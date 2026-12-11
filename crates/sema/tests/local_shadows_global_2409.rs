//! #2409 — a local binding (parameter or `let`-bound variable) shadows a global
//! function of the same name at a call site.
//!
//! Host-only (parse + sema, no LLVM). The reported symptom: a user program with
//! a global `def mk(str a, str b)` and a call `mk("http", "x")` spuriously
//! reported `ZAP4020 too few arguments to 'mk' (expected at least 2)` — at any
//! arity — while renaming the function OR changing the `"http"` string made it
//! compile.
//!
//! Root cause: the whole needle-gated prelude is injected into a module whenever
//! *any* prelude needle fires (a `"http"` string literal is one such needle —
//! `"url"`, `"json"`, … fire it too). The injected prelude carries
//! `DefaultDict.__getitem__`, whose body binds a **local** `fn() -> V mk =
//! self.factory` and calls `mk()`. The sema call checker's bare-name dispatch
//! consulted the global function table (`self.sigs`) *before* the in-scope local
//! binding, so that local `mk()` was type-checked against the user's global
//! two-parameter `mk`, firing ZAP4020. It is therefore a general lexical-scoping
//! bug — a local callable must shadow a global of the same name — reproducible
//! in pure user code without the prelude at all. The fix decides the local-shadow
//! precedence before every global interpretation (function / enum / struct ctor).
//!
//! These tests are intent documentation and a walled garden: they pin both the
//! exact reported shape (global + needle) and the underlying scoping rule across
//! arities, definition order, needle choice, and callable kind, and they pin that
//! a genuine wrong-arity *direct* call to the global is still rejected.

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
fn no_arity_error(src: &str) {
    let e = errors(src);
    assert!(
        !e.iter().any(|(c, _)| c == "ZAP4020"),
        "a ZAP4020 arity error must not fire for this program, got: {e:?}"
    );
}

#[track_caller]
fn has(src: &str, want: &str) {
    let e = errors(src);
    assert!(
        e.iter().any(|(c, _)| c == want),
        "expected a {want} error, got: {e:?}"
    );
}

// ---- The exact reported shape: global `mk` + a prelude-firing `"http"` -------

#[test]
fn reported_repro_mk_http_type_checks() {
    // The minimal program from the issue. `"http"` fires a prelude needle, which
    // injects `DefaultDict.__getitem__` with its local `mk()`.
    ok("def mk(str a, str b) -> str:\n    return a\n\ndef main():\n    print(mk(\"http\", \"x\"))\n");
}

#[test]
fn reported_repro_does_not_fire_zap4020() {
    // Pin the specific symptom code, in case some other diagnostic ever changes.
    no_arity_error(
        "def mk(str a, str b) -> str:\n    return a\n\ndef main():\n    print(mk(\"http\", \"x\"))\n",
    );
}

// ---- Other needle literals fire the same prelude injection -------------------

#[test]
fn other_needle_string_literals_also_type_check() {
    // The bug was never about `"http"` specifically — any needle injects the
    // whole prelude. Each of these must behave identically to `"http"`.
    for needle in ["http", "url", "json", "time", "uuid", "gc", "runtime"] {
        ok(&format!(
            "def mk(str a, str b) -> str:\n    return a\n\n\
             def main():\n    print(mk(\"{needle}\", \"x\"))\n"
        ));
    }
}

#[test]
fn a_user_type_named_like_a_needle_still_type_checks() {
    // A needle also fires on a matching identifier/type name (e.g. `Counter`),
    // not just a string literal; the global `mk` must still be callable.
    ok("struct Counter:\n    int64 n\n\n\
        def mk(str a, str b) -> str:\n    return a\n\n\
        def main():\n    Counter c = Counter(n=1)\n    print(mk(\"x\", \"y\"))\n");
}

// ---- The underlying scoping rule, in pure user code (no prelude needed) ------

#[test]
fn local_fn_value_shadows_global_function() {
    // The distilled root cause: a local `fn() -> ...` named `mk` must shadow the
    // global `def mk(...)` at the call site `mk()`, and be called indirectly.
    ok("def mk(str a, str b) -> str:\n    return a\n\n\
        def zero() -> int64:\n    return 0\n\n\
        def main():\n    fn() -> int64 mk = zero\n    int64 v = mk()\n    print(v)\n");
}

