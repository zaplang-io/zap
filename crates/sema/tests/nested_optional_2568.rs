//! The sema half of #2568: which values sema admits into a nested `Optional`.
//! Lowering (`crates/ir/tests/nested_optional_wrap_2568.rs`) builds exactly the
//! set admitted here, so the two phases agree:
//!
//! * a **bare** payload `T` is admitted into `Optional[Optional[T]]` (and any
//!   deeper nesting) in every type-contextual position, by the recursive #1265
//!   lift; lowering wraps it `Some(Some(T))`;
//! * a literal `None` is the outermost `None`;
//! * an explicitly built value of the exact nested type
//!   (`Optional.Some(Optional.Some(x))`) is admitted as is;
//! * a user's own `Optional[T]` value is **not** re-wrapped into
//!   `Optional[Optional[T]]` (#1452): it is rejected at its own span, with source
//!   type names;
//! * a bare value that does not coerce to the innermost payload is rejected
//!   (#2468).
//!
//! Host-only sema checks.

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

#[track_caller]
fn assert_ok(src: &str) {
    let errs = sema_errors(src);
    assert!(errs.is_empty(), "expected no sema errors, got: {errs:?}");
}

/// An error `code` whose message names both `found` and `want`, located at the
/// first occurrence of `at`, and no mangled (`$`) names anywhere.
#[track_caller]
fn assert_rejected(src: &str, code: &str, found: &str, want: &str, at: &str) {
    let errs = sema_errors(src);
    let start = src.find(at).expect("anchor");
    assert!(
        errs.iter()
            .any(|(c, m, s)| c == code && m.contains(found) && m.contains(want) && *s == start),
        "expected {code} naming {found} / {want} at {at:?}, got: {errs:?}"
    );
    assert!(
        errs.iter().all(|(_, m, _)| !m.contains('$')),
        "no mangled names in sema diagnostics: {errs:?}"
    );
}

const IFACE: &str = "\
interface Reading:
    def read(self) -> int64

struct R:
    int64 n

    def read(self) -> int64:
        return self.n

";

// ----- admitted: a bare payload, every position -----

#[test]
fn issue_repro_is_accepted() {
    assert_ok(&format!(
        "{IFACE}\
def nested_int(Optional[Optional[int64]] v = None):
    pass

def nested_fn(Optional[Optional[fn(str) -> int64]] cb = None):
    pass

def good(str s) -> int64:
    return len(s)

def nested_iface(Reading r) -> Optional[Optional[Reading]]:
    return Optional.Some(Optional.Some(r))

def main():
    nested_int(5)
    Optional[Optional[int64]] x = 5
    nested_fn(good)
    print(x.is_some())
"
    ));
}

#[test]
fn bare_payload_in_every_position() {
    assert_ok(
        "\
struct Box:
    Optional[Optional[int64]] v

def f(Optional[Optional[int64]] v = 5) -> Optional[Optional[int64]]:
    return 6

def main():
    f(7)
    f(v=8)
    Optional[Optional[int64]] x = 9
    x = 10
    list[Optional[Optional[int64]]] xs = [1, None]
    xs.append(2)
    xs[0] = 3
    dict[str, Optional[Optional[int64]]] d = {\"a\": 4}
    d[\"b\"] = 5
    Box b = Box(v=6)
    b.v = 7
    print(x.is_some())
",
    );
}

#[test]
fn bare_payload_of_other_kinds() {
    assert_ok(&format!(
        "{IFACE}\
def good(str s) -> int64:
    return len(s)

def main():
    Optional[Optional[str]] s = \"hi\"
    Optional[Optional[float64]] f = 2
    Optional[Optional[fn(str) -> int64]] g = good
    Optional[Optional[Reading]] r = R(n=1)
    Optional[Optional[Optional[int64]]] t = 5
    print(s.is_some())
"
    ));
}

#[test]
fn none_and_explicit_nested_values_are_accepted() {
    assert_ok(
        "\
def main():
    Optional[Optional[int64]] a = None
    Optional[Optional[int64]] b = Optional.Some(Optional.Some(5))
    Optional[int64] inner = None
    Optional[Optional[int64]] c = Optional.Some(inner)
    Optional[Optional[int64]] d = b
    print(a.is_none())
",
    );
}

// ----- rejected: an Optional value is never re-wrapped (#1452) -----

#[test]
fn optional_binding_into_nested_binding_rejected() {
    let src = "\
def main():
    Optional[int64] a = 5
    Optional[Optional[int64]] x = a
";
    assert_rejected(
        src,
        "ZAP4001",
        "Optional[int64]",
        "Optional[Optional[int64]]",
        "a\n",
    );
}

#[test]
fn optional_argument_into_nested_parameter_rejected() {
    let src = "\
def f(Optional[Optional[int64]] v):
    pass

def main():
    Optional[int64] a = None
    f(a)
";
    assert_rejected(
        src,
        "ZAP4021",
        "Optional[int64]",
        "Optional[Optional[int64]]",
        "a)",
    );
}

#[test]
fn optional_return_into_nested_return_rejected() {
    let src = "\
def f(Optional[int64] a) -> Optional[Optional[int64]]:
    return a
";
    assert_rejected(
        src,
        "ZAP4003",
        "Optional[int64]",
        "Optional[Optional[int64]]",
        "a\n",
    );
}

#[test]
fn explicit_single_some_into_nested_binding_rejected() {
    let src = "\
def main():
    Optional[Optional[int64]] x = Optional.Some(5)
";
    assert_rejected(
        src,
        "ZAP4001",
        "Optional[int64]",
        "Optional[Optional[int64]]",
        "Optional.Some(5)",
    );
}

#[test]
fn optional_into_triple_rejected() {
    let src = "\
def main():
    Optional[int64] a = 3
    Optional[Optional[Optional[int64]]] y = a
";
    assert_rejected(
        src,
        "ZAP4001",
        "Optional[int64]",
        "Optional[Optional[Optional[int64]]]",
        "a\n",
    );
}

#[test]
fn doubly_optional_into_triple_rejected() {
    let src = "\
def main():
    Optional[Optional[int64]] a = 3
    Optional[Optional[Optional[int64]]] y = a
";
    assert_rejected(
        src,
        "ZAP4001",
        "Optional[Optional[int64]]",
        "Optional[Optional[Optional[int64]]]",
        "a\n",
    );
}

// ----- rejected: a bare value that does not fit the innermost payload -----

#[test]
fn str_into_nested_int_rejected() {
    let src = "\
def main():
    Optional[Optional[int64]] x = \"s\"
";
    assert_rejected(src, "ZAP4001", "str", "Optional[Optional[int64]]", "\"s\"");
}

#[test]
fn mismatched_optional_payload_into_nested_rejected() {
    let src = "\
def main():
    Optional[str] a = \"s\"
    Optional[Optional[int64]] x = a
";
    assert_rejected(
        src,
        "ZAP4001",
        "Optional[str]",
        "Optional[Optional[int64]]",
        "a\n",
    );
}

#[test]
fn str_into_nested_int_parameter_rejected() {
    let src = "\
def f(Optional[Optional[int64]] v = None):
    pass

def main():
    f(\"s\")
";
    assert_rejected(src, "ZAP4021", "str", "Optional[Optional[int64]]", "\"s\")");
}
