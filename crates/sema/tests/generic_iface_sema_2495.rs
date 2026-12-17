//! #2495: generic interfaces in sema. A generic struct INSTANCE conforms with
//! its type arguments substituted (`Box[str]`'s `get` returns `str`); a
//! generic supertype's arguments flow down the refinement chain
//! (`interface Bag[E]: Source[E]`, so `Bag[int64]` needs `Source[int64]`);
//! and a generic function binds `E` from an `Iface[E]` parameter. Wrong
//! instantiations stay rejected. Host-only.

use zapc_sema::check_str;

#[track_caller]
fn sema_errors(src: &str) -> Vec<(String, String)> {
    let (terrs, perrs, lerrs) = check_str(src);
    assert!(lerrs.is_empty() && perrs.is_empty(), "{lerrs:?} {perrs:?}");
    terrs
        .into_iter()
        .map(|e| (e.code.to_string(), e.message))
        .collect()
}

#[track_caller]
fn assert_ok(src: &str) {
    let errs = sema_errors(src);
    assert!(errs.is_empty(), "expected no sema errors, got: {errs:?}");
}

#[track_caller]
fn assert_code(src: &str, code: &str, needle: &str) {
    let errs = sema_errors(src);
    assert!(
        errs.iter().any(|(c, m)| c == code && m.contains(needle)),
        "expected {code} containing {needle:?}, got: {errs:?}"
    );
}

const PRELUDE: &str = "interface Source[E]:
    def get(self) -> E

interface Bag[E]: Source[E]
    def size(self) -> int64

interface Crate[E]: Bag[E]
    def label(self) -> str

interface Pair[A, B]:
    def first(self) -> A
    def second(self) -> B

interface Swapped[X, Y]: Pair[Y, X]
    def tag(self) -> int64

interface Sink[E]:
    def put(self, E v) -> int64

struct Box[T]:
    T item

    def get(self) -> T:
        return self.item

struct Duo[A, B]:
    A a
    B b

    def first(self) -> A:
        return self.a

    def second(self) -> B:
        return self.b

    def tag(self) -> int64:
        return 0

struct IB:
    int64 v

    def get(self) -> int64:
        return self.v

    def size(self) -> int64:
        return 1

    def label(self) -> str:
        return \"ib\"

struct IntSink:
    def put(self, int64 v) -> int64:
        return v

struct ListSink[T]:
    list[T] items

    def put(self, T v) -> int64:
        self.items.append(v)
        return len(self.items)

def feed[E](Sink[E] s, E v) -> int64:
    return s.put(v)

def pull[E](Source[E] s) -> E:
    return s.get()

";

fn prog(body: &str) -> String {
    format!("{PRELUDE}def main():\n{body}\n")
}

#[test]
fn issue_repro_type_checks() {
    assert_ok(&prog(
        "    Source[str] a = Box[str](\"x\")\n    Bag[int64] b = IB(4)\n    \
         Sink[int64] s = IntSink()\n    print(feed(s, 9))",
    ));
}

#[test]
fn generic_struct_instance_conformance() {
    assert_ok(&prog(
        "    Source[str] a = Box[str](\"x\")\n    Source[int64] b = Box[int64](1)\n    \
         Source[list[int64]] c = Box[list[int64]]([1])\n    Sink[str] d = ListSink[str]([])\n    \
         Pair[int64, str] e = Duo[int64, str](1, \"a\")\n    print(a.get(), b.get(), c.get(), d.put(\"q\"), e.first())",
    ));
    assert_code(
        &prog("    Source[int64] a = Box[str](\"x\")"),
        "ZAP4001",
        "Source[int64]",
    );
    assert_code(
        &prog("    Sink[int64] a = ListSink[str]([])"),
        "ZAP4001",
        "Sink[int64]",
    );
    assert_code(
        &prog("    Pair[str, int64] e = Duo[int64, str](1, \"a\")"),
        "ZAP4001",
        "Pair[str, int64]",
    );
}

#[test]
fn generic_supertype_arguments_flow_down() {
    assert_ok(&prog(
        "    Bag[int64] b = IB(4)\n    Crate[int64] c = IB(5)\n    Source[int64] s = IB(6)\n    \
         print(b.get(), b.size(), c.label(), s.get())",
    ));
    assert_code(
        &prog("    Bag[str] b = IB(4)"),
        "ZAP4001",
        "required by supertype 'Source'",
    );
    assert_code(
        &prog("    Crate[str] c = IB(4)"),
        "ZAP4001",
        "required by supertype 'Source'",
    );
}

#[test]
fn supertype_arguments_are_permuted_by_position() {
    // `Swapped[X, Y]: Pair[Y, X]`: `Swapped[str, int64]` needs `Pair[int64, str]`.
    assert_ok(&prog(
        "    Swapped[str, int64] w = Duo[int64, str](1, \"a\")\n    print(w.tag())",
    ));
    assert_code(
        &prog("    Swapped[int64, str] w = Duo[int64, str](1, \"a\")"),
        "ZAP4001",
        "required by supertype 'Pair'",
    );
}

#[test]
fn inference_from_interface_parameters() {
    assert_ok(&prog(
        "    Sink[int64] s = IntSink()\n    print(feed(s, 9))\n    \
         Source[str] a = Box[str](\"x\")\n    str got = pull(a)\n    print(got)",
    ));
    assert_code(
        &prog("    Sink[int64] s = IntSink()\n    print(feed(s, \"x\"))"),
        "ZAP4021",
        "type parameter 'E' is bound to int64",
    );
    assert_code(
        &prog("    Source[str] a = Box[str](\"x\")\n    int64 n = pull(a)"),
        "ZAP4001",
        "",
    );
}

#[test]
fn distinct_interfaces_do_not_coerce() {
    assert_code(
        &prog("    Source[str] a = Box[str](\"x\")\n    Sink[str] b = a"),
        "ZAP4001",
        "Sink[str]",
    );
    assert_code(
        &prog("    Sink[int64] s = IntSink()\n    Sink[str] t = s"),
        "ZAP4001",
        "Sink[str]",
    );
}
