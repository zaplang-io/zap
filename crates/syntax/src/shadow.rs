//! Built-in name shadowing for the program's own top-level names (#2458, #2457).
//!
//! Python resolves a bare name through the enclosing function, then the module,
//! then the `builtins` module, so a module-level `def len(...)` (or `class
//! range`, or `len = 3`) shadows the built-in for every reference in that
//! module, while every other module, including `builtins` itself, keeps the
//! real built-in. Zap keeps its built-ins, its pure-Zap prelude and its
//! runtime seams (`zap_*`) in one flat namespace with the program's names, and
//! the checker and the lowerer special-case a built-in by NAME in many places.
//!
//! This pass restores the Python model without touching any of those places.
//! [`rename_shadowing_items`] runs over the program's own items (never the
//! prelude) inside [`crate::parser::with_prelude`], the single helper that sema,
//! monomorphization and lowering all call. A top-level user definition whose
//! name is reserved (see [`is_reserved_value_name`]) is renamed to the
//! unspellable-in-practice [`SHADOW_PREFIX`]`<name>`, and so is every reference
//! to it in the program's own code, so:
//!
//! * no built-in special case can ever match the user definition (the name is
//!   different), wherever the special case sits;
//! * the prelude, which is not rewritten, keeps reaching the real built-in;
//! * a user function named like a runtime seam (`zap_str_concat`, #2457) or a
//!   prelude function (`new_counter`) no longer replaces it for the calls the
//!   compiler or the prelude generate.
//!
//! References are resolved with the same scoping rule modlink uses for an
//! imported module's own symbols (`crates/driver/src/modlink/rewrite.rs`): a
//! name bound anywhere in a callable (parameter, local, loop target, `with`/
//! `except`/pattern binding, lambda parameter, comprehension variable) is a
//! local throughout that callable and is never renamed. The entry module and an
//! imported module therefore shadow in exactly the same way. A local named like
//! a built-in is handled by the checker and the lowerer, which resolve a call
//! through an in-scope local before any built-in.
//!
//! f-string replacement fields are re-parsed from the literal text by sema,
//! monomorphization and lowering, so they are invisible to an AST rewrite. When
//! a field refers to a renamed name, the renamed field expressions are recorded
//! in `Expr::Str::fstring_fields`, which all three consumers prefer over the
//! re-parsed ones.
//!
//! [`display_name`] / [`demangle_text`] strip the prefix again for anything a
//! user reads: diagnostics, `repr`, reflection names.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use crate::ast::{
    Arg, BindTarget, Block, CompClause, DictItem, Expr, Function, Item, Pattern, SelectOp, Stmt,
    Type, TypeParam,
};

/// The prefix a shadowing user definition is renamed with. Identifier
/// characters only, so the renamed symbol is a valid ZIR / LLVM name, and no
/// `$` (monomorphization splits instance names such as `Box$int64` on it).
pub const SHADOW_PREFIX: &str = "__zr_";

/// Every bare name the checker or the lowerer special-cases as a built-in
/// callable (a function call `name(...)`, a subscripted constructor
/// `name[T](...)` or a function value). A user top-level definition with one of
/// these names shadows the built-in in the program's own code.
///
/// Exception class names (`ValueError`, ...) are not listed: a user type of
/// that name already takes precedence through the checker's user-type check.
/// Kept in step with `zapc_sema::BUILTINS` and the lowering call dispatch by
/// the `builtin_callables_cover_*` tests in sema and ir.
pub const BUILTIN_CALLABLES: &[&str] = &[
    // I/O and core built-ins.
    "print",
    "input",
    "open",
    "close",
    "range",
    "len",
    "checkpoint",
    "hash_combine",
    // C FFI buffer heads (`with pin(buf) as p:`, `with leaf(n) as b:`).
    "pin",
    "leaf",
    // Numeric built-ins.
    "sum",
    "min",
    "max",
    "abs",
    "divmod",
    "round",
    "pow",
    // Iteration built-ins.
    "any",
    "all",
    "reversed",
    "enumerate",
    "zip",
    "iter",
    "next",
    "map",
    "filter",
    "sorted",
    // Array built-ins.
    "dot",
    "concatenate",
    "stack",
    "where",
    "sort",
    "argsort",
    "argmin",
    "argmax",
    "searchsorted",
    "partition",
    "argpartition",
    "unique",
    "zeros",
    "ones",
    "full",
    "arange",
    "linspace",
    // Conversions and constructors.
    "ord",
    "chr",
    "char",
    "str",
    "int",
    "float",
    "bigint",
    "complex",
    "bool",
    "bytes",
    "bytearray",
    "list",
    "tuple",
    "dict",
    "set",
    "deque",
    "oset",
    "heap",
    "array",
    "channel",
    "AtomicArray",
    "ContextVar",
    "format",
    "repr",
    "ascii",
    "bin",
    "oct",
    "hex",
    // Introspection.
    "reflect_has",
    "reflect_names",
    "reflect_params",
    "reflect_param_type",
    "reflect_param_has_default",
    "reflect_param_annotations",
    "reflect_sig",
    "isinstance",
    "issubclass",
    "dir",
    "id",
    "callable",
    "type",
    "vars",
    "getattr",
    "hasattr",
    "setattr",
    "delattr",
    "Any",
    // Internal test hooks and REPL entry points the dispatch also matches.
    "__netpoll_selftest",
    "__signal_selftest",
    "__gc_finalizer_selftest",
    "__ht_resize_count",
    "__raise_signal",
    "__signal_drain",
    "__repl_load_i64",
    "__repl_load_f64",
    "__repl_load_ptr",
    "__repl_store_i64",
    "__repl_store_f64",
    "__repl_store_ptr",
];

/// Is `name` a built-in callable name (see [`BUILTIN_CALLABLES`])?
pub fn is_builtin_callable(name: &str) -> bool {
    BUILTIN_CALLABLES.contains(&name)
}

/// The names of every free function the prelude can inject (the full needle
/// prelude with every optional part, the operator interfaces and the library
/// `@derive(Json)` codec). Computed once.
fn prelude_function_names() -> &'static HashSet<String> {
    static NAMES: OnceLock<HashSet<String>> = OnceLock::new();
    NAMES.get_or_init(|| {
        let mut items = crate::parser::prelude_items_with_opts(true, true, true);
        items.extend(crate::parser::operator_prelude_items());
        items.extend(crate::parser::json_derive_items());
        items
            .iter()
            .filter_map(|it| match it {
                Item::Function(f) => Some(f.name.clone()),
                _ => None,
            })
            .collect()
    })
}

