//! Render a parsed [`Unit`] + the integer `#define`s + the link directives into
//! a raw `-sys` `.zap` module, then canonicalize it through the shipped
//! `zap fmt` so the output is formatter-stable by construction.
//!
//! ### Soundness rule (do not emit a partial struct)
//!
//! A C struct whose layout the binding would get wrong is *worse than no
//! binding* — it is latent memory corruption at the call boundary. So a record
//! with **any** field we cannot represent (a bitfield, an anonymous member, a
//! by-value array, an unmappable scalar) is skipped **whole**, with a `# NOTE:`
//! comment naming why. Pointer fields whose pointee we cannot map are kept as
//! `cptr[cvoid]` (pointer-width, so the layout stays correct).

use crate::ctype::{map_bitfield_base, map_type, Pos, TypeCtx};
use crate::glob::GlobSet;
use crate::model::{CDecl, Unit};

/// A linkage directive the user supplied on the command line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkDirective {
    pub kind: LinkKind,
    pub value: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkKind {
    System,
    Static,
    Source,
}

impl LinkKind {
    fn as_str(self) -> &'static str {
        match self {
            LinkKind::System => "system",
            LinkKind::Static => "static",
            LinkKind::Source => "source",
        }
    }
}

/// An object-like `#define NAME value` harvested from `clang -dM -E` whose body
/// is a single literal the generator can emit as a module `const` (FFI-10c /
/// #2275). Integer, string, and float literals are kept; function-like macros,
/// multi-token bodies, and expression bodies are dropped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Define {
    pub name: String,
    pub value: DefineValue,
}

/// The value of an emittable object-like macro.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DefineValue {
    /// An integer literal → `const c_int NAME = <decimal>`.
    Int(i64),
    /// A single string literal, stored verbatim **with** its surrounding quotes
    /// (C and Zap share the `\n`/`\t`/`\\`/`\"` escape basics) → `const str`.
    Str(String),
    /// A float literal, stored as its source spelling with any `f`/`l` suffix
    /// stripped (Zap's `FLOAT` grammar accepts the same forms) → `const float64`.
    Float(String),
}

/// Everything the emitter needs besides the parsed unit.
pub struct EmitOptions<'a> {
    /// The header path/name, for the generated-by comment.
    pub header_label: &'a str,
    /// The module name used in the comment (`<lib>_sys`).
    pub module_label: &'a str,
    /// Object-like `#define`s to emit as module `const`s (int/string/float).
    pub defines: Vec<Define>,
    /// Linkage directives (`--link system:z`, …).
    pub links: Vec<LinkDirective>,
    /// Name allowlist; empty = keep everything (in the main file).
    pub only: GlobSet,
}

/// Produce the final, `zap fmt`-canonical `.zap` source.
pub fn emit(unit: &Unit, opts: &EmitOptions) -> Result<String, zapc_fmt::FmtError> {
    let raw = render(unit, opts);
    // Canonicalize through the shipped formatter so the output passes
    // `zap fmt --check` and is diff-stable regardless of our spacing choices.
    zapc_fmt::format_source(&raw)
}

