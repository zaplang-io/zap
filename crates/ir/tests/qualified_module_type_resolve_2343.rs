//! Qualified module type in a written annotation — IR lowering `resolve_ty`
//! checks for zaplang-io/zap#2343.
//!
//! A **qualified module type** (`uuid.Uuid`, `datetime.Date`) used in a type
//! annotation was accepted by sema (it resolved loosely to `Unknown`) but
//! rejected by IR lowering with `type 'uuid.Uuid' is not supported by codegen
//! yet`: lowering's `resolve_ty` looked the whole dotted name up in
//! `env.enums`/`env.ifaces`/`env.ids` and missed, because the struct is
//! registered under its bare prelude name (`Uuid` / `Date`), not the
//! `module.Type` surface spelling. The same type reached by `auto` inference —
//! or written bare where it is in scope — compiled fine, so the annotated and
//! inferred forms were not interchangeable (it bit the #2329 `list_sort_ord`
//! golden, which had to drop `list[uuid.Uuid]` for `auto`).
//!
//! The fix makes `resolve_ty` resolve a `module.Type` qualified annotation to
//! the same struct id `auto`/sema produce: on a whole-name miss, a dotted name
//! retries its last segment (the real, registered type name), since the only
//! dotted type annotations that reach lowering are builtin-module-qualified
//! prelude types (a linkable module's `alias.Type` is rewritten to its mangled
//! bare name by modlink before lowering).
//!
//! Host-only (no LLVM): `lower_module` runs mono + lowering, so these assert the
//! annotation lowers WITHOUT the "not supported by codegen yet" error — no
//! runtime needed. The needle-gated prelude injects the `Uuid`/`Date` structs
//! for a program that names the module.

use zapc_ir::lower_module;
use zapc_syntax::parser::parse_str;

/// Lower `src`, asserting there are no lowering errors.
fn lower_ok(src: &str) {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
    let (_module, errs) = lower_module(&ast);
    assert!(
        errs.is_empty(),
        "expected the qualified module type annotation to lower cleanly, got:\n{errs:?}"
    );
}

#[test]
fn qualified_uuid_type_in_a_local_annotation_resolves() {
    // The #2343 repro: `list[uuid.Uuid]` as a LOCAL annotation. Before the fix
    // this raised "type 'uuid.Uuid' is not supported by codegen yet".
    lower_ok(
        "import uuid\n\n\
         def main():\n    \
         list[uuid.Uuid] xs = [uuid.NIL, uuid.MAX]\n    \
         print(len(xs))\n",
    );
}

#[test]
fn qualified_uuid_type_in_a_param_annotation_resolves() {
    // The #2343 repro: `list[uuid.Uuid]` as a PARAMETER annotation.
    lower_ok(
        "import uuid\n\n\
         def count(list[uuid.Uuid] xs) -> int64:\n    \
         return len(xs)\n\n\
         def main():\n    \
         auto xs = [uuid.NIL, uuid.MAX]\n    \
         print(count(xs))\n",
    );
}

#[test]
fn bare_qualified_uuid_type_in_a_local_annotation_resolves() {
    // The unwrapped qualified type `uuid.Uuid` (not inside `list[...]`), as a
    // local annotation, resolves to the same struct.
    lower_ok(
        "import uuid\n\n\
         def main():\n    \
         uuid.Uuid u = uuid.NIL\n    \
         print(str(u))\n",
    );
}

#[test]
fn qualified_datetime_date_type_resolves() {
    // The other #2343 case: `list[datetime.Date]` — a different builtin module /
    // prelude struct, proving the fix is not uuid-specific.
    lower_ok(
        "import datetime\n\n\
         def first(list[datetime.Date] ds) -> datetime.Date:\n    \
         return ds[0]\n\n\
         def main():\n    \
         list[datetime.Date] ds = [datetime.date(2024, 1, 1), datetime.date(2024, 1, 2)]\n    \
         auto d = first(ds)\n    \
         print(str(d))\n",
    );
}

#[test]
fn bare_type_annotation_still_resolves_and_unknown_still_errors() {
    // A plain (non-dotted) user struct annotation is unaffected by the dotted
    // fallback — it resolves as before.
    lower_ok(
        "value struct Pt:\n    int64 x\n    int64 y\n\n\
         def main():\n    \
         list[Pt] xs = [Pt(x=1, y=2)]\n    \
         print(len(xs))\n",
    );
    // A genuinely unknown dotted type whose last segment is also unknown still
    // raises the original "not supported by codegen yet" error (the fallback
    // only rescues a real registered tail type).
    let (ast, perrs, lerrs) = parse_str(
        "def main():\n    \
         list[nope.Missing] xs = []\n    \
         print(len(xs))\n",
    );
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
    let (_m, errs) = lower_module(&ast);
    assert!(
        errs.iter()
            .any(|e| format!("{e:?}").contains("is not supported by codegen yet")),
        "an unknown dotted type should still error, got:\n{errs:?}"
    );
}
