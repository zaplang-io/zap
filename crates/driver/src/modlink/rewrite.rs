//! The module-qualification rewrite (I#283/D-0081).
//!
//! Given one parsed module and facts about the modules it imports, this renames
//! the module's top-level symbols to their mangled form and rewrites every
//! reference — bare references to the module's own symbols and qualified
//! cross-module accesses (`alias.member`, `alias.Type`, `alias.Enum.Variant`
//! patterns) — to the mangled target symbol, enforcing `_`-privacy. The result
//! is an item list that merges into the single program module.
//!
//! Local shadowing is handled with a per-callable **flat** set of value
//! bindings ([`collect_bindings`]): a name that is bound anywhere in a callable
//! is treated as a local throughout it, so it never mangles to a module symbol.
//! This is a deliberate over-approximation (Stage A); the only programs it
//! misreads are those that use a module symbol *and* a local of the very same
//! name in one function, which is already shadowing-confusing code.

use std::collections::{HashMap, HashSet};
use std::path::{Component, Path};

use zapc_diag::ErrorCode;
use zapc_syntax::ast::{
    BindTarget, Block, CompClause, DictItem, EnumDef, Expr, Function, InterfaceDef, Item,
    LinkBlock, LinkKind, Pattern, SelectOp, Stmt, StructDef, Type, TypeAliasDef, TypeParam,
};
use zapc_syntax::span::Span;

use super::{ModDiag, ModuleFacts};

pub(super) struct Rewriter<'a> {
    /// Mangle prefix for this module's own symbols (empty for the entry module).
    pub prefix: &'a str,
    /// This module's own top-level symbol names.
    pub own: &'a HashSet<String>,
    /// `import alias -> target module facts`.
    pub aliases: &'a HashMap<String, &'a ModuleFacts>,
    pub file: &'a str,
    pub diags: &'a mut Vec<ModDiag>,
    /// Built-in stdlib import aliases, `alias -> module` (#2078, #2466): every
    /// `<alias>.X` (value, type, `except` type) not shadowed by a local is
    /// rewritten to `<module>.X`, so an alias reaches every place the module
    /// name does — seam constructors (`c.Queue()`), seam annotation types
    /// (`c.Queue[int64]`), and qualified exception types — not only module
    /// function calls. `import concurrent.futures as cf` maps `cf` to
    /// `concurrent` (#2072).
    pub stdlib_aliases: &'a HashMap<String, String>,
}

