//! `Any` as a container element/value — lowering (ZIR) shape for #1728
//! (ADR `decisions/lang/1724-any-type.md`).
//!
//! Host-only (parse + lower, no LLVM). Pins the lowered IR of `Any` flowing
//! through a container element / value slot and a tuple field:
//!
//! * An `Any` stored into a collection element (`list[Any]`, a `dict`/`channel`
//!   value) or a tuple field is **heap-boxed** — the two-word `{desc, data}`
//!   pair (built by `AnyMake` on a stack alloca) is copied into a heap cell via
//!   `StructNew` of the synthetic `$any` layout, so the stored word is a stable,
//!   GC-traced pointer. Codegen stamps that layout's descriptor as the runtime
//!   `zap_desc_any` (kind `ZAP_TD_ANY`, #1726), whose conditional tracer walks
//!   the cell; the end-to-end moving-GC survival is the `any_container_gc_survive`
//!   golden on CI.
//! * Reading an `Any` element back (index / iteration) reconstitutes an `Any`
//!   value the #1727 unbox surface consumes, so build-then-unbox lowers clean.
//! * `Any` as a hashed/ordered **key** (`set[Any]`, `dict[Any, _]`, `oset[Any]`)
//!   is rejected in lowering as a backstop to sema's `ZAP4094`.

use zapc_ir::{lower_module, Inst};
use zapc_syntax::parser::parse_str;

/// Parse + lower `src`; return the lowered module's `main` instruction stream
/// and the struct id of the synthetic `$any` layout.
#[track_caller]
fn lower_main(src: &str) -> (Vec<Inst>, u32) {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
    let (module, errs) = lower_module(&ast);
    assert!(errs.is_empty(), "unexpected lower errors: {errs:?}");
    let any_sid = module
        .structs
        .iter()
        .position(|s| s.name == "$any")
        .expect("a module with `Any` has the synthetic `$any` layout") as u32;
    let main = module
        .funcs
        .iter()
        .find(|f| f.is_main)
        .expect("a lowered program has a `main`");
    (
        main.blocks.iter().flat_map(|b| b.insts.clone()).collect(),
        any_sid,
    )
}

/// Parse + lower `src`, expecting at least one lowering error; return the joined
/// error messages.
#[track_caller]
fn lower_err(src: &str) -> String {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
    let (_module, errs) = lower_module(&ast);
    assert!(!errs.is_empty(), "expected a lowering error for {src:?}");
    errs.iter()
        .map(|e| e.message.clone())
        .collect::<Vec<_>>()
        .join("\n")
}

fn count_anymake(insts: &[Inst]) -> usize {
    insts
        .iter()
        .filter(|i| matches!(i, Inst::AnyMake { .. }))
        .count()
}

fn count_structnew(insts: &[Inst], sid: u32) -> usize {
    insts
        .iter()
        .filter(|i| matches!(i, Inst::StructNew { sid: s, .. } if *s == sid))
        .count()
}

// ---- heap-boxing of an `Any` element / value / field --------------------

#[test]
fn list_of_any_boxes_each_element_into_a_heap_any_cell() {
    // Three elements → three `AnyMake` boxes AND three `StructNew($any)` heap
    // cells (one per stored element), so no element word is a dangling stack
    // pointer to the building frame's `Any` alloca.
    let (insts, any) =
        lower_main("def main():\n    list[Any] xs = [Any(1), Any(\"two\"), Any(3.5)]\n");
    assert_eq!(count_anymake(&insts), 3, "one AnyMake per element");
    assert_eq!(
        count_structnew(&insts, any),
        3,
        "one heap `$any` cell per stored element"
    );
}

#[test]
fn dict_with_any_values_boxes_each_value() {
    let (insts, any) =
        lower_main("def main():\n    dict[str, Any] d = {\"a\": Any(1), \"b\": Any(\"x\")}\n");
    assert_eq!(count_anymake(&insts), 2);
    assert_eq!(
        count_structnew(&insts, any),
        2,
        "one heap `$any` cell per stored dict value"
    );
}

#[test]
fn tuple_any_fields_are_boxed_into_heap_cells() {
    // Both `Any` fields are heap-boxed; a mixed tuple boxes only its `Any` field.
    let (insts, any) = lower_main("def main():\n    auto t = (Any(1), Any(2))\n");
    assert_eq!(count_anymake(&insts), 2);
    assert_eq!(
        count_structnew(&insts, any),
        2,
        "one heap `$any` cell per `Any` tuple field"
    );

    let (insts, any) = lower_main("def main():\n    auto u = (Any(3.5), 99)\n");
    assert_eq!(count_anymake(&insts), 1);
    assert_eq!(
        count_structnew(&insts, any),
        1,
        "only the single `Any` field is boxed in a mixed tuple"
    );
}

// ---- build-then-read-back / iterate lowers cleanly -----------------------

#[test]
fn list_of_any_index_and_unbox_lowers() {
    // Build, index, and unbox at the use site — the read-back reconstitutes an
    // `Any` the `isinstance` / `x as T` surface consumes.
    lower_main(
        "def main():\n    list[Any] xs = [Any(1), Any(\"two\")]\n    \
         auto k = isinstance(xs[0], int64)\n    auto n = xs[0] as int64\n",
    );
}

#[test]
fn iterating_a_list_of_any_lowers() {
    lower_main(
        "def main():\n    list[Any] xs = [Any(1), Any(2)]\n    \
         for x in xs:\n        auto k = isinstance(x, int64)\n",
    );
}

#[test]
fn dict_any_value_read_back_lowers() {
    lower_main(
        "def main():\n    dict[str, Any] d = {\"n\": Any(1)}\n    auto v = d[\"n\"] as int64\n",
    );
}

#[test]
fn nested_container_under_any_lowers() {
    lower_main(
        "struct Point:\n    int64 x\n    int64 y\n\ndef main():\n    \
         list[Any] xs = [Any([1, 2, 3]), Any({\"k\": 10}), Any(Point(1, 2))]\n    \
         auto inner = xs[0] as list[int64]\n",
    );
}

// ---- `Any` as a KEY is rejected in lowering (backstop) -------------------
//
// Sema (`ZAP4094`) is the primary, user-facing gate (it fires on any key
// annotation, parameters included); this lowering rejection is a backstop so a
// key `Any` reaching element-kind resolution never falls through to the
// struct-key `__hash__` path. It is exercised at the construction site that
// actually resolves the key element kind.

#[test]
fn set_of_any_is_rejected_in_lowering() {
    let msg = lower_err("def main():\n    set[Any] s = set[Any]()\n");
    assert!(
        msg.contains("collection key"),
        "expected an Any-as-key rejection, got: {msg}"
    );
}

#[test]
fn dict_any_key_is_rejected_in_lowering() {
    let msg = lower_err("def main():\n    dict[Any, int64] m = dict[Any, int64]()\n");
    assert!(msg.contains("collection key"), "got: {msg}");
}

#[test]
fn oset_of_any_is_rejected_in_lowering() {
    let msg = lower_err("def main():\n    oset[Any] s = oset[Any]()\n");
    assert!(msg.contains("collection key"), "got: {msg}");
}
