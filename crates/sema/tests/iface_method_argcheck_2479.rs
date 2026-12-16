//! #2479: a method call through an **interface value** or a **bounded type
//! parameter** type-checks its arguments against the interface method's
//! signature, exactly like a struct (#1653) or enum (#1642) method call:
//! positional arguments `coercible` against the declared parameters (ZAP4021),
//! keywords against their named parameter (ZAP4022), the interface's type
//! parameters substituted by the bound's arguments (`subst_iface_sig`). Before
//! #2479 sema only inferred the arguments, so `s.sh("x")` for
//! `def sh(self, int64 n)` was accepted (and a `str` for a `list[int64]`
//! parameter was invisible to every stage). Host-only.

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

/// Exactly one `code` error whose message contains every `needle`, located at
/// the first occurrence of `at`.
#[track_caller]
fn assert_one(src: &str, code: &str, needles: &[&str], at: &str) {
    let errs = sema_errors(src);
    let hits: Vec<_> = errs.iter().filter(|(c, _, _)| c == code).collect();
    assert_eq!(hits.len(), 1, "expected one {code}, got: {errs:?}");
    let (_, msg, start) = hits[0];
    for n in needles {
        assert!(msg.contains(n), "message {msg:?} lacks {n:?}");
    }
    assert_eq!(
        *start,
        src.find(at).expect("anchor"),
        "wrong span: {errs:?}"
    );
}

