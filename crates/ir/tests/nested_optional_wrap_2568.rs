//! Implicit wrapping of a bare payload into a *nested* `Optional` (#2568).
//!
//! Sema admits a bare `T` wherever an `Optional[Optional[T]]` (or any deeper
//! nesting) is expected: the #1265 bare-payload lift is recursive
//! (`coercible(T, Optional[P])` asks `coercible(T, P)`). Lowering used to build
//! only the innermost `Some`, then reject the result at the outer layer with a
//! spanless `ZAP4001` that printed mangled names (`Optional$Optional$int64`).
//! Now lowering wraps as many layers as the target needs, in every
//! type-contextual position, and the implicit wrap allocates exactly what the
//! spelled-out `Optional.Some(Optional.Some(...))` does.
//!
//! Only a *bare* payload is wrapped. A user's own `Optional[T]` value is never
//! re-wrapped into `Some(Some(..))`: sema rejects it (#1452), and the lowering
//! backstop still rejects it, now with a span and source type names.
//!
//! Also pinned: an `Optional` value is never treated as a concrete implementer
//! of an interface payload. Before the fix, `Optional.Some(a)` with
//! `a: Optional[I]` lowered against `Optional[Optional[I]]` was `ifacemake`'d
//! into an `I` fat pointer inside the recursion.
//!
//! Host-only (`lower_module`); runtime values are in the
//! `nested_optional_wrap_2568` golden.

use zapc_ir::lower_module;
use zapc_syntax::parser::parse_str;

fn lower_ok(src: &str) -> String {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
    let (module, errs) = lower_module(&ast);
    assert!(errs.is_empty(), "lower errors: {errs:?}");
    format!("{module}")
}

/// Lower `src`, expecting exactly the #1407 payload-mismatch backstop. Returns
/// the error's message and span start.
fn lower_payload_mismatch(src: &str) -> (String, usize) {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
    let (_module, errs) = lower_module(&ast);
    let e = errs
        .iter()
        .find(|e| e.message.contains("different payload type"))
        .unwrap_or_else(|| panic!("expected the Optional payload-mismatch error, got: {errs:?}"));
    assert_eq!(e.code, zapc_diag::ErrorCode::ZAP4001);
    let span = e
        .span
        .unwrap_or_else(|| panic!("the payload-mismatch error must carry a span: {e:?}"));
    (e.message.clone(), span.start as usize)
}

/// The text of `func @<name>(...)` up to its closing brace.
fn func_body<'a>(zir: &'a str, name: &str) -> &'a str {
    let head = format!("func @{name}(");
    let start = zir
        .find(&head)
        .unwrap_or_else(|| panic!("no {head} in:\n{zir}"));
    let rest = &zir[start..];
    let end = rest.find("\n}").map(|i| i + 2).unwrap_or(rest.len());
    &rest[..end]
}

/// Optional allocations in a function: a heap `structnew` or a stack-promoted
/// `stackstruct` (escape analysis may promote the outermost layer).
fn allocs(body: &str) -> usize {
    body.matches("structnew").count() + body.matches("stackstruct").count()
}

const IFACE: &str = "interface Reading:\n\
    \x20   def read(self) -> int64\n\
    struct R:\n\
    \x20   int64 n\n\
    \x20   def read(self) -> int64:\n\
    \x20       return self.n\n";

// ---------------------------------------------------------------------------
// Every type-contextual position lowers a bare payload into a nested Optional.
// ---------------------------------------------------------------------------

#[test]
fn issue_repro_all_three_forms_lower() {
    // The issue's exact program: a default-`None` int parameter given `5`, a
    // typed binding, a fn-typed parameter given a function, and an interface
    // value returned through an explicit double `Some`.
    lower_ok(&format!(
        "{IFACE}\
        def nested_int(Optional[Optional[int64]] v = None):\n\
        \x20   pass\n\
        def nested_fn(Optional[Optional[fn(str) -> int64]] cb = None):\n\
        \x20   pass\n\
        def good(str s) -> int64:\n\
        \x20   return len(s)\n\
        def nested_iface(Reading r) -> Optional[Optional[Reading]]:\n\
        \x20   return Optional.Some(Optional.Some(r))\n\
        def main():\n\
        \x20   nested_int(5)\n\
        \x20   Optional[Optional[int64]] x = 5\n\
        \x20   nested_fn(good)\n\
        \x20   print(x.is_some())\n"
    ));
}

