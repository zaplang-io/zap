//! C FFI numeric-`array` (ptr, len) marshalling — lowering (ZIR) shape (#2237,
//! epic #539, `docs/design/c-ffi.md` §4/§5).
//!
//! Host-only (parse + lower, no LLVM): pins the lowered IR of `with pin(array)`.
//! A numeric `array[T]` reaches sema as `Ty::Unknown` (#24) but carries its dtype
//! and rank in the lowered `Ty::Array`, so `lower_pin_with` dispatches on it and
//! emits the array-specific runtime path: the buffer is pinned via
//! `zap_ffi_pin_array` (a THROWING call — it raises a catchable `ValueError` on a
//! non-contiguous/strided array, so it must `Invoke` under an enclosing `try`),
//! and `p.ptr`/`p.len` come from `zap_ffi_array_ptr` / `zap_ffi_array_count` (the
//! first element's base and the total element count), NOT the `bytes`/`str`
//! `zap_ffi_buf_ptr`/`_len` path nor the `bytearray` accessors. The end-to-end
//! borrow, write-back, contiguity rejection and evac-stability are pinned by the
//! `ffi_array` golden and the immix-only `gc.rs` self-test on CI.

use zapc_ir::{lower_module, Inst};
use zapc_syntax::parser::parse_str;

#[track_caller]
fn lower_main_insts(src: &str) -> Vec<Inst> {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
    let (module, errs) = lower_module(&ast);
    assert!(errs.is_empty(), "lower errors: {errs:?}");
    module
        .funcs
        .iter()
        .flat_map(|f| f.blocks.iter().flat_map(|b| b.insts.clone()))
        .collect()
}

/// The diagnostic codes a lowering produces (used to assert a complex-array pin
/// now lowers with NO diagnostic — #2247 lifted the former ZAP5156 guard).
#[track_caller]
fn lower_codes(src: &str) -> Vec<String> {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
    let (_module, errs) = lower_module(&ast);
    errs.iter().map(|e| e.code.to_string()).collect()
}

fn calls_to(insts: &[Inst], func: &str) -> usize {
    insts
        .iter()
        .filter(
            |i| matches!(i, Inst::Call { func: f, .. } | Inst::Invoke { func: f, .. } if f == func),
        )
        .count()
}

#[test]
fn pin_array_uses_the_array_accessors() {
    // `with pin(array[f64])` pins the element buffer and reads `p.ptr`/`p.len` via
    // the array-specific accessors — not the inline `{len;data}` buf path, and not
    // the bytearray path.
    let insts = lower_main_insts(
        "extern \"c\":\n    def c_sum(cptr[cvoid] p, int64 n) -> float64\n\
         def main():\n    auto xs = array[f64]([1.0, 2.0, 3.0])\n    with pin(xs) as p:\n        \
         c_sum(p.ptr, p.len)\n",
    );
    assert_eq!(
        calls_to(&insts, "zap_ffi_pin_array"),
        1,
        "pins the array element buffer"
    );
    assert_eq!(
        calls_to(&insts, "zap_ffi_array_ptr"),
        1,
        "p.ptr is the first element's base"
    );
    assert_eq!(
        calls_to(&insts, "zap_ffi_array_count"),
        1,
        "p.len is the total element count"
    );
    assert!(
        calls_to(&insts, "zap_ffi_unpin") >= 1,
        "unpins the element buffer at block exit"
    );
    // The bytes/str and bytearray paths are NOT used for a numeric array.
    assert_eq!(calls_to(&insts, "zap_ffi_buf_ptr"), 0);
    assert_eq!(calls_to(&insts, "zap_ffi_buf_len"), 0);
    assert_eq!(calls_to(&insts, "zap_ffi_pin_bytearray"), 0);
    assert_eq!(calls_to(&insts, "zap_ffi_bytearray_len"), 0);
}

#[test]
fn pin_array_pin_is_a_throwing_call_under_try() {
    // The pin can raise `ValueError` (a strided/non-contiguous array), so under a
    // `try` it must lower to an `Invoke` (catchable), never a plain `Call` — the
    // same discipline as `ffi.to_cstr`. Without this, `except ValueError` could not
    // catch the contiguity rejection (a known footgun).
    let insts = lower_main_insts(
        "extern \"c\":\n    def c_sum(cptr[cvoid] p, int64 n) -> int64\n\
         def main():\n    auto xs = array[i64]([1, 2, 3, 4])\n    try:\n        \
         with pin(xs[::2]) as p:\n            c_sum(p.ptr, p.len)\n    except ValueError:\n        \
         print(\"caught\")\n",
    );
    assert!(
        insts
            .iter()
            .any(|i| matches!(i, Inst::Invoke { func, .. } if func == "zap_ffi_pin_array")),
        "pin of a numeric array under a try lowers to a throwing call (Invoke)"
    );
    assert_eq!(
        calls_to(&insts, "zap_ffi_pin_array"),
        1,
        "exactly one array pin is emitted"
    );
}

#[test]
fn pin_complex_array_borrows_like_the_real_dtypes() {
    // #2247 lifts the former #2237/ZAP5156 deferral: a `complex128` element is two
    // contiguous f64 lanes `(re, im)` — 16 bytes, byte-identical to C99 `double
    // _Complex` (verified by the `borrow_complex` golden) — so `with pin` on an
    // `array[complex]` now lowers through the SAME dtype-agnostic array path as any
    // real dtype, with no diagnostic. (`lower_codes` asserts no lowering error via
    // `lower_main_insts`, which already requires `errs.is_empty()`.)
    let insts = lower_main_insts(
        "extern \"c\":\n    def c_sum(cptr[cvoid] p, int64 n) -> float64\n\
         def main():\n    auto z = array[complex]([complex(1.0, 2.0)])\n    with pin(z) as p:\n        \
         c_sum(p.ptr, p.len)\n",
    );
    // Same accessors as every other numeric array — no complex special-casing.
    assert_eq!(
        calls_to(&insts, "zap_ffi_pin_array"),
        1,
        "a complex array pins its element buffer like any dtype"
    );
    assert_eq!(calls_to(&insts, "zap_ffi_array_ptr"), 1);
    assert_eq!(calls_to(&insts, "zap_ffi_array_count"), 1);
    // And no ZAP5156 (or any other) lowering diagnostic is produced.
    let codes = lower_codes(
        "extern \"c\":\n    def c_sum(cptr[cvoid] p, int64 n) -> float64\n\
         def main():\n    auto z = array[complex]([complex(1.0, 2.0)])\n    with pin(z) as p:\n        \
         c_sum(p.ptr, p.len)\n",
    );
    assert!(
        codes.is_empty(),
        "pinning a complex array now lowers with no diagnostic, got: {codes:?}"
    );
}

#[test]
fn pin_array_multidim_uses_the_same_path() {
    // A contiguous N-D array borrows through the identical accessors (p.len is the
    // flattened element count, computed at runtime from the live header).
    let insts = lower_main_insts(
        "extern \"c\":\n    def c_sum(cptr[cvoid] p, int64 n) -> int64\n\
         def main():\n    auto m = array[i32]([[1, 2], [3, 4]])\n    with pin(m) as p:\n        \
         c_sum(p.ptr, p.len)\n",
    );
    assert_eq!(calls_to(&insts, "zap_ffi_pin_array"), 1);
    assert_eq!(calls_to(&insts, "zap_ffi_array_ptr"), 1);
    assert_eq!(calls_to(&insts, "zap_ffi_array_count"), 1);
}