/// Build the raw (pre-fmt) text. Kept separate so a test can read it directly.
pub fn render(unit: &Unit, opts: &EmitOptions) -> String {
    let keep = |name: &str| opts.only.is_empty() || opts.only.matches(name);

    // Transitive dependencies (FFI-10e / #2277): a bound main-file root may
    // reference a record/enum/typedef that lives in an included header. Pull in
    // the closure of such deps so the emitted module type-checks even when the
    // main header only forward-declares what it uses. Included deps are always
    // emitted (they are pulled by need, not by the `--only`/allowlist selection).
    let included = close_over_deps(unit, &keep);
    let included_names: std::collections::BTreeSet<&str> =
        included.iter().filter_map(|d| decl_name(d)).collect();
    // Keep a decl when the allowlist keeps it OR it was pulled as a dependency.
    let keep_or_dep = |name: &str| keep(name) || included_names.contains(name);
    // Every decl to emit: main-file roots then the pulled dependencies.
    let all_decls: Vec<&CDecl> = unit.decls.iter().chain(included.iter().copied()).collect();

    // Build the resolution context from the *kept* records/enums (so a by-value
    // reference to a filtered-out aggregate is reported, not silently bound to a
    // type we never emit) plus *all* typedefs (resolution-only, never emitted).
    let mut ctx = TypeCtx::default();
    for d in &all_decls {
        match d {
            CDecl::Record { name, .. } if !name.is_empty() && keep_or_dep(name) => {
                ctx.records.insert(name.clone());
            }
            CDecl::Enum { name, .. } if !name.is_empty() && keep_or_dep(name) => {
                ctx.enums.insert(name.clone());
            }
            CDecl::Typedef { name, underlying } => {
                ctx.typedefs.insert(name.clone(), underlying.clone());
            }
            _ => {}
        }
    }

    let mut out = String::new();
    header_comment(&mut out, opts);

    // ---- constants: enum members (source order) then sorted int #defines ----
    let mut const_lines: Vec<String> = Vec::new();
    let mut notes: Vec<String> = Vec::new();
    for d in &all_decls {
        if let CDecl::Enum { name, consts } = d {
            for (cname, val) in consts {
                // Keep a constant when: no allowlist, or its enum name matches,
                // or its own name matches (covers anonymous enums), or the enum
                // was pulled in as a dependency.
                let keep_this =
                    opts.only.is_empty() || (!name.is_empty() && keep_or_dep(name)) || keep(cname);
                if keep_this {
                    const_lines.push(format!("const c_int {cname} = {val}"));
                }
            }
        }
    }
    let mut defs = opts.defines.clone();
    defs.sort_by(|a, b| a.name.cmp(&b.name));
    for d in &defs {
        if keep(&d.name) {
            const_lines.push(match &d.value {
                DefineValue::Int(v) => format!("const c_int {} = {}", d.name, v),
                DefineValue::Str(lit) => format!("const str {} = {}", d.name, lit),
                DefineValue::Float(lit) => format!("const float64 {} = {}", d.name, lit),
            });
        }
    }
    if !const_lines.is_empty() {
        out.push_str("# ---- constants (enum members + object-like #defines) ----\n");
        for l in &const_lines {
            out.push_str(l);
            out.push('\n');
        }
        out.push('\n');
    }

    // ---- @repr(c) structs (declaration order; fields in C layout order) ----
    for d in &all_decls {
        if let CDecl::Record { name, fields } = d {
            if name.is_empty() || !keep_or_dep(name) {
                continue;
            }
            match render_struct(name, fields, &ctx) {
                Ok(s) => {
                    out.push_str(&s);
                    out.push('\n');
                }
                Err(reason) => notes.push(format!("# NOTE: skipped struct `{name}`: {reason}")),
            }
        }
    }

    // ---- unions: not bound by value (no Zap union type), noted never silent ----
    for d in &all_decls {
        if let CDecl::Union { name } = d {
            if keep(name) {
                notes.push(format!(
                    "# NOTE: skipped union `{name}`: Zap has no union type, so a C union \
                     cannot be bound by value (FFI-10b / #2274); use it behind a pointer \
                     (`cptr[{name}]`), which maps as an opaque handle"
                ));
            }
        }
    }

    // ---- extern "c": block (functions) ----
    let mut extern_lines: Vec<String> = Vec::new();
    for d in &all_decls {
        if let CDecl::Func {
            name,
            params,
            ret,
            variadic,
        } = d
        {
            if !keep(name) {
                continue;
            }
            match render_func(name, params, ret, *variadic, &ctx) {
                Ok(line) => extern_lines.push(line),
                Err(reason) => notes.push(format!("# NOTE: skipped function `{name}`: {reason}")),
            }
        }
    }
    if !extern_lines.is_empty() {
        out.push_str("extern \"c\":\n");
        for l in &extern_lines {
            out.push_str("    ");
            out.push_str(l);
            out.push('\n');
        }
        out.push('\n');
    }

    // ---- skip notes (so nothing is dropped silently) ----
    if !notes.is_empty() {
        notes.sort();
        for n in &notes {
            out.push_str(n);
            out.push('\n');
        }
        out.push('\n');
    }

    // ---- link: block ----
    if opts.links.is_empty() {
        out.push_str(
            "# TODO: add a `link:` block so these symbols resolve, e.g.\n\
             #   link:\n\
             #       system \"<lib>\"   # or: static \"<lib>\" / source \"csrc/shim.c\"\n",
        );
    } else {
        out.push_str("link:\n");
        for l in &opts.links {
            out.push_str(&format!("    {} \"{}\"\n", l.kind.as_str(), l.value));
        }
    }

    out
}