#[test]
fn positional_argument() {
    lower_ok(
        "def f(Optional[Optional[int64]] v):\n\
        \x20   print(v.is_some())\n\
        def main():\n\
        \x20   f(5)\n",
    );
}

#[test]
fn keyword_argument() {
    lower_ok(
        "def f(Optional[Optional[int64]] v = None):\n\
        \x20   print(v.is_some())\n\
        def main():\n\
        \x20   f(v=5)\n",
    );
}

#[test]
fn parameter_default() {
    lower_ok(
        "def f(Optional[Optional[int64]] v = 5):\n\
        \x20   print(v.is_some())\n\
        def main():\n\
        \x20   f()\n",
    );
}

#[test]
fn typed_binding_and_reassignment() {
    lower_ok(
        "def main():\n\
        \x20   Optional[Optional[int64]] x = 5\n\
        \x20   x = 6\n\
        \x20   x = None\n\
        \x20   print(x.is_some())\n",
    );
}

#[test]
fn return_value() {
    lower_ok(
        "def f() -> Optional[Optional[int64]]:\n\
        \x20   return 5\n\
        def main():\n\
        \x20   print(f().is_some())\n",
    );
}

#[test]
fn list_literal_element_and_append() {
    lower_ok(
        "def main():\n\
        \x20   list[Optional[Optional[int64]]] xs = [5, None]\n\
        \x20   xs.append(6)\n\
        \x20   xs[0] = 7\n\
        \x20   print(len(xs))\n",
    );
}

#[test]
fn dict_literal_value_and_key_assignment() {
    lower_ok(
        "def main():\n\
        \x20   dict[str, Optional[Optional[int64]]] d = {\"a\": 5}\n\
        \x20   d[\"b\"] = 6\n\
        \x20   print(len(d))\n",
    );
}

#[test]
fn constructor_field_and_field_assignment() {
    lower_ok(
        "struct Box:\n\
        \x20   Optional[Optional[int64]] v\n\
        def main():\n\
        \x20   Box b = Box(v=5)\n\
        \x20   b.v = 7\n\
        \x20   print(b.v.is_some())\n",
    );
}

#[test]
fn value_struct_constructor_field() {
    lower_ok(
        "value struct Cell:\n\
        \x20   Optional[Optional[int64]] v = None\n\
        def main():\n\
        \x20   auto c = Cell(v=5)\n\
        \x20   print(c.v.is_some())\n",
    );
}

#[test]
fn str_payload() {
    lower_ok(
        "def main():\n\
        \x20   Optional[Optional[str]] s = \"hi\"\n\
        \x20   print(s.is_some())\n",
    );
}

#[test]
fn numeric_widening_payload() {
    // An int literal into a nested float payload: the innermost frame applies
    // the numeric coercion, the outer frames wrap.
    lower_ok(
        "def main():\n\
        \x20   Optional[Optional[float64]] f = 2\n\
        \x20   Optional[Optional[int32]] n = 3\n\
        \x20   print(f.is_some())\n\
        \x20   print(n.is_some())\n",
    );
}

#[test]
fn function_value_payload() {
    lower_ok(
        "def good(str s) -> int64:\n\
        \x20   return len(s)\n\
        def f(Optional[Optional[fn(str) -> int64]] cb = None):\n\
        \x20   print(cb.is_some())\n\
        def main():\n\
        \x20   f(good)\n\
        \x20   Optional[Optional[fn(str) -> int64]] g = good\n\
        \x20   print(g.is_some())\n",
    );
}

#[test]
fn interface_payload_from_concrete_struct() {
    lower_ok(&format!(
        "{IFACE}\
        def g(Optional[Optional[Reading]] r = None):\n\
        \x20   print(r.is_some())\n\
        def main():\n\
        \x20   g(R(n=1))\n\
        \x20   Optional[Optional[Reading]] b = R(n=2)\n\
        \x20   print(b.is_some())\n"
    ));
}

#[test]
fn triple_nesting() {
    lower_ok(
        "def f(Optional[Optional[Optional[int64]]] v):\n\
        \x20   print(v.is_some())\n\
        def main():\n\
        \x20   Optional[Optional[Optional[int64]]] x = 5\n\
        \x20   f(6)\n\
        \x20   print(x.is_some())\n",
    );
}

