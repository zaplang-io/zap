//! #2606: two kinds of type error are reported by sema, at the offending
//! expression, with Zap type names, instead of an unlocated ZAP6001 from
//! lowering.
//!
//! 1. A bare `None` where the expected type cannot hold `None` (ZAP4101). Under
//!    D-0014 only reference types (`str`, `bytes`, collections, plain `struct`
//!    instances, interfaces) and `Optional[T]` are nullable. A scalar (`int*`,
//!    `uint*`, `float*`, `bool`, `char`), a tier-1 enum and a `value struct` are
//!    not. Every typed position is covered: arguments (positional, keyword,
//!    variadic, method, enum method, interface method, constructor), bindings,
//!    reassignment, returns, field and element stores, collection displays,
//!    tuple fields, conditional expressions, parameter and field defaults.
//! 2. A field read, field store or method call on an `Optional[T]` value that
//!    was not unwrapped (ZAP4102). The `Optional` enum's own methods
//!    (`unwrap`, `unwrap_or`, `is_some`, ...) stay callable, and narrowing
//!    (`if p is not None:`, #2175) and `match` still reach the payload.
//!
//! Passing `None` to a non-`Optional` reference type stays accepted (D-0014,
//! #2562) and raises `NullReferenceError` on dereference (#1489). ADR
//! `decisions/lang/2606-none-non-nullable-sema.md`. Host-only.

use zapc_sema::check_str;