impl Rewriter<'_> {
    fn diag(&mut self, code: ErrorCode, message: String, span: Span) {
        self.diags.push(ModDiag {
            code,
            message,
            span,
            file: self.file.to_string(),
        });
    }

    fn mangle_own(&self, name: &str) -> Option<String> {
        (!self.prefix.is_empty() && self.own.contains(name))
            .then(|| format!("{}{name}", self.prefix))
    }

    // --- items -------------------------------------------------------------

    pub(super) fn item(&mut self, it: &mut Item) {
        match it {
            Item::Function(f) => self.function(f, &HashSet::new()),
            Item::Struct(s) => self.struct_def(s),
            Item::Enum(e) => self.enum_def(e),
            Item::TypeAlias(a) => self.type_alias(a),
            Item::Interface(i) => self.interface_def(i),
            // Annotation/decorator *declarations* are not mangled in Stage A, but
            // any statement/field exprs they carry still need reference rewriting.
            Item::Annotation(a) => {
                for field in &mut a.fields {
                    let tl = HashSet::new();
                    self.ty(&mut field.ty, &tl);
                    if let Some(d) = &mut field.default {
                        self.expr(d, &HashSet::new());
                    }
                }
            }
            Item::Decorator(d) => {
                let locals = decorator_bindings(d);
                let tl = HashSet::new();
                for p in &mut d.params {
                    if let Some(t) = &mut p.ty {
                        self.ty(t, &tl);
                    }
                }
                for m in &mut d.members {
                    if let Some(body) = &mut m.body {
                        self.block(body, &locals, &tl);
                    }
                }
            }
            // A top-level statement. Executable ones are rejected before the
            // merge (ZAP3016/ZAP3014/ZAP3018 in `check_toplevel_statements`,
            // ticket #459 / D-0112), so the statements that reach a successful
            // rewrite are a module docstring (a bare string literal) and a
            // module-level declaration — `const` (D-0112, #658) or mutable
            // (D-0112, #662). The binding name is a module member, so it is
            // mangled with the module prefix (like any top-level decl) before its
            // initializer's references are rewritten — keeping cross-module
            // `alias.NAME` resolution and post-merge name uniqueness consistent.
            Item::Stmt(st) => {
                if let Stmt::Let { name, .. } = st {
                    self.rename_decl(name);
                }
                self.stmt(st, &HashSet::new(), &HashSet::new());
            }
            Item::Import(_) => {}
            // C FFI `extern` blocks (FFI-1 / #541): an extern function name is
            // the *C* symbol as written and must not be module-mangled, so
            // nothing is rewritten here.
            Item::Extern(_) => {}
            // C FFI `link:` block (FFI-7 / #547): activate the inert #541 syntax.
            // modlink is the one place with the declaring module's file path, so
            // it resolves and validates `source`/`static` paths here (relative to
            // the `.zap` file's directory), rewriting them to absolute so the
            // later link step (`build_executable`) is provenance-free. `system`
            // names pass through unchanged. Link directives emit NO IR — they are
            // a build concern — so lowering still drops the block.
            Item::Link(lb) => self.link_block(lb),
            Item::Cfg(_) => unreachable!("cfg resolved before linking"),
        }
    }

    fn rename_decl(&self, name: &mut String) {
        if let Some(m) = self.mangle_own(name) {
            *name = m;
        }
    }

    /// Activate a `link:` block (FFI-7 / #547): validate each directive and
    /// rewrite `source`/`static` paths to absolute, anchored at the directory of
    /// the declaring `.zap` file (`self.file`). The later link step consumes the
    /// rewritten, validated directives with no module-file context of its own.
    ///
    /// Rules:
    /// * `system "<name>"` — a system library (`-l<name>`); the name is validated
    ///   as a bare library token (ZAP5165) and otherwise passed through.
    /// * `static "<name>"` — a vendored archive `lib<name>.a` (or, when the value
    ///   ends in `.a`, that literal relative path) under the declaring directory;
    ///   resolved to absolute, must exist (ZAP5164) and stay within the directory
    ///   (ZAP5166).
    /// * `source "<path>"` — a vendored C source under the declaring directory;
    ///   resolved to absolute, must exist (ZAP5163) and stay within the directory
    ///   (ZAP5166).
    fn link_block(&mut self, lb: &mut LinkBlock) {
        // The directory the `.zap` declaring this block lives in, canonicalized
        // when it exists so the rewritten paths are absolute and symlink-stable;
        // the link step then needs no provenance. A non-existent/odd base (e.g. a
        // synthetic file label in a unit test) falls back to the lexical dir.
        let base_raw = Path::new(self.file).parent().unwrap_or(Path::new("."));
        let base = std::fs::canonicalize(base_raw).unwrap_or_else(|_| base_raw.to_path_buf());
        for li in &mut lb.items {
            match li.kind {
                LinkKind::System => {
                    if !is_valid_lib_name(&li.value) {
                        self.diag(
                            ErrorCode::ZAP5165,
                            format!(
                                "`link: system {:?}` is not a valid library name (a bare \
                                 library token like `pq` or `z`)",
                                li.value
                            ),
                            li.span,
                        );
                    }
                }
                LinkKind::Static => {
                    // A value ending in `.a` is a literal archive path; otherwise
                    // `<name>` denotes the archive `lib<name>.a`.
                    let rel: String = if li.value.ends_with(".a") {
                        li.value.clone()
                    } else {
                        if !is_valid_lib_name(&li.value) {
                            self.diag(
                                ErrorCode::ZAP5165,
                                format!(
                                    "`link: static {:?}` is not a valid library name (a bare \
                                     library token like `pq`) or a vendored `.a` path",
                                    li.value
                                ),
                                li.span,
                            );
                            continue;
                        }
                        format!("lib{}.a", li.value)
                    };
                    if let Some(abs) =
                        self.resolve_link_path(&rel, &base, li.span, ErrorCode::ZAP5164)
                    {
                        li.value = abs;
                    }
                }
                LinkKind::Source => {
                    let rel = li.value.clone();
                    if let Some(abs) =
                        self.resolve_link_path(&rel, &base, li.span, ErrorCode::ZAP5163)
                    {
                        li.value = abs;
                    }
                }
                // FFI-7a (#2322): `pkg_config "<name>"` /
                // `cflags_from_pkg_config "<name>"` name a pkg-config module the
                // compiler probes at build time. The name becomes an argument to
                // `pkg-config`, so it is validated here as a bare token (ZAP5165)
                // — exactly like a `system` library name — so a directive can
                // never splice extra pkg-config arguments. The probe itself runs
                // in codegen (build-only), not here.
                LinkKind::PkgConfig | LinkKind::CflagsFromPkgConfig => {
                    if !is_valid_lib_name(&li.value) {
                        self.diag(
                            ErrorCode::ZAP5165,
                            format!(
                                "`link: {} {:?}` is not a valid pkg-config module name \
                                 (a bare token like `libpq`)",
                                li.kind.as_str(),
                                li.value
                            ),
                            li.span,
                        );
                    }
                }
            }
        }
    }

    /// Resolve a `source`/`static` relative path under `base`, validating
    /// containment (ZAP5166) and existence (`not_found`). Returns the absolute
    /// path string on success, or `None` after pushing a diagnostic.
    fn resolve_link_path(
        &mut self,
        rel: &str,
        base: &Path,
        span: Span,
        not_found: ErrorCode,
    ) -> Option<String> {
        if !is_contained_relative(rel) {
            self.diag(
                ErrorCode::ZAP5166,
                format!(
                    "`link` path {rel:?} must be a relative path that stays within the \
                     package's own source directory (no absolute path, no `..` escape)"
                ),
                span,
            );
            return None;
        }
        let abs = base.join(rel);
        if !abs.is_file() {
            self.diag(
                not_found,
                format!(
                    "`link` file {rel:?} was not found (looked for `{}`)",
                    abs.display()
                ),
                span,
            );
            return None;
        }
        Some(abs.to_string_lossy().into_owned())
    }

    /// Rewrite the interface name inside each type parameter's bound (#1222).
    ///
    /// A bound like `C: Codec[T]` names an interface (`Codec`) that is one of
    /// the declaring module's own top-level symbols, so it is mangled with the
    /// module prefix exactly as the interface *declaration* and every ordinary
    /// type reference is. Without this, an imported generic's declaration and
    /// its concrete argument are mangled while the bound's interface name stays
    /// unqualified, and the monomorphizer cannot resolve the bound to the
    /// (mangled) imported interface — it reports `'Codec' is not an interface`.
    ///
    /// The bound's own type arguments are the surrounding type parameters
    /// (`T` in `Codec[T]`), which are kept in `tl` and so are left untouched;
    /// a built-in capability bound (`Comparable`, `Add`, …) is not a module
    /// symbol, so `mangle_own` leaves it untouched as well.
    fn bounds(&mut self, generics: &mut [TypeParam], tl: &HashSet<String>) {
        for g in generics {
            if let Some(b) = &mut g.bound {
                self.ty(b, tl);
            }
        }
    }

    /// Rewrite a **top-level** function: its name is a module member, so it is
    /// mangled with the module prefix like any other top-level declaration.
    fn function(&mut self, f: &mut Function, extra_tlocals: &HashSet<String>) {
        self.rename_decl(&mut f.name);
        self.function_body(f, extra_tlocals);
    }

    /// Rewrite a struct/enum **method** (#1258): everything a top-level function
    /// rewrite does *except* renaming the method's own name. A method is not a
    /// top-level symbol — it lives in its type's namespace and is resolved by the
    /// `{Struct}__{method}` mangling in lowering (built from the type's own,
    /// already-prefixed name). Mangling the method name with the module prefix is
    /// wrong whenever the method name happens to coincide with one of the
    /// declaring module's top-level symbols (e.g. a free function of the same
    /// name): the method's definition would then be emitted under
    /// `{Struct}__{prefix}{method}` while every call site resolves it to
    /// `{Struct}__{method}`, so an imported module's method call failed with the
    /// generic `ZAP6001` ("no method '…' on that value"). The standalone build
    /// has an empty prefix, so the mangle was a no-op and the gap stayed hidden.
    fn method(&mut self, m: &mut Function, extra_tlocals: &HashSet<String>) {
        self.function_body(m, extra_tlocals);
    }

    /// The shared body of function/method rewriting: generics bounds, parameter
    /// types/defaults, return type, and the body block. The caller decides
    /// whether to rename the declaration's own name first (top-level: yes;
    /// method: no — see [`Self::method`]).
    fn function_body(&mut self, f: &mut Function, extra_tlocals: &HashSet<String>) {
        let tl = generics_set(&f.generics, extra_tlocals);
        self.bounds(&mut f.generics, &tl);
        let locals = collect_bindings_fn(f);
        for p in &mut f.params {
            if let Some(t) = &mut p.ty {
                self.ty(t, &tl);
            }
            if let Some(d) = &mut p.default {
                self.expr(d, &locals);
            }
        }
        if let Some(r) = &mut f.ret {
            self.ty(r, &tl);
        }
        self.block(&mut f.body, &locals, &tl);
    }

    fn struct_def(&mut self, s: &mut StructDef) {
        self.rename_decl(&mut s.name);
        // `@exception(Parent)` (#1278): the parent names another exception struct
        // in this module, so it must mangle to the same symbol as that struct's
        // renamed declaration — otherwise a cross-module `except pkg.Parent` would
        // not match a member raised inside the package. Decorator args are not
        // otherwise rewritten; mangle only this marker's bare parent name through
        // the own-symbol mangler (`rename_decl`), which no-ops on anything that is
        // not one of this module's own top-level symbols. (A non-bare parent is
        // rejected in sema as ZAP5136, so it never reaches here.)
        for d in &mut s.decorators {
            if d.name == zapc_syntax::EXCEPTION_MARKER {
                for a in &mut d.args {
                    if let Expr::Name(n, _) = &mut a.value {
                        self.rename_decl(n);
                    }
                }
            }
        }
        let tl = generics_set(&s.generics, &HashSet::new());
        self.bounds(&mut s.generics, &tl);
        for field in &mut s.fields {
            self.ty(&mut field.ty, &tl);
            if let Some(d) = &mut field.default {
                self.expr(d, &HashSet::new());
            }
        }
        for m in &mut s.methods {
            self.method(m, &tl);
        }
    }

    fn enum_def(&mut self, e: &mut EnumDef) {
        self.rename_decl(&mut e.name);
        let tl = generics_set(&e.generics, &HashSet::new());
        self.bounds(&mut e.generics, &tl);
        for v in &mut e.variants {
            for vf in &mut v.fields {
                self.ty(&mut vf.ty, &tl);
            }
            if let Some(val) = &mut v.value {
                self.expr(val, &HashSet::new());
            }
        }
        for m in &mut e.methods {
            self.method(m, &tl);
        }
    }

    fn type_alias(&mut self, a: &mut TypeAliasDef) {
        self.rename_decl(&mut a.name);
        let tl = generics_set(&a.generics, &HashSet::new());
        self.bounds(&mut a.generics, &tl);
        self.ty(&mut a.target, &tl);
    }

    fn interface_def(&mut self, i: &mut InterfaceDef) {
        self.rename_decl(&mut i.name);
        let tl = generics_set(&i.generics, &HashSet::new());
        self.bounds(&mut i.generics, &tl);
        for sig in &mut i.methods {
            for p in &mut sig.params {
                if let Some(t) = &mut p.ty {
                    self.ty(t, &tl);
                }
            }
            if let Some(r) = &mut sig.ret {
                self.ty(r, &tl);
            }
        }
    }

    // --- statements & blocks ----------------------------------------------

    fn block(&mut self, b: &mut Block, locals: &HashSet<String>, tl: &HashSet<String>) {
        for st in &mut b.stmts {
            self.stmt(st, locals, tl);
        }
    }

    fn stmt(&mut self, st: &mut Stmt, locals: &HashSet<String>, tl: &HashSet<String>) {
        match st {
            Stmt::Let { ty, value, .. } => {
                if let Some(t) = ty {
                    self.ty(t, tl);
                }
                self.expr(value, locals);
            }
            Stmt::LetTuple { ty, value, .. } => {
                if let Some(t) = ty {
                    self.ty(t, tl);
                }
                self.expr(value, locals);
            }
            Stmt::Assign { target, value, .. } => {
                self.expr(target, locals);
                self.expr(value, locals);
            }
            Stmt::AssignChain { targets, value, .. } => {
                for target in targets {
                    self.expr(target, locals);
                }
                self.expr(value, locals);
            }
            Stmt::Del { target, .. } => self.expr(target, locals),
            Stmt::AugAssign { target, value, .. } => {
                self.expr(target, locals);
                self.expr(value, locals);
            }
            Stmt::Expr(e) => self.expr(e, locals),
            Stmt::If {
                branches,
                else_block,
                ..
            } => {
                for (c, body) in branches {
                    self.expr(c, locals);
                    self.block(body, locals, tl);
                }
                if let Some(b) = else_block {
                    self.block(b, locals, tl);
                }
            }
            Stmt::While { cond, body, .. } => {
                self.expr(cond, locals);
                self.block(body, locals, tl);
            }
            Stmt::DoWhile { body, cond, .. } => {
                self.block(body, locals, tl);
                self.expr(cond, locals);
            }
            Stmt::For {
                target, iter, body, ..
            }
            | Stmt::ComptimeFor {
                target, iter, body, ..
            } => {
                self.expr(target, locals);
                self.expr(iter, locals);
                self.block(body, locals, tl);
            }
            Stmt::Match {
                scrutinee, arms, ..
            } => {
                self.expr(scrutinee, locals);
                for arm in arms {
                    self.pattern(&mut arm.pattern, locals);
                    if let Some(g) = &mut arm.guard {
                        self.expr(g, locals);
                    }
                    self.block(&mut arm.body, locals, tl);
                }
            }
            Stmt::Select { cases, .. } => {
                for case in cases {
                    match &mut case.op {
                        SelectOp::Recv { chan, .. } => self.expr(chan, locals),
                        SelectOp::Send { chan, value } => {
                            self.expr(chan, locals);
                            self.expr(value, locals);
                        }
                        SelectOp::Default => {}
                    }
                    self.block(&mut case.body, locals, tl);
                }
            }
            Stmt::Return { value, .. } | Stmt::Raise { value, .. } => {
                if let Some(v) = value {
                    self.expr(v, locals);
                }
            }
            Stmt::Assert { cond, msg, .. } => {
                self.expr(cond, locals);
                if let Some(m) = msg {
                    self.expr(m, locals);
                }
            }
            Stmt::Try {
                body,
                excepts,
                finally,
                ..
            } => {
                self.block(body, locals, tl);
                for ex in excepts {
                    if let Some(t) = &mut ex.ty {
                        self.ty(t, tl);
                    }
                    self.block(&mut ex.body, locals, tl);
                }
                if let Some(f) = finally {
                    self.block(f, locals, tl);
                }
            }
            Stmt::With { items, body, .. } => {
                for item in items {
                    self.expr(&mut item.expr, locals);
                }
                self.block(body, locals, tl);
            }
            Stmt::Spawn { call, .. } => self.expr(call, locals),
            Stmt::Scope { opts, body, .. } => {
                for a in opts {
                    self.expr(&mut a.value, locals);
                }
                self.block(body, locals, tl);
            }
            Stmt::Unsafe { body, .. } => self.block(body, locals, tl),
            Stmt::AssignTuple { target, value, .. } => {
                self.assign_target(target, locals);
                self.expr(value, locals);
            }
            Stmt::Break(_) | Stmt::Continue(_) | Stmt::Pass(_) => {}
            Stmt::Cfg(_) => unreachable!("cfg resolved before linking"),
        }
    }

    /// Walk the lvalue expressions inside a tuple-assignment target.
    fn assign_target(&mut self, t: &mut BindTarget, locals: &HashSet<String>) {
        match t {
            BindTarget::Elem(e) => self.expr(e, locals),
            BindTarget::Rest(inner, _) => self.assign_target(inner, locals),
            BindTarget::Tuple(parts, _) => {
                for p in parts {
                    self.assign_target(p, locals);
                }
            }
        }
    }

    // --- expressions -------------------------------------------------------

    fn expr(&mut self, e: &mut Expr, locals: &HashSet<String>) {
        match e {
            Expr::Name(n, span) => {
                if locals.contains(n) {
                    return;
                }
                if let Some(m) = self.mangle_own(n) {
                    *n = m;
                } else if self.aliases.contains_key(n) {
                    // A bare module alias is not a value.
                    self.diag(
                        ErrorCode::ZAP3015,
                        format!("`{n}` is an imported module, not a value"),
                        *span,
                    );
                }
            }
            Expr::Attr { base, name, span } => {
                // `concurrent.futures.X` is the Python spelling of `concurrent.X`
                // (#2072): drop the `futures` segment (unless `concurrent` is a
                // local or an imported user module).
                let futures_base = match base.as_ref() {
                    Expr::Attr {
                        base: inner,
                        name: seg,
                        span: inner_span,
                    } if seg == "futures" => match inner.as_ref() {
                        Expr::Name(m, _)
                            if m == "concurrent"
                                && !locals.contains(m)
                                && !self.aliases.contains_key(m) =>
                        {
                            Some(*inner_span)
                        }
                        _ => None,
                    },
                    _ => None,
                };
                if let Some(sp) = futures_base {
                    **base = Expr::Name("concurrent".to_string(), sp);
                    return;
                }
                let alias_hit = match base.as_ref() {
                    Expr::Name(a, sp) if !locals.contains(a) => {
                        self.stdlib_aliases.get(a).map(|m| (m.clone(), *sp))
                    }
                    _ => None,
                };
                if let Some((module, sp)) = alias_hit {
                    **base = Expr::Name(module, sp);
                    return;
                }
                // Cross-module qualified access `alias.member`. Decide before
                // mutating `*e` so the match borrows are released first.
                let module_access = match base.as_ref() {
                    Expr::Name(a, _) if !locals.contains(a) => self
                        .aliases
                        .get(a)
                        .copied()
                        .map(|f| (f, name.clone(), *span)),
                    _ => None,
                };
                if let Some((facts, member, sp)) = module_access {
                    self.resolve_member(e, facts, member, sp);
                } else {
                    self.expr(base, locals);
                }
            }
            Expr::Call { callee, args, .. } => {
                self.expr(callee, locals);
                for a in args {
                    self.expr(&mut a.value, locals);
                }
            }
            Expr::Index { base, index, .. } => {
                self.expr(base, locals);
                self.expr(index, locals);
            }
            Expr::Slice {
                base, lo, hi, step, ..
            } => {
                self.expr(base, locals);
                for part in [lo, hi, step].into_iter().flatten() {
                    self.expr(part, locals);
                }
            }
            Expr::SliceSpec { lo, hi, step, .. } => {
                for part in [lo, hi, step].into_iter().flatten() {
                    self.expr(part, locals);
                }
            }
            Expr::Comptime { expr, .. } | Expr::Unary { expr, .. } | Expr::Cast { expr, .. } => {
                self.expr(expr, locals)
            }
            Expr::Binary { lhs, rhs, .. } => {
                self.expr(lhs, locals);
                self.expr(rhs, locals);
            }
            Expr::Compare { first, rest, .. } => {
                self.expr(first, locals);
                for (_, operand) in rest.iter_mut() {
                    self.expr(operand, locals);
                }
            }
            Expr::Tuple(xs, _) | Expr::List(xs, _) | Expr::Set(xs, _) => {
                for x in xs {
                    self.expr(x, locals);
                }
            }
            Expr::Starred { value, .. } => self.expr(value, locals),
            // `(name := value)` — rewrite the operand; the walrus target is a
            // local binding (collected into `locals`), so it is never mangled.
            Expr::Named { value, .. } => self.expr(value, locals),
            Expr::Dict(items, _) => {
                for it in items {
                    match it {
                        DictItem::Pair(k, v) => {
                            self.expr(k, locals);
                            self.expr(v, locals);
                        }
                        DictItem::Spread(e) => self.expr(e, locals),
                    }
                }
            }
            Expr::ListComp { elem, clauses, .. }
            | Expr::SetComp { elem, clauses, .. }
            | Expr::GenExp { elem, clauses, .. } => {
                for c in clauses {
                    self.expr(&mut c.iter, locals);
                    for f in &mut c.ifs {
                        self.expr(f, locals);
                    }
                }
                self.expr(elem, locals);
            }
            Expr::DictComp {
                key,
                value,
                clauses,
                ..
            } => {
                for c in clauses {
                    self.expr(&mut c.iter, locals);
                    for f in &mut c.ifs {
                        self.expr(f, locals);
                    }
                }
                self.expr(key, locals);
                self.expr(value, locals);
            }
            Expr::Lambda { body, .. } => self.expr(body, locals),
            Expr::RegexMatch { subject, .. } | Expr::RegexSubst { subject, .. } => {
                self.expr(subject, locals)
            }
            Expr::ChanRecv { chan, .. } => self.expr(chan, locals),
            Expr::Yield { value, .. } => {
                if let Some(v) = value {
                    self.expr(v, locals);
                }
            }
            Expr::IfElse {
                cond, then, els, ..
            } => {
                self.expr(cond, locals);
                self.expr(then, locals);
                self.expr(els, locals);
            }
            // Literals and a type argument (`g[fn(A) -> B]`, #1488 — a type, no
            // module-qualified names to resolve) carry nothing to rewrite.
            Expr::Int(..)
            | Expr::Float(..)
            | Expr::Imaginary(..)
            | Expr::Str { .. }
            | Expr::Bool(..)
            | Expr::TypeArg { .. }
            | Expr::None(..) => {}
        }
    }

    /// Resolve `alias.member` (where `alias` is a known import) to the target's
    /// mangled symbol, enforcing privacy. Replaces `*e` in place.
    fn resolve_member(&mut self, e: &mut Expr, facts: &ModuleFacts, member: String, span: Span) {
        if member.starts_with('_') {
            self.diag(
                ErrorCode::ZAP3012,
                format!("`{member}` is private to its module"),
                span,
            );
            return;
        }
        if facts.symbols.contains(&member) {
            *e = Expr::Name(format!("{}{member}", facts.prefix), span);
        } else {
            self.diag(
                ErrorCode::ZAP3013,
                format!("the imported module has no public `{member}`"),
                span,
            );
        }
    }

    // --- types -------------------------------------------------------------

    fn ty(&mut self, t: &mut Type, tl: &HashSet<String>) {
        match t {
            Type::Named { name, args, span } => {
                // `concurrent.futures.Future[T]` → `concurrent.Future[T]` (#2072).
                if !self.aliases.contains_key("concurrent") {
                    if let Some(flat) = zapc_syntax::seam::canonical_futures_path(name) {
                        *name = flat;
                    }
                }
                if let Some((first, rest)) = name.split_once('.') {
                    if let Some(module) = self.stdlib_aliases.get(first) {
                        *name = format!("{module}.{rest}");
                    }
                }
                if let Some((first, rest)) = name.split_once('.') {
                    // Module-qualified type `alias.Type` (no deeper nesting in A).
                    if let Some(facts) = self.aliases.get(first).copied() {
                        let sp = *span;
                        if rest.contains('.') {
                            self.diag(
                                ErrorCode::ZAP3013,
                                format!("`{rest}` is not a type in the imported module"),
                                sp,
                            );
                        } else if rest.starts_with('_') {
                            self.diag(
                                ErrorCode::ZAP3012,
                                format!("`{rest}` is private to its module"),
                                sp,
                            );
                        } else if facts.symbols.contains(rest) {
                            *name = format!("{}{rest}", facts.prefix);
                        } else {
                            self.diag(
                                ErrorCode::ZAP3013,
                                format!("the imported module has no public type `{rest}`"),
                                sp,
                            );
                        }
                    }
                    // A dotted name whose head is not an import is left for sema.
                } else if !tl.contains(name) {
                    if let Some(m) = self.mangle_own(name) {
                        *name = m;
                    }
                }
                for a in args {
                    self.ty(a, tl);
                }
            }
            Type::Tuple { elems, .. } => {
                for e in elems {
                    self.ty(e, tl);
                }
            }
            Type::Func { params, ret, .. } => {
                for p in params {
                    self.ty(p, tl);
                }
                if let Some(r) = ret {
                    self.ty(r, tl);
                }
            }
        }
    }

    // --- patterns ----------------------------------------------------------

    fn pattern(&mut self, p: &mut Pattern, locals: &HashSet<String>) {
        match p {
            Pattern::Struct { path, args, span } => {
                self.rewrite_pat_path(path, *span);
                if let Some(args) = args {
                    for a in args {
                        self.pattern(&mut a.pattern, locals);
                    }
                }
            }
            Pattern::Literal(e) => self.expr(e, locals),
            Pattern::Or(ps, _) | Pattern::Sequence(ps, _) | Pattern::Tuple(ps, _) => {
                for p in ps {
                    self.pattern(p, locals);
                }
            }
            Pattern::As { pattern, .. } => self.pattern(pattern, locals),
            // #2158: rewrite the type-switch arm's type reference (an imported
            // type `alias.T` or an own type gets prefixed); the binding is a
            // local, not rewritten.
            Pattern::Type { ty, .. } => self.ty(ty, locals),
            // #1374: rewrite imported names in the comptime iterator expression;
            // the loop var and payload binding are locals, not rewritten.
            Pattern::ComptimeVariants { iter, .. } => self.expr(iter, locals),
            Pattern::Wildcard(_) | Pattern::Capture { .. } | Pattern::Rest { .. } => {}
        }
    }

    /// Rewrite the head of a qualified pattern path: `alias.Enum.Variant`
    /// (import) or `Enum.Variant` (own type).
    fn rewrite_pat_path(&mut self, path: &mut Vec<String>, span: Span) {
        if path.is_empty() {
            return;
        }
        if let Some(facts) = self.aliases.get(&path[0]).copied() {
            if path.len() < 2 {
                return;
            }
            let member = path[1].clone();
            if member.starts_with('_') {
                self.diag(
                    ErrorCode::ZAP3012,
                    format!("`{member}` is private to its module"),
                    span,
                );
                return;
            }
            if facts.symbols.contains(&member) {
                // Drop the alias segment; mangle the type segment.
                path.remove(0);
                path[0] = format!("{}{member}", facts.prefix);
            } else {
                self.diag(
                    ErrorCode::ZAP3013,
                    format!("the imported module has no public `{member}`"),
                    span,
                );
            }
        } else if let Some(m) = self.mangle_own(&path[0]) {
            path[0] = m;
        }
    }
}