const LIB: &str = "\
interface Sh:
    def sh(self, int64 n) -> int64
    def many(self, int64 a, str b, list[int64] c) -> int64
    def named(self, int64 a, *, str tag = \"t\", float64 w = 1.0) -> int64
    def flt(self, float64 x) -> float64
    def opt(self, Optional[int64] o) -> int64
    def take(self, Sh other) -> int64
    def var(self, int64... xs) -> int64

struct S:
    int64 k

    def sh(self, int64 n) -> int64:
        return n + self.k

    def many(self, int64 a, str b, list[int64] c) -> int64:
        return a + len(b) + len(c)

    def named(self, int64 a, *, str tag = \"t\", float64 w = 1.0) -> int64:
        return a

    def flt(self, float64 x) -> float64:
        return x

    def opt(self, Optional[int64] o) -> int64:
        return 0

    def take(self, Sh other) -> int64:
        return other.sh(1)

    def var(self, int64... xs) -> int64:
        return len(xs)

struct T2:
    int64 q
";

fn prog(body: &str) -> String {
    format!("{LIB}\ndef via(Sh s):\n{body}\n\ndef main():\n    via(S(1))\n")
}

// --- the issue's repro and plain positional mismatches -----------------------

#[test]
fn issue_repro_str_for_int64_is_rejected() {
    let src = prog("    print(s.sh(\"x\"))");
    assert_one(
        &src,
        "ZAP4021",
        &["argument 1", "'Sh.sh'", "str", "int64"],
        "\"x\"",
    );
}

#[test]
fn matching_argument_is_accepted() {
    assert_ok(&prog("    print(s.sh(3))"));
}

#[test]
fn untyped_literal_and_int_variable_are_accepted() {
    assert_ok(&prog(
        "    int64 n = 4\n    print(s.sh(n))\n    print(s.sh(1 + 2))",
    ));
}

#[test]
fn int_widens_to_float_parameter() {
    // The ordinary implicit int -> float64 widening applies, as for a struct.
    assert_ok(&prog("    print(s.flt(2))"));
}

#[test]
fn pointer_to_pointer_mismatch_is_rejected() {
    // The case the #2467 representation backstop cannot see: str for list[int64].
    let src = prog("    print(s.many(1, \"b\", \"not a list\"))");
    assert_one(
        &src,
        "ZAP4021",
        &["argument 3", "'Sh.many'", "str", "list[int64]"],
        "\"not a list\"",
    );
}

#[test]
fn each_bad_positional_argument_is_reported_at_its_own_span() {
    let src = prog("    print(s.many(\"a\", 2, [1]))");
    let errs = sema_errors(&src);
    let hits: Vec<_> = errs.iter().filter(|(c, _, _)| c == "ZAP4021").collect();
    assert_eq!(hits.len(), 2, "{errs:?}");
    assert!(hits[0].1.contains("argument 1"), "{errs:?}");
    assert_eq!(hits[0].2, src.find("\"a\"").unwrap());
    assert!(hits[1].1.contains("argument 2"), "{errs:?}");
    assert_eq!(hits[1].2, src.find(", 2,").unwrap() + 2);
}

#[test]
fn list_element_type_mismatch_is_rejected() {
    let src = prog("    print(s.many(1, \"b\", [\"x\"]))");
    assert_one(&src, "ZAP4021", &["argument 3", "list[int64]"], "[\"x\"]");
}

#[test]
fn struct_for_wrong_struct_parameter_is_rejected() {
    // T2 does not conform to Sh.
    let src = prog("    print(s.take(T2(1)))");
    assert_one(&src, "ZAP4021", &["argument 1", "'Sh.take'", "T2"], "T2(1)");
}

#[test]
fn conforming_struct_for_interface_parameter_is_accepted() {
    assert_ok(&prog("    print(s.take(S(2)))\n    print(s.take(s))"));
}

#[test]
fn optional_parameter_accepts_payload_and_none() {
    assert_ok(&prog("    print(s.opt(3))\n    print(s.opt(None))"));
}

#[test]
fn optional_parameter_rejects_wrong_payload() {
    let src = prog("    print(s.opt(\"x\"))");
    assert_one(&src, "ZAP4021", &["argument 1", "'Sh.opt'"], "\"x\"");
}

#[test]
fn variadic_parameter_is_not_checked_as_a_fixed_positional() {
    // Arity and the `*xs` collector stay loose, as on the struct path.
    assert_ok(&prog("    print(s.var(1, 2, 3))\n    print(s.var())"));
}

// --- keyword arguments --------------------------------------------------------

#[test]
fn keyword_argument_of_wrong_type_is_zap4022() {
    let src = prog("    print(s.named(1, tag=5))");
    assert_one(
        &src,
        "ZAP4022",
        &["keyword argument 'tag'", "'Sh.named'", "str"],
        "5))",
    );
}

#[test]
fn keyword_arguments_of_right_type_are_accepted() {
    assert_ok(&prog(
        "    print(s.named(1, tag=\"u\", w=2.5))\n    print(s.named(a=1))",
    ));
}

#[test]
fn keyword_float_parameter_accepts_int() {
    assert_ok(&prog("    print(s.named(1, w=2))"));
}

#[test]
fn keyword_only_still_rejects_positional() {
    // #2469 behaviour is preserved alongside the new type check.
    let src = prog("    print(s.named(1, \"u\"))");
    let errs = sema_errors(&src);
    assert!(errs.iter().any(|(c, _, _)| c == "ZAP4029"), "{errs:?}");
    assert!(!errs.iter().any(|(c, _, _)| c == "ZAP4021"), "{errs:?}");
}

#[test]
fn positional_type_error_with_keyword_after_it() {
    let src = prog("    print(s.named(\"x\", tag=\"u\"))");
    assert_one(&src, "ZAP4021", &["argument 1", "'Sh.named'"], "\"x\"");
}

// --- receivers: bounded type parameters ---------------------------------------

#[test]
fn bounded_type_parameter_receiver_is_checked() {
    let src = format!(
        "{LIB}\ndef gen[X: Sh](X v) -> int64:\n    return v.sh(\"bad\")\n\n\
         def main():\n    print(gen(S(1)))\n"
    );
    assert_one(
        &src,
        "ZAP4021",
        &["argument 1", "'Sh.sh'", "str"],
        "\"bad\"",
    );
}

#[test]
fn bounded_type_parameter_receiver_accepts_good_args() {
    let src = format!(
        "{LIB}\ndef gen[X: Sh](X v) -> int64:\n    return v.sh(2) + v.many(1, \"b\", [3])\n\n\
         def main():\n    print(gen(S(1)))\n"
    );
    assert_ok(&src);
}

#[test]
fn parametrized_bound_substitutes_interface_type_arguments() {
    let src = "\
interface Sink[E]:
    def put(self, E v) -> int64

struct IntSink:
    int64 n

    def put(self, int64 v) -> int64:
        return v

def feed[X: Sink[int64]](X s) -> int64:
    return s.put(\"no\")

def main():
    print(feed(IntSink(0)))
";
    assert_one(
        src,
        "ZAP4021",
        &["argument 1", "'Sink.put'", "str", "int64"],
        "\"no\"",
    );
}

#[test]
fn parametrized_bound_accepts_matching_argument() {
    let src = "\
interface Sink[E]:
    def put(self, E v) -> int64

struct IntSink:
    int64 n

    def put(self, int64 v) -> int64:
        return v

def feed[X: Sink[int64]](X s) -> int64:
    return s.put(7)

def main():
    print(feed(IntSink(0)))
";
    assert_ok(src);
}

#[test]
fn bound_parameter_typed_by_outer_type_parameter_is_accepted() {
    // `E := V` from the bound; passing a V value is fine.
    let src = "\
interface Sink[E]:
    def put(self, E v) -> int64

struct IntSink:
    int64 n

    def put(self, int64 v) -> int64:
        return v

def feed[V, X: Sink[V]](X s, V item) -> int64:
    return s.put(item)

def main():
    print(feed(IntSink(0), 3))
";
    assert_ok(src);
}

#[test]
fn supertype_method_through_refined_bound_is_checked() {
    let src = "\
interface Base:
    def b(self, int64 n) -> int64

interface Child: Base
    def c(self) -> int64

struct K:
    int64 z

    def b(self, int64 n) -> int64:
        return n

    def c(self) -> int64:
        return 0

def use[X: Child](X v) -> int64:
    return v.b(\"s\")

def main():
    print(use(K(1)))
";
    let errs = sema_errors(src);
    let hits: Vec<_> = errs.iter().filter(|(c, _, _)| c == "ZAP4021").collect();
    assert_eq!(hits.len(), 1, "{errs:?}");
    assert!(hits[0].1.contains("argument 1"), "{errs:?}");
    assert_eq!(hits[0].2, src.find("\"s\"").unwrap());
}

#[test]
fn self_typed_parameter_through_bound_accepts_same_type_parameter() {
    let src = "\
interface Cmp:
    def same(self, Self other) -> bool

struct P:
    int64 v

    def same(self, P other) -> bool:
        return self.v == other.v

def eq[X: Cmp](X a, X b) -> bool:
    return a.same(b)

def main():
    print(eq(P(1), P(1)))
";
    assert_ok(src);
}

#[test]
fn associated_type_parameter_is_a_wildcard() {
    let src = "\
interface Prod:
    type Out
    def give(self, Out seed) -> Out

struct IP:
    int64 z

    def give(self, int64 seed) -> int64:
        return seed

def run[X: Prod](X p, X.Out s) -> X.Out:
    return p.give(s)

def main():
    print(run(IP(0), 4))
";
    assert_ok(src);
}

// --- receivers: interface values ----------------------------------------------

const SINK: &str = "\
interface Sink[E]:
    def put(self, E v) -> int64

struct IntSink:
    int64 n

    def put(self, int64 v) -> int64:
        return v
";

#[test]
fn parametrized_interface_value_receiver_substitutes_its_arguments() {
    // `Sink[int64] s` carries `E := int64` (#1428): the argument is checked.
    let src =
        format!("{SINK}\ndef main():\n    Sink[int64] s = IntSink(0)\n    print(s.put(\"x\"))\n");
    assert_one(
        &src,
        "ZAP4021",
        &["argument 1", "'Sink.put'", "str", "int64"],
        "\"x\"",
    );
}

#[test]
fn parametrized_interface_value_receiver_accepts_matching_argument() {
    let src = format!("{SINK}\ndef main():\n    Sink[int64] s = IntSink(0)\n    print(s.put(5))\n");
    assert_ok(&src);
}

#[test]
fn parametrized_interface_parameter_receiver_is_checked() {
    let src = format!(
        "{SINK}\ndef use(Sink[int64] s) -> int64:\n    return s.put([1])\n\n\
         def main():\n    print(use(IntSink(0)))\n"
    );
    assert_one(
        &src,
        "ZAP4021",
        &["argument 1", "'Sink.put'", "list[int]", "expected int64"],
        "[1]",
    );
}

#[test]
fn local_interface_binding_receiver_is_checked() {
    let src = format!("{LIB}\ndef main():\n    Sh s = S(1)\n    print(s.sh(1.5))\n");
    assert_one(&src, "ZAP4021", &["argument 1", "'Sh.sh'", "float"], "1.5");
}

#[test]
fn every_argument_is_inferred_once_so_nested_errors_still_surface() {
    // An unknown name inside an argument is reported exactly once.
    let src = prog("    print(s.sh(nope))");
    let errs = sema_errors(&src);
    let hits: Vec<_> = errs.iter().filter(|(_, m, _)| m.contains("nope")).collect();
    assert_eq!(hits.len(), 1, "{errs:?}");
}

#[test]
fn unknown_interface_method_still_zap4080() {
    let src = prog("    print(s.nope(1))");
    let errs = sema_errors(&src);
    assert!(errs.iter().any(|(c, _, _)| c == "ZAP4080"), "{errs:?}");
}

#[test]
fn struct_method_path_is_unchanged() {
    // The concrete receiver keeps its own (#1653) check.
    let src = format!("{LIB}\ndef main():\n    S s = S(1)\n    print(s.sh(\"x\"))\n");
    assert_one(&src, "ZAP4021", &["argument 1", "'S.sh'"], "\"x\"");
}

// --- receivers that are not a bare name ---------------------------------------

#[test]
fn field_receiver_of_interface_type_is_checked() {
    let src = format!(
        "{LIB}\nstruct Holder:\n    Sh inner\n\n    def go(self) -> int64:\n        return self.inner.sh(\"f\")\n\n\
         def main():\n    print(Holder(S(1)).go())\n"
    );
    assert_one(&src, "ZAP4021", &["argument 1", "'Sh.sh'", "str"], "\"f\"");
}

#[test]
fn call_result_receiver_of_interface_type_is_checked() {
    let src = format!(
        "{LIB}\ndef mk() -> Sh:\n    return S(1)\n\ndef main():\n    print(mk().sh(\"c\"))\n"
    );
    assert_one(&src, "ZAP4021", &["argument 1", "'Sh.sh'", "str"], "\"c\"");
}

#[test]
fn call_result_receiver_unknown_method_is_zap4080() {
    let src = format!(
        "{LIB}\ndef mk() -> Sh:\n    return S(1)\n\ndef main():\n    print(mk().nope(1))\n"
    );
    let errs = sema_errors(&src);
    assert!(errs.iter().any(|(c, _, _)| c == "ZAP4080"), "{errs:?}");
}

#[test]
fn non_simple_receiver_accepts_good_arguments_and_types_result() {
    let src = format!(
        "{LIB}\ndef mk() -> Sh:\n    return S(1)\n\ndef main():\n    int64 r = mk().sh(2)\n    print(r)\n"
    );
    assert_ok(&src);
}
