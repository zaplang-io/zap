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

#[test]
fn optional_callable_argument_checks_the_payload_signature() {
    let declarations = r#"def arity(str a, str b) -> int64:
    return 1

def parameter(bytes a) -> int64:
    return 2

def result(str a) -> bytes:
    return b"x"

def take(Optional[fn(str) -> int64] cb = None):
    pass
"#;
    for (callback, signature, detail) in [
        (
            "arity",
            "fn(str, str) -> int64",
            "takes 2 argument(s), but 1 argument(s) are expected",
        ),
        (
            "parameter",
            "fn(bytes) -> int64",
            "parameter 1 is bytes, but str is expected",
        ),
        (
            "result",
            "fn(str) -> bytes",
            "its return type bytes is not int64",
        ),
    ] {
        let binding = format!("    auto boxed = Optional.Some({callback})\n");
        for (setup, argument) in [
            ("", callback.to_string()),
            ("", format!("Optional.Some({callback})")),
            ("", format!("Optional.Some(value={callback})")),
            (binding.as_str(), "boxed".to_string()),
        ] {
            for prefix in ["", "cb="] {
                let src =
                    format!("{declarations}\ndef main():\n{setup}    take({prefix}{argument})\n");
                let (errors, parse, lex) = check_str(&src);
                assert!(parse.is_empty() && lex.is_empty(), "{parse:?} {lex:?}");
                let [error] = errors.as_slice() else {
                    panic!("take({prefix}{argument}): expected one diagnostic, got {errors:?}");
                };
                // A keyword argument reports ZAP4022, exactly like a keyword
                // mismatch against a plain `fn(...)` parameter.
                let want = if prefix.is_empty() {
                    zapc_diag::ErrorCode::ZAP4021
                } else {
                    zapc_diag::ErrorCode::ZAP4022
                };
                assert_eq!(error.code, want, "{error:?}");
                assert_eq!(
                    &src[error.span.start as usize..error.span.end as usize],
                    argument,
                    "{error:?}"
                );
                for expected in [signature, "Optional[fn(str) -> int64]", detail] {
                    assert!(error.message.contains(expected), "{error:?}");
                }
            }
        }
    }
}

