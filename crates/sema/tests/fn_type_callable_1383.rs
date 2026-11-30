//! `Ty::Func` (sema function-value typing) + `callable(x)` — sema behaviour for
//! #1383 / #163 (D-0067).
//!
//! Host-only (parse + sema, no LLVM). PR A gives sema a distinct `Ty::Func` for
//! function values (was `Ty::Unknown`), with assignability kept permissive so no
//! first-class-fn program regresses. PR B adds `callable(x) -> bool`, a
//! compile-time fold: true for a free function / lambda / `fn(...)->...` value /
//! constructible type / built-in, false otherwise. The folded True/False values
//! are pinned end-to-end by `tests/golden/introspection_callable`.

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

#[track_caller]
fn code(src: &str, want: &str) {
    let e = errors(src);
    assert!(
        e.iter().any(|(c, _)| c == want),
        "expected a {want} error, got: {e:?}",
    );
}

const F: &str = "def inc(int64 x) -> int64:\n    return x + 1\n\n";

// ---- Ty::Func foundation: first-class fn programs still type-check ----------

#[test]
fn fn_value_binding_and_call_still_type_check() {
    // A `fn(...)->...` annotated binding takes a bare function value and is
    // called through — the core #163 flow, still accepted under `Ty::Func`'s
    // permissive assignability.
    ok(&format!(
        "{F}def main():\n    fn(int64) -> int64 g = inc\n    int64 n = g(1)\n"
    ));
}

#[test]
fn fn_value_as_a_parameter_still_type_checks() {
    ok(&format!(
        "{F}def apply(fn(int64) -> int64 op, int64 v) -> int64:\n    return op(v)\n\n\
         def main():\n    int64 n = apply(inc, 2)\n"
    ));
}

#[test]
fn auto_bound_function_value_still_type_checks() {
    ok(&format!(
        "{F}def main():\n    auto g = inc\n    int64 n = g(3)\n"
    ));
}

#[test]
fn optional_boxed_function_value_still_type_checks() {
    // Regression (#1383 fn-type slice): a function value boxed in `Optional` and
    // passed to a parameter annotated `Optional[fn(..)->..]` must still check.
    // The annotation's inner fn type has no param names; the named function value
    // carries real ones, so the two inner `FnSig`s are structurally unequal and
    // `Optional` invariance (#1452) would reject them without the function-value
    // payload wildcard. This is the shape of the `datetime_tzresolver_box_1400`
    // golden that failed in the merge queue (host build can't catch codegen, but
    // this *sema* check reproduces the type error directly).
    ok(
        "def pick(Optional[str] name, Optional[int64] offset) -> Optional[int64]:\n    \
            return offset\n\n\
         def run(Optional[fn(Optional[str], Optional[int64]) -> Optional[int64]] cb) -> bool:\n    \
            return cb.is_none()\n\n\
         def main():\n    bool b = run(Optional.Some(pick))\n",
    );
}

#[test]
fn optional_boxed_function_value_accepts_a_none_and_a_binding() {
    // The `None`/bare-`Optional` path (an `Unknown` payload) and a round-trip
    // through a typed binding both stay accepted alongside the boxed value.
    ok(
        "def pick(Optional[str] name) -> Optional[int64]:\n    return Optional.None\n\n\
         def run(Optional[fn(Optional[str]) -> Optional[int64]] cb) -> bool:\n    \
            return cb.is_none()\n\n\
         def main():\n    \
            Optional[fn(Optional[str]) -> Optional[int64]] r = None\n    \
            bool b = run(r)\n    bool c = run(Optional.Some(pick))\n",
    );
}

// ---- callable(x) ------------------------------------------------------------

#[test]
fn callable_accepts_a_named_function() {
    ok(&format!("{F}def main():\n    bool b = callable(inc)\n"));
}

#[test]
fn callable_accepts_a_function_valued_binding() {
    ok(&format!(
        "{F}def main():\n    fn(int64) -> int64 g = inc\n    bool b = callable(g)\n"
    ));
    ok(&format!(
        "{F}def main():\n    auto g = inc\n    bool b = callable(g)\n"
    ));
}

#[test]
fn callable_accepts_a_non_callable_value() {
    // A non-function value is still a well-formed argument — it simply folds to
    // False (pinned by the golden).
    ok("def main():\n    int64 n = 5\n    bool b = callable(n)\n");
}

#[test]
fn callable_accepts_a_struct_type_name() {
    ok("struct Point:\n    int64 x\n\ndef main():\n    bool b = callable(Point)\n");
}

#[test]
fn callable_result_is_specifically_bool() {
    assert!(
        !errors(&format!("{F}def main():\n    int64 b = callable(inc)\n")).is_empty(),
        "callable() must not be assignable to int64"
    );
}

#[test]
fn callable_wrong_arity_is_rejected() {
    code(
        &format!("{F}def main():\n    bool b = callable()\n"),
        "ZAP4025",
    );
    code(
        &format!("{F}def main():\n    bool b = callable(inc, inc)\n"),
        "ZAP4025",
    );
}
