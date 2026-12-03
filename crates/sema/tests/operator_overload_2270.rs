//! Operator-dunder overloading by operand type + `abs`/`divmod`/`sum` struct
//! dispatch — sema slice (#2270, the CORE capability that unblocks the
//! `Duration`/`timedelta` operator parity #1750).
//!
//! Host-only (parse + sema), no LLVM. These pin the *type-level* surface:
//!
//!  1. A struct may declare **several** same-named forward operator dunders,
//!     each with a different right-operand type and its own return type; `a OP b`
//!     selects the overload whose parameter accepts `b` and the expression takes
//!     that overload's return type. The motivating `timedelta` shapes:
//!       * `d * k`   — `k: int64`  → Duration, `k: float64` → Duration
//!       * `d / x`   — `x: int64`  → Duration, `x: Duration` → float64 (ratio)
//!       * `d // x`  — `x: int64`  → Duration, `x: Duration` → int64
//!  2. `abs(x)` / `divmod(a, b)` / `sum(xs[, start])` dispatch to the struct
//!     operator dunders `__abs__` / `__divmod__` (or `__floordiv__`+`__mod__`)
//!     / `__add__`.
//!
//! The result *type* of each overloaded expression is pinned indirectly: the
//! value is bound to an explicitly typed slot, so a wrong result type is an
//! assignability error (and the matching negative — binding to the *other*
//! overload's type — must error, proving the two overloads are distinct).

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
        "expected a {code} error, got: {errs:?}",
    );
}

/// A `Q` carrying the full timedelta-shaped overload set: `*` by int/float,
/// `/` and `//` with a per-operand return type, `__abs__`, `__divmod__`,
/// `__add__`, and the reflected `__rmul__`.
const Q: &str = "\
struct Q:\n\
\x20   int64 n\n\
\x20   def __mul__(self, int64 k) -> Q:\n        return Q(n=self.n * k)\n\
\x20   def __mul__(self, float64 k) -> Q:\n        return Q(n=self.n)\n\
\x20   def __rmul__(self, int64 k) -> Q:\n        return Q(n=self.n * k)\n\
\x20   def __truediv__(self, int64 k) -> Q:\n        return Q(n=self.n // k)\n\
\x20   def __truediv__(self, Q other) -> float64:\n        return 1.0\n\
\x20   def __floordiv__(self, int64 k) -> Q:\n        return Q(n=self.n // k)\n\
\x20   def __floordiv__(self, Q other) -> int64:\n        return 0\n\
\x20   def __mod__(self, Q other) -> Q:\n        return Q(n=0)\n\
\x20   def __abs__(self) -> Q:\n        return Q(n=self.n)\n\
\x20   def __divmod__(self, Q other) -> (int64, int64):\n        return (0, 0)\n\
\x20   def __add__(self, Q other) -> Q:\n        return Q(n=self.n + other.n)\n";

fn prog(body: &str) -> String {
    format!("{Q}\ndef main():\n{body}\n")
}

// ---------------------------------------------------------------------------
// 1. Overloading by operand type with a per-operand return type.
// ---------------------------------------------------------------------------

#[test]
fn mul_by_int_and_float_both_select_their_overload() {
    // `q * 2` picks `__mul__(int64)` -> Q; `q * 2.0` picks `__mul__(float64)`
    // -> Q. Both return Q, so both bind into a Q slot.
    assert_ok(&prog(
        "    auto q = Q(n=10)\n    Q a = q * 2\n    Q b = q * 2.0\n    print(a.n + b.n)\n",
    ));
}

#[test]
fn truediv_return_type_differs_by_operand() {
    // `q / 2` (int operand) -> Q; `q / q` (Q operand) -> float64. The two
    // overloads have *different* return types, the shape no single dunder can
    // express (the heart of #2270).
    assert_ok(&prog(
        "    auto q = Q(n=10)\n    Q c = q / 2\n    float64 r = q / q\n    print(c.n)\n    print(r)\n",
    ));
}

#[test]
fn floordiv_return_type_differs_by_operand() {
    // `q // 2` -> Q; `q // q` -> int64.
    assert_ok(&prog(
        "    auto q = Q(n=10)\n    Q g = q // 2\n    int64 h = q // q\n    print(g.n)\n    print(h)\n",
    ));
}