// --- binding collection ------------------------------------------------------

fn generics_set(generics: &[TypeParam], extra: &HashSet<String>) -> HashSet<String> {
    let mut s = extra.clone();
    for g in generics {
        s.insert(g.name.clone());
    }
    s
}

fn decorator_bindings(d: &zapc_syntax::ast::DecoratorDef) -> HashSet<String> {
    let mut s = HashSet::new();
    for p in &d.params {
        s.insert(p.name.clone());
    }
    for m in &d.members {
        for p in &m.params {
            s.insert(p.clone());
        }
        if let Some(body) = &m.body {
            collect_block_bindings(body, &mut s);
        }
    }
    s
}

/// The flat set of value bindings visible anywhere in a function (params + every
/// binding in its body). See the module doc for why this is flat.
fn collect_bindings_fn(f: &Function) -> HashSet<String> {
    let mut s = HashSet::new();
    for p in &f.params {
        s.insert(p.name.clone());
    }
    collect_block_bindings(&f.body, &mut s);
    s
}

fn collect_block_bindings(b: &Block, s: &mut HashSet<String>) {
    for st in &b.stmts {
        collect_stmt_bindings(st, s);
    }
}

fn collect_stmt_bindings(st: &Stmt, s: &mut HashSet<String>) {
    match st {
        Stmt::Let { name, value, .. } => {
            s.insert(name.clone());
            collect_expr_bindings(value, s);
        }
        Stmt::LetTuple { target, value, .. } => {
            collect_bindtarget(target, s);
            collect_expr_bindings(value, s);
        }
        Stmt::Assign { target, value, .. } => {
            if let Expr::Name(n, _) = target {
                s.insert(n.clone());
            }
            collect_expr_bindings(target, s);
            collect_expr_bindings(value, s);
        }
        Stmt::AssignChain { targets, value, .. } => {
            for target in targets {
                if let Expr::Name(n, _) = target {
                    s.insert(n.clone());
                }
                collect_expr_bindings(target, s);
            }
            collect_expr_bindings(value, s);
        }
        Stmt::Del { target, .. } => collect_expr_bindings(target, s),
        Stmt::AugAssign { target, value, .. } => {
            collect_expr_bindings(target, s);
            collect_expr_bindings(value, s);
        }
        Stmt::Expr(e) => collect_expr_bindings(e, s),
        Stmt::If {
            branches,
            else_block,
            ..
        } => {
            for (c, body) in branches {
                collect_expr_bindings(c, s);
                collect_block_bindings(body, s);
            }
            if let Some(b) = else_block {
                collect_block_bindings(b, s);
            }
        }
        Stmt::While { cond, body, .. } => {
            collect_expr_bindings(cond, s);
            collect_block_bindings(body, s);
        }
        Stmt::DoWhile { body, cond, .. } => {
            collect_block_bindings(body, s);
            collect_expr_bindings(cond, s);
        }
        Stmt::For {
            target, iter, body, ..
        }
        | Stmt::ComptimeFor {
            target, iter, body, ..
        } => {
            collect_target_names(target, s);
            collect_expr_bindings(iter, s);
            collect_block_bindings(body, s);
        }
        Stmt::Select { cases, .. } => {
            for case in cases {
                match &case.op {
                    SelectOp::Recv { value, ok, chan } => {
                        s.insert(value.clone());
                        if let Some(okn) = ok {
                            s.insert(okn.clone());
                        }
                        collect_expr_bindings(chan, s);
                    }
                    SelectOp::Send { chan, value } => {
                        collect_expr_bindings(chan, s);
                        collect_expr_bindings(value, s);
                    }
                    SelectOp::Default => {}
                }
                collect_block_bindings(&case.body, s);
            }
        }
        Stmt::Match {
            scrutinee, arms, ..
        } => {
            collect_expr_bindings(scrutinee, s);
            for arm in arms {
                collect_pattern_bindings(&arm.pattern, s);
                if let Some(g) = &arm.guard {
                    collect_expr_bindings(g, s);
                }
                collect_block_bindings(&arm.body, s);
            }
        }
        Stmt::Return { value, .. } | Stmt::Raise { value, .. } => {
            if let Some(v) = value {
                collect_expr_bindings(v, s);
            }
        }
        Stmt::Assert { cond, msg, .. } => {
            collect_expr_bindings(cond, s);
            if let Some(m) = msg {
                collect_expr_bindings(m, s);
            }
        }
        Stmt::Try {
            body,
            excepts,
            finally,
            ..
        } => {
            collect_block_bindings(body, s);
            for ex in excepts {
                if let Some(b) = &ex.binding {
                    s.insert(b.clone());
                }
                collect_block_bindings(&ex.body, s);
            }
            if let Some(f) = finally {
                collect_block_bindings(f, s);
            }
        }
        Stmt::With { items, body, .. } => {
            for item in items {
                if let Some(a) = &item.alias {
                    s.insert(a.clone());
                }
                collect_expr_bindings(&item.expr, s);
            }
            collect_block_bindings(body, s);
        }
        Stmt::Spawn { call, .. } => collect_expr_bindings(call, s),
        Stmt::Scope { opts, body, .. } => {
            for a in opts {
                collect_expr_bindings(&a.value, s);
            }
            collect_block_bindings(body, s);
        }
        Stmt::Unsafe { body, .. } => collect_block_bindings(body, s),
        Stmt::AssignTuple { target, value, .. } => {
            collect_bindtarget(target, s);
            collect_expr_bindings(value, s);
        }
        Stmt::Break(_) | Stmt::Continue(_) | Stmt::Pass(_) => {}
        Stmt::Cfg(_) => {}
    }
}

