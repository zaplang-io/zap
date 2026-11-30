//! Check-time (sema) signature-compatibility of first-class function values
//! (#1383 fn-type slice, D-0067 "full checking", option B).
//!
//! Now that sema carries the structural `Ty::Func` signature, a coercion
//! between two *concrete* function types is checked at `zap check` time rather
//! than only at AST→ZIR lowering: `coercible` requires exact signature
//! compatibility (`fn_sigs_compatible`) when BOTH sides are a known `Ty::Func`.
//! The lowering backstop (`crates/driver/tests/fnval_coercion.rs`) is retained
//! as defense in depth for signatures sema cannot see (a value erased to `ptr`
//! through a collection and read back).
//!
//! Two properties are pinned exhaustively here:
//!   * REJECT — every concrete-vs-concrete mismatch (arity / parameter type /
//!     return type), at every coercion site (argument / binding / assignment /
//!     return), with the site's stable code and a precise detail fragment;
//!     and EXACTNESS (a parameter/return type is matched invariantly, so no
//!     assignable widening such as `int32`→`int64` slips through).
//!   * NEVER OVER-REJECT — the check fires ONLY when both sides are concrete
//!     functions, so an exact match (even with differing parameter names), a
//!     `lambda` (infers to `Unknown`), a signature-erased collection round-trip,
//!     an `auto` binding, and a nested function-typed parameter all still pass.
//!     This is the walled garden guarding the check against the over-rejection
//!     an earlier first cut of the lowering backstop fell into (#1104).

use zapc_sema::check_str;