#[test]
fn optional_callable_argument_accepts_matching_signatures_and_absence() {
    ok(r#"def callback(str s) -> int64:
    return len(s)

def take(Optional[fn(str) -> int64] cb = None):
    pass

def main():
    fn(str) -> int64 bound = callback
    Optional[fn(str) -> int64] boxed = Optional.Some(callback)
    take(callback)
    take(cb=bound)
    take(boxed)
    take(cb=Optional.Some(value=callback))
    take(cb=lambda s: len(s))
    take(cb=None)
    take()
"#);
}

#[test]
fn keyword_callable_mismatch_code_matches_plain_fn_parameter() {
    // Plain and optional callable keyword mismatches share one code (ZAP4022).
    let src = r#"def two(str a, str b) -> int64:
    return 1

def plain(fn(str) -> int64 f):
    pass

def optional(Optional[fn(str) -> int64] f = None):
    pass

def main():
    plain(f=two)
    optional(f=two)
"#;
    let e = errors(src);
    assert_eq!(e.len(), 2, "{e:?}");
    for (c, m) in &e {
        assert_eq!(c, "ZAP4022", "{e:?}");
        assert!(
            m.contains("takes 2 argument(s), but 1 argument(s) are expected"),
            "{m}"
        );
    }
}

/// Every non-call coercion site into an optional callable slot, each with the
/// code, the located span text, and the signature detail it reports (#2554,
/// #2561, #2567).
#[test]
fn optional_callable_mismatch_is_located_at_every_coercion_site() {
    let decls = r#"def wrong(bytes value) -> int64:
    return len(value)

struct H:
    Optional[fn(str) -> int64] cb = None

    def on(self, Optional[fn(str) -> int64] cb = None):
        pass

def nested(Optional[Optional[fn(str) -> int64]] cb = None):
    pass

def ret_bare() -> Optional[fn(str) -> int64]:
    return wrong

def ret_some() -> Optional[fn(str) -> int64]:
    return Optional.Some(wrong)
"#;
    // (statement, code, located text)
    let cases = [
        (
            "    Optional[fn(str) -> int64] x = wrong",
            "ZAP4001",
            "wrong",
        ),
        (
            "    Optional[fn(str) -> int64] x = Optional.Some(wrong)",
            "ZAP4001",
            "Optional.Some(wrong)",
        ),
        ("    auto h = H(cb=wrong)", "ZAP4064", "wrong"),
        ("    auto h = H()\n    h.cb = wrong", "ZAP4001", "wrong"),
        ("    H().on(wrong)", "ZAP4021", "wrong"),
        ("    H().on(cb=wrong)", "ZAP4022", "wrong"),
        ("    nested(wrong)", "ZAP4021", "wrong"),
        (
            "    nested(Optional.Some(wrong))",
            "ZAP4021",
            "Optional.Some(wrong)",
        ),
        ("    nested(cb=wrong)", "ZAP4022", "wrong"),
        (
            "    list[Optional[fn(str) -> int64]] xs = [wrong]",
            "ZAP4001",
            "[wrong]",
        ),
        (
            "    list[Optional[fn(str) -> int64]] xs = [Optional.Some(wrong)]",
            "ZAP4001",
            "[Optional.Some(wrong)]",
        ),
        (
            "    list[fn(str) -> int64] xs = [wrong]",
            "ZAP4001",
            "[wrong]",
        ),
        (
            "    dict[str, Optional[fn(str) -> int64]] d = {\"a\": wrong}",
            "ZAP4001",
            "{\"a\": wrong}",
        ),
        (
            "    (fn(str) -> int64, int64) t = (wrong, 1)",
            "ZAP4001",
            "(wrong, 1)",
        ),
        (
            "    list[Optional[fn(str) -> int64]] xs = []\n    xs.append(wrong)",
            "ZAP4024",
            "wrong",
        ),
        (
            "    list[fn(str) -> int64] xs = []\n    xs.insert(0, wrong)",
            "ZAP4024",
            "wrong",
        ),
        (
            "    list[Optional[fn(str) -> int64]] xs = [None]\n    xs[0] = wrong",
            "ZAP4001",
            "wrong",
        ),
        (
            "    dict[str, fn(str) -> int64] d = {}\n    d[\"a\"] = wrong",
            "ZAP4001",
            "wrong",
        ),
    ];
    for (stmt, want, located) in cases {
        let src = format!("{decls}\ndef main():\n{stmt}\n");
        let (errs, perrs, lerrs) = check_str(&src);
        assert!(perrs.is_empty() && lerrs.is_empty(), "{perrs:?} {lerrs:?}");
        // The two `ret_*` declarations each report one ZAP4003; the statement
        // under test adds exactly one more.
        let rets: Vec<_> = errs
            .iter()
            .filter(|e| e.code.to_string() == "ZAP4003")
            .collect();
        assert_eq!(rets.len(), 2, "{stmt}: {errs:?}");
        let rest: Vec<_> = errs
            .iter()
            .filter(|e| e.code.to_string() != "ZAP4003")
            .collect();
        let [e] = rest.as_slice() else {
            panic!("{stmt}: expected one diagnostic, got {errs:?}");
        };
        assert_eq!(e.code.to_string(), want, "{stmt}: {e:?}");
        assert_eq!(
            &src[e.span.start as usize..e.span.end as usize],
            located,
            "{stmt}: {e:?}"
        );
        assert!(
            e.message
                .contains("parameter 1 is bytes, but str is expected"),
            "{stmt}: {e:?}"
        );
    }
}

#[test]
fn optional_callable_return_mismatch_is_located() {
    let src = r#"def wrong(bytes value) -> int64:
    return len(value)

def ret_bare() -> Optional[fn(str) -> int64]:
    return wrong

def ret_some() -> Optional[fn(str) -> int64]:
    return Optional.Some(wrong)
"#;
    let (errs, _, _) = check_str(src);
    assert_eq!(errs.len(), 2, "{errs:?}");
    let located: Vec<_> = errs
        .iter()
        .map(|e| &src[e.span.start as usize..e.span.end as usize])
        .collect();
    assert_eq!(located, ["wrong", "Optional.Some(wrong)"], "{errs:?}");
    for e in &errs {
        assert_eq!(e.code.to_string(), "ZAP4003", "{e:?}");
        assert!(
            e.message
                .contains("parameter 1 is bytes, but str is expected"),
            "{e:?}"
        );
    }
}

#[test]
fn optional_callable_slots_accept_compatible_values_everywhere() {
    ok(r#"def good(str value) -> int64:
    return len(value)

struct H:
    Optional[fn(str) -> int64] cb = None

    def on(self, Optional[fn(str) -> int64] cb = None):
        pass

def nested(Optional[Optional[fn(str) -> int64]] cb = None):
    pass

def ret_bare() -> Optional[fn(str) -> int64]:
    return good

def ret_none() -> Optional[fn(str) -> int64]:
    return None

def generic[T](T v, Optional[fn(T) -> T] cb = None) -> T:
    return v

def inc(int64 x) -> int64:
    return x + 1

def main():
    Optional[fn(str) -> int64] a = good
    Optional[fn(str) -> int64] b = Optional.Some(good)
    Optional[fn(str) -> int64] c = None
    auto h = H(cb=good)
    h.cb = Optional.Some(good)
    h.cb = None
    h.on(good)
    h.on(cb=lambda s: len(s))
    nested(None)
    list[Optional[fn(str) -> int64]] xs = [good, None, Optional.Some(good)]
    xs.append(good)
    xs.append(None)
    xs.append(Optional.Some(good))
    xs.insert(0, good)
    xs[0] = good
    xs[1] = None
    list[fn(str) -> int64] ys = []
    ys.append(good)
    ys.append(lambda s: len(s))
    dict[str, Optional[fn(str) -> int64]] d = {"a": good, "b": None}
    d["c"] = good
    d["d"] = None
    (fn(str) -> int64, int64) t = (good, 1)
    print(generic(1, inc))
    print(generic(2))
"#);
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