fn collect_bindtarget(t: &BindTarget, s: &mut HashSet<String>) {
    match t {
        BindTarget::Elem(Expr::Name(n, _)) => {
            s.insert(n.clone());
        }
        BindTarget::Elem(_) => {}
        BindTarget::Rest(inner, _) => collect_bindtarget(inner, s),
        BindTarget::Tuple(parts, _) => {
            for p in parts {
                collect_bindtarget(p, s);
            }
        }
    }
}

/// Names bound by a `for` target expression (a name or a tuple of names).
fn collect_target_names(e: &Expr, s: &mut HashSet<String>) {
    match e {
        Expr::Name(n, _) => {
            s.insert(n.clone());
        }
        Expr::Tuple(xs, _) | Expr::List(xs, _) => {
            for x in xs {
                collect_target_names(x, s);
            }
        }
        _ => {}
    }
}

fn collect_pattern_bindings(p: &Pattern, s: &mut HashSet<String>) {
    match p {
        Pattern::Capture { name, .. } => {
            s.insert(name.clone());
        }
        Pattern::Rest { name: Some(n), .. } => {
            s.insert(n.clone());
        }
        Pattern::Rest { .. } | Pattern::Wildcard(_) | Pattern::Literal(_) => {}
        Pattern::Or(ps, _) | Pattern::Sequence(ps, _) | Pattern::Tuple(ps, _) => {
            for p in ps {
                collect_pattern_bindings(p, s);
            }
        }
        Pattern::Struct { args, .. } => {
            if let Some(args) = args {
                for a in args {
                    collect_pattern_bindings(&a.pattern, s);
                }
            }
        }
        Pattern::As { pattern, name, .. } => {
            collect_pattern_bindings(pattern, s);
            s.insert(name.clone());
        }
        // #2158: a type-switch arm binds its (non-`_`) binding name.
        Pattern::Type {
            binding: Some(name),
            ..
        } => {
            s.insert(name.clone());
        }
        Pattern::Type { binding: None, .. } => {}
        // #1374: the comptime loop variable and the optional payload handle are
        // locals introduced by the arm.
        Pattern::ComptimeVariants { loop_var, bind, .. } => {
            s.insert(loop_var.clone());
            if let Some(b) = bind {
                s.insert(b.clone());
            }
        }
    }
}