#[test]
fn local_fn_value_shadow_is_called_with_its_own_arity() {
    // The shadowing local takes a different arity than the global; both the
    // zero-arg local call and the two-arg global call in the same scope check.
    ok("def mk(str a, str b) -> str:\n    return a\n\n\
        def one(int64 x) -> int64:\n    return x\n\n\
        def main():\n    fn(int64) -> int64 mk = one\n    \
            int64 v = mk(7)\n    print(v)\n");
}

#[test]
fn parameter_fn_value_shadows_global_function() {
    // A function-typed *parameter* named like a global is the same shadow case.
    ok("def mk(str a, str b) -> str:\n    return a\n\n\
        def run(fn(int64) -> int64 mk, int64 v) -> int64:\n    return mk(v)\n\n\
        def main():\n    print(run(mk2, 3))\n\n\
        def mk2(int64 x) -> int64:\n    return x\n");
}

#[test]
fn callable_struct_local_shadows_global_function() {
    // A callable user struct held in a local, named like a global function,
    // desugars to `mk.__call__(...)` — the local must still win (D-0047).
    ok("struct Doubler:\n    int64 k\n\n    \
            def __call__(self, int64 x) -> int64:\n        return x * self.k\n\n\
        def mk(str a, str b) -> str:\n    return a\n\n\
        def main():\n    Doubler mk = Doubler(k=2)\n    int64 v = mk(5)\n    print(v)\n");
}

// ---- Definition order: global defined before AND after its shadowing use -----

#[test]
fn shadow_holds_when_global_defined_after_use() {
    ok(
        "def main():\n    fn() -> int64 mk = zero\n    int64 v = mk()\n    print(v)\n\n\
        def zero() -> int64:\n    return 0\n\n\
        def mk(str a, str b) -> str:\n    return a\n",
    );
}

// ---- Arity breadth: the spurious error appeared at ANY global arity ----------

#[test]
fn shadow_holds_across_global_arities() {
    // Build a global `mk` of 1..=8 required string params; a `"http"` call that
    // matches the arity must type-check at every width (the issue reported the
    // phantom at every arity).
    for n in 1..=8usize {
        let params = (0..n)
            .map(|i| format!("str a{i}"))
            .collect::<Vec<_>>()
            .join(", ");
        let callargs = std::iter::once("\"http\"".to_string())
            .chain((1..n).map(|_| "\"x\"".to_string()))
            .collect::<Vec<_>>()
            .join(", ");
        ok(&format!(
            "def mk({params}) -> str:\n    return a0\n\n\
             def main():\n    print(mk({callargs}))\n"
        ));
    }
}

// ---- The real arity check must still catch genuine mistakes ------------------

#[test]
fn genuine_too_few_args_to_global_still_rejected() {
    // Fixing the shadow precedence must not disarm the real backstop: a direct
    // call to the global `mk` with too few arguments still reports ZAP4020.
    has(
        "def mk(str a, str b) -> str:\n    return a\n\ndef main():\n    print(mk(\"http\"))\n",
        "ZAP4020",
    );
}

#[test]
fn genuine_too_many_args_to_global_still_rejected() {
    has(
        "def mk(str a, str b) -> str:\n    return a\n\n\
         def main():\n    print(mk(\"http\", \"x\", \"y\"))\n",
        "ZAP4020",
    );
}

#[test]
fn a_shadowing_local_does_not_hide_a_later_genuine_global_mistake() {
    // After a shadowing local goes out of scope, a direct global call with the
    // wrong arity in another function is still a ZAP4020.
    has(
        "def mk(str a, str b) -> str:\n    return a\n\n\
         def uses_local():\n    fn() -> int64 mk = zero\n    int64 v = mk()\n    print(v)\n\n\
         def zero() -> int64:\n    return 0\n\n\
         def bad():\n    print(mk(\"http\"))\n",
        "ZAP4020",
    );
}

// ---- A short-identifier / short-string collision space (documents that the ---
// ---- trigger is needle injection, not a hash collision between the two) ------

#[test]
fn assorted_short_name_and_literal_pairs_type_check() {
    // The issue speculated a hash collision between the identifier and the string
    // literal. It is not — the literal merely fires a prelude needle. Probe a
    // spread of short function names against needle and non-needle literals; a
    // name that collides with a prelude *type* (e.g. `Time`) would duplicate a
    // definition, so keep these lowercase non-type names.
    for name in ["mk", "fn2", "go", "do", "q", "zz"] {
        for lit in ["http", "https", "url", "ftp", "mk", "json", "xyz"] {
            ok(&format!(
                "def {name}(str a, str b) -> str:\n    return a\n\n\
                 def main():\n    print({name}(\"{lit}\", \"x\"))\n"
            ));
        }
    }
}
