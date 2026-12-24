//! #2467: a value of one generic struct instance, or a value whose type sema
//! saw only through an erased type parameter, never reaches a slot of a
//! different representation unconverted. Before #2467 a generic struct method
//! result or field read was untyped in sema, and lowering stored it wherever it
//! went: `str s = b.get()` for a `Box[int64]` stored the `i64` into a `str`
//! slot, `Box[str] b = Box[int64](v=1)` and `concurrent.Future[str] f =
//! ex.submit(lambda: 7)` stored one instance in another's slot, and
//! `Box[float64] c = Box(1)` built a `Box[int64]` for a `Box[float64]` binding.
//!
//! Now:
//! * every typed coercion site rejects a representation change (a scalar into a
//!   pointer slot or back, one generic instance into another) and a
//!   generic-instance field read is checked like a specialized method result,
//!   each with a located ZAP4001 / ZAP4021 naming both types in source spelling;
//! * `coerce` itself records any representation-changing pass-through, which
//!   the enclosing statement reports (the backstop behind every other site);
//! * a bare generic constructor takes its type arguments from the annotation
//!   it flows into.
//!
//! Host-only (parse + mono + lower, no LLVM).

use zapc_ir::lower_module;
use zapc_syntax::parser::parse_str;

struct Diag {
    code: String,
    message: String,
    start: Option<usize>,
}

#[track_caller]
fn lower_errs(src: &str) -> Vec<Diag> {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
    let (_, errs) = lower_module(&ast);
    errs.into_iter()
        .map(|e| Diag {
            code: e.code.to_string(),
            message: e.message,
            start: e.span.map(|s| s.start as usize),
        })
        .collect()
}

#[track_caller]
fn assert_ok(src: &str) {
    let errs = lower_errs(src);
    let shown: Vec<_> = errs.iter().map(|d| (&d.code, &d.message)).collect();
    assert!(
        errs.is_empty(),
        "expected no lowering errors, got: {shown:?}"
    );
}

/// Assert a located error `code` whose message names `found` and `want`, at
/// the first occurrence of `at` in `src`.
#[track_caller]
fn assert_rejected(src: &str, code: &str, found: &str, want: &str, at: &str) {
    let errs = lower_errs(src);
    let start = src.find(at).expect("anchor");
    let shown: Vec<_> = errs
        .iter()
        .map(|d| (&d.code, &d.message, d.start))
        .collect();
    assert!(
        errs.iter().any(|d| d.code == code
            && d.message.contains(&format!("`{found}`"))
            && d.message.contains(&format!("`{want}`"))
            && d.start == Some(start)),
        "expected {code} naming `{found}` / `{want}` at {at:?} ({start}), got: {shown:?}"
    );
}

const BOX: &str = "\
struct Box[T]:
    T v

    def get(self) -> T:
        return self.v

    def put(self, T x):
        self.v = x

struct S:
    str name

def take(str s):
    print(s)

def mk[T](T x) -> Box[T]:
    return Box[T](v=x)

";

fn main_with(body: &str) -> String {
    format!("{BOX}def main():\n    Box[int64] b = Box[int64](v=1)\n{body}")
}

// --- method results and arguments (the issue's headline cases) ---------------

#[test]
fn method_result_into_a_different_scalar_slot() {
    let src = main_with("    str s = b.get()\n    print(s)\n");
    assert_rejected(&src, "ZAP4001", "int64", "str", "b.get()\n    print");
}

#[test]
fn method_argument_of_the_wrong_type() {
    let src = main_with("    b.put(\"x\")\n");
    assert_rejected(&src, "ZAP4021", "str", "int64", "\"x\")");
}

#[test]
fn method_result_of_an_inferred_instance() {
    let src = format!("{BOX}def main():\n    auto c = mk(5)\n    str t = c.get()\n    print(t)\n");
    assert_rejected(&src, "ZAP4001", "int64", "str", "c.get()");
}

#[test]
fn method_result_passed_to_a_function() {
    let src = main_with("    take(b.get())\n");
    assert_rejected(&src, "ZAP4021", "int64", "str", "b.get())");
}

// --- field reads and writes ---------------------------------------------------

#[test]
fn field_read_into_a_different_scalar_slot() {
    let src = main_with("    str s = b.v\n    print(s)\n");
    assert_rejected(&src, "ZAP4001", "int64", "str", "b.v\n");
}

#[test]
fn field_read_passed_to_a_function() {
    let src = main_with("    take(b.v)\n");
    assert_rejected(&src, "ZAP4021", "int64", "str", "b.v)");
}

#[test]
fn field_read_into_a_struct_field() {
    let src = main_with("    S st = S(name=b.v)\n    print(st.name)\n");
    assert_rejected(&src, "ZAP4001", "int64", "str", "b.v)");
}

#[test]
fn field_write_of_the_wrong_type() {
    let src = main_with("    b.v = \"x\"\n");
    assert_rejected(&src, "ZAP4001", "str", "int64", "\"x\"");
}

#[test]
fn pointer_field_read_into_a_different_pointer_slot() {
    // Both sides are pointers, so only the specialized-result check sees it.
    let src = format!("{BOX}def main():\n    Box[str] s = Box[str](v=\"x\")\n    list[int64] xs = s.v\n    print(xs)\n");
    assert_rejected(&src, "ZAP4001", "str", "list[int64]", "s.v\n");
}

