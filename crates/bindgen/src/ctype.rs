//! C type (clang `qualType` string) → Zap FFI type mapping — the inverted §4
//! table of `docs/design/c-ffi.md`.
//!
//! This is the correctness heart of the generator. The FFI surface that shipped
//! is a **closed** set of target types, so this module maps **only** C types it
//! can render onto a shipped type, and returns [`Unmappable`] for everything
//! else. An unmappable type is never guessed at: the caller turns it into a
//! skip-with-`# NOTE:` comment (a function is dropped; a struct with any
//! unmappable *value* field is dropped whole, because a struct missing a field
//! would have the wrong C layout — latent memory corruption).
//!
//! ## The LP64 model (stated once, here)
//!
//! C's `int`/`long`/`size_t`/`char` map to the shipped platform aliases
//! `c_int`/`c_long`/`c_size`/`c_char` (resolving to `int32`/`int64`/`usize`/
//! `int8`). C's platform-width types that have **no** shipped alias — `unsigned`,
//! `short`, `long long`, `signed char`, … — are mapped to fixed-width Zap ints
//! under the **LP64** data model (`unsigned int`→`uint32`, `unsigned long`→
//! `uint64`, `short`→`int16`, …). This is the *same* soundness envelope FFI-2
//! already commits to (`c_long`→`int64`, `c_size`→`usize` "on the supported LP64
//! targets"): the FFI goldens run only on the LP64 triples (x86-64 Linux, arm64
//! macOS). On an LLP64 target (Windows `long` = 32-bit) these mappings would be
//! wrong — but C FFI does not run there today. The generated file header and the
//! ADR state this model explicitly.

use std::collections::{BTreeSet, HashMap};

/// A C type that the v1 subset cannot soundly map, with a human reason for the
/// skip-with-`# NOTE:` comment the emitter writes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unmappable(pub String);

/// The names the generator knows about from the whole translation unit, so a
/// type reference can be resolved in context (a `struct Foo` by value needs to
/// know `Foo` is an emitted `@repr(c)` record; a typedef needs its underlying).
#[derive(Default, Debug)]
pub struct TypeCtx {
    /// Record (struct) names that will be emitted as `@repr(c) struct`.
    pub records: BTreeSet<String>,
    /// Enum names — an `enum E` by value maps to `c_int`.
    pub enums: BTreeSet<String>,
    /// `typedef NAME -> underlying qualType`, for resolving a typedef reference.
    pub typedefs: HashMap<String, String>,
}

/// Where a type appears, which changes a couple of mappings (`void` is a valid
/// *return* and a valid *pointee* (`void*`), but never a by-value parameter or
/// field).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pos {
    Return,
    Param,
    Field,
    Pointee,
}

/// Map a clang `qualType` string to a Zap FFI type spelling, or report why it
/// cannot be mapped in the v1 subset.
pub fn map_type(qual: &str, ctx: &TypeCtx, pos: Pos) -> Result<String, Unmappable> {
    let s = normalize(qual);
    map_normalized(&s, ctx, pos, 0)
}