// ---------------------------------------------------------------------------
// Structure: the implicit wrap allocates exactly what the explicit form does.
// ---------------------------------------------------------------------------

#[test]
fn implicit_double_wrap_matches_explicit_double_some() {
    let auto = lower_ok(
        "def main():\n\
        \x20   Optional[Optional[int64]] x = 5\n\
        \x20   print(x.is_some())\n",
    );
    let explicit = lower_ok(
        "def main():\n\
        \x20   Optional[Optional[int64]] x = Optional.Some(Optional.Some(5))\n\
        \x20   print(x.is_some())\n",
    );
    let (a, e) = (func_body(&auto, "main"), func_body(&explicit, "main"));
    assert_eq!(
        allocs(a),
        allocs(e),
        "implicit Some(Some(5)) must allocate like the explicit form\nauto:\n{a}\nexplicit:\n{e}"
    );
    assert!(allocs(a) >= 2, "two Optional layers must be built:\n{a}");
}

#[test]
fn implicit_triple_wrap_builds_three_layers() {
    let double = lower_ok(
        "def main():\n\
        \x20   Optional[Optional[int64]] x = 5\n\
        \x20   print(x.is_some())\n",
    );
    let triple = lower_ok(
        "def main():\n\
        \x20   Optional[Optional[Optional[int64]]] x = 5\n\
        \x20   print(x.is_some())\n",
    );
    let (d, t) = (func_body(&double, "main"), func_body(&triple, "main"));
    assert_eq!(
        allocs(t),
        allocs(d) + 1,
        "a third layer is one more Some\ndouble:\n{d}\ntriple:\n{t}"
    );
}

#[test]
fn implicit_return_wrap_matches_explicit() {
    let auto = lower_ok(
        "def f() -> Optional[Optional[int64]]:\n\
        \x20   return 5\n\
        def main():\n\
        \x20   print(f().is_some())\n",
    );
    let explicit = lower_ok(
        "def f() -> Optional[Optional[int64]]:\n\
        \x20   return Optional.Some(Optional.Some(5))\n\
        def main():\n\
        \x20   print(f().is_some())\n",
    );
    let (a, e) = (func_body(&auto, "f"), func_body(&explicit, "f"));
    assert_eq!(allocs(a), allocs(e), "auto:\n{a}\nexplicit:\n{e}");
    assert!(allocs(a) >= 2, "{a}");
}

#[test]
fn bare_none_into_nested_optional_is_the_outer_none() {
    // A literal `None` stays the outermost `None` (#1075): no `Some` is built.
    let zir = lower_ok(
        "def main():\n\
        \x20   Optional[Optional[int64]] x = None\n\
        \x20   print(x.is_none())\n",
    );
    let some = lower_ok(
        "def main():\n\
        \x20   Optional[Optional[int64]] x = 5\n\
        \x20   print(x.is_none())\n",
    );
    let (n, s) = (func_body(&zir, "main"), func_body(&some, "main"));
    assert!(
        allocs(n) < allocs(s),
        "None must not build Some layers\nnone:\n{n}\nsome:\n{s}"
    );
}

// ---------------------------------------------------------------------------
// An Optional value is never an interface implementer (miscompile before #2568).
// ---------------------------------------------------------------------------

#[test]
fn explicit_some_of_optional_interface_is_not_boxed_as_the_interface() {
    let zir = lower_ok(&format!(
        "{IFACE}\
        def g(Optional[Reading] a) -> Optional[Optional[Reading]]:\n\
        \x20   return Optional.Some(a)\n\
        def main():\n\
        \x20   print(g(None).is_some())\n"
    ));
    let body = func_body(&zir, "g");
    assert!(
        !body.contains("ifacemake"),
        "an Optional[Optional[Reading]] must not be boxed as a Reading:\n{body}"
    );
}

#[test]
fn explicit_double_some_of_interface_lowers() {
    let zir = lower_ok(&format!(
        "{IFACE}\
        def g(Reading r) -> Optional[Optional[Reading]]:\n\
        \x20   return Optional.Some(Optional.Some(r))\n\
        def main():\n\
        \x20   print(g(R(n=1)).is_some())\n"
    ));
    let body = func_body(&zir, "g");
    assert!(
        !body.contains("ifacemake"),
        "`r` is already a Reading; nothing is re-boxed:\n{body}"
    );
}