/// Is a program top-level VALUE name (a function or a module-level variable)
/// reserved, so that the program's definition must be renamed to shadow it?
///
/// * a built-in callable (`len`, `open`, `range`, ...);
/// * the runtime seam namespace `zap_*` that lowering emits calls to (#2457);
/// * a prelude free function (`new_counter`, `__zap_open`, ...), which seam
///   rewrites and other prelude code call by name;
/// * a name that already carries [`SHADOW_PREFIX`], so the renaming stays
///   one-to-one.
pub fn is_reserved_value_name(name: &str) -> bool {
    // `__zap*` is not reserved as a prefix: the driver injects synthetic entry
    // thunks such as `__zap_build_entry` into the program's own items, and the
    // prelude's `__zap_*` helpers are covered by `prelude_function_names`.
    is_builtin_callable(name)
        || name.starts_with("zap_")
        || name.starts_with(SHADOW_PREFIX)
        || prelude_function_names().contains(name)
}

/// Is a program top-level TYPE name (struct, enum, interface, type alias)
/// reserved? Only a built-in callable name: Python has one namespace, so a
/// `class range` shadows `range()` exactly like a `def range` does. A user type
/// named like a PRELUDE type keeps its existing rule (#689: the prelude type and
/// everything built on it is dropped), so it is not renamed here.
pub fn is_reserved_type_name(name: &str) -> bool {
    is_builtin_callable(name) || name.starts_with(SHADOW_PREFIX)
}

/// The renamed form of a shadowing definition.
pub fn shadow_name(name: &str) -> String {
    format!("{SHADOW_PREFIX}{name}")
}

/// The name a user wrote for a (possibly renamed) symbol: strips one
/// [`SHADOW_PREFIX`]. Instance and method names keep their suffix
/// (`__zr_range__size` -> `range__size`).
pub fn display_name(name: &str) -> &str {
    name.strip_prefix(SHADOW_PREFIX).unwrap_or(name)
}

/// [`display_name`] applied to every symbol inside a message, e.g. a
/// diagnostic `too many arguments to '__zr_len'` -> `... to 'len'`. Removes one
/// prefix at each occurrence that starts an identifier.
pub fn demangle_text(text: &str) -> std::borrow::Cow<'_, str> {
    if !text.contains(SHADOW_PREFIX) {
        return std::borrow::Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let mut prev: Option<char> = None;
    while let Some(pos) = rest.find(SHADOW_PREFIX) {
        let (head, tail) = rest.split_at(pos);
        out.push_str(head);
        let before = head.chars().last().or(prev);
        let starts_ident = !before.is_some_and(|c| c.is_alphanumeric() || c == '_');
        if starts_ident {
            rest = &tail[SHADOW_PREFIX.len()..];
            prev = Some('_');
            // Keep a doubly prefixed name's inner prefix: `__zr___zr_x` -> `__zr_x`.
            if let Some(after) = rest.strip_prefix(SHADOW_PREFIX) {
                out.push_str(SHADOW_PREFIX);
                rest = after;
            }
        } else {
            out.push_str(SHADOW_PREFIX);
            rest = &tail[SHADOW_PREFIX.len()..];
            prev = Some('_');
        }
    }
    out.push_str(rest);
    std::borrow::Cow::Owned(out)
}

/// Rename the program's top-level definitions that shadow a reserved name, and
/// every reference to them in the program's own items. `items` must be the
/// program's items only (never the prelude). A program with no such
/// definition is left untouched, byte for byte.
pub fn rename_shadowing_items(items: &mut [Item]) {
    let mut values: HashMap<String, String> = HashMap::new();
    let mut types: HashMap<String, String> = HashMap::new();
    for it in items.iter() {
        collect_top_level(it, &mut values, &mut types);
    }
    if values.is_empty() && types.is_empty() {
        return;
    }
    let rw = Renamer {
        values: &values,
        types: &types,
    };
    for it in items.iter_mut() {
        rw.item(it);
    }
}

fn collect_top_level(
    it: &Item,
    values: &mut HashMap<String, String>,
    types: &mut HashMap<String, String>,
) {
    let mut value = |n: &str| {
        if is_reserved_value_name(n) {
            values.insert(n.to_string(), shadow_name(n));
        }
    };
    match it {
        Item::Function(f) => value(&f.name),
        Item::Stmt(st) => {
            let mut bound = HashSet::new();
            top_level_stmt_bindings(st, &mut bound);
            for n in &bound {
                value(n);
            }
        }
        Item::Struct(s) => type_name(&s.name, types),
        Item::Enum(e) => type_name(&e.name, types),
        Item::Interface(i) => type_name(&i.name, types),
        Item::TypeAlias(a) => type_name(&a.name, types),
        Item::Cfg(c) => {
            for arm in &c.arms {
                for it in &arm.body {
                    collect_top_level(it, values, types);
                }
            }
            if let Some(els) = &c.else_body {
                for it in els {
                    collect_top_level(it, values, types);
                }
            }
        }
        Item::Annotation(_)
        | Item::Decorator(_)
        | Item::Import(_)
        | Item::Extern(_)
        | Item::Link(_) => {}
    }
}

fn type_name(n: &str, types: &mut HashMap<String, String>) {
    if is_reserved_type_name(n) {
        types.insert(n.to_string(), shadow_name(n));
    }
}

/// The module-level names a top-level statement binds (`int64 len = 3`,
/// `len = 3`, `(a, b) = ...`).
fn top_level_stmt_bindings(st: &Stmt, s: &mut HashSet<String>) {
    match st {
        Stmt::Let { name, .. } => {
            s.insert(name.clone());
        }
        Stmt::LetTuple { target, .. } | Stmt::AssignTuple { target, .. } => {
            bindtarget_names(target, s)
        }
        Stmt::Assign {
            target: Expr::Name(n, _),
            ..
        } => {
            s.insert(n.clone());
        }
        Stmt::AssignChain { targets, .. } => {
            for t in targets {
                if let Expr::Name(n, _) = t {
                    s.insert(n.clone());
                }
            }
        }
        _ => {}
    }
}

struct Renamer<'a> {
    values: &'a HashMap<String, String>,
    types: &'a HashMap<String, String>,
}

/// The names bound in one callable (flat, as in modlink), plus the type
/// parameters in scope.
struct Scope {
    locals: HashSet<String>,
    tparams: HashSet<String>,
}

impl Scope {
    fn with_locals(&self, extra: impl Iterator<Item = String>) -> Scope {
        let mut locals = self.locals.clone();
        locals.extend(extra);
        Scope {
            locals,
            tparams: self.tparams.clone(),
        }
    }

    fn module() -> Scope {
        Scope {
            locals: HashSet::new(),
            tparams: HashSet::new(),
        }
    }
}