/// Collapse runs of whitespace and trim, so spelling comparisons are stable
/// across clang's minor rendering differences.
fn normalize(qual: &str) -> String {
    qual.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Strip one leading `const`/`volatile`/`restrict` qualifier word (not a `*`).
fn strip_leading_qual(s: &str) -> Option<&str> {
    for q in ["const ", "volatile ", "restrict "] {
        if let Some(rest) = s.strip_prefix(q) {
            return Some(rest.trim_start());
        }
    }
    None
}

fn map_normalized(s: &str, ctx: &TypeCtx, pos: Pos, depth: usize) -> Result<String, Unmappable> {
    // A C declarator can nest arbitrarily; a real header never needs the kind of
    // depth that would run us out of stack, but bound it defensively.
    if depth > 24 {
        return Err(Unmappable(format!("type too deeply nested: `{s}`")));
    }
    let s = s.trim();

    // Leading qualifier: `const char *` keeps its `const` meaning for the
    // `char *` → `cstr` test, so detect that specially before stripping.
    if let Some(rest) = strip_leading_qual(s) {
        // A leading `const T` with no pointer is just `T` for our purposes
        // (Zap has no const qualifier on value types); but `const char *` is
        // handled in the pointer branch below, so only strip when there is no
        // trailing pointer OR the pointee is not a bare `char`.
        if !s.ends_with('*') {
            return map_normalized(rest, ctx, pos, depth + 1);
        }
    }

    // A function-pointer (or pointer-to-array) declarator — `R (*)(A,...)`,
    // `T (*)[N]` — is pointer-width. It never ends in a bare `*`, so detect the
    // `(*` declarator here and keep the slot pointer-correct and opaque (mapping
    // a function pointer to `cfn` is the FFI-10a follow-up).
    if s.contains("(*") {
        return Ok("cptr[cvoid]".to_string());
    }

    // Pointer: split off the *last* `*` and map the pointee.
    if let Some(inner) = s.strip_suffix('*') {
        let inner = inner.trim_end();
        // `const char *` / `char *`.
        let pointee_norm = normalize(inner);
        let (pointee_wo_qual, had_const) = match strip_leading_qual(&pointee_norm) {
            Some(rest) => (normalize(rest), pointee_norm.starts_with("const")),
            None => (pointee_norm.clone(), false),
        };
        if pointee_wo_qual == "char" {
            return Ok(if had_const {
                "cstr".to_string()
            } else {
                // A mutable `char *` is a raw byte pointer, not a NUL-terminated
                // borrowed string.
                "cptr[c_char]".to_string()
            });
        }
        if pointee_wo_qual == "void" {
            return Ok("cptr[cvoid]".to_string());
        }
        // A function pointer (`R (*)(A,...)`) is pointer-width and opaque in v1
        // (mapping it to `cfn` is FFI-10a). Keep the slot pointer-correct.
        if inner.contains('(') {
            return Ok("cptr[cvoid]".to_string());
        }
        // A named record/enum/typedef pointer → `cptr[Name]`. Even a pointer to
        // a type we did not emit resolves permissively to `cptr[Unknown]` in
        // sema (the forward-declared-handle case, FFI-2 vocab test), so a named
        // opaque handle like `cptr[PGconn]` is sound and faithful.
        if let Some(name) = record_like_name(&pointee_wo_qual, ctx) {
            return Ok(format!("cptr[{name}]"));
        }
        // Otherwise map the pointee as a pointee and wrap. If the pointee is
        // itself unmappable, fall back to an opaque pointer (pointer-width).
        return Ok(
            match map_normalized(&pointee_wo_qual, ctx, Pos::Pointee, depth + 1) {
                Ok(t) => format!("cptr[{t}]"),
                Err(_) => "cptr[cvoid]".to_string(),
            },
        );
    }

    // Non-pointer base types.
    if let Some(t) = map_scalar(s) {
        return Ok(t.to_string());
    }

    // `void` with no pointer: valid only as a return.
    if s == "void" {
        return match pos {
            Pos::Return => Ok("void".to_string()),
            _ => Err(Unmappable("`void` is only valid as a return type".into())),
        };
    }

    // A record/enum reference by value.
    if let Some(stripped) = s
        .strip_prefix("struct ")
        .or_else(|| s.strip_prefix("union "))
        .or_else(|| s.strip_prefix("enum "))
    {
        let name = stripped.trim();
        if s.starts_with("enum ") || ctx.enums.contains(name) {
            // An enum by value is its underlying integer (C: `int`).
            return Ok("c_int".to_string());
        }
        if ctx.records.contains(name) {
            // A by-value `@repr(c)` aggregate (FFI-2 #2225 by-value ABI).
            return Ok(name.to_string());
        }
        return Err(Unmappable(format!(
            "by-value `{s}`: an incomplete/unemitted aggregate cannot be passed by value"
        )));
    }

    // A bare identifier: a typedef name or an enum/record name without its tag.
    if is_ident(s) {
        if ctx.enums.contains(s) {
            return Ok("c_int".to_string());
        }
        if ctx.records.contains(s) {
            return Ok(s.to_string());
        }
        if let Some(under) = ctx.typedefs.get(s) {
            // Resolve one level of typedef and re-map. (Guarded by `depth`.)
            let under = under.clone();
            return map_normalized(&normalize(&under), ctx, pos, depth + 1);
        }
    }

    Err(Unmappable(format!("unsupported C type `{s}`")))
}

/// Map a C scalar spelling to a shipped Zap type. Returns `None` for anything
/// that is not a plain scalar (pointers/records handled by the caller).
///
/// LP64 model (see the module docs): platform-width C types with no shipped
/// `c_*` alias map to fixed-width Zap ints.
fn map_scalar(s: &str) -> Option<&'static str> {
    Some(match s {
        // Platform aliases that shipped (FFI-2 §4).
        "int" | "signed int" | "signed" => "c_int",
        "long" | "long int" | "signed long" | "signed long int" => "c_long",
        "char" => "c_char",
        "size_t" => "c_size",

        // Exact fixed-width stdint typedefs → fixed-width Zap ints.
        "int8_t" => "int8",
        "int16_t" => "int16",
        "int32_t" => "int32",
        "int64_t" => "int64",
        "uint8_t" => "uint8",
        "uint16_t" => "uint16",
        "uint32_t" => "uint32",
        "uint64_t" => "uint64",

        // Platform-width types with no `c_*` alias → fixed-width under LP64.
        "unsigned int" | "unsigned" => "uint32",
        "unsigned long" | "long unsigned int" | "unsigned long int" => "uint64",
        "long long" | "long long int" | "signed long long" => "int64",
        "unsigned long long" | "long long unsigned int" => "uint64",
        "short" | "short int" | "signed short" => "int16",
        "unsigned short" | "short unsigned int" => "uint16",
        "signed char" => "int8",
        "unsigned char" => "uint8",

        // Pointer-width signed/unsigned platform typedefs (LP64).
        "ssize_t" | "intptr_t" | "ptrdiff_t" => "int64",
        "uintptr_t" => "uint64",

        // Floating point and bool.
        "float" => "float32",
        "double" => "float64",
        "_Bool" | "bool" => "bool",

        _ => return None,
    })
}

