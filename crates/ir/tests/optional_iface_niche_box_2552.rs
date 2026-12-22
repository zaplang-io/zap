//! #2552: `Optional.Some(<interface value>)` must own a heap copy of the
//! interface pair.
//!
//! An interface value is a fat `{object, vtable}` pair. A coercion
//! (`Target t = A()`) or a by-value call boundary leaves that pair in a stack
//! slot. `Optional[Target]` uses the niche layout, so `Optional.Some(t)` is
//! physically the payload pointer. Before the fix the niche constructor returned
//! the slot address unchanged. Once the producing frame returned, a later
//! `unwrap().hit(...)` jumped through a dead vtable (SIGSEGV on every LLVM leg;
//! found as the #2547 merge-queue failure in `xml.XMLParser()`).
//!
//! Every other aggregate store already copies the pair: struct fields, tagged
//! enum payloads and the auto-wrap into `Optional`. These host-only (no LLVM)
//! tests pin the copy at each `Optional.Some` store site. The
//! `optional_iface_escape` golden checks the runtime behaviour.

use zapc_ir::{lower_module, Inst, Module};
use zapc_syntax::parser::parse_str;

fn lower_ok(src: &str) -> Module {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
    let (module, errs) = lower_module(&ast);
    assert!(errs.is_empty(), "lower errors: {errs:?}");
    module
}

fn sid_of(m: &Module, name: &str) -> u32 {
    m.structs
        .iter()
        .position(|s| s.name == name)
        .unwrap_or_else(|| panic!("no struct named {name}")) as u32
}

fn structnew_count(m: &Module, fname: &str, sid: u32) -> usize {
    let f = m
        .funcs
        .iter()
        .find(|f| f.name == fname)
        .unwrap_or_else(|| panic!("no fn {fname}"));
    f.blocks
        .iter()
        .flat_map(|b| &b.insts)
        .filter(|i| matches!(i, Inst::StructNew { sid: s, .. } if *s == sid))
        .count()
}

const PRELUDE: &str = r#"
interface Target:
    def hit(self, str s)

struct A:
    int64 n = 0
    def hit(self, str s):
        print("A", s)

struct Holder:
    Optional[Target] target = None

enum Maybe:
    Just(Target t)
    Nothing
"#;

fn program(body: &str) -> String {
    format!("{PRELUDE}\n{body}\ndef main():\n    pass\n")
}

fn assert_boxed(body: &str, fname: &str) {
    let m = lower_ok(&program(body));
    let fat = sid_of(&m, "$iface:Target");
    assert!(
        structnew_count(&m, fname, fat) >= 1,
        "{fname}: Optional.Some(<interface>) must copy the interface pair onto the heap (#2552)"
    );
}

#[test]
fn returned_some_of_coerced_local_is_boxed() {
    assert_boxed(
        "def make() -> Optional[Target]:\n    Target t = A()\n    return Optional.Some(t)\n",
        "make",
    );
}

#[test]
fn some_stored_in_struct_field_is_boxed() {
    // The #2547 shape: `XmlBuildState(target=Optional.Some(selected))`.
    assert_boxed(
        "def make() -> Holder:\n    Target t = A()\n    return Holder(target=Optional.Some(t))\n",
        "make",
    );
}

#[test]
fn some_assigned_to_caller_owned_field_is_boxed() {
    assert_boxed(
        "def put(Holder h):\n    Target t = A()\n    h.target = Optional.Some(t)\n",
        "put",
    );
}

#[test]
fn some_appended_to_list_is_boxed() {
    assert_boxed(
        "def fill(list[Optional[Target]] xs):\n    Target t = A()\n    xs.append(Optional.Some(t))\n",
        "fill",
    );
}

#[test]
fn some_stored_as_dict_value_is_boxed() {
    assert_boxed(
        "def fill(dict[str, Optional[Target]] d):\n    Target t = A()\n    d[\"k\"] = Optional.Some(t)\n",
        "fill",
    );
}

#[test]
fn some_of_interface_parameter_is_boxed() {
    // A parameter pair lives in the caller's argument slot.
    assert_boxed(
        "def wrap(Target t) -> Optional[Target]:\n    return Optional.Some(t)\n",
        "wrap",
    );
}

#[test]
fn user_niche_enum_payload_is_boxed() {
    // `Maybe.Just(t)` also uses the niche layout, not just `Optional`.
    assert_boxed(
        "def make() -> Maybe:\n    Target t = A()\n    return Maybe.Just(t)\n",
        "make",
    );
}

#[test]
fn some_of_reference_payload_is_not_copied() {
    // A plain heap reference keeps its identity: no copy of an unrelated
    // struct is introduced.
    let m = lower_ok(&program(
        "def make() -> Optional[A]:\n    auto a = A()\n    return Optional.Some(a)\n",
    ));
    let a = sid_of(&m, "A");
    assert_eq!(
        structnew_count(&m, "make", a),
        1,
        "only the constructor allocates A"
    );
}