impl Renamer<'_> {
    fn value(&self, name: &mut String, sc: &Scope) -> bool {
        if sc.locals.contains(name.as_str()) {
            return false;
        }
        match self
            .values
            .get(name.as_str())
            .or_else(|| self.types.get(name.as_str()))
        {
            Some(new) => {
                *name = new.clone();
                true
            }
            None => false,
        }
    }

    fn type_ref(&self, name: &mut String, sc: &Scope) -> bool {
        if sc.tparams.contains(name.as_str()) {
            return false;
        }
        match self.types.get(name.as_str()) {
            Some(new) => {
                *name = new.clone();
                true
            }
            None => false,
        }
    }

    // --- items -----------------------------------------------------------

    fn item(&self, it: &mut Item) {
        match it {
            Item::Function(f) => {
                if let Some(new) = self.values.get(&f.name) {
                    f.name = new.clone();
                }
                self.function(f, &HashSet::new());
            }
            Item::Struct(s) => {
                if let Some(new) = self.types.get(&s.name) {
                    s.name = new.clone();
                }
                let tp = tparam_set(&s.generics, &HashSet::new());
                let sc = Scope {
                    locals: HashSet::new(),
                    tparams: tp.clone(),
                };
                self.decorators(&mut s.decorators, &sc);
                self.type_params(&mut s.generics, &sc);
                for f in &mut s.fields {
                    self.ty(&mut f.ty, &sc);
                    if let Some(d) = &mut f.default {
                        self.expr(d, &sc);
                    }
                    self.decorators(&mut f.decorators, &sc);
                }
                for m in &mut s.methods {
                    self.function(m, &tp);
                }
            }
            Item::Enum(e) => {
                if let Some(new) = self.types.get(&e.name) {
                    e.name = new.clone();
                }
                let tp = tparam_set(&e.generics, &HashSet::new());
                let sc = Scope {
                    locals: HashSet::new(),
                    tparams: tp.clone(),
                };
                self.decorators(&mut e.decorators, &sc);
                self.type_params(&mut e.generics, &sc);
                for v in &mut e.variants {
                    for f in &mut v.fields {
                        self.ty(&mut f.ty, &sc);
                    }
                    if let Some(val) = &mut v.value {
                        self.expr(val, &sc);
                    }
                }
                for m in &mut e.methods {
                    self.function(m, &tp);
                }
            }
            Item::Interface(i) => {
                if let Some(new) = self.types.get(&i.name) {
                    i.name = new.clone();
                }
                let mut tp = tparam_set(&i.generics, &HashSet::new());
                tp.extend(i.assoc_types.iter().map(|a| a.name.clone()));
                let sc = Scope {
                    locals: HashSet::new(),
                    tparams: tp,
                };
                self.type_params(&mut i.generics, &sc);
                for parent in &mut i.supertypes {
                    self.ty(parent, &sc);
                }
                for m in &mut i.methods {
                    for p in &mut m.params {
                        if let Some(t) = &mut p.ty {
                            self.ty(t, &sc);
                        }
                    }
                    if let Some(r) = &mut m.ret {
                        self.ty(r, &sc);
                    }
                }
            }
            Item::TypeAlias(a) => {
                if let Some(new) = self.types.get(&a.name) {
                    a.name = new.clone();
                }
                let sc = Scope {
                    locals: HashSet::new(),
                    tparams: tparam_set(&a.generics, &HashSet::new()),
                };
                self.ty(&mut a.target, &sc);
            }
            Item::Annotation(a) => {
                let sc = Scope::module();
                for f in &mut a.fields {
                    self.ty(&mut f.ty, &sc);
                    if let Some(d) = &mut f.default {
                        self.expr(d, &sc);
                    }
                }
            }
            Item::Decorator(d) => {
                let mut locals: HashSet<String> = d.params.iter().map(|p| p.name.clone()).collect();
                for m in &d.members {
                    locals.extend(m.params.iter().cloned());
                    if let Some(b) = &m.body {
                        block_bindings(b, &mut locals);
                    }
                    if let Some(w) = &m.wrap {
                        locals.insert(w.inner_name.clone());
                        locals.extend(w.inner_params.iter().map(|p| p.name.clone()));
                        for st in &w.trailer {
                            stmt_bindings(st, &mut locals);
                        }
                    }
                }
                let sc = Scope {
                    locals,
                    tparams: HashSet::new(),
                };
                for p in &mut d.params {
                    if let Some(t) = &mut p.ty {
                        self.ty(t, &sc);
                    }
                    if let Some(def) = &mut p.default {
                        self.expr(def, &sc);
                    }
                }
                for m in &mut d.members {
                    if let Some(b) = &mut m.body {
                        self.block(b, &sc);
                    }
                    if let Some(w) = &mut m.wrap {
                        for st in &mut w.trailer {
                            self.stmt(st, &sc);
                        }
                    }
                }
            }
            Item::Stmt(st) => {
                // Module-level code: its bindings are module globals (already in
                // `values` when reserved); lambda parameters and comprehension
                // variables are its only locals.
                let mut locals = HashSet::new();
                stmt_expr_bindings(st, &mut locals);
                let sc = Scope {
                    locals,
                    tparams: HashSet::new(),
                };
                self.stmt_module_level(st, &sc);
            }
            Item::Cfg(c) => {
                for arm in &mut c.arms {
                    for it in &mut arm.body {
                        self.item(it);
                    }
                }
                if let Some(els) = &mut c.else_body {
                    for it in els {
                        self.item(it);
                    }
                }
            }
            Item::Import(_) | Item::Extern(_) | Item::Link(_) => {}
        }
    }

    fn function(&self, f: &mut Function, outer_tparams: &HashSet<String>) {
        let tparams = tparam_set(&f.generics, outer_tparams);
        let mut locals: HashSet<String> = f.params.iter().map(|p| p.name.clone()).collect();
        block_bindings(&f.body, &mut locals);
        let sc = Scope { locals, tparams };
        // Defaults and decorator arguments are evaluated outside the body, but
        // treating the body's bindings as locals there only ever renames less.
        self.decorators(&mut f.decorators, &sc);
        self.type_params(&mut f.generics, &sc);
        for p in &mut f.params {
            if let Some(t) = &mut p.ty {
                self.ty(t, &sc);
            }
            if let Some(d) = &mut p.default {
                self.expr(d, &sc);
            }
            self.decorators(&mut p.decorators, &sc);
        }
        if let Some(r) = &mut f.ret {
            self.ty(r, &sc);
        }
        self.block(&mut f.body, &sc);
    }

    fn decorators(&self, ds: &mut [crate::ast::Decorator], sc: &Scope) {
        for d in ds {
            self.args(&mut d.args, sc);
        }
    }

    fn type_params(&self, ps: &mut [TypeParam], sc: &Scope) {
        for p in ps {
            if let Some(b) = &mut p.bound {
                self.ty(b, sc);
            }
        }
    }

    fn ty(&self, t: &mut Type, sc: &Scope) {
        match t {
            Type::Named { name, args, .. } => {
                self.type_ref(name, sc);
                for a in args {
                    self.ty(a, sc);
                }
            }
            Type::Tuple { elems, .. } => {
                for e in elems {
                    self.ty(e, sc);
                }
            }
            Type::Func { params, ret, .. } => {
                for p in params {
                    self.ty(p, sc);
                }
                if let Some(r) = ret {
                    self.ty(r, sc);
                }
            }
        }
    }

    // --- statements -------------------------------------------------------

    fn block(&self, b: &mut Block, sc: &Scope) {
        for st in &mut b.stmts {
            self.stmt(st, sc);
        }
    }

    /// A top-level statement: a binding of a renamed module global is renamed
    /// along with the references (a local statement never renames its own
    /// binding: the name is a local there).
    fn stmt_module_level(&self, st: &mut Stmt, sc: &Scope) {
        if let Stmt::Let { name, .. } = st {
            if let Some(new) = self.values.get(name.as_str()) {
                *name = new.clone();
            }
        }
        if let Stmt::LetTuple { target, .. } = st {
            self.bindtarget_global(target);
        }
        self.stmt(st, sc);
    }

    fn bindtarget_global(&self, t: &mut BindTarget) {
        match t {
            BindTarget::Elem(Expr::Name(n, _)) => {
                if let Some(new) = self.values.get(n.as_str()) {
                    *n = new.clone();
                }
            }
            BindTarget::Elem(_) => {}
            BindTarget::Rest(inner, _) => self.bindtarget_global(inner),
            BindTarget::Tuple(parts, _) => {
                for p in parts {
                    self.bindtarget_global(p);
                }
            }
        }
    }

    fn stmt(&self, st: &mut Stmt, sc: &Scope) {
        match st {
            Stmt::Let { ty, value, .. } => {
                if let Some(t) = ty {
                    self.ty(t, sc);
                }
                self.expr(value, sc);
            }
            Stmt::LetTuple {
                ty, target, value, ..
            } => {
                if let Some(t) = ty {
                    self.ty(t, sc);
                }
                self.bindtarget(target, sc);
                self.expr(value, sc);
            }
            Stmt::AssignTuple { target, value, .. } => {
                self.bindtarget(target, sc);
                self.expr(value, sc);
            }
            Stmt::Assign { target, value, .. } | Stmt::AugAssign { target, value, .. } => {
                self.expr(target, sc);
                self.expr(value, sc);
            }
            Stmt::AssignChain { targets, value, .. } => {
                for t in targets {
                    self.expr(t, sc);
                }
                self.expr(value, sc);
            }
            Stmt::Expr(e) => self.expr(e, sc),
            Stmt::If {
                branches,
                else_block,
                ..
            } => {
                for (c, b) in branches {
                    self.expr(c, sc);
                    self.block(b, sc);
                }
                if let Some(b) = else_block {
                    self.block(b, sc);
                }
            }
            Stmt::While { cond, body, .. } | Stmt::DoWhile { body, cond, .. } => {
                self.expr(cond, sc);
                self.block(body, sc);
            }
            Stmt::For {
                target, iter, body, ..
            }
            | Stmt::ComptimeFor {
                target, iter, body, ..
            } => {
                self.expr(target, sc);
                self.expr(iter, sc);
                self.block(body, sc);
            }
            Stmt::Match {
                scrutinee, arms, ..
            } => {
                self.expr(scrutinee, sc);
                for arm in arms {
                    self.pattern(&mut arm.pattern, sc);
                    if let Some(g) = &mut arm.guard {
                        self.expr(g, sc);
                    }
                    self.block(&mut arm.body, sc);
                }
            }
            Stmt::Select { cases, .. } => {
                for case in cases {
                    match &mut case.op {
                        SelectOp::Recv { chan, .. } => self.expr(chan, sc),
                        SelectOp::Send { chan, value } => {
                            self.expr(chan, sc);
                            self.expr(value, sc);
                        }
                        SelectOp::Default => {}
                    }
                    self.block(&mut case.body, sc);
                }
            }
            Stmt::Cfg(c) => {
                for arm in &mut c.arms {
                    self.block(&mut arm.body, sc);
                }
                if let Some(b) = &mut c.else_body {
                    self.block(b, sc);
                }
            }
            Stmt::Return { value, .. } => {
                if let Some(v) = value {
                    self.expr(v, sc);
                }
            }
            Stmt::Raise { value, cause, .. } => {
                if let Some(v) = value {
                    self.expr(v, sc);
                }
                if let Some(c) = cause {
                    self.expr(c, sc);
                }
            }
            Stmt::Assert { cond, msg, .. } => {
                self.expr(cond, sc);
                if let Some(m) = msg {
                    self.expr(m, sc);
                }
            }
            Stmt::Try {
                body,
                excepts,
                finally,
                ..
            } => {
                self.block(body, sc);
                for ex in excepts {
                    if let Some(t) = &mut ex.ty {
                        self.ty(t, sc);
                    }
                    self.block(&mut ex.body, sc);
                }
                if let Some(f) = finally {
                    self.block(f, sc);
                }
            }
            Stmt::With { items, body, .. } => {
                for item in items {
                    self.expr(&mut item.expr, sc);
                }
                self.block(body, sc);
            }
            Stmt::Unsafe { body, .. } => self.block(body, sc),
            Stmt::Spawn { call, .. } => self.expr(call, sc),
            Stmt::Scope { opts, body, .. } => {
                self.args(opts, sc);
                self.block(body, sc);
            }
            Stmt::Del { target, .. } => self.expr(target, sc),
            Stmt::Break(_) | Stmt::Continue(_) | Stmt::Pass(_) => {}
        }
    }

    fn bindtarget(&self, t: &mut BindTarget, sc: &Scope) {
        match t {
            BindTarget::Elem(e) => self.expr(e, sc),
            BindTarget::Rest(inner, _) => self.bindtarget(inner, sc),
            BindTarget::Tuple(parts, _) => {
                for p in parts {
                    self.bindtarget(p, sc);
                }
            }
        }
    }

    fn pattern(&self, p: &mut Pattern, sc: &Scope) {
        match p {
            Pattern::Struct { path, args, .. } => {
                // The head names a type (`range(n=1)`, `Shape.Circle(...)`):
                // rename it when the program's type shadows a built-in.
                if let Some(first) = path.first_mut() {
                    self.type_ref(first, sc);
                }
                if let Some(args) = args {
                    for a in args {
                        self.pattern(&mut a.pattern, sc);
                    }
                }
            }
            Pattern::Literal(e) => self.expr(e, sc),
            Pattern::Or(ps, _) | Pattern::Sequence(ps, _) | Pattern::Tuple(ps, _) => {
                for p in ps {
                    self.pattern(p, sc);
                }
            }
            Pattern::As { pattern, .. } => self.pattern(pattern, sc),
            Pattern::Type { ty, .. } => self.ty(ty, sc),
            Pattern::ComptimeVariants { iter, .. } => self.expr(iter, sc),
            Pattern::Wildcard(_) | Pattern::Capture { .. } | Pattern::Rest { .. } => {}
        }
    }

    // --- expressions ------------------------------------------------------

    fn args(&self, args: &mut [Arg], sc: &Scope) {
        for a in args {
            self.expr(&mut a.value, sc);
        }
    }

    /// A comprehension's clauses: each clause's variable is in scope for the
    /// later clauses, the filters and the element (returned scope), not for
    /// its own iterable.
    fn comp(&self, clauses: &mut [CompClause], sc: &Scope, hit: &mut bool) -> Scope {
        let mut cur = sc.with_locals(std::iter::empty());
        for c in clauses {
            *hit |= self.expr_hit(&mut c.iter, &cur);
            cur.locals.insert(c.var.clone());
            for f in &mut c.ifs {
                *hit |= self.expr_hit(f, &cur);
            }
        }
        cur
    }

    fn expr(&self, e: &mut Expr, sc: &Scope) {
        self.expr_hit(e, sc);
    }

    /// Rewrite `e`; returns whether anything was renamed (used for f-string
    /// fields).
    fn expr_hit(&self, e: &mut Expr, sc: &Scope) -> bool {
        let mut hit = false;
        self.expr_inner(e, sc, &mut hit);
        hit
    }

    fn expr_inner(&self, e: &mut Expr, sc: &Scope, hit: &mut bool) {
        let mut sub = |x: &mut Expr| {
            if self.expr_hit(x, sc) {
                *hit = true;
            }
        };
        match e {
            Expr::Name(n, _) => {
                if self.value(n, sc) {
                    *hit = true;
                }
            }
            Expr::Str {
                value,
                fstring: true,
                span,
                fstring_fields,
                ..
            } => {
                if fstring_fields.is_empty() {
                    let base = span.start.saturating_add(2);
                    let (parts, errs) = crate::fstring::split_fstring(value, base);
                    if !errs.is_empty() {
                        return;
                    }
                    let mut fields: Vec<Expr> = parts
                        .into_iter()
                        .filter_map(|p| match p {
                            crate::fstring::FStringPart::Field { expr, .. } => Some(expr),
                            crate::fstring::FStringPart::Text(_) => None,
                        })
                        .collect();
                    let mut any = false;
                    for f in &mut fields {
                        any |= self.expr_hit(f, sc);
                    }
                    if any {
                        *fstring_fields = fields;
                        *hit = true;
                    }
                } else {
                    for f in fstring_fields.iter_mut() {
                        sub(f);
                    }
                }
            }
            Expr::Str { .. }
            | Expr::Int(..)
            | Expr::Float(..)
            | Expr::Imaginary(..)
            | Expr::Bool(..)
            | Expr::None(_) => {}
            Expr::Tuple(xs, _) | Expr::List(xs, _) | Expr::Set(xs, _) => {
                for x in xs {
                    sub(x);
                }
            }
            Expr::Dict(items, _) => {
                for it in items {
                    match it {
                        DictItem::Pair(k, v) => {
                            sub(k);
                            sub(v);
                        }
                        DictItem::Spread(x) => sub(x),
                    }
                }
            }
            Expr::Starred { value, .. } => sub(value),
            Expr::ListComp { elem, clauses, .. }
            | Expr::SetComp { elem, clauses, .. }
            | Expr::GenExp { elem, clauses, .. } => {
                let inner = self.comp(clauses, sc, hit);
                *hit |= self.expr_hit(elem, &inner);
            }
            Expr::DictComp {
                key,
                value,
                clauses,
                ..
            } => {
                let inner = self.comp(clauses, sc, hit);
                *hit |= self.expr_hit(key, &inner);
                *hit |= self.expr_hit(value, &inner);
            }
            Expr::Comptime { expr, .. } | Expr::Unary { expr, .. } => sub(expr),
            Expr::Binary { lhs, rhs, .. } => {
                sub(lhs);
                sub(rhs);
            }
            Expr::Compare { first, rest, .. } => {
                sub(first);
                for (_, x) in rest {
                    sub(x);
                }
            }
            Expr::Call { callee, args, .. } => {
                sub(callee);
                for a in args {
                    sub(&mut a.value);
                }
            }
            Expr::Index { base, index, .. } => {
                sub(base);
                sub(index);
            }
            Expr::Slice {
                base, lo, hi, step, ..
            } => {
                sub(base);
                for x in [lo, hi, step].into_iter().flatten() {
                    sub(x);
                }
            }
            Expr::SliceSpec { lo, hi, step, .. } => {
                for x in [lo, hi, step].into_iter().flatten() {
                    sub(x);
                }
            }
            // `base.name`: only the base is a reference; the attribute name is
            // a field / method / module member, never a renamed global.
            Expr::Attr { base, .. } => sub(base),
            Expr::Lambda { params, body, .. } => {
                let inner = sc.with_locals(params.iter().cloned());
                *hit |= self.expr_hit(body, &inner);
            }
            Expr::RegexMatch { subject, .. } | Expr::RegexSubst { subject, .. } => sub(subject),
            Expr::ChanRecv { chan, .. } => sub(chan),
            Expr::Yield { value, .. } => {
                if let Some(v) = value {
                    sub(v);
                }
            }
            Expr::IfElse {
                cond, then, els, ..
            } => {
                sub(cond);
                sub(then);
                sub(els);
            }
            Expr::Named { value, .. } => sub(value),
            Expr::TypeArg { ty, .. } => {
                let mut t = (**ty).clone();
                if self.ty_hit(&mut t, sc) {
                    **ty = t;
                    *hit = true;
                }
            }
            Expr::Cast { expr, ty, .. } => {
                sub(expr);
                let mut t = (**ty).clone();
                if self.ty_hit(&mut t, sc) {
                    **ty = t;
                    *hit = true;
                }
            }
        }
    }

    fn ty_hit(&self, t: &mut Type, sc: &Scope) -> bool {
        let before = format!("{t:?}");
        self.ty(t, sc);
        format!("{t:?}") != before
    }
}

