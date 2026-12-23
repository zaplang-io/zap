//! A program's own definitions shadow a built-in of the same name, as in Python
//! (#2458, #2457; decisions/lang/2458-program-names-shadow-builtins.md).
//!
//! Before #2458 a top-level `def len(...)` / `def range(...)` / `def close(...)`
//! / `struct range` was accepted and then ignored: every unqualified use still
//! reached the built-in, so the program got the built-in's diagnostics (or its
//! behaviour). A local or parameter named like a built-in was ignored the same
//! way. These checks pin the Python scoping rule at the type-checker: each
//! program would be rejected (or typed as the built-in) if the built-in still
//! won.

use zapc_diag::ErrorCode;
use zapc_sema::check_str;

#[track_caller]
fn assert_ok(src: &str) {
    let (terrs, perrs, lerrs) = check_str(src);
    assert!(lerrs.is_empty(), "unexpected lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "unexpected parse errors: {perrs:?}");
    assert!(terrs.is_empty(), "unexpected sema errors: {terrs:?}");
}

/// The type errors of `src` (which must lex and parse).
#[track_caller]
fn errors(src: &str) -> Vec<(ErrorCode, String)> {
    let (terrs, perrs, lerrs) = check_str(src);
    assert!(lerrs.is_empty(), "unexpected lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "unexpected parse errors: {perrs:?}");
    terrs.into_iter().map(|e| (e.code, e.message)).collect()
}

#[track_caller]
fn assert_err(src: &str, code: ErrorCode, needle: &str) {
    let errs = errors(src);
    assert!(
        errs.iter().any(|(c, m)| *c == code && m.contains(needle)),
        "expected {code:?} containing {needle:?}, got {errs:?}"
    );
    for (_, m) in &errs {
        assert!(
            !m.contains("__zr_"),
            "a diagnostic leaked the internal name: {m}"
        );
    }
}

// ---- top-level functions shadow built-in functions -------------------------

#[test]
fn user_len_with_a_different_signature_is_called() {
    // The built-in `len(int)` is an error and returns int; the user's takes an
    // int and returns a str.
    assert_ok("def len(int64 x) -> str:\n    return \"n\"\n\ndef main():\n    str s = len(3)\n");
}

#[test]
fn user_range_returning_str_is_called() {
    // The #2458 repro from #2525: `str r = range(3)` was ZAP4001 (range, not str).
    assert_ok(
        "def range(int64 x) -> str:\n    return \"mine\"\n\ndef main():\n    str r = range(3)\n",
    );
}

#[test]
fn user_range_in_a_for_header_is_called() {
    assert_ok(
        "def range(int64 n) -> list[str]:\n    return [\"a\"]\n\ndef main():\n    for s in range(3):\n        str t = s\n",
    );
}

#[test]
fn user_close_taking_an_int_is_called() {
    // Was ZAP4024 "close() expects a channel".
    assert_ok(
        "def close(int64 fd) -> int64:\n    return fd + 1\n\ndef main():\n    int64 r = close(3)\n",
    );
}

#[test]
fn user_open_print_abs_sorted_are_called() {
    assert_ok(
        "def open(str p) -> int64:\n    return 5\n\ndef main():\n    int64 fd = open(\"abc\")\n",
    );
    assert_ok("def print(int64 a, int64 b) -> int64:\n    return a + b\n\ndef main():\n    int64 r = print(1, 2)\n");
    assert_ok("def abs(str s) -> str:\n    return s\n\ndef main():\n    str r = abs(\"x\")\n");
    assert_ok(
        "def sorted(int64 x) -> int64:\n    return x\n\ndef main():\n    int64 r = sorted(4)\n",
    );
}

#[test]
fn user_definition_used_as_a_function_value() {
    // A function value and a `key=` argument name the user's function.
    assert_ok(
        "def len(str s) -> int64:\n    return 99\n\ndef main():\n    list[str] xs = [\"bb\", \"a\"]\n    auto ys = sorted(xs, key=len)\n    auto f = len\n    int64 n = f(\"x\")\n",
    );
}

#[test]
fn user_definition_reached_from_an_fstring_field_and_a_comprehension() {
    // Built-in `len(3)` is an error; the user's takes an int.
    assert_ok(
        "def len(int64 x) -> int64:\n    return x\n\ndef main():\n    str s = f\"{len(3)} {len(4):>3}\"\n    list[int64] ys = [len(i) for i in [1, 2]]\n",
    );
}

#[test]
fn diagnostics_name_the_function_as_written() {
    assert_err(
        "def len(str s) -> int64:\n    return 99\n\ndef main():\n    int64 n = len(1, 2)\n",
        ErrorCode::ZAP4020,
        "'len'",
    );
    assert_err(
        "def len(str s) -> int64:\n    return 99\n\ndef main():\n    int64 n = len(3)\n",
        ErrorCode::ZAP4021,
        "'len'",
    );
}

#[test]
fn builtin_still_works_in_a_program_without_a_user_definition() {
    assert_ok("def main():\n    int64 n = len(\"ab\")\n    for i in range(3):\n        print(i)\n");
}

#[test]
fn method_named_like_a_builtin_and_a_top_level_def_coexist() {
    assert_ok(
        "def len(int64 x) -> str:\n    return \"top\"\n\nstruct S:\n    int64 v\n\n    def len(self) -> int64:\n        return self.v\n\n    def both(self) -> str:\n        return len(self.len())\n\ndef main():\n    auto s = S(v=1)\n    int64 a = s.len()\n    str b = s.both()\n",
    );
}

#[test]
fn keyword_label_and_field_named_like_the_user_definition_are_untouched() {
    assert_ok(
        "def len(int64 x) -> int64:\n    return x\n\nstruct T:\n    int64 len\n\ndef f(int64 len) -> int64:\n    return len\n\ndef main():\n    auto t = T(len=1)\n    int64 a = t.len\n    int64 b = f(len=2)\n    int64 c = len(3)\n",
    );
}

#[test]
fn prelude_keeps_the_real_builtin_when_the_program_shadows_it() {
    // The statistics prelude calls `len(...)` on lists throughout; a user
    // `len(int64)` must not capture those calls.
    assert_ok(
        "import statistics\n\ndef len(int64 x) -> int64:\n    return x\n\ndef main():\n    float64 m = statistics.mean([1.0, 2.0, 3.0])\n    float64 v = statistics.variance([1.0, 2.0, 3.0])\n    int64 n = len(3)\n",
    );
}

#[test]
fn module_level_variable_shadows_a_builtin() {
    assert_ok("int64 len = 3\n\ndef main():\n    int64 n = len + 1\n");
    assert_err(
        "int64 len = 3\n\ndef main():\n    int64 n = len(\"ab\")\n",
        ErrorCode::ZAP4100,
        "'len'",
    );
}

// ---- types shadow built-in functions ---------------------------------------

#[test]
fn user_struct_named_range_is_constructed_and_annotated() {
    // Was ZAP4025 "range() takes one to three positional arguments".
    assert_ok(
        "struct range:\n    int64 n\n\ndef total(range r) -> int64:\n    return r.n\n\ndef main():\n    range r = range(n=3)\n    list[range] rs = [r]\n    int64 t = total(rs[0])\n",
    );
}

#[test]
fn user_struct_named_open_is_constructed() {
    // Was ZAP4023 "open() has no keyword argument 'x'".
    assert_ok(
        "struct open:\n    int64 x\n\ndef main():\n    auto o = open(x=1)\n    int64 v = o.x\n",
    );
}

#[test]
fn user_enum_named_like_a_builtin_is_used_and_matched() {
    assert_ok(
        "enum len:\n    A\n    B\n\ndef name(len v) -> str:\n    match v:\n        case len.A:\n            return \"a\"\n        case _:\n            return \"b\"\n\ndef main():\n    str s = name(len.B)\n",
    );
}

#[test]
fn user_struct_pattern_head_named_like_a_builtin() {
    assert_ok(
        "struct range:\n    int64 n\n\ndef f(range r) -> int64:\n    match r:\n        case range(n=1):\n            return 1\n        case _:\n            return 0\n\ndef main():\n    int64 v = f(range(n=1))\n",
    );
}

#[test]
fn generic_struct_parameter_named_like_a_shadowed_type_is_the_parameter() {
    // Inside `Box[range]` the name is the type parameter, not the program's
    // `struct range`. (A generic FUNCTION parameter named `range` resolves to
    // the built-in type even without a program `range`: #2576.)
    assert_ok(
        "struct range:\n    int64 n\n\nstruct Box[range]:\n    range v\n\ndef main():\n    auto b = Box[int64](v=5)\n    int64 x = b.v\n    auto r = range(n=1)\n",
    );
}

// ---- locals and parameters shadow built-ins --------------------------------

#[test]
fn local_function_value_named_len_is_called() {
    // Previously the call silently went to the built-in `len`.
    assert_ok(
        "def k(int64 x) -> str:\n    return \"k\"\n\ndef main():\n    auto len = k\n    str s = len(3)\n",
    );
}

#[test]
fn parameter_function_named_len_is_called() {
    assert_ok(
        "def apply(fn(int64) -> str len, int64 x) -> str:\n    return len(x)\n\ndef k(int64 x) -> str:\n    return \"k\"\n\ndef main():\n    str s = apply(k, 3)\n",
    );
}

#[test]
fn local_of_a_non_callable_type_is_a_located_error() {
    // Python raises `TypeError: 'int' object is not callable`.
    assert_err(
        "def main():\n    int64 len = 3\n    int64 n = len(\"ab\")\n",
        ErrorCode::ZAP4100,
        "'len' is a local of type int64, which is not callable",
    );
    assert_err(
        "def main():\n    list[int64] sorted = [1]\n    auto n = sorted([2, 1])\n",
        ErrorCode::ZAP4100,
        "'sorted'",
    );
    assert_err(
        "def f(str print):\n    print(\"x\")\n\ndef main():\n    f(\"a\")\n",
        ErrorCode::ZAP4100,
        "'print' is a local of type str",
    );
}

#[test]
fn callable_struct_local_named_like_a_builtin_is_called() {
    assert_ok(
        "struct Adder:\n    int64 base\n\n    def __call__(self, int64 x) -> int64:\n        return self.base + x\n\ndef main():\n    auto max = Adder(base=1)\n    int64 r = max(2)\n",
    );
}

#[test]
fn loop_variable_named_like_a_builtin_is_scoped_to_the_loop() {
    // A `for` target is block-scoped in Zap: after the loop the built-in is
    // visible again.
    assert_ok("def main():\n    for len in [1, 2]:\n        int64 a = len + 1\n    int64 n = len(\"ab\")\n");
}

// ---- reserved namespaces (#2457) and prelude functions ---------------------

#[test]
fn user_function_named_like_a_runtime_seam_does_not_disturb_string_ops() {
    assert_ok(
        "def zap_str_concat(str a, str b) -> int64:\n    return 7\n\ndef main():\n    auto x = \"a\"\n    str y = x + \"b\"\n    int64 z = zap_str_concat(\"p\", \"q\")\n",
    );
}

#[test]
fn user_function_named_like_a_prelude_function_keeps_the_stdlib_working() {
    // `collections.Counter[str]()` is rewritten to the prelude `new_counter`;
    // a user `new_counter(int64)` used to capture it (ZAP4080/ZAP4021).
    assert_ok(
        "import collections\n\ndef new_counter(int64 x) -> int64:\n    return x\n\ndef main():\n    auto c = collections.Counter[str]()\n    c.update([\"a\"])\n    int64 n = new_counter(3)\n",
    );
}