#[track_caller]
fn sema_errors(src: &str) -> Vec<(String, String, usize)> {
    let (terrs, perrs, lerrs) = check_str(src);
    assert!(lerrs.is_empty(), "unexpected lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "unexpected parse errors: {perrs:?}");
    terrs
        .into_iter()
        .map(|e| (e.code.to_string(), e.message, e.span.start as usize))
        .collect()
}

/// Byte offset of the `nth` (0-based) occurrence of `needle` in `src`.
#[track_caller]
fn offset_of(src: &str, needle: &str, nth: usize) -> usize {
    src.match_indices(needle)
        .nth(nth)
        .unwrap_or_else(|| panic!("`{needle}` #{nth} not in source:\n{src}"))
        .0
}

/// Assert exactly one error, with `code`, located at the `nth` `needle`, whose
/// message contains every fragment in `parts`.
#[track_caller]
fn assert_one_at(src: &str, code: &str, needle: &str, nth: usize, parts: &[&str]) {
    let errs = sema_errors(src);
    let want = offset_of(src, needle, nth);
    assert_eq!(
        errs.len(),
        1,
        "expected exactly one {code} at `{needle}` #{nth}, got {errs:#?}\n{src}"
    );
    let (c, msg, at) = &errs[0];
    assert_eq!(c, code, "wrong code: {msg}\n{src}");
    assert_eq!(*at, want, "wrong span for {msg}\n{src}");
    for p in parts {
        assert!(msg.contains(p), "message `{msg}` lacks `{p}`\n{src}");
    }
}

/// `None` into a non-nullable type: ZAP4101 at the `nth` `None` literal.
#[track_caller]
fn rejects_none(src: &str, nth: usize, ty: &str) {
    assert_one_at(
        src,
        "ZAP4101",
        "None",
        nth,
        &[&format!("`{ty}`"), "cannot be None"],
    );
}

#[track_caller]
fn accepts(src: &str) {
    let errs = sema_errors(src);
    assert!(errs.is_empty(), "expected no errors, got {errs:#?}\n{src}");
}

const FIXTURES: &str = "enum Color:
    Red
    Green

value struct V:
    int64 n

struct S:
    int64 n
    str label

    def set_n(self, int64 n):
        self.n = n

interface Sink:
    def put(self, int64 n)

struct Buf:
    list[int64] items

    def put(self, int64 n):
        self.items.append(n)

enum Shape:
    Circle(int64 r)
    Unit

    def scaled(self, int64 k) -> int64:
        return k

def take_i(int64 n) -> int64:
    return n

def take_b(bool b) -> bool:
    return b

def take_f(float64 x) -> float64:
    return x

def take_c(char c) -> char:
    return c

def take_u8(uint8 n) -> uint8:
    return n

def take_color(Color c) -> int64:
    return 0

def take_v(V v) -> int64:
    return v.n

def take_many(int64... xs) -> int64:
    return 0

";

/// A program: the fixtures, then `main` running `body` (indented 4 spaces).
fn prog(body: &str) -> String {
    let mut s = String::from(FIXTURES);
    s.push_str("def main():\n");
    for line in body.lines() {
        s.push_str("    ");
        s.push_str(line);
        s.push('\n');
    }
    s
}

// ---- Part 1: arguments ----------------------------------------------------

#[test]
fn none_positional_arg_to_int64() {
    rejects_none(&prog("print(take_i(None))"), 0, "int64");
}

#[test]
fn none_positional_arg_to_bool() {
    rejects_none(&prog("print(take_b(None))"), 0, "bool");
}

#[test]
fn none_positional_arg_to_float64() {
    rejects_none(&prog("print(take_f(None))"), 0, "float64");
}

#[test]
fn none_positional_arg_to_char() {
    rejects_none(&prog("print(take_c(None))"), 0, "char");
}

#[test]
fn none_positional_arg_to_uint8() {
    rejects_none(&prog("print(take_u8(None))"), 0, "uint8");
}

#[test]
fn none_arg_to_tier1_enum() {
    rejects_none(&prog("print(take_color(None))"), 0, "Color");
}

#[test]
fn none_arg_to_value_struct() {
    rejects_none(&prog("print(take_v(None))"), 0, "V");
}

#[test]
fn none_keyword_arg_to_int64() {
    rejects_none(&prog("print(take_i(n=None))"), 0, "int64");
}

#[test]
fn none_variadic_arg_to_int64() {
    rejects_none(&prog("print(take_many(1, None))"), 0, "int64");
}

#[test]
fn none_struct_method_arg() {
    rejects_none(&prog("auto s = S(1, \"a\")\ns.set_n(None)"), 0, "int64");
}

#[test]
fn none_enum_method_arg() {
    rejects_none(
        &prog("auto sh = Shape.Unit\nprint(sh.scaled(None))"),
        0,
        "int64",
    );
}

#[test]
fn none_interface_method_arg() {
    rejects_none(&prog("Sink k = Buf([])\nk.put(None)"), 0, "int64");
}

#[test]
fn none_constructor_positional_field() {
    rejects_none(&prog("auto s = S(None, \"a\")\nprint(s.n)"), 0, "int64");
}

#[test]
fn none_constructor_keyword_field() {
    rejects_none(
        &prog("auto s = S(n=None, label=\"a\")\nprint(s.n)"),
        0,
        "int64",
    );
}

#[test]
fn none_value_struct_constructor_field() {
    rejects_none(&prog("auto v = V(None)\nprint(v.n)"), 0, "int64");
}

// ---- Part 1: bindings, returns, stores ------------------------------------

#[test]
fn none_local_binding_int64() {
    rejects_none(&prog("int64 x = None\nprint(x)"), 0, "int64");
}

#[test]
fn none_local_binding_value_struct() {
    rejects_none(&prog("V v = None\nprint(v.n)"), 0, "V");
}

#[test]
fn none_local_binding_tier1_enum() {
    rejects_none(&prog("Color c = None\nprint(c == Color.Red)"), 0, "Color");
}

#[test]
fn none_reassign_int64() {
    rejects_none(&prog("int64 x = 1\nx = None\nprint(x)"), 0, "int64");
}

#[test]
fn none_chained_assign_int64() {
    rejects_none(
        &prog("int64 a = 1\nint64 b = 2\na = b = None\nprint(a + b)"),
        0,
        "int64",
    );
}

#[test]
fn none_return_int64() {
    let src =
        format!("{FIXTURES}def f() -> int64:\n    return None\n\ndef main():\n    print(f())\n");
    rejects_none(&src, 0, "int64");
}

#[test]
fn none_return_bool() {
    let src =
        format!("{FIXTURES}def f() -> bool:\n    return None\n\ndef main():\n    print(f())\n");
    rejects_none(&src, 0, "bool");
}

#[test]
fn none_field_store_int64() {
    rejects_none(&prog("auto s = S(1, \"a\")\ns.n = None"), 0, "int64");
}

#[test]
fn none_index_store_list_int64() {
    rejects_none(&prog("list[int64] xs = [1, 2]\nxs[0] = None"), 0, "int64");
}

#[test]
fn none_list_append_int64() {
    rejects_none(&prog("list[int64] xs = [1]\nxs.append(None)"), 0, "int64");
}

#[test]
fn none_dict_store_value_int64() {
    rejects_none(
        &prog("dict[str, int64] d = {}\nd[\"a\"] = None"),
        0,
        "int64",
    );
}

// ---- Part 1: collection displays, tuples, conditionals ---------------------

#[test]
fn none_list_display_element() {
    rejects_none(&prog("list[int64] xs = [1, None]\nprint(xs)"), 0, "int64");
}

#[test]
fn none_nested_list_display_element() {
    rejects_none(
        &prog("list[list[int64]] xs = [[1], [None]]\nprint(xs)"),
        0,
        "int64",
    );
}

#[test]
fn none_set_display_element() {
    rejects_none(&prog("set[int64] s = {1, None}\nprint(s)"), 0, "int64");
}

#[test]
fn none_dict_display_value() {
    rejects_none(
        &prog("dict[str, int64] d = {\"a\": None}\nprint(d)"),
        0,
        "int64",
    );
}

#[test]
fn none_dict_display_key() {
    rejects_none(
        &prog("dict[int64, str] d = {None: \"a\"}\nprint(d)"),
        0,
        "int64",
    );
}

#[test]
fn none_tuple_display_field() {
    rejects_none(
        &prog("(int64, str) t = (None, \"a\")\nprint(t)"),
        0,
        "int64",
    );
}

#[test]
fn none_list_display_as_argument() {
    let src = format!(
        "{FIXTURES}def total(list[int64] xs) -> int64:\n    return 0\n\ndef main():\n    print(total([1, None]))\n"
    );
    rejects_none(&src, 0, "int64");
}

#[test]
fn none_returned_in_list_display() {
    let src = format!(
        "{FIXTURES}def f() -> list[bool]:\n    return [True, None]\n\ndef main():\n    print(f())\n"
    );
    rejects_none(&src, 0, "bool");
}

#[test]
fn none_conditional_branch_into_int64() {
    rejects_none(
        &prog("bool c = True\nint64 x = 1 if c else None\nprint(x)"),
        0,
        "int64",
    );
}

#[test]
fn none_conditional_then_branch_into_int64() {
    rejects_none(
        &prog("bool c = True\nint64 x = None if c else 1\nprint(x)"),
        0,
        "int64",
    );
}

#[test]
fn none_optional_payload_display_element() {
    // The display is the payload of an `Optional`: its elements are still
    // checked against the payload's element type.
    rejects_none(
        &prog("Optional[list[int64]] xs = [1, None]\nprint(xs)"),
        0,
        "int64",
    );
}

// ---- Part 1: defaults and module scope -------------------------------------

#[test]
fn none_param_default_int64() {
    let src = format!(
        "{FIXTURES}def f(int64 n = None) -> int64:\n    return n\n\ndef main():\n    print(f())\n"
    );
    rejects_none(&src, 0, "int64");
}

#[test]
fn none_method_param_default_int64() {
    let src = format!(
        "{FIXTURES}struct T:\n    int64 n\n\n    def bump(self, int64 k = None) -> int64:\n        return k\n\ndef main():\n    print(T(1).bump())\n"
    );
    rejects_none(&src, 0, "int64");
}

#[test]
fn none_struct_field_default_int64() {
    let src = format!("{FIXTURES}struct D:\n    int64 n = None\n\ndef main():\n    print(D().n)\n");
    rejects_none(&src, 0, "int64");
}

#[test]
fn none_module_binding_int64() {
    let src = format!("{FIXTURES}int64 LIMIT = None\n\ndef main():\n    print(LIMIT)\n");
    rejects_none(&src, 0, "int64");
}

// ---- Part 1: message shape -------------------------------------------------

#[test]
fn none_message_names_zap_type_and_optional_fix() {
    let src = prog("print(take_i(None))");
    assert_one_at(
        &src,
        "ZAP4101",
        "None",
        0,
        &["`int64` cannot be None", "Optional[int64]"],
    );
    let errs = sema_errors(&src);
    assert!(
        !errs[0].1.contains("i64`") && !errs[0].1.contains("`i1"),
        "message leaks an IR type name: {}",
        errs[0].1
    );
}

#[test]
fn none_value_struct_message_names_value_struct() {
    let src = prog("print(take_v(None))");
    assert_one_at(&src, "ZAP4101", "None", 0, &["value struct", "Optional[V]"]);
}

// ---- Part 1: positive guards (must keep compiling) --------------------------

#[test]
fn none_into_optional_scalar_everywhere_is_accepted() {
    accepts(&format!(
        "{FIXTURES}struct O:\n    Optional[int64] n\n\ndef f(Optional[int64] n = None) -> Optional[int64]:\n    return None\n\ndef main():\n    Optional[int64] a = None\n    a = None\n    auto o = O(None)\n    o.n = None\n    list[Optional[int64]] xs = [1, None]\n    xs.append(None)\n    xs[0] = None\n    dict[str, Optional[bool]] d = {{\"k\": None}}\n    (Optional[int64], str) t = (None, \"a\")\n    print(f(None))\n    print(f(n=None))\n    print(a, o.n, xs, d, t)\n"
    ));
}

#[test]
fn none_into_reference_types_is_accepted() {
    // D-0014: reference types are nullable without `Optional`.
    accepts(&format!(
        "{FIXTURES}def take_s(str s) -> int64:\n    return 0\n\ndef take_l(list[int64] xs) -> int64:\n    return 0\n\ndef take_struct(S s) -> int64:\n    return 0\n\ndef take_sink(Sink k) -> int64:\n    return 0\n\ndef main():\n    print(take_s(None))\n    print(take_l(None))\n    print(take_struct(None))\n    print(take_sink(None))\n    str s = None\n    list[S] ss = [None]\n    print(s, ss)\n"
    ));
}

#[test]
fn none_into_nested_optional_is_accepted() {
    accepts(&prog(
        "Optional[Optional[int64]] a = None\nOptional[list[Optional[int64]]] b = [None, 1]\nprint(a, b)",
    ));
}

#[test]
fn none_conditional_into_optional_is_accepted() {
    accepts(&prog(
        "bool c = True\nOptional[int64] x = 1 if c else None\nprint(x)",
    ));
}

#[test]
fn none_equality_check_on_scalar_keeps_zap4074() {
    // `== None` on a never-None value keeps its own diagnostic (not ZAP4101).
    let errs = sema_errors(&prog("int64 x = 1\nprint(x == None)"));
    assert!(
        errs.iter().any(|(c, _, _)| c == "ZAP4074") && !errs.iter().any(|(c, _, _)| c == "ZAP4101"),
        "{errs:#?}"
    );
}

// ---- Part 2: member access on an Optional -----------------------------------

const OPT_FIXTURES: &str = "struct P:
    str name

    def hi(self) -> str:
        return self.name

";

fn opt_prog(body: &str) -> String {
    let mut s = String::from(OPT_FIXTURES);
    s.push_str("def main():\n    Optional[P] p = P(\"x\")\n");
    for line in body.lines() {
        s.push_str("    ");
        s.push_str(line);
        s.push('\n');
    }
    s
}

#[test]
fn optional_field_read_is_rejected() {
    let src = opt_prog("print(p.name)");
    assert_one_at(
        &src,
        "ZAP4102",
        "name)",
        0,
        &["Optional[P]", "'name'", "unwrap"],
    );
}

#[test]
fn optional_field_read_from_parameter_is_rejected() {
    let src = format!(
        "{OPT_FIXTURES}def f(Optional[P] p) -> str:\n    return p.name\n\ndef main():\n    print(f(None))\n"
    );
    assert_one_at(&src, "ZAP4102", "name\n", 2, &["Optional[P]", "'name'"]);
}

#[test]
fn optional_field_store_is_rejected() {
    let src = opt_prog("p.name = \"y\"");
    assert_one_at(&src, "ZAP4102", "name =", 0, &["Optional[P]", "'name'"]);
}

#[test]
fn optional_method_call_is_rejected() {
    let src = opt_prog("print(p.hi())");
    assert_one_at(
        &src,
        "ZAP4102",
        "hi())",
        0,
        &["Optional[P]", "'hi'", "unwrap"],
    );
}

#[test]
fn optional_unknown_method_call_is_rejected() {
    let src = opt_prog("print(p.nosuch())");
    assert_one_at(&src, "ZAP4102", "nosuch", 0, &["Optional[P]", "'nosuch'"]);
}

#[test]
fn optional_scalar_payload_field_read_is_rejected() {
    let src = format!("{OPT_FIXTURES}def main():\n    Optional[int64] o = 3\n    print(o.real)\n");
    assert_one_at(&src, "ZAP4102", "real", 0, &["Optional[int64]", "'real'"]);
}

#[test]
fn optional_own_methods_stay_callable() {
    accepts(&opt_prog(
        "print(p.is_some())\nprint(p.is_none())\nprint(p.unwrap().name)\nprint(p.unwrap_or(P(\"d\")).name)\nprint(p.unwrap().hi())",
    ));
}

#[test]
fn optional_narrowed_by_is_not_none_reaches_payload() {
    accepts(&opt_prog(
        "if p is not None:\n    print(p.name)\n    print(p.hi())",
    ));
}

#[test]
fn optional_narrowed_by_early_return_reaches_payload() {
    let src = format!(
        "{OPT_FIXTURES}def f(Optional[P] p) -> str:\n    if p is None:\n        return \"\"\n    return p.name\n\ndef main():\n    print(f(None))\n"
    );
    accepts(&src);
}

#[test]
fn optional_match_binding_reaches_payload() {
    accepts(&opt_prog("match p:\n    case Some(v):\n        print(v.name)\n    case None:\n        print(\"none\")"));
}

#[test]
fn plain_reference_field_read_is_accepted() {
    // A non-Optional reference that may hold None keeps compiling (D-0014); it
    // raises NullReferenceError at run time (#1489).
    accepts(&format!(
        "{OPT_FIXTURES}def f(P p) -> str:\n    return p.name\n\ndef main():\n    print(f(None))\n"
    ));
}

// ---- Part 1: enum variant payloads -----------------------------------------

#[test]
fn none_enum_variant_positional_payload() {
    rejects_none(
        &prog("auto sh = Shape.Circle(None)\nprint(sh.scaled(1))"),
        0,
        "int64",
    );
}

#[test]
fn none_enum_variant_keyword_payload() {
    rejects_none(
        &prog("auto sh = Shape.Circle(r=None)\nprint(sh.scaled(1))"),
        0,
        "int64",
    );
}

#[test]
fn none_explicit_optional_some_scalar_payload() {
    rejects_none(
        &prog("auto o = Optional[int64].Some(None)\nprint(o)"),
        0,
        "int64",
    );
}

#[test]
fn none_optional_some_against_expected_scalar_payload() {
    rejects_none(
        &prog("Optional[int64] o = Optional.Some(None)\nprint(o)"),
        0,
        "int64",
    );
}

#[test]
fn none_generic_enum_explicit_payload() {
    let src = format!(
        "{FIXTURES}enum Box[T]:\n    Full(T v)\n    Empty\n\ndef main():\n    auto b = Box[bool].Full(None)\n    print(b)\n"
    );
    rejects_none(&src, 0, "bool");
}

#[test]
fn none_in_some_of_nested_optional_is_accepted() {
    // `Some(None)` of an `Optional[Optional[T]]` is a real value (#2568).
    accepts(&prog(
        "Optional[Optional[int64]] o = Optional.Some(None)\nauto p = Optional[Optional[int64]].Some(None)\nprint(o, p)",
    ));
}

#[test]
fn none_variant_payload_of_reference_type_is_accepted() {
    accepts(&format!(
        "{FIXTURES}enum Msg:\n    Text(str body)\n    Empty\n\ndef main():\n    auto m = Msg.Text(None)\n    auto o = Optional[str].Some(None)\n    print(m, o)\n"
    ));
}