/// Collect the loop-variable bindings introduced by a comprehension clause list
/// (#599), along with any bindings inside the iterables and `if` filters.
fn collect_comp_clause_bindings(clauses: &[CompClause], s: &mut HashSet<String>) {
    for c in clauses {
        s.insert(c.var.clone());
        collect_expr_bindings(&c.iter, s);
        for f in &c.ifs {
            collect_expr_bindings(f, s);
        }
    }
}

/// Bindings introduced *inside* an expression (lambda params, comprehension
/// vars) — these shadow module symbols within the enclosing callable.
fn collect_expr_bindings(e: &Expr, s: &mut HashSet<String>) {
    match e {
        Expr::Lambda { params, body, .. } => {
            for p in params {
                s.insert(p.clone());
            }
            collect_expr_bindings(body, s);
        }
        Expr::ListComp { elem, clauses, .. }
        | Expr::SetComp { elem, clauses, .. }
        | Expr::GenExp { elem, clauses, .. } => {
            collect_comp_clause_bindings(clauses, s);
            collect_expr_bindings(elem, s);
        }
        Expr::DictComp {
            key,
            value,
            clauses,
            ..
        } => {
            collect_comp_clause_bindings(clauses, s);
            collect_expr_bindings(key, s);
            collect_expr_bindings(value, s);
        }
        Expr::Call { callee, args, .. } => {
            collect_expr_bindings(callee, s);
            for a in args {
                collect_expr_bindings(&a.value, s);
            }
        }
        Expr::Binary { lhs, rhs, .. } => {
            collect_expr_bindings(lhs, s);
            collect_expr_bindings(rhs, s);
        }
        Expr::Compare { first, rest, .. } => {
            collect_expr_bindings(first, s);
            for (_, operand) in rest {
                collect_expr_bindings(operand, s);
            }
        }
        Expr::Unary { expr, .. } => collect_expr_bindings(expr, s),
        Expr::Index { base, index, .. } => {
            collect_expr_bindings(base, s);
            collect_expr_bindings(index, s);
        }
        Expr::Slice {
            base, lo, hi, step, ..
        } => {
            collect_expr_bindings(base, s);
            for part in [lo, hi, step].iter().copied().flatten() {
                collect_expr_bindings(part, s);
            }
        }
        Expr::SliceSpec { lo, hi, step, .. } => {
            for part in [lo, hi, step].iter().copied().flatten() {
                collect_expr_bindings(part, s);
            }
        }
        Expr::Attr { base, .. } => collect_expr_bindings(base, s),
        Expr::Tuple(xs, _) | Expr::List(xs, _) | Expr::Set(xs, _) => {
            for x in xs {
                collect_expr_bindings(x, s);
            }
        }
        Expr::Starred { value, .. } => collect_expr_bindings(value, s),
        // `(name := value)` introduces the local binding `name` (#600).
        Expr::Named { name, value, .. } => {
            s.insert(name.clone());
            collect_expr_bindings(value, s);
        }
        Expr::Dict(items, _) => {
            for it in items {
                match it {
                    DictItem::Pair(k, v) => {
                        collect_expr_bindings(k, s);
                        collect_expr_bindings(v, s);
                    }
                    DictItem::Spread(e) => collect_expr_bindings(e, s),
                }
            }
        }
        Expr::RegexMatch { subject, .. } | Expr::RegexSubst { subject, .. } => {
            collect_expr_bindings(subject, s)
        }
        Expr::ChanRecv { chan, .. } => collect_expr_bindings(chan, s),
        Expr::Yield { value: Some(v), .. } => collect_expr_bindings(v, s),
        Expr::IfElse {
            cond, then, els, ..
        } => {
            collect_expr_bindings(cond, s);
            collect_expr_bindings(then, s);
            collect_expr_bindings(els, s);
        }
        _ => {}
    }
}