#[test]
fn truediv_by_int_is_not_the_ratio_float() {
    // The int overload returns Q, NOT the float64 the Q-operand overload
    // returns: binding `q / 2` to a float64 slot must fail. This proves the
    // two `__truediv__` overloads are genuinely distinct (on `origin/main`
    // one silently overwrites the other, so exactly one of these two
    // directions is wrong).
    assert_code(
        &prog("    auto q = Q(n=10)\n    float64 bad = q / 2\n    print(bad)\n"),
        "ZAP4001",
    );
}

#[test]
fn truediv_ratio_is_not_a_struct() {
    // Symmetrically, `q / q` is a float64 ratio, NOT a Q: binding it to a Q
    // slot must fail.
    assert_code(
        &prog("    auto q = Q(n=10)\n    Q bad = q / q\n    print(bad.n)\n"),
        "ZAP4001",
    );
}

#[test]
fn reflected_rmul_still_resolves() {
    // `2 * q` has an int left and a struct right: the right's `__rmul__`
    // handles it (unchanged by the forward-overload work). Result is Q.
    assert_ok(&prog(
        "    auto q = Q(n=10)\n    Q a = 2 * q\n    print(a.n)\n",
    ));
}

#[test]
fn no_overload_accepts_the_operand_is_a_clean_error() {
    // `q * q` — neither `__mul__(int64)` nor `__mul__(float64)` accepts a Q,
    // and Q defines no `__rmul__(Q)`: a clean ZAP4071, never a silent commit.
    assert_code(
        &prog("    auto q = Q(n=10)\n    auto bad = q * q\n    print(bad.n)\n"),
        "ZAP4071",
    );
}

// ---------------------------------------------------------------------------
// 2. abs / divmod / sum dispatch to struct dunders.
// ---------------------------------------------------------------------------

#[test]
fn abs_dispatches_to_struct_dunder() {
    // `abs(q)` calls `q.__abs__()` -> Q (previously ZAP4024 "numeric scalar").
    assert_ok(&prog(
        "    auto q = Q(n=-5)\n    Q a = abs(q)\n    print(a.n)\n",
    ));
}

#[test]
fn divmod_dispatches_to_struct_dunder() {
    // `divmod(q, q)` calls `q.__divmod__(q)` -> (int64, int64).
    assert_ok(&prog(
        "    auto q = Q(n=10)\n    (int64, int64) dm = divmod(q, q)\n    print(dm[0] + dm[1])\n",
    ));
}

#[test]
fn sum_with_struct_start_accumulates_via_add() {
    // `sum(xs, Q(n=0))` seeds a Q accumulator and folds with `__add__` -> Q.
    assert_ok(&prog(
        "    list[Q] xs = [Q(n=1), Q(n=2), Q(n=3)]\n    Q s = sum(xs, Q(n=0))\n    print(s.n)\n",
    ));
}

#[test]
fn sum_of_struct_list_without_start_folds_via_add() {
    // `sum(list_of_durations)` with no start folds the elements with
    // `__add__` -> Q (the exact #2270 ask).
    assert_ok(&prog(
        "    list[Q] xs = [Q(n=1), Q(n=2), Q(n=3)]\n    Q s = sum(xs)\n    print(s.n)\n",
    ));
}

#[test]
fn sum_of_empty_list_with_struct_start_is_the_start() {
    // An empty iterable with a struct start reduces to the start value (Q).
    assert_ok(&prog(
        "    list[Q] xs = []\n    Q s = sum(xs, Q(n=7))\n    print(s.n)\n",
    ));
}

#[test]
fn abs_of_a_struct_without_dunder_still_errors() {
    // A struct that does NOT define `__abs__` is still a clean ZAP4024, not a
    // silent pass (the dispatch is opt-in on the dunder's presence).
    assert_code(
        "struct P:\n    int64 n\n\ndef main():\n    auto p = P(n=1)\n    auto a = abs(p)\n    print(1)\n",
        "ZAP4024",
    );
}