/// Compute the transitive closure of record/enum/typedef **dependencies** that
/// the bound (kept) main-file roots reference but that live in included headers
/// (FFI-10e / #2277). Returns the pulled dep decls in `unit.deps` source order
/// (so emission stays deterministic). Resolution is purely name-based: a root's
/// type spellings are tokenized into identifiers, and any identifier that names a
/// dep is pulled and its own references followed. A name that resolves to nothing
/// in the dep pool is simply not pulled (an opaque forward-declared handle, which
/// maps soundly to `cptr[Name]` anyway).
fn close_over_deps<'a>(unit: &'a Unit, keep: &dyn Fn(&str) -> bool) -> Vec<&'a CDecl> {
    use std::collections::{BTreeMap, BTreeSet};
    let pool: BTreeMap<&str, &CDecl> = unit
        .deps
        .iter()
        .filter_map(|d| decl_name(d).map(|n| (n, d)))
        .collect();
    if pool.is_empty() {
        return Vec::new();
    }
    let mut included: BTreeSet<String> = BTreeSet::new();
    let mut work: Vec<String> = Vec::new();
    // Seed from the type references of every kept main-file root.
    for d in &unit.decls {
        if decl_name(d).map(keep).unwrap_or(true) {
            work.extend(referenced_names(d));
        }
    }
    while let Some(n) = work.pop() {
        if let Some(dep) = pool.get(n.as_str()) {
            if included.insert(n.clone()) {
                work.extend(referenced_names(dep));
            }
        }
    }
    unit.deps
        .iter()
        .filter(|d| decl_name(d).is_some_and(|n| included.contains(n)))
        .collect()
}

/// The bound name of a declaration (the key other decls reference it by), or
/// `None` for an anonymous enum.
fn decl_name(d: &CDecl) -> Option<&str> {
    match d {
        CDecl::Func { name, .. }
        | CDecl::Record { name, .. }
        | CDecl::Typedef { name, .. }
        | CDecl::Union { name } => Some(name).filter(|n| !n.is_empty()).map(|n| n.as_str()),
        CDecl::Enum { name, .. } => {
            if name.is_empty() {
                None
            } else {
                Some(name.as_str())
            }
        }
    }
}

/// The identifier tokens appearing in a declaration's type spellings — the set of
/// names it could depend on. Over-approximate (it also yields `int`, `struct`,
/// `const`, …), which is harmless: only tokens that actually name a dep are
/// pulled.
fn referenced_names(d: &CDecl) -> Vec<String> {
    let mut quals: Vec<&str> = Vec::new();
    match d {
        CDecl::Record { fields, .. } => quals.extend(fields.iter().map(|f| f.qual.as_str())),
        CDecl::Typedef { underlying, .. } => quals.push(underlying),
        CDecl::Func { params, ret, .. } => {
            quals.extend(params.iter().map(|(_, q)| q.as_str()));
            quals.push(ret);
        }
        CDecl::Enum { .. } | CDecl::Union { .. } => {}
    }
    let mut out = Vec::new();
    for q in quals {
        let mut cur = String::new();
        for c in q.chars() {
            if c.is_ascii_alphanumeric() || c == '_' {
                cur.push(c);
            } else if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
        }
        if !cur.is_empty() {
            out.push(cur);
        }
    }
    out
}