/// Is `name` a bare library token safe to splice into `-l<name>` / `lib<name>.a`?
///
/// A `link: system`/`static` name becomes a linker argument, so it must not be
/// empty and must contain only characters a library name legitimately uses —
/// never whitespace, a path separator, or a shell metacharacter — so a `link:`
/// directive can never smuggle extra linker/shell arguments (FFI-7 / #547 §13).
fn is_valid_lib_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '+'))
}

/// Is `rel` a relative path that never escapes its base directory?
///
/// Purely lexical (no filesystem access): rejects an absolute path and any `..`
/// sequence that would climb above the base. This is the FFI-7 containment
/// guardrail (ZAP5166) — a dependency's `link:` block may only reach files under
/// its own source directory.
fn is_contained_relative(rel: &str) -> bool {
    let p = Path::new(rel);
    if p.is_absolute() {
        return false;
    }
    let mut depth: i32 = 0;
    for comp in p.components() {
        match comp {
            Component::CurDir => {}
            Component::Normal(_) => depth += 1,
            Component::ParentDir => {
                depth -= 1;
                if depth < 0 {
                    return false;
                }
            }
            // A root or drive prefix means the path was absolute-ish; reject.
            Component::RootDir | Component::Prefix(_) => return false,
        }
    }
    true
}