fn tparam_set(generics: &[TypeParam], outer: &HashSet<String>) -> HashSet<String> {
    let mut s = outer.clone();
    s.extend(generics.iter().map(|g| g.name.clone()));
    s
}

// --- binding collection (the modlink rule: flat per callable) -------------

fn block_bindings(b: &Block, s: &mut HashSet<String>) {
    for st in &b.stmts {
        stmt_bindings(st, s);
    }
}

fn stmt_bindings(st: &Stmt, s: &mut HashSet<String>) {
    match st {
        Stmt::Let { name, .. } => {
            s.insert(name.clone());
        }
        Stmt::LetTuple { target, .. } | Stmt::AssignTuple { target, .. } => {
            bindtarget_names(target, s)
        }
        Stmt::Assign {
            target: Expr::Name(n, _),
            ..
        } => {
            s.insert(n.clone());
        }
        Stmt::AssignChain { targets, .. } => {
            for t in targets {
                if let Expr::Name(n, _) = t {
                    s.insert(n.clone());
                }
            }
        }
        Stmt::For { target, body, .. } | Stmt::ComptimeFor { target, body, .. } => {
            target_names(target, s);
            block_bindings(body, s);
        }
        Stmt::If {
            branches,
            else_block,
            ..
        } => {
            for (_, b) in branches {
                block_bindings(b, s);
            }
            if let Some(b) = else_block {
                block_bindings(b, s);
            }
        }
        Stmt::While { body, .. }
        | Stmt::DoWhile { body, .. }
        | Stmt::Unsafe { body, .. }
        | Stmt::Scope { body, .. } => block_bindings(body, s),
        Stmt::Select { cases, .. } => {
            for case in cases {
                if let SelectOp::Recv { value, ok, .. } = &case.op {
                    s.insert(value.clone());
                    if let Some(okn) = ok {
                        s.insert(okn.clone());
                    }
                }
                block_bindings(&case.body, s);
            }
        }
        Stmt::Match { arms, .. } => {
            for arm in arms {
                pattern_bindings(&arm.pattern, s);
                block_bindings(&arm.body, s);
            }
        }
        Stmt::Try {
            body,
            excepts,
            finally,
            ..
        } => {
            block_bindings(body, s);
            for ex in excepts {
                if let Some(b) = &ex.binding {
                    s.insert(b.clone());
                }
                block_bindings(&ex.body, s);
            }
            if let Some(f) = finally {
                block_bindings(f, s);
            }
        }
        Stmt::With { items, body, .. } => {
            for item in items {
                if let Some(a) = &item.alias {
                    s.insert(a.clone());
                }
            }
            block_bindings(body, s);
        }
        Stmt::Cfg(c) => {
            for arm in &c.arms {
                block_bindings(&arm.body, s);
            }
            if let Some(b) = &c.else_body {
                block_bindings(b, s);
            }
        }
        _ => {}
    }
    stmt_expr_bindings(st, s);
}