fn header_comment(out: &mut String, opts: &EmitOptions) {
    out.push_str(&format!(
        "# {module} — GENERATED by `zap bindgen` from `{header}`.\n\
         #\n\
         # This is the raw, UNSAFE `-sys` layer (C FFI, FFI-10 / #550): raw `extern`,\n\
         # `cptr`, and `@repr(c)` with no ownership or lifetime guarantees. Wrap it in a\n\
         # safe `{wrapper}` module (upholding the pin/root/handle rules of\n\
         # docs/design/c-ffi.md §5/§11) before using it from application code.\n\
         #\n\
         # Integer widths follow the LP64 data model (the supported C-FFI targets:\n\
         # x86-64 Linux, arm64 macOS): `unsigned int`->`uint32`, `unsigned long`->`uint64`,\n\
         # etc. Regenerate with `zap bindgen` after a header change; do not hand-edit.\n\n",
        module = opts.module_label,
        header = opts.header_label,
        wrapper = opts
            .module_label
            .strip_suffix("_sys")
            .unwrap_or(opts.module_label),
    ));
}

fn render_struct(
    name: &str,
    fields: &[crate::model::CField],
    ctx: &TypeCtx,
) -> Result<String, String> {
    if fields.is_empty() {
        return Err("no representable fields".into());
    }
    // A struct with any bitfield must be an all-bitfield `@repr(c) value struct`
    // (the I#173 subset); a mixed struct is dropped whole (FFI-10b / #2274).
    if fields.iter().any(|f| f.bits.is_some()) {
        return render_bitfield_struct(name, fields);
    }
    let mut body = String::new();
    for f in fields {
        if f.name.is_empty() {
            return Err("has an anonymous member (nested aggregate)".into());
        }
        let ty = map_type(&f.qual, ctx, Pos::Field)
            .map_err(|e| format!("field `{}`: {}", f.name, e.0))?;
        body.push_str(&format!("    {ty} {}\n", f.name));
    }
    Ok(format!("@repr(c)\nstruct {name}:\n{body}"))
}

/// Render an **all-bitfield** struct as a `@repr(c) value struct` (the I#173 /
/// D-0068 subset the language supports). Every field must carry a width, map to
/// a bitfield-eligible fixed-width base, and the widths must sum to ≤ 64 bits; a
/// struct that mixes bitfields with full-width fields, has an unnamed (padding)
/// bitfield, an ineligible base, or over-packs is dropped whole (`Err`).
fn render_bitfield_struct(name: &str, fields: &[crate::model::CField]) -> Result<String, String> {
    let mut body = String::new();
    let mut total: u64 = 0;
    for f in fields {
        let Some(width) = f.bits else {
            return Err(format!(
                "mixes a full-width field `{}` with bitfields; the I#173 bitfield subset \
                 requires an all-bitfield struct",
                f.name
            ));
        };
        if f.name.is_empty() {
            return Err("has an unnamed (padding) bitfield, which Zap cannot represent".into());
        }
        let base = map_bitfield_base(&f.qual).ok_or_else(|| {
            format!(
                "bitfield `{}` has base type `{}`, which is not a bitfield-eligible fixed-width \
                 integer or bool (I#173/D-0068)",
                f.name, f.qual
            )
        })?;
        total += u64::from(width);
        body.push_str(&format!("    {base} {}: {width}\n", f.name));
    }
    if total > 64 {
        return Err(format!(
            "packs {total} bits, more than one 64-bit machine word (I#173/D-0068)"
        ));
    }
    Ok(format!("@repr(c)\nvalue struct {name}:\n{body}"))
}