#[cfg(test)]
mod link_tests {
    use super::{is_contained_relative, is_valid_lib_name};

    #[test]
    fn valid_lib_names() {
        // Bare library tokens the linker accepts in `-l<name>`/`lib<name>.a`.
        for ok in [
            "pq", "z", "ssl", "pcre2-8", "stdc++", "my_lib", "a.b", "c99",
        ] {
            assert!(is_valid_lib_name(ok), "{ok:?} should be a valid lib name");
        }
    }

    #[test]
    fn invalid_lib_names() {
        // Empty, or anything that could splice an extra linker/shell argument.
        // Each value becomes a single argv entry (no shell), so the hazard is a
        // character that splits an argument (whitespace) or a path separator /
        // metacharacter that is not part of a bare library token. A leading `-`
        // is NOT rejected: it is concatenated into one `-l<name>` arg, never a
        // separate flag, and `-` is legitimately part of names like `pcre2-8`.
        for bad in [
            "",
            "foo bar",   // space
            "a/b",       // path separator
            "../x",      // path separator + escape
            "a;rm -rf",  // shell metacharacters + space
            "a\tb",      // tab
            "$(whoami)", // command-substitution metacharacters
        ] {
            assert!(!is_valid_lib_name(bad), "{bad:?} should be rejected");
        }
    }

    #[test]
    fn contained_relative_paths() {
        for ok in [
            "csrc/shim.c",
            "shim.c",
            "./csrc/shim.c",
            "a/b/../c.c", // dips into `a/b` then back to `a` — never above base
            "libshim.a",
        ] {
            assert!(is_contained_relative(ok), "{ok:?} should be contained");
        }
    }

    #[test]
    fn escaping_or_absolute_paths_rejected() {
        for bad in [
            "../shim.c", // climbs above the package directory
            "../../etc/passwd",
            "a/../../b.c",     // net-escapes after dipping in
            "/etc/passwd",     // absolute
            "/usr/lib/libc.a", // absolute
        ] {
            assert!(!is_contained_relative(bad), "{bad:?} should be rejected");
        }
    }
}
