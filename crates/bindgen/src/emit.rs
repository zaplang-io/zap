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

use crate::ctype::{map_type, Pos, TypeCtx};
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

/// An integer `#define NAME value` harvested from `clang -dM -E`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IntDefine {
    pub name: String,
    pub value: i64,
}

/// Everything the emitter needs besides the parsed unit.
pub struct EmitOptions<'a> {
    /// The header path/name, for the generated-by comment.
    pub header_label: &'a str,
    /// The module name used in the comment (`<lib>_sys`).
    pub module_label: &'a str,
    /// Integer object-like `#define`s to emit as `const c_int`.
    pub defines: Vec<IntDefine>,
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

    // Build the resolution context from the *kept* records/enums (so a by-value
    // reference to a filtered-out aggregate is reported, not silently bound to a
    // type we never emit) plus *all* typedefs (resolution-only, never emitted).
    let mut ctx = TypeCtx::default();
    for d in &unit.decls {
        match d {
            CDecl::Record { name, .. } if !name.is_empty() && keep(name) => {
                ctx.records.insert(name.clone());
            }
            CDecl::Enum { name, .. } if !name.is_empty() && keep(name) => {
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
    for d in &unit.decls {
        if let CDecl::Enum { name, consts } = d {
            for (cname, val) in consts {
                // Keep a constant when: no allowlist, or its enum name matches,
                // or its own name matches (covers anonymous enums).
                let keep_this =
                    opts.only.is_empty() || (!name.is_empty() && keep(name)) || keep(cname);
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
            const_lines.push(format!("const c_int {} = {}", d.name, d.value));
        }
    }
    if !const_lines.is_empty() {
        out.push_str("# ---- constants (enum members + integer #defines) ----\n");
        for l in &const_lines {
            out.push_str(l);
            out.push('\n');
        }
        out.push('\n');
    }

    // ---- @repr(c) structs (declaration order; fields in C layout order) ----
    for d in &unit.decls {
        if let CDecl::Record { name, fields } = d {
            if name.is_empty() || !keep(name) {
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

    // ---- extern "c": block (functions) ----
    let mut extern_lines: Vec<String> = Vec::new();
    for d in &unit.decls {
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
    let mut body = String::new();
    for f in fields {
        if f.bitfield {
            return Err(format!("field `{}` is a bitfield (beyond I#173)", f.name));
        }
        if f.name.is_empty() {
            return Err("has an anonymous member (nested aggregate)".into());
        }
        let ty = map_type(&f.qual, ctx, Pos::Field)
            .map_err(|e| format!("field `{}`: {}", f.name, e.0))?;
        body.push_str(&format!("    {ty} {}\n", f.name));
    }
    Ok(format!("@repr(c)\nstruct {name}:\n{body}"))
}

fn render_func(
    name: &str,
    params: &[(String, String)],
    ret: &str,
    variadic: bool,
    ctx: &TypeCtx,
) -> Result<String, String> {
    if variadic {
        return Err("variadic (`...`) functions are a tracked follow-up (FFI-10d)".into());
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
                            bitfield: false,
                        },
                        CField {
                            name: "name".into(),
                            qual: "const char *".into(),
                            bitfield: false,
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
        }
    }

    fn opts<'a>() -> EmitOptions<'a> {
        EmitOptions {
            header_label: "sample.h",
            module_label: "sample_sys",
            defines: vec![IntDefine {
                name: "WIDTH".into(),
                value: 10,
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
    fn struct_with_bitfield_is_skipped_whole() {
        let u = Unit {
            decls: vec![CDecl::Record {
                name: "Flags".into(),
                fields: vec![
                    CField {
                        name: "a".into(),
                        qual: "int".into(),
                        bitfield: false,
                    },
                    CField {
                        name: "b".into(),
                        qual: "int".into(),
                        bitfield: true,
                    },
                ],
            }],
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
    fn variadic_function_is_skipped_with_note() {
        let u = Unit {
            decls: vec![CDecl::Func {
                name: "printk".into(),
                params: vec![("fmt".into(), "const char *".into())],
                ret: "int".into(),
                variadic: true,
            }],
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