/// Lambda parameters, comprehension variables and walrus targets inside the
/// expressions a statement carries (not inside its nested blocks, which
/// [`stmt_bindings`] visits itself).
fn stmt_expr_bindings(st: &Stmt, s: &mut HashSet<String>) {
    let mut visit = |e: &Expr| expr_bindings(e, s);
    match st {
        Stmt::Let { value, .. }
        | Stmt::LetTuple { value, .. }
        | Stmt::AssignTuple { value, .. } => visit(value),
        Stmt::Assign { target, value, .. } | Stmt::AugAssign { target, value, .. } => {
            visit(target);
            visit(value);
        }
        Stmt::AssignChain { targets, value, .. } => {
            for t in targets {
                visit(t);
            }
            visit(value);
        }
        Stmt::Expr(e) | Stmt::Spawn { call: e, .. } | Stmt::Del { target: e, .. } => visit(e),
        Stmt::If { branches, .. } => {
            for (c, _) in branches {
                visit(c);
            }
        }
        Stmt::While { cond, .. } | Stmt::DoWhile { cond, .. } => visit(cond),
        Stmt::For { iter, .. } | Stmt::ComptimeFor { iter, .. } => visit(iter),
        Stmt::Match {
            scrutinee, arms, ..
        } => {
            visit(scrutinee);
            for arm in arms {
                if let Some(g) = &arm.guard {
                    visit(g);
                }
            }
        }
        Stmt::Select { cases, .. } => {
            for case in cases {
                match &case.op {
                    SelectOp::Recv { chan, .. } => visit(chan),
                    SelectOp::Send { chan, value } => {
                        visit(chan);
                        visit(value);
                    }
                    SelectOp::Default => {}
                }
            }
        }
        Stmt::Return { value: Some(v), .. } => visit(v),
        Stmt::Raise { value, cause, .. } => {
            for v in [value, cause].into_iter().flatten() {
                visit(v);
            }
        }
        Stmt::Assert { cond, msg, .. } => {
            visit(cond);
            if let Some(m) = msg {
                visit(m);
            }
        }
        Stmt::With { items, .. } => {
            for item in items {
                visit(&item.expr);
            }
        }
        Stmt::Scope { opts, .. } => {
            for a in opts {
                visit(&a.value);
            }
        }
        _ => {}
    }
}