#[test]
fn field_read_in_a_collection_literal_is_rejected() {
    let errs = lower_errs(&main_with("    list[str] xs = [b.v]\n    print(xs)\n"));
    assert!(!errs.is_empty(), "list literal mixing int64 into list[str]");
    let errs = lower_errs(&main_with(
        "    dict[str, str] d = {\"k\": b.v}\n    print(d)\n",
    ));
    assert!(
        !errs.is_empty(),
        "dict literal mixing int64 into dict[str, str]"
    );
}

#[test]
fn conditional_expression_arms_of_different_representations() {
    // The arms of `a if c else b` merge through one slot typed by the first
    // arm; a second arm of another representation is a located error (the
    // `coerce` backstop), not a reinterpreted pointer.
    let src = main_with("    auto x = b.v if True else \"q\"\n    print(x)\n");
    // Sema accepts arms of different types (#2571, probe
    // tests/sema_lower/2571_ternary_arms_differ_auto.zap), so the
    // representation backstop's debug assertion (#2621) is off to pin it.
    let errs = zapc_ir::without_backstop_assertions(|| lower_errs(&src));
    let start = src.find("\"q\"").unwrap();
    assert!(
        errs.iter()
            .any(|d| d.code == "ZAP4001" && d.start == Some(start) && d.message.contains("`str`")),
        "{:?}",
        errs.iter()
            .map(|d| (&d.code, &d.message, d.start))
            .collect::<Vec<_>>()
    );
}

// --- one generic instance into another's slot ---------------------------------

#[test]
fn explicit_instance_into_another_instance_slot() {
    let src = format!("{BOX}def main():\n    Box[str] b = Box[int64](v=1)\n    print(b.v)\n");
    assert_rejected(&src, "ZAP4001", "Box[int64]", "Box[str]", "Box[int64](v=1)");
}

#[test]
fn instance_passed_for_another_instance_parameter() {
    let src = format!(
        "{BOX}def show(Box[str] b):\n    print(b.v)\n\ndef main():\n    show(Box[int64](v=1))\n"
    );
    assert_rejected(
        &src,
        "ZAP4021",
        "Box[int64]",
        "Box[str]",
        "Box[int64](v=1))",
    );
}

#[test]
fn future_of_one_type_into_a_future_of_another() {
    let src = "import concurrent\n\ndef main():\n    auto ex = concurrent.ThreadPoolExecutor()\n    concurrent.Future[str] f = ex.submit(lambda: 7)\n    print(f.result())\n";
    assert_rejected(
        src,
        "ZAP4001",
        "concurrent.Future[int64]",
        "concurrent.Future[str]",
        "ex.submit",
    );
}

// --- the annotation drives a bare constructor's type arguments ----------------

#[test]
fn bare_constructor_takes_type_arguments_from_the_annotation() {
    assert_ok(&format!(
        "{BOX}def main():\n    Box[float64] c = Box(1)\n    Box[int32] d = Box(v=1)\n    print(c.v, d.v)\n"
    ));
}

#[test]
fn bare_constructor_with_an_incompatible_argument_is_rejected() {
    let errs = lower_errs(&format!(
        "{BOX}def main():\n    Box[int64] c = Box(\"x\")\n    print(c.v)\n"
    ));
    assert!(!errs.is_empty(), "str argument for a Box[int64] annotation");
}

#[test]
fn stdlib_atomic_constructor_follows_the_annotation() {
    assert_ok("def main():\n    Atomic[int32] b = Atomic(1)\n    print(b.add(2))\n");
}

// --- everything well-typed still lowers ---------------------------------------

#[test]
fn well_typed_generic_uses_still_lower() {
    assert_ok(&format!(
        "{BOX}interface Shows:\n    def show(self) -> str\n\nstruct Named:\n    str n\n\n    def show(self) -> str:\n        return self.n\n\ndef main():\n    Box[int64] b = Box[int64](v=1)\n    int64 n = b.get()\n    float64 f = b.get()\n    float64 g = b.v\n    Optional[int64] o = b.get()\n    Optional[int64] p = b.v\n    b.put(2)\n    b.v = 3\n    auto c = mk(\"s\")\n    str t = c.get()\n    take(c.v)\n    Box[Exception] e = Box[Exception](v=ValueError(\"bad\"))\n    str m = e.v\n    Box[Named] w = Box[Named](v=Named(\"x\"))\n    Shows sh = w.v\n    list[int64] xs = [b.v, b.get()]\n    auto y = b.v if True else 9\n    print(n, f, g, o, p, t, m, sh.show(), xs, y)\n"
    ));
}

#[test]
fn ffi_out_pointer_to_a_cptr_parameter_is_not_a_mismatch() {
    // A Zap reference handed to a `cptr` parameter is the FFI boundary's own
    // conversion (both are pointers), not a representation change.
    assert_ok("import ffi\n\nextern \"c\":\n    def outp(cptr[int32] p) -> int32\n\ndef main():\n    int32 code = 0\n    print(outp(ffi.out(code)))\n");
}
