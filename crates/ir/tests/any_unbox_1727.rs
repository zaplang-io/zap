//! `Any` unbox surface — lowering (ZIR) shape for #1727
//! (ADR `decisions/lang/1724-any-type.md`).
//!
//! Host-only (parse + lower, no LLVM): pins the lowered IR of `isinstance` and
//! the `x as T` checked downcast. `isinstance(anyval, T)` lowers to a runtime
//! descriptor compare (`AnyGetDesc` == `AnyDescOf`); `anyval as T` compares and
//! branches, unboxing with `AnyGetData` on a match and raising `TypeError` via a
//! throwing call to `zap_any_cast_fail` on a mismatch. Inside a `try` the raise
//! is an `Invoke` (an unwind edge), so `except` can catch it — the central
//! correctness point. The unboxed VALUES, the descriptor identity, and the
//! caught/uncaught `TypeError` behaviour are pinned by the `any_unbox_*` goldens
//! (both GC builds) on CI, since they only run under native codegen.

use zapc_ir::{lower_module, AnyDesc, Inst};
use zapc_syntax::parser::parse_str;

/// Parse + lower `src`, asserting it is clean, and return `main`'s flattened IR.
#[track_caller]
fn lower_main_insts(src: &str) -> Vec<Inst> {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
    let (module, errs) = lower_module(&ast);
    assert!(errs.is_empty(), "lower errors: {errs:?}");
    let main = module
        .funcs
        .iter()
        .find(|f| f.is_main)
        .expect("a lowered program has a `main`");
    main.blocks.iter().flat_map(|b| b.insts.clone()).collect()
}

fn count<F: Fn(&Inst) -> bool>(insts: &[Inst], pred: F) -> usize {
    insts.iter().filter(|i| pred(i)).count()
}

fn calls_to(insts: &[Inst], func: &str) -> usize {
    count(
        insts,
        |i| matches!(i, Inst::Call { func: f, .. } if f == func),
    )
}

fn invokes_to(insts: &[Inst], func: &str) -> usize {
    count(
        insts,
        |i| matches!(i, Inst::Invoke { func: f, .. } if f == func),
    )
}

// ---- `isinstance(x, T)` — a runtime descriptor compare, no raise ----------

#[test]
fn isinstance_lowers_to_a_descriptor_compare() {
    let insts =
        lower_main_insts("def main():\n    Any a = Any(42)\n    bool b = isinstance(a, int64)\n");
    assert_eq!(
        count(&insts, |i| matches!(i, Inst::AnyGetDesc { .. })),
        1,
        "isinstance loads the boxed value's descriptor word",
    );
    assert!(
        matches!(
            insts.iter().find(|i| matches!(i, Inst::AnyDescOf { .. })),
            Some(Inst::AnyDescOf {
                desc: AnyDesc::I64,
                ..
            }),
        ),
        "isinstance materializes the int64 descriptor",
    );
    assert_eq!(
        count(&insts, |i| matches!(i, Inst::ICmp { .. })),
        1,
        "isinstance is a single equality compare",
    );
    // A test never raises and never unboxes.
    assert_eq!(calls_to(&insts, "zap_any_cast_fail"), 0);
    assert_eq!(count(&insts, |i| matches!(i, Inst::AnyGetData { .. })), 0);
}

// ---- `x as T` — checked downcast: compare, unbox, or raise ---------------

#[test]
fn downcast_lowers_to_compare_unbox_and_raise() {
    let insts = lower_main_insts("def main():\n    Any a = Any(42)\n    int64 n = a as int64\n");
    assert_eq!(
        count(&insts, |i| matches!(i, Inst::AnyMake { .. })),
        1,
        "the `Any(42)` box is still emitted",
    );
    assert_eq!(count(&insts, |i| matches!(i, Inst::AnyGetDesc { .. })), 1);
    assert_eq!(count(&insts, |i| matches!(i, Inst::AnyDescOf { .. })), 1);
    assert_eq!(
        count(&insts, |i| matches!(
            i,
            Inst::AnyGetData {
                desc: AnyDesc::I64,
                ..
            }
        )),
        1,
        "the match arm unboxes the int64 payload",
    );
    // The raise always goes through an unwind edge (an `Invoke`): outside a
    // `try` it targets the top-level uncaught-exception handler, so a bad
    // downcast reports a `TypeError` rather than being a plain call.
    assert_eq!(invokes_to(&insts, "zap_any_cast_fail"), 1);
    assert_eq!(calls_to(&insts, "zap_any_cast_fail"), 0);
}

#[test]
fn downcast_of_a_heap_payload_reads_the_pointer_word() {
    let insts = lower_main_insts("def main():\n    Any a = Any(\"hi\")\n    str s = a as str\n");
    assert_eq!(
        count(&insts, |i| matches!(
            i,
            Inst::AnyGetData {
                desc: AnyDesc::Str,
                ..
            }
        )),
        1,
    );
    assert_eq!(invokes_to(&insts, "zap_any_cast_fail"), 1);
}

#[test]
fn downcast_inside_a_try_raises_through_an_invoke() {
    // The central correctness point (#1566 family): the raise MUST be an
    // `Invoke` with an unwind edge so `except` can catch it, not a plain call
    // that terminates the process.
    let insts = lower_main_insts(concat!(
        "def main():\n    Any a = Any(42)\n",
        "    try:\n        str s = a as str\n",
        "    except TypeError:\n        print(\"caught\")\n",
    ));
    assert_eq!(
        invokes_to(&insts, "zap_any_cast_fail"),
        1,
        "the downcast raise is an unwind-edged invoke inside a try",
    );
    assert_eq!(calls_to(&insts, "zap_any_cast_fail"), 0);
}

// ---- `x as Any` — the widening box, no compare / unbox / raise -----------

#[test]
fn widen_to_any_lowers_to_a_box_only() {
    let insts = lower_main_insts("def main():\n    int64 n = 7\n    Any a = n as Any\n");
    assert_eq!(
        count(&insts, |i| matches!(
            i,
            Inst::AnyMake {
                desc: AnyDesc::I64,
                ..
            }
        )),
        1,
    );
    assert_eq!(count(&insts, |i| matches!(i, Inst::AnyGetData { .. })), 0);
    assert_eq!(calls_to(&insts, "zap_any_cast_fail"), 0);
}