#[track_caller]
fn errors(src: &str) -> Vec<(String, String)> {
    let (terrs, perrs, lerrs) = check_str(src);
    assert!(lerrs.is_empty(), "unexpected lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "unexpected parse errors: {perrs:?}");
    terrs
        .into_iter()
        .map(|e| (e.code.to_string(), e.message))
        .collect()
}

#[track_caller]
fn ok(src: &str) {
    let e = errors(src);
    assert!(e.is_empty(), "expected no sema errors, got: {e:?}");
}

/// Assert exactly one error, with the given code, whose message contains every
/// fragment (the base `fn(..)->..` spellings and the precise mismatch detail).
#[track_caller]
fn rejects(src: &str, want: &str, fragments: &[&str]) {
    let e = errors(src);
    let hit: Vec<_> = e.iter().filter(|(c, _)| c == want).collect();
    assert_eq!(
        hit.len(),
        1,
        "expected exactly one {want} error, got: {e:?}"
    );
    let msg = &hit[0].1;
    for frag in fragments {
        assert!(
            msg.contains(frag),
            "message {msg:?} is missing fragment {frag:?}",
        );
    }
}

// Two one-param handlers plus a zero-arg one, each a distinct concrete shape.
const DEFS: &str = "struct Req:\n    str path\n\n\
                    struct Resp:\n    int64 status\n\n\
                    def h_arity() -> Resp:\n    return Resp(1)\n\n\
                    def h_ptype(str s) -> Resp:\n    return Resp(1)\n\n\
                    def h_rtype(Req r) -> int64:\n    return 7\n\n\
                    def good(Req r) -> Resp:\n    return Resp(200)\n\n\
                    def call_it(fn(Req) -> Resp h) -> Resp:\n    return h(Req(\"/\"))\n\n";

// ---- REJECT at the argument site (ZAP4021) ---------------------------------

#[test]
fn argument_arity_mismatch_is_a_check_time_error() {
    rejects(
        &format!("{DEFS}def main():\n    auto r = call_it(h_arity)\n"),
        "ZAP4021",
        &[
            "fn() -> Resp",
            "fn(Req) -> Resp",
            "it takes 0 argument(s), but 1 argument(s) are expected",
        ],
    );
}

#[test]
fn argument_parameter_type_mismatch_is_a_check_time_error() {
    rejects(
        &format!("{DEFS}def main():\n    auto r = call_it(h_ptype)\n"),
        "ZAP4021",
        &[
            "fn(str) -> Resp",
            "fn(Req) -> Resp",
            "parameter 1 is str, but Req is expected",
        ],
    );
}

#[test]
fn argument_return_type_mismatch_is_a_check_time_error() {
    rejects(
        &format!("{DEFS}def main():\n    auto r = call_it(h_rtype)\n"),
        "ZAP4021",
        &[
            "fn(Req) -> int64",
            "fn(Req) -> Resp",
            "its return type int64 is not Resp",
        ],
    );
}

// ---- REJECT at the binding / assignment sites (ZAP4001) --------------------

#[test]
fn incompatible_typed_let_binding_is_a_check_time_error() {
    rejects(
        "def h() -> int64:\n    return 1\n\n\
         def main():\n    fn(int64) -> int64 f = h\n",
        "ZAP4001",
        &[
            "fn() -> int64",
            "fn(int64) -> int64",
            "it takes 0 argument(s), but 1 argument(s) are expected",
        ],
    );
}

#[test]
fn incompatible_reassignment_is_a_check_time_error() {
    rejects(
        "def inc(int64 x) -> int64:\n    return x + 1\n\n\
         def two(int64 a, int64 b) -> int64:\n    return a + b\n\n\
         def main():\n    fn(int64) -> int64 f = inc\n    f = two\n",
        "ZAP4001",
        &[
            "fn(int64, int64) -> int64",
            "fn(int64) -> int64",
            "it takes 2 argument(s), but 1 argument(s) are expected",
        ],
    );
}

// ---- REJECT at the return site (ZAP4003) -----------------------------------

#[test]
fn incompatible_returned_function_value_is_a_check_time_error() {
    rejects(
        "def g(str s) -> int64:\n    return 1\n\n\
         def make() -> fn(int64) -> int64:\n    return g\n",
        "ZAP4003",
        &[
            "fn(str) -> int64",
            "fn(int64) -> int64",
            "parameter 1 is str",
        ],
    );
}

// ---- EXACTNESS: invariant, not assignable-widening -------------------------

#[test]
fn parameter_type_is_matched_invariantly_not_widened() {
    // `int32` is *assignable* to `int64`, but a function value's ABI is exact:
    // `fn(int32)->int64` must NOT satisfy `fn(int64)->int64` (the thunk would
    // read the wrong width). This is the key difference from `assignable`.
    rejects(
        "def narrow(int32 x) -> int64:\n    return 0\n\n\
         def want(fn(int64) -> int64 f) -> int64:\n    return f(1)\n\n\
         def main():\n    auto r = want(narrow)\n",
        "ZAP4021",
        &["parameter 1 is int32, but int64 is expected"],
    );
}

#[test]
fn return_type_is_matched_invariantly_not_widened() {
    rejects(
        "def rwide(int64 x) -> int32:\n    return 0\n\n\
         def want(fn(int64) -> int64 f) -> int64:\n    return f(1)\n\n\
         def main():\n    auto r = want(rwide)\n",
        "ZAP4021",
        &["its return type int32 is not int64"],
    );
}

// ---- NEVER OVER-REJECT: the walled garden ----------------------------------

#[test]
fn exact_match_passes_even_when_parameter_names_differ() {
    // The annotation's inner fn type has no parameter names; the named function
    // value carries real ones. Compatibility is by TYPE only, so this is an
    // exact match and must pass (not a spurious ZAP4021).
    ok(&format!("{DEFS}def main():\n    auto r = call_it(good)\n"));
}

#[test]
fn a_lambda_is_always_compatible() {
    // A `lambda` infers to `Unknown` (it adopts the expected signature in
    // lowering), so the "both concrete `Ty::Func`" guard never fires — it is
    // compatible with any `fn(...)` slot by construction (D-0067).
    ok(
        "def apply(fn(int64) -> int64 f, int64 x) -> int64:\n    return f(x)\n\n\
        def main():\n    auto r = apply(lambda n: n + 1, 10)\n",
    );
}

#[test]
fn a_signature_erased_collection_round_trip_passes() {
    // A function value stored in a `list` loses its signature (uniform
    // reference word); re-attaching the expected call signature at the
    // `fn(...)`-annotated binding is the legitimate D-0067 round-trip, not a
    // mismatch — the element is not a concrete `Ty::Func` sema can compare, so
    // the check stays permissive and the lowering backstop owns it.
    ok("def inc(int64 x) -> int64:\n    return x + 1\n\n\
        def main():\n    auto ops = [inc]\n    \
        fn(int64) -> int64 g = ops[0]\n    auto n = g(41)\n");
}

#[test]
fn an_auto_binding_of_a_function_value_passes() {
    // No annotation → no concrete target `Ty::Func` to compare against, so the
    // function value binds without a compatibility check.
    ok("def inc(int64 x) -> int64:\n    return x + 1\n\n\
        def main():\n    auto g = inc\n    auto n = g(3)\n");
}

#[test]
fn a_compatible_typed_binding_and_parameter_pass() {
    ok("def inc(int64 x) -> int64:\n    return x + 1\n\n\
        def apply(fn(int64) -> int64 op, int64 v) -> int64:\n    return op(v)\n\n\
        def main():\n    fn(int64) -> int64 g = inc\n    auto n = apply(g, 2)\n");
}

#[test]
fn a_nested_function_typed_parameter_matches_structurally() {
    // `fn(fn(int64) -> bool) -> int64`: the higher-order parameter's own inner
    // fn type carries no names on either side, so an exact structural match
    // passes (the name-insensitivity holds at every nesting depth).
    ok("def pred(int64 x) -> bool:\n    return x > 0\n\n\
        def run(fn(int64) -> bool p) -> int64:\n    return 1 if p(1) else 0\n\n\
        def hof(fn(fn(int64) -> bool) -> int64 f) -> int64:\n    return f(pred)\n\n\
        def main():\n    auto r = hof(run)\n");
}

#[test]
fn a_nested_function_typed_parameter_mismatch_is_rejected() {
    // ...but a genuinely different nested signature is still caught: `run2`
    // takes `fn(str)->bool`, incompatible with the expected `fn(int64)->bool`.
    rejects(
        "def run2(fn(str) -> bool p) -> int64:\n    return 0\n\n\
         def hof(fn(fn(int64) -> bool) -> int64 f) -> int64:\n    return 1\n\n\
         def main():\n    auto r = hof(run2)\n",
        "ZAP4021",
        &["parameter 1 is"],
    );
}

// ===========================================================================
// #2193 — tuple-destructure coercion sites
//
// A function value bound (`LetTuple`) or reassigned (`AssignTuple`) through a
// tuple destructure reached sema via the whole-tuple `assignable` path, where
// `Ty::Func` stays universally assignable, so a signature mismatch was caught
// only at the AST→ZIR lowering backstop (`check_fn_coercion`) — a diagnostic-
// timing gap, not a soundness hole. These sites now funnel each slot through
// the same Func/Func interception (`tuple_slot_coercible`) the scalar sites use,
// so the mismatch is a check-time ZAP4001 with a source span. The walled garden
// below pins that it never over-rejects relative to that backstop — the exact
// counterpart of the scalar no-over-reject cases above.
// ===========================================================================

// `inc` : fn(int64) -> int64   `two` : fn(int64, int64) -> int64
// `narrow` : fn(int32) -> int64   `good` : fn(Req) -> Resp
const TDEFS: &str = "struct Req:\n    str path\n\n\
                     struct Resp:\n    int64 status\n\n\
                     def inc(int64 x) -> int64:\n    return x + 1\n\n\
                     def two(int64 a, int64 b) -> int64:\n    return a + b\n\n\
                     def narrow(int32 x) -> int64:\n    return 0\n\n\
                     def good(Req r) -> Resp:\n    return Resp(200)\n\n";

// ---- REJECT at the tuple-let declaration site (ZAP4001) --------------------

#[test]
fn tuple_let_incompatible_function_slot_arity_is_a_check_time_error() {
    // `two` is fn(int64,int64)->int64 bound into an `fn(int64)->int64` slot of a
    // typed tuple declaration: a check-time arity mismatch, not a lowering-only
    // one. The second slot (`int64 n = 5`) is a clean untyped-literal widening,
    // so EXACTLY ONE error is reported — the function slot.
    rejects(
        &format!(
            "{TDEFS}def main():\n    \
             (fn(int64) -> int64, int64) g, n = two, 5\n"
        ),
        "ZAP4001",
        &[
            "fn(int64, int64) -> int64",
            "fn(int64) -> int64",
            "it takes 2 argument(s), but 1 argument(s) are expected",
        ],
    );
}

#[test]
fn tuple_let_incompatible_function_slot_parameter_type_is_a_check_time_error() {
    rejects(
        &format!(
            "{TDEFS}def main():\n    \
             (int64, fn(int64) -> int64) n, g = 5, narrow\n"
        ),
        "ZAP4001",
        &[
            "fn(int32) -> int64",
            "fn(int64) -> int64",
            "parameter 1 is int32, but int64 is expected",
        ],
    );
}

// ---- REJECT at the tuple reassignment site (ZAP4001) -----------------------

#[test]
fn tuple_reassignment_incompatible_function_slot_is_a_check_time_error() {
    // `g` is a pre-declared `fn(int64)->int64` lvalue; reassigning `two` into it
    // through a tuple destructure must be rejected at check time, like the
    // scalar `f = two` reassignment (`incompatible_reassignment_...` above).
    rejects(
        &format!(
            "{TDEFS}def main():\n    \
             fn(int64) -> int64 g = inc\n    \
             int64 n = 0\n    \
             g, n = two, 5\n"
        ),
        "ZAP4001",
        &[
            "fn(int64, int64) -> int64",
            "fn(int64) -> int64",
            "it takes 2 argument(s), but 1 argument(s) are expected",
        ],
    );
}

// ---- EXACTNESS inside a tuple slot: invariant, not assignable-widening -----

#[test]
fn tuple_slot_parameter_type_is_matched_invariantly_not_widened() {
    // `fn(int32)->int64` must NOT satisfy an `fn(int64)->int64` tuple slot even
    // though `int32` is assignable to `int64` — a function value's ABI is exact,
    // exactly as at the scalar sites.
    rejects(
        &format!(
            "{TDEFS}def main():\n    \
             (fn(int64) -> int64, int64) g, n = narrow, 1\n"
        ),
        "ZAP4001",
        &["parameter 1 is int32, but int64 is expected"],
    );
}

// ---- NEVER OVER-REJECT: the tuple walled garden ----------------------------

#[test]
fn tuple_let_exact_match_passes_even_when_parameter_names_differ() {
    // `good` : fn(Req)->Resp (named params) into an anonymous `fn(Req)->Resp`
    // tuple slot — compatible by TYPE only, must pass.
    ok(&format!(
        "{TDEFS}def main():\n    \
         (fn(Req) -> Resp, int64) g, n = good, 7\n"
    ));
}

#[test]
fn tuple_reassignment_exact_match_passes() {
    ok(&format!(
        "{TDEFS}def main():\n    \
         fn(int64) -> int64 g = inc\n    \
         int64 n = 0\n    \
         g, n = inc, 9\n"
    ));
}

#[test]
fn tuple_let_lambda_slot_passes() {
    // A `lambda` infers to `Unknown`, so the "both concrete `Ty::Func`" guard
    // never fires — it adopts the slot's signature in lowering and must pass.
    ok(&format!(
        "{TDEFS}def main():\n    \
         (int64, fn(int64) -> int64) n, g = 5, lambda x: x + 1\n"
    ));
}

#[test]
fn tuple_let_signature_erased_collection_round_trip_slot_passes() {
    // A function value read back from a `list` element has lost its concrete
    // signature (uniform reference word), so re-attaching the slot's call
    // signature through the tuple destructure is the legitimate D-0067 round-
    // trip, owned by the lowering backstop — the check stays permissive.
    ok(&format!(
        "{TDEFS}def main():\n    \
         auto ops = [inc]\n    \
         (fn(int64) -> int64, int64) g, n = ops[0], 5\n"
    ));
}

#[test]
fn tuple_let_nested_function_in_collection_slot_stays_permissive() {
    // A tuple slot that is itself a collection of function values
    // (`list[fn(int64)->int64]`) is compared by `assignable`, which keeps
    // `Ty::Func` permissive at any depth — the signature-erased round-trip the
    // backstop owns — so a legitimately-compatible nested value still passes.
    ok(&format!(
        "{TDEFS}def main():\n    \
         (list[fn(int64) -> int64], int64) fs, n = [inc], 3\n"
    ));
}

#[test]
fn tuple_let_untyped_binding_of_a_function_slot_passes() {
    // No tuple type annotation → no concrete target `Ty::Func` to compare, so
    // the function value binds without a compatibility check (mirrors the scalar
    // `auto` binding).
    ok(&format!(
        "{TDEFS}def main():\n    \
         auto g, n = inc, 4\n    auto r = g(n)\n"
    ));
}
