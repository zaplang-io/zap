//! C FFI numeric-`array` pin — front-end (sema) checks (#2237, epic #539,
//! `docs/design/c-ffi.md` §4/§5).
//!
//! A numeric `array[T]` is pinnable: `with pin(xs) as p:` type-checks and binds
//! `p : Pin`, whose `p.ptr` and `p.len` (`int64`) flow into an `extern "c"` call.
//! Since #2291 a numeric array reaches sema as `Ty::Array(_)` (a known-dtype leaf
//! or a decayed `Array(None)`, replacing the old loose `Ty::Unknown`), so
//! acceptance is through the `Array(_)` arm of the ZAP5146 pinnable set; the
//! precise rank dispatch and the runtime contiguity check live in lowering +
//! runtime (pinned by the `ffi_array` golden). Genuinely non-pinnable operands (a
//! scalar, a `list`) still raise ZAP5146. These tests pin only the ACCEPTANCE
//! surface; element typing of `p.ptr` as a per-dtype `cptr[T]` shipped in #2246
//! (`crates/sema/tests/typed_pin_ptr_2246.rs`), so these fixtures keep the opaque
//! `cptr[cvoid]` externs that cvoid-sink any typed `p.ptr`.

use zapc_sema::check_str;

#[track_caller]
fn sema_errors(src: &str) -> Vec<(String, String)> {
    let (terrs, perrs, lerrs) = check_str(src);
    assert!(lerrs.is_empty(), "unexpected lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "unexpected parse errors: {perrs:?}");
    terrs
        .into_iter()
        .map(|e| (e.code.to_string(), e.message))
        .collect()
}

#[track_caller]
fn assert_ok(src: &str) {
    let errs = sema_errors(src);
    assert!(errs.is_empty(), "expected no sema errors, got: {errs:?}");
}

#[track_caller]
fn assert_code(src: &str, code: &str) {
    let errs = sema_errors(src);
    assert!(
        errs.iter().any(|(c, _)| c == code),
        "expected a {code} error, got: {errs:?}"
    );
}

#[test]
fn pin_accepts_numeric_array_f64() {
    // A numeric `array[f64]` is pinnable; `p.ptr`/`p.len` flow into an extern call.
    assert_ok(
        "extern \"c\":\n    def c_sum(cptr[cvoid] p, int64 n) -> float64\n\
         def main():\n    auto xs = array[f64]([1.0, 2.0, 3.0])\n    with pin(xs) as p:\n        \
         auto s = c_sum(p.ptr, p.len)\n        print(s)\n",
    );
}

#[test]
fn pin_accepts_numeric_array_declared_type() {
    // Also via an explicit `array[i64]` annotation (not just `auto`).
    assert_ok(
        "extern \"c\":\n    def c_sum(cptr[cvoid] p, int64 n) -> int64\n\
         def main():\n    array[i64] xs = array[i64]([1, 2, 3])\n    with pin(xs) as p:\n        \
         print(c_sum(p.ptr, p.len))\n",
    );
}

#[test]
fn pin_accepts_multidim_array() {
    // A contiguous N-D array is pinnable (borrowed flattened at runtime).
    assert_ok(
        "extern \"c\":\n    def c_sum(cptr[cvoid] p, int64 n) -> int64\n\
         def main():\n    auto m = array[i32]([[1, 2], [3, 4]])\n    with pin(m) as p:\n        \
         print(c_sum(p.ptr, p.len))\n",
    );
}

#[test]
fn pin_still_rejects_scalar() {
    // A scalar is not a pinnable buffer (unchanged).
    assert_code(
        "def main():\n    int64 n = 5\n    with pin(n) as p:\n        print(p.len)\n",
        "ZAP5146",
    );
}

#[test]
fn pin_still_rejects_list() {
    // A `list` is never a flat buffer — still rejected (a numeric `array` is the
    // pinnable one, not a `list`).
    assert_code(
        "def main():\n    list[int64] xs = [1, 2]\n    with pin(xs) as p:\n        print(p.len)\n",
        "ZAP5146",
    );
}