fn expr_bindings(e: &Expr, s: &mut HashSet<String>) {
    match e {
        // A lambda's parameters and a comprehension's variables are scoped to
        // that expression (handled in `Renamer::expr_inner`), as in Python; only
        // a walrus target inside them binds in the enclosing callable.
        Expr::Lambda { body, .. } => expr_bindings(body, s),
        Expr::ListComp { elem, clauses, .. }
        | Expr::SetComp { elem, clauses, .. }
        | Expr::GenExp { elem, clauses, .. } => {
            comp_bindings(clauses, s);
            expr_bindings(elem, s);
        }
        Expr::DictComp {
            key,
            value,
            clauses,
            ..
        } => {
            comp_bindings(clauses, s);
            expr_bindings(key, s);
            expr_bindings(value, s);
        }
        Expr::Named { name, value, .. } => {
            s.insert(name.clone());
            expr_bindings(value, s);
        }
        Expr::Tuple(xs, _) | Expr::List(xs, _) | Expr::Set(xs, _) => {
            for x in xs {
                expr_bindings(x, s);
            }
        }
        Expr::Dict(items, _) => {
            for it in items {
                match it {
                    DictItem::Pair(k, v) => {
                        expr_bindings(k, s);
                        expr_bindings(v, s);
                    }
                    DictItem::Spread(x) => expr_bindings(x, s),
                }
            }
        }
        Expr::Starred { value: x, .. }
        | Expr::Comptime { expr: x, .. }
        | Expr::Unary { expr: x, .. }
        | Expr::Attr { base: x, .. }
        | Expr::ChanRecv { chan: x, .. }
        | Expr::Cast { expr: x, .. }
        | Expr::RegexMatch { subject: x, .. }
        | Expr::RegexSubst { subject: x, .. } => expr_bindings(x, s),
        Expr::Binary { lhs, rhs, .. } => {
            expr_bindings(lhs, s);
            expr_bindings(rhs, s);
        }
        Expr::Compare { first, rest, .. } => {
            expr_bindings(first, s);
            for (_, x) in rest {
                expr_bindings(x, s);
            }
        }
        Expr::Call { callee, args, .. } => {
            expr_bindings(callee, s);
            for a in args {
                expr_bindings(&a.value, s);
            }
        }
        Expr::Index { base, index, .. } => {
            expr_bindings(base, s);
            expr_bindings(index, s);
        }
        Expr::Slice {
            base, lo, hi, step, ..
        } => {
            expr_bindings(base, s);
            for x in [lo, hi, step].into_iter().flatten() {
                expr_bindings(x, s);
            }
        }
        Expr::SliceSpec { lo, hi, step, .. } => {
            for x in [lo, hi, step].into_iter().flatten() {
                expr_bindings(x, s);
            }
        }
        Expr::Yield { value: Some(v), .. } => expr_bindings(v, s),
        Expr::IfElse {
            cond, then, els, ..
        } => {
            expr_bindings(cond, s);
            expr_bindings(then, s);
            expr_bindings(els, s);
        }
        _ => {}
    }
}

fn comp_bindings(clauses: &[CompClause], s: &mut HashSet<String>) {
    for c in clauses {
        expr_bindings(&c.iter, s);
        for f in &c.ifs {
            expr_bindings(f, s);
        }
    }
}