/// If `s` names a record (`struct X`/`union X`/`enum X`/a tagless typedef'd
/// record or enum), return the bare name to use inside a `cptr[...]`.
fn record_like_name(s: &str, ctx: &TypeCtx) -> Option<String> {
    for tag in ["struct ", "union ", "enum "] {
        if let Some(name) = s.strip_prefix(tag) {
            let name = name.trim();
            if is_ident(name) {
                return Some(name.to_string());
            }
        }
    }
    // A bare identifier that names a known record or enum (typedef'd aggregate).
    if is_ident(s) && (ctx.records.contains(s) || ctx.enums.contains(s)) {
        return Some(s.to_string());
    }
    None
}

/// A plain C identifier (what a typedef/record name looks like).
fn is_ident(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .next()
            .map(|c| c.is_ascii_alphabetic() || c == '_')
            .unwrap_or(false)
        && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx() -> TypeCtx {
        let mut c = TypeCtx::default();
        c.records.insert("P".into());
        c.records.insert("z_stream".into());
        c.enums.insert("Color".into());
        c
    }

    #[track_caller]
    fn ok(qual: &str, pos: Pos, want: &str) {
        assert_eq!(
            map_type(qual, &ctx(), pos).as_deref(),
            Ok(want),
            "for `{qual}`"
        );
    }
    #[track_caller]
    fn bad(qual: &str, pos: Pos) {
        assert!(
            map_type(qual, &ctx(), pos).is_err(),
            "expected unmappable for `{qual}`"
        );
    }

    #[test]
    fn platform_aliases() {
        ok("int", Pos::Param, "c_int");
        ok("signed int", Pos::Param, "c_int");
        ok("long", Pos::Param, "c_long");
        ok("long int", Pos::Param, "c_long");
        ok("char", Pos::Param, "c_char");
        ok("size_t", Pos::Param, "c_size");
    }

    #[test]
    fn fixed_width_stdint() {
        ok("int8_t", Pos::Param, "int8");
        ok("int16_t", Pos::Param, "int16");
        ok("int32_t", Pos::Param, "int32");
        ok("int64_t", Pos::Param, "int64");
        ok("uint8_t", Pos::Param, "uint8");
        ok("uint16_t", Pos::Param, "uint16");
        ok("uint32_t", Pos::Param, "uint32");
        ok("uint64_t", Pos::Param, "uint64");
    }

    #[test]
    fn unsigned_and_short_under_lp64() {
        ok("unsigned int", Pos::Param, "uint32");
        ok("unsigned", Pos::Param, "uint32");
        ok("unsigned long", Pos::Param, "uint64");
        ok("long unsigned int", Pos::Param, "uint64");
        ok("long long", Pos::Param, "int64");
        ok("unsigned long long", Pos::Param, "uint64");
        ok("short", Pos::Param, "int16");
        ok("unsigned short", Pos::Param, "uint16");
        ok("signed char", Pos::Param, "int8");
        ok("unsigned char", Pos::Param, "uint8");
    }

    #[test]
    fn floats_and_bool() {
        ok("float", Pos::Param, "float32");
        ok("double", Pos::Param, "float64");
        ok("_Bool", Pos::Param, "bool");
        ok("bool", Pos::Param, "bool");
    }

    #[test]
    fn void_only_as_return() {
        ok("void", Pos::Return, "void");
        bad("void", Pos::Param);
        bad("void", Pos::Field);
    }

    #[test]
    fn pointers() {
        ok("const char *", Pos::Param, "cstr");
        ok("char *", Pos::Param, "cptr[c_char]");
        ok("void *", Pos::Param, "cptr[cvoid]");
        ok("int *", Pos::Param, "cptr[c_int]");
        ok("int32_t *", Pos::Param, "cptr[int32]");
        // `T**` nests.
        ok("int **", Pos::Param, "cptr[cptr[c_int]]");
        // const pointee that is not char maps the pointee plainly.
        ok("const int *", Pos::Param, "cptr[c_int]");
    }

    #[test]
    fn named_record_and_enum_pointers() {
        ok("struct P *", Pos::Param, "cptr[P]");
        ok("P *", Pos::Param, "cptr[P]");
        ok("z_stream *", Pos::Param, "cptr[z_stream]");
        // A pointer to an *undeclared* opaque type stays a named handle
        // (permissive `cptr[Unknown]` in sema).
        ok("struct PGconn *", Pos::Param, "cptr[PGconn]");
        ok("enum Color *", Pos::Param, "cptr[Color]");
    }

    #[test]
    fn by_value_record_and_enum() {
        ok("struct P", Pos::Param, "P");
        ok("P", Pos::Param, "P");
        ok("enum Color", Pos::Param, "c_int");
        ok("Color", Pos::Param, "c_int");
        // A by-value aggregate we never emitted cannot be passed by value.
        bad("struct Unknown", Pos::Param);
    }

    #[test]
    fn function_pointer_field_is_opaque() {
        // A function-pointer parameter/field stays pointer-width opaque in v1.
        ok("void (*)(void *)", Pos::Field, "cptr[cvoid]");
        ok("int (*)(int, int)", Pos::Param, "cptr[cvoid]");
    }

    #[test]
    fn genuinely_unmappable() {
        bad("long double", Pos::Param);
        bad("int [4]", Pos::Field);
        bad("__int128", Pos::Param);
    }
}