fn render_func(
    name: &str,
    params: &[(String, String)],
    ret: &str,
    variadic: bool,
    ctx: &TypeCtx,
) -> Result<String, String> {
    if variadic {
        return Err(
            "variadic (`...`) C functions are not bound — the C varargs calling \
                    convention has no safe Zap `extern` form, and binding only the fixed \
                    parameters would be ABI-unsound (FFI-10d / #2276, by design)"
                .into(),
        );
    }
    let ret_ty = map_type(ret, ctx, Pos::Return).map_err(|e| format!("return type: {}", e.0))?;
    let mut ps: Vec<String> = Vec::new();
    for (pname, pq) in params {
        // A lone `void` parameter list means "no parameters" in C.
        if params.len() == 1 && pq.trim() == "void" {
            break;
        }
        let ty = map_type(pq, ctx, Pos::Param).map_err(|e| format!("param `{pname}`: {}", e.0))?;
        ps.push(format!("{ty} {pname}"));
    }
    Ok(format!("def {name}({}) -> {ret_ty}", ps.join(", ")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{CDecl, CField};

    fn unit() -> Unit {
        Unit {
            decls: vec![
                CDecl::Enum {
                    name: "E".into(),
                    consts: vec![("A".into(), 0), ("B".into(), 5)],
                },
                CDecl::Record {
                    name: "P".into(),
                    fields: vec![
                        CField {
                            name: "x".into(),
                            qual: "int".into(),
                            bits: None,
                        },
                        CField {
                            name: "name".into(),
                            qual: "const char *".into(),
                            bits: None,
                        },
                    ],
                },
                CDecl::Func {
                    name: "add".into(),
                    params: vec![("a".into(), "int".into()), ("b".into(), "int".into())],
                    ret: "int".into(),
                    variadic: false,
                },
            ],
            deps: Vec::new(),
        }
    }

    fn opts<'a>() -> EmitOptions<'a> {
        EmitOptions {
            header_label: "sample.h",
            module_label: "sample_sys",
            defines: vec![Define {
                name: "WIDTH".into(),
                value: DefineValue::Int(10),
            }],
            links: vec![LinkDirective {
                kind: LinkKind::System,
                value: "sample".into(),
            }],
            only: GlobSet::empty(),
        }
    }

    #[test]
    fn emits_canonical_module() {
        let out = emit(&unit(), &opts()).expect("fmt ok");
        assert!(out.contains("const c_int A = 0"));
        assert!(out.contains("const c_int B = 5"));
        assert!(out.contains("const c_int WIDTH = 10"));
        assert!(out.contains("@repr(c)"));
        assert!(out.contains("struct P:"));
        assert!(out.contains("c_int x"));
        assert!(out.contains("cstr name"));
        assert!(out.contains("extern \"c\":"));
        assert!(out.contains("def add(c_int a, c_int b) -> c_int"));
        assert!(out.contains("link:"));
        assert!(out.contains("system \"sample\""));
        // Idempotent through fmt.
        assert_eq!(zapc_fmt::format_source(&out).unwrap(), out);
    }

    #[test]
    fn struct_mixing_bitfield_and_full_width_is_skipped_whole() {
        // A struct that mixes a full-width field with a bitfield is outside the
        // I#173 all-bitfield subset and is dropped whole (FFI-10b / #2274).
        let u = Unit {
            decls: vec![CDecl::Record {
                name: "Flags".into(),
                fields: vec![
                    CField {
                        name: "a".into(),
                        qual: "int".into(),
                        bits: None,
                    },
                    CField {
                        name: "b".into(),
                        qual: "unsigned int".into(),
                        bits: Some(3),
                    },
                ],
            }],
            deps: Vec::new(),
        };
        let out = render(&u, &opts());
        assert!(
            !out.contains("struct Flags:"),
            "must not emit a partial struct"
        );
        assert!(out.contains("# NOTE: skipped struct `Flags`"));
        assert!(out.contains("bitfield"));
    }

    #[test]
    fn all_bitfield_struct_emits_a_value_struct() {
        // An all-bitfield struct within one 64-bit word emits a
        // `@repr(c) value struct` with per-field widths, bases mapped to
        // bitfield-eligible fixed-width ints (FFI-10b / #2274).
        let u = Unit {
            decls: vec![CDecl::Record {
                name: "Bits".into(),
                fields: vec![
                    CField {
                        name: "lo".into(),
                        qual: "unsigned int".into(),
                        bits: Some(3),
                    },
                    CField {
                        name: "hi".into(),
                        qual: "int".into(),
                        bits: Some(5),
                    },
                    CField {
                        name: "flag".into(),
                        qual: "_Bool".into(),
                        bits: Some(1),
                    },
                ],
            }],
            deps: Vec::new(),
        };
        let out = emit(&u, &opts()).expect("fmt ok");
        assert!(out.contains("@repr(c)\nvalue struct Bits:"));
        assert!(out.contains("uint32 lo: 3"));
        assert!(out.contains("int32 hi: 5"));
        assert!(out.contains("bool flag: 1"));
    }

    #[test]
    fn over_packed_bitfield_struct_is_skipped_whole() {
        let u = Unit {
            decls: vec![CDecl::Record {
                name: "Big".into(),
                fields: vec![
                    CField {
                        name: "a".into(),
                        qual: "unsigned long".into(),
                        bits: Some(40),
                    },
                    CField {
                        name: "b".into(),
                        qual: "unsigned long".into(),
                        bits: Some(40),
                    },
                ],
            }],
            deps: Vec::new(),
        };
        let out = render(&u, &opts());
        assert!(!out.contains("struct Big:"));
        assert!(out.contains("# NOTE: skipped struct `Big`"));
        assert!(out.contains("64-bit machine word"));
    }

    #[test]
    fn anonymous_nested_aggregate_gets_a_synthesized_name() {
        // `struct Outer { int tag; struct { int x; int y; } inner; }` emits the
        // anonymous member as its own `@repr(c) struct Outer_inner` and types the
        // field to it (FFI-10b / #2274). The parser synthesizes the record; here
        // we exercise the emitter with the shape the parser produces.
        let u = Unit {
            decls: vec![
                CDecl::Record {
                    name: "Outer_inner".into(),
                    fields: vec![
                        CField {
                            name: "x".into(),
                            qual: "int".into(),
                            bits: None,
                        },
                        CField {
                            name: "y".into(),
                            qual: "int".into(),
                            bits: None,
                        },
                    ],
                },
                CDecl::Record {
                    name: "Outer".into(),
                    fields: vec![
                        CField {
                            name: "tag".into(),
                            qual: "int".into(),
                            bits: None,
                        },
                        CField {
                            name: "inner".into(),
                            qual: "Outer_inner".into(),
                            bits: None,
                        },
                    ],
                },
            ],
            deps: Vec::new(),
        };
        let out = emit(&u, &opts()).expect("fmt ok");
        assert!(out.contains("struct Outer_inner:"));
        assert!(out.contains("struct Outer:"));
        assert!(
            out.contains("Outer_inner inner"),
            "inner typed to the synthesized record"
        );
    }

    #[test]
    fn union_is_noted_not_silently_dropped() {
        let u = Unit {
            decls: vec![CDecl::Union {
                name: "Variant".into(),
            }],
            deps: Vec::new(),
        };
        let out = render(&u, &opts());
        assert!(!out.contains("struct Variant"));
        assert!(out.contains("# NOTE: skipped union `Variant`"));
        assert!(out.contains("cptr[Variant]"));
    }

    #[test]
    fn variadic_function_is_skipped_with_note() {
        let u = Unit {
            decls: vec![CDecl::Func {
                name: "printk".into(),
                params: vec![("fmt".into(), "const char *".into())],
                ret: "int".into(),
                variadic: true,
            }],
            deps: Vec::new(),
        };
        let out = render(&u, &opts());
        assert!(!out.contains("def printk"));
        assert!(out.contains("# NOTE: skipped function `printk`"));
        assert!(out.contains("FFI-10d"));
    }

    #[test]
    fn void_param_list_becomes_no_params() {
        let u = Unit {
            decls: vec![CDecl::Func {
                name: "now".into(),
                params: vec![("arg0".into(), "void".into())],
                ret: "long".into(),
                variadic: false,
            }],
            deps: Vec::new(),
        };
        let out = render(&u, &opts());
        assert!(out.contains("def now() -> c_long"));
    }

    #[test]
    fn only_allowlist_filters_roots() {
        let mut o = opts();
        o.only = GlobSet::parse("add");
        let out = render(&unit(), &o);
        assert!(out.contains("def add("));
        assert!(!out.contains("struct P:"), "P filtered out by --only");
        assert!(!out.contains("const c_int WIDTH"), "WIDTH filtered out");
    }
}