#[test]
fn optional_interface_binding_into_nested_slot() {
    lower_ok(&format!(
        "{IFACE}\
        def main():\n\
        \x20   Optional[Reading] a = None\n\
        \x20   Optional[Optional[Reading]] b = Optional.Some(a)\n\
        \x20   print(b.is_some())\n"
    ));
}

// ---------------------------------------------------------------------------
// The backstop: a user's Optional value is never re-wrapped, and the error has
// a span and source type names.
// ---------------------------------------------------------------------------

#[test]
fn optional_value_into_nested_optional_still_rejected_with_span() {
    let src = "def main():\n\
        \x20   Optional[int64] a = 5\n\
        \x20   Optional[Optional[int64]] x = a\n\
        \x20   print(x.is_some())\n";
    let (msg, start) = lower_payload_mismatch(src);
    assert!(
        msg.contains("`Optional[int64]`") && msg.contains("`Optional[Optional[int64]]`"),
        "source type names expected: {msg}"
    );
    assert!(!msg.contains('$'), "no mangled names: {msg}");
    assert_eq!(
        start,
        src.find("a\n    print").unwrap(),
        "span at the value"
    );
}

#[test]
fn optional_value_into_triple_optional_still_rejected() {
    let src = "def main():\n\
        \x20   Optional[int64] a = 5\n\
        \x20   Optional[Optional[Optional[int64]]] x = a\n\
        \x20   print(x.is_some())\n";
    let (msg, _) = lower_payload_mismatch(src);
    assert!(
        msg.contains("`Optional[Optional[Optional[int64]]]`"),
        "{msg}"
    );
}

#[test]
fn doubly_optional_value_into_triple_optional_still_rejected() {
    let src = "def main():\n\
        \x20   Optional[Optional[int64]] a = 5\n\
        \x20   Optional[Optional[Optional[int64]]] x = a\n\
        \x20   print(x.is_some())\n";
    let (msg, _) = lower_payload_mismatch(src);
    assert!(msg.contains("`Optional[Optional[int64]]`"), "{msg}");
}

#[test]
fn optional_argument_into_nested_parameter_still_rejected() {
    let src = "def f(Optional[Optional[int64]] v):\n\
        \x20   print(v.is_some())\n\
        def main():\n\
        \x20   Optional[int64] a = None\n\
        \x20   f(a)\n";
    let (_, start) = lower_payload_mismatch(src);
    assert_eq!(start, src.find("a)").unwrap());
}

#[test]
fn optional_return_into_nested_return_still_rejected() {
    let src = "def f(Optional[int64] a) -> Optional[Optional[int64]]:\n\
        \x20   return a\n\
        def main():\n\
        \x20   print(f(None).is_some())\n";
    lower_payload_mismatch(src);
}

#[test]
fn optional_element_into_nested_list_still_rejected() {
    let src = "def main():\n\
        \x20   Optional[int64] a = 5\n\
        \x20   list[Optional[Optional[int64]]] xs = [a]\n\
        \x20   print(len(xs))\n";
    lower_payload_mismatch(src);
}

#[test]
fn explicit_single_some_into_nested_optional_still_rejected() {
    // `Optional.Some(5)` is a user-built `Optional[int64]`, not a bare payload.
    let src = "def main():\n\
        \x20   Optional[Optional[int64]] x = Optional.Some(5)\n\
        \x20   print(x.is_some())\n";
    let (msg, start) = lower_payload_mismatch(src);
    assert!(!msg.contains('$'), "{msg}");
    assert_eq!(start, src.find("Optional.Some").unwrap());
}

#[test]
fn mismatched_optional_payload_message_is_readable() {
    // The pre-existing #1407 reject now names source types, not `Optional$str`.
    let src = "def main():\n\
        \x20   str s = \"hi\"\n\
        \x20   Optional[int64] x = Optional.Some(s)\n\
        \x20   print(x.is_some())\n";
    let (msg, start) = lower_payload_mismatch(src);
    assert!(
        msg.contains("`Optional[str]`") && msg.contains("`Optional[int64]`"),
        "{msg}"
    );
    assert_eq!(start, src.find("Optional.Some").unwrap());
}