fn bindtarget_names(t: &BindTarget, s: &mut HashSet<String>) {
    match t {
        BindTarget::Elem(Expr::Name(n, _)) => {
            s.insert(n.clone());
        }
        BindTarget::Elem(_) => {}
        BindTarget::Rest(inner, _) => bindtarget_names(inner, s),
        BindTarget::Tuple(parts, _) => {
            for p in parts {
                bindtarget_names(p, s);
            }
        }
    }
}

fn target_names(e: &Expr, s: &mut HashSet<String>) {
    match e {
        Expr::Name(n, _) => {
            s.insert(n.clone());
        }
        Expr::Tuple(xs, _) | Expr::List(xs, _) => {
            for x in xs {
                target_names(x, s);
            }
        }
        _ => {}
    }
}

fn pattern_bindings(p: &Pattern, s: &mut HashSet<String>) {
    match p {
        Pattern::Capture { name, .. } => {
            s.insert(name.clone());
        }
        Pattern::Rest { name: Some(n), .. } => {
            s.insert(n.clone());
        }
        Pattern::Or(ps, _) | Pattern::Sequence(ps, _) | Pattern::Tuple(ps, _) => {
            for p in ps {
                pattern_bindings(p, s);
            }
        }
        Pattern::Struct {
            args: Some(args), ..
        } => {
            for a in args {
                pattern_bindings(&a.pattern, s);
            }
        }
        Pattern::As { pattern, name, .. } => {
            pattern_bindings(pattern, s);
            s.insert(name.clone());
        }
        Pattern::Type {
            binding: Some(name),
            ..
        } => {
            s.insert(name.clone());
        }
        Pattern::ComptimeVariants { loop_var, bind, .. } => {
            s.insert(loop_var.clone());
            if let Some(b) = bind {
                s.insert(b.clone());
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::{parse_str, with_prelude};

    /// Parse `src` and run the rename over its items.
    fn renamed(src: &str) -> Vec<Item> {
        let (m, perrs, lerrs) = parse_str(src);
        assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
        assert!(perrs.is_empty(), "parse errors: {perrs:?}");
        let mut items = m.items;
        rename_shadowing_items(&mut items);
        items
    }

    fn function<'a>(items: &'a [Item], name: &str) -> &'a Function {
        items
            .iter()
            .find_map(|it| match it {
                Item::Function(f) if f.name == name => Some(f),
                _ => None,
            })
            .unwrap_or_else(|| panic!("no function `{name}`"))
    }

    /// The Debug text of one function's body (its references).
    fn body(items: &[Item], name: &str) -> String {
        format!("{:?}", function(items, name).body)
    }

    fn name_ref(n: &str) -> String {
        format!("Name(\"{n}\"")
    }

    #[test]
    fn program_without_a_reserved_name_is_untouched() {
        let src = "def f(int64 x) -> int64:\n    return len([x])\n\ndef main():\n    print(f(1))\n";
        let (m, _, _) = parse_str(src);
        let before = format!("{:?}", m.items);
        let after = format!("{:?}", renamed(src));
        assert_eq!(before, after);
    }

    #[test]
    fn top_level_def_and_its_call_are_renamed() {
        let items = renamed(
            "def len(str s) -> int64:\n    return 99\n\ndef main():\n    print(len(\"ab\"))\n",
        );
        function(&items, "__zr_len");
        assert!(body(&items, "main").contains(&name_ref("__zr_len")));
        assert!(!body(&items, "main").contains(&name_ref("len")));
    }

    #[test]
    fn function_values_key_arguments_defaults_and_decorator_args_are_renamed() {
        let items = renamed(
            "def len(str s) -> int64:\n    return 99\n\n\
             def g(fn(str) -> int64 k = len) -> int64:\n    return k(\"x\")\n\n\
             def main():\n    auto f = len\n    print(sorted([\"a\"], key=len))\n",
        );
        let main = body(&items, "main");
        assert_eq!(main.matches(&name_ref("__zr_len")).count(), 2, "{main}");
        let g = format!("{:?}", function(&items, "g").params);
        assert!(g.contains(&name_ref("__zr_len")), "{g}");
    }

    #[test]
    fn locals_and_parameters_are_never_renamed() {
        let items = renamed(
            "def len(str s) -> int64:\n    return 99\n\n\
             def a(fn(str) -> int64 len) -> int64:\n    return len(\"x\")\n\n\
             def b() -> int64:\n    auto len = 3\n    return len\n\n\
             def c() -> int64:\n    for len in [1]:\n        pass\n    return 0\n\n\
             def d() -> int64:\n    try:\n        pass\n    except ValueError as len:\n        pass\n    return 0\n\n\
             def e() -> int64:\n    return len(\"y\")\n",
        );
        for f in ["a", "b", "c", "d"] {
            assert!(
                !body(&items, f).contains("__zr_len"),
                "{f}: {}",
                body(&items, f)
            );
        }
        assert!(body(&items, "e").contains(&name_ref("__zr_len")));
    }

    #[test]
    fn walrus_target_is_a_local_of_the_callable() {
        let items = renamed(
            "def len(str s) -> int64:\n    return 99\n\n\
             def main():\n    if (len := 3) > 1:\n        print(len)\n",
        );
        assert!(!body(&items, "main").contains("__zr_len"));
    }

    #[test]
    fn lambda_parameter_is_scoped_to_the_lambda() {
        let items = renamed(
            "def len(str s) -> int64:\n    return 99\n\n\
             def main():\n    fn(int64) -> int64 g = lambda len: len + 1\n    print(len(\"ab\"))\n",
        );
        let main = body(&items, "main");
        assert_eq!(main.matches(&name_ref("__zr_len")).count(), 1, "{main}");
        assert_eq!(main.matches(&name_ref("len")).count(), 1, "{main}");
    }

    #[test]
    fn comprehension_variable_is_scoped_to_the_comprehension() {
        // `len` the loop variable inside, the user function outside and in the
        // first clause's iterable (evaluated in the enclosing scope).
        let items = renamed(
            "def len(str s) -> list[int64]:\n    return [1]\n\n\
             def main():\n    auto xs = [len for len in len(\"ab\")]\n    print(len(\"c\"))\n",
        );
        let main = body(&items, "main");
        assert_eq!(main.matches(&name_ref("__zr_len")).count(), 2, "{main}");
        assert_eq!(main.matches(&name_ref("len")).count(), 1, "{main}");
    }

    #[test]
    fn attributes_methods_fields_and_keyword_labels_are_not_renamed() {
        let items = renamed(
            "def len(str s) -> int64:\n    return 99\n\n\
             struct S:\n    int64 len\n\n    def open(self) -> int64:\n        return len(\"q\")\n\n\
             def f(int64 len) -> int64:\n    return len\n\n\
             def main():\n    auto s = S(len=1)\n    print(s.len)\n    print(s.open())\n    print(f(len=2))\n",
        );
        let s = items
            .iter()
            .find_map(|it| match it {
                Item::Struct(s) if s.name == "S" => Some(s),
                _ => None,
            })
            .expect("struct S keeps its name");
        assert_eq!(s.fields[0].name, "len");
        assert_eq!(s.methods[0].name, "open");
        assert!(format!("{:?}", s.methods[0].body).contains(&name_ref("__zr_len")));
        let main = body(&items, "main");
        assert!(
            main.contains("name: Some(\"len\")"),
            "keyword labels: {main}"
        );
        assert!(main.contains("name: \"len\""), "attribute: {main}");
        assert!(!main.contains("__zr_len"), "{main}");
    }

    #[test]
    fn fstring_field_is_recorded_renamed() {
        let items = renamed(
            "def len(str s) -> int64:\n    return 99\n\n\
             def main():\n    print(f\"{len('ab')} and {1 + 2}\")\n    print(f\"{3}\")\n",
        );
        let dbg = body(&items, "main");
        // The literal text is kept; the recorded fields carry the rename, one
        // per replacement field.
        assert!(dbg.contains("value: \"{len('ab')} and {1 + 2}\""), "{dbg}");
        assert!(dbg.contains(&name_ref("__zr_len")), "{dbg}");
        assert!(!dbg.contains(&name_ref("len")), "{dbg}");
        // An f-string with no reference to a renamed name records nothing.
        let plain = &dbg[dbg.find("value: \"{3}\"").expect("second f-string")..];
        let fields = &plain[plain.find("fstring_fields: ").expect("fields")..];
        assert!(fields.starts_with("fstring_fields: []"), "{plain}");
    }

    #[test]
    fn struct_enum_and_alias_named_like_builtins_are_renamed_everywhere() {
        let items = renamed(
            "struct range:\n    int64 n\n\nenum open:\n    A\n    B\n\ntype len = list[range]\n\n\
             def f(range r, open o) -> len:\n    match o:\n        case open.A:\n            return [r]\n        case _:\n            return [range(n=1)]\n\n\
             def g(range r) -> int64:\n    match r:\n        case range(n=1):\n            return 1\n        case _:\n            return 0\n",
        );
        let dbg = format!("{items:?}");
        for n in ["range", "open", "len"] {
            assert!(
                !dbg.contains(&format!("\"{n}\"")),
                "{n} left unrenamed: {dbg}"
            );
            assert!(dbg.contains(&format!("\"__zr_{n}\"")), "{n}: {dbg}");
        }
    }

    #[test]
    fn generic_parameter_named_like_a_renamed_type_is_kept() {
        let items = renamed(
            "struct range:\n    int64 n\n\ndef ident[range](range x) -> range:\n    return x\n",
        );
        let f = function(&items, "ident");
        assert_eq!(format!("{:?}", f.params).matches("\"range\"").count(), 1);
        assert!(format!("{:?}", f.ret).contains("\"range\""));
    }

    #[test]
    fn module_level_variable_and_its_uses_are_renamed() {
        let items = renamed("int64 abs = 7\n\ndef main():\n    print(abs + 1)\n");
        assert!(format!("{:?}", items[0]).contains("name: \"__zr_abs\""));
        assert!(body(&items, "main").contains(&name_ref("__zr_abs")));
    }

    #[test]
    fn runtime_seam_prelude_and_prefixed_names_are_renamed() {
        let items = renamed(
            "def zap_str_concat(str a, str b) -> str:\n    return a\n\n\
             def new_counter(int64 x) -> int64:\n    return x\n\n\
             def __zr_len(int64 x) -> int64:\n    return x\n\n\
             def main():\n    print(zap_str_concat(\"a\", \"b\"))\n    print(new_counter(1))\n    print(__zr_len(1))\n",
        );
        for n in ["__zr_zap_str_concat", "__zr_new_counter", "__zr___zr_len"] {
            function(&items, n);
            assert!(body(&items, "main").contains(&name_ref(n)), "{n}");
        }
    }

    #[test]
    fn cfg_items_are_renamed() {
        let items = renamed(
            "when target.arch == .x86_64:\n    def len(str s) -> int64:\n        return 1\nelse:\n    def len(str s) -> int64:\n        return 2\n\n\
             def main():\n    print(len(\"a\"))\n",
        );
        let dbg = format!("{items:?}");
        assert_eq!(dbg.matches("name: \"__zr_len\"").count(), 2, "{dbg}");
        assert!(body(&items, "main").contains(&name_ref("__zr_len")));
    }

    #[test]
    fn modlink_mangled_and_ordinary_names_are_not_reserved() {
        for n in [
            "__zm1_mymod__len",
            "main",
            "lens",
            "my_len",
            "Range",
            "__zap_build_entry",
            "__repl_entry_1",
        ] {
            assert!(!is_reserved_value_name(n), "{n}");
        }
        for n in [
            "len",
            "open",
            "close",
            "range",
            "print",
            "zap_str_concat",
            "new_counter",
            "__zap_open",
            "__zr_x",
        ] {
            assert!(is_reserved_value_name(n), "{n}");
        }
        assert!(is_reserved_type_name("range"));
        assert!(
            !is_reserved_type_name("Counter"),
            "prelude types keep the #689 rule"
        );
        assert!(!is_reserved_type_name("zap_thing"));
    }

    #[test]
    fn with_prelude_renames_only_the_program() {
        // The statistics prelude calls `len(...)`; with a user `len` it must
        // still name the built-in, while the program's call is renamed.
        let (m, _, _) = parse_str(
            "import statistics\n\ndef len(int64 x) -> int64:\n    return x\n\n\
             def main():\n    print(statistics.mean([1.0]))\n    print(len(3))\n",
        );
        let full = with_prelude(&m);
        let user_start = full.items.len() - m.items.len();
        let prelude = format!("{:?}", &full.items[..user_start]);
        let user = format!("{:?}", &full.items[user_start..]);
        assert!(
            prelude.contains(&name_ref("len")),
            "the prelude still calls len"
        );
        assert!(!prelude.contains("__zr_"), "the prelude is never renamed");
        assert!(user.contains(&name_ref("__zr_len")));
    }

    #[test]
    fn display_name_and_demangle_text() {
        assert_eq!(display_name("__zr_len"), "len");
        assert_eq!(display_name("__zr___zr_len"), "__zr_len");
        assert_eq!(display_name("len"), "len");
        assert_eq!(display_name("__zr_range__size"), "range__size");
        assert_eq!(
            demangle_text("too many arguments to '__zr_len'"),
            "too many arguments to 'len'"
        );
        assert_eq!(
            demangle_text("list[__zr_range] vs __zr_open.A"),
            "list[range] vs open.A"
        );
        assert_eq!(demangle_text("'__zr___zr_len'"), "'__zr_len'");
        assert_eq!(demangle_text("my__zr_len stays"), "my__zr_len stays");
        assert!(matches!(
            demangle_text("nothing here"),
            std::borrow::Cow::Borrowed(_)
        ));
    }

    #[test]
    fn builtin_callables_has_no_duplicates() {
        let mut seen = HashSet::new();
        for n in BUILTIN_CALLABLES {
            assert!(seen.insert(*n), "duplicate {n}");
        }
    }
}
