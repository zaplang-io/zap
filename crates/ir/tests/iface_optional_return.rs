//! #1309: an `Optional[T]` (or any generic instance) returned by an interface
//! method must keep its instantiated struct type through lowering, so a method
//! call on that result (`reader.end_time().is_some()`) lowers.
//!
//! Before the fix, monomorphization emitted the interface declaration verbatim:
//! the method's `Optional[int64]` return annotation was never renamed to the
//! mangled concrete instance (`Optional$int64`) nor requested, so IR lowering
//! resolved the un-mangled `Optional[…]` head with its type arguments ignored.
//! The interface call's result therefore lost its `Optional` struct type and the
//! chained `.is_some()` failed to lower with `ZAP6001` ("method call on a
//! non-struct value"). These tests run the real lowering pass (which prepends
//! the prelude and monomorphizes), host-only — no LLVM — so they guard the fix
//! wherever `cargo test` runs. End-to-end Some/None behavior and the
//! cross-module form are covered by the `iface_optional_return` golden fixture
//! and the `iface_optional_cross_module` golden project.

use zapc_ir::lower_module;
use zapc_syntax::parser::parse_str;

/// Lower `src`, asserting it parses and lowers with no errors.
fn lower_ok(src: &str) {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
    let (_zir, errs) = lower_module(&ast);
    assert!(errs.is_empty(), "expected clean lowering, got: {errs:?}");
}

#[test]
fn optional_return_method_call_as_expression() {
    // The issue's exact reproduction: `.is_some()` directly on the call result.
    lower_ok(
        "interface Reader:\n\
         \x20   def end_time(self) -> Optional[int64]\n\
         def finished(Reader reader) -> bool:\n\
         \x20   return reader.end_time().is_some()\n",
    );
}

#[test]
fn optional_return_method_call_via_local_binding() {
    // The issue states the same error occurs through an `auto` local; the result
    // type must survive the binding so the method resolves off the local too.
    lower_ok(
        "interface Reader:\n\
         \x20   def end_time(self) -> Optional[int64]\n\
         def finished(Reader reader) -> bool:\n\
         \x20   auto t = reader.end_time()\n\
         \x20   return t.is_some()\n",
    );
}

#[test]
fn optional_return_unwrap_and_is_none() {
    // Every `Optional` method must be reachable off the interface-call result,
    // not just `is_some`: `is_none` and `unwrap` lower too.
    lower_ok(
        "interface Reader:\n\
         \x20   def end_time(self) -> Optional[int64]\n\
         def still_running(Reader reader) -> bool:\n\
         \x20   return reader.end_time().is_none()\n\
         def stamp(Reader reader) -> int64:\n\
         \x20   return reader.end_time().unwrap()\n",
    );
}

#[test]
fn optional_return_with_struct_conformer_some_and_none() {
    // A full program: a struct conforms to the interface, returning both a
    // `Some` and a `None`, and the result is consumed behind the interface type.
    // This is what the otel span/processor shape needs (#1309 downstream).
    lower_ok(
        "interface Reader:\n\
         \x20   def end_time(self) -> Optional[int64]\n\
         struct EndedSpan:\n\
         \x20   int64 t\n\
         \x20   def end_time(self) -> Optional[int64]:\n\
         \x20       return Optional.Some(self.t)\n\
         struct LiveSpan:\n\
         \x20   def end_time(self) -> Optional[int64]:\n\
         \x20       return Optional.None\n\
         def finished(Reader reader) -> bool:\n\
         \x20   return reader.end_time().is_some()\n\
         def main():\n\
         \x20   Reader a = EndedSpan(t=5)\n\
         \x20   Reader b = LiveSpan()\n\
         \x20   print(finished(a))\n\
         \x20   print(finished(b))\n",
    );
}

#[test]
fn optional_of_string_return() {
    // A different payload type (`Optional[str]`) is mangled and resolved just as
    // `Optional[int64]` is — the fix is not special-cased to one payload.
    lower_ok(
        "interface Labeled:\n\
         \x20   def label(self) -> Optional[str]\n\
         def has_label(Labeled x) -> bool:\n\
         \x20   return x.label().is_some()\n",
    );
}

#[test]
fn nested_optional_of_list_return() {
    // A compound generic return (`Optional[list[int64]]`) mangles through its
    // nested argument and still resolves to a struct the methods dispatch on.
    lower_ok(
        "interface Rows:\n\
         \x20   def head(self) -> Optional[list[int64]]\n\
         def has_rows(Rows r) -> bool:\n\
         \x20   return r.head().is_some()\n",
    );
}

#[test]
fn optional_return_through_refined_supertype() {
    // The return type survives even when the method is inherited through a
    // refined supertype (#830/D-0139): `Timed` refines `Reader`, and a `Timed`
    // value still calls the supertype's `Optional`-returning method.
    lower_ok(
        "interface Reader:\n\
         \x20   def end_time(self) -> Optional[int64]\n\
         interface Timed: Reader\n\
         \x20   def started(self) -> bool\n\
         def finished(Timed t) -> bool:\n\
         \x20   return t.end_time().is_some()\n",
    );
}

#[test]
fn plain_non_generic_interface_return_still_lowers() {
    // Regression guard: an interface method returning a non-generic type is
    // unaffected by the signature rewrite and still lowers.
    lower_ok(
        "interface Named:\n\
         \x20   def name(self) -> int64\n\
         def label(Named n) -> int64:\n\
         \x20   return n.name()\n",
    );
}

#[test]
fn interface_field_owns_its_pair_after_the_storing_function_returns() {
    use zapc_ir::Inst;

    let (ast, parse, lex) = parse_str(
        r#"interface Readable:
    def read(self) -> int64

struct Holder:
    Readable item

def wrap(Readable item) -> Holder:
    return Holder(item=item)

def replace(Holder holder, Readable item):
    holder.item = item

def replace_chained(Holder a, Holder b, Readable item):
    a.item = b.item = item
"#,
    );
    assert!(parse.is_empty() && lex.is_empty(), "{parse:?} {lex:?}");
    let errors = zapc_sema::check(&ast);
    assert!(errors.is_empty(), "{errors:?}");
    let (module, errors) = lower_module(&ast);
    assert!(errors.is_empty(), "{errors:?}");
    let holder_sid = module
        .structs
        .iter()
        .position(|s| s.name == "Holder")
        .unwrap() as u32;
    let fat_sid = module
        .interfaces
        .iter()
        .find(|i| i.name == "Readable")
        .unwrap()
        .fat_sid;
    for (function, expected) in [("wrap", 1), ("replace", 1), ("replace_chained", 2)] {
        let f = module.funcs.iter().find(|f| f.name == function).unwrap();
        let insts: Vec<_> = f.blocks.iter().flat_map(|b| &b.insts).collect();
        let mut owned: Vec<_> = insts
            .iter()
            .filter_map(|inst| match inst {
                Inst::StructNew { dest, sid } if *sid == fat_sid => Some(*dest),
                _ => None,
            })
            .collect();
        // The null-guarded copy (#2566) merges through a slot: a load of a slot
        // that the heap copy was stored into is owned too.
        let slots: Vec<_> = insts
            .iter()
            .filter_map(|inst| match inst {
                Inst::Store { ptr, val } if owned.contains(val) => Some(*ptr),
                _ => None,
            })
            .collect();
        owned.extend(insts.iter().filter_map(|inst| match inst {
            Inst::Load { dest, ptr } if slots.contains(ptr) => Some(*dest),
            _ => None,
        }));
        let stored: Vec<_> = insts
            .iter()
            .filter_map(|inst| match inst {
                Inst::FieldSet {
                    sid, idx: 0, val, ..
                } if *sid == holder_sid => Some(*val),
                _ => None,
            })
            .collect();
        assert_eq!(stored.len(), expected, "{function}");
        assert!(
            stored.iter().all(|v| owned.contains(v)),
            "{function} stored an interface from its stack"
        );
    }
}

#[test]
fn explicit_some_owns_its_interface_pair() {
    use zapc_ir::Inst;

    let (ast, parse, lex) = parse_str(
        r#"interface Readable:
    def read(self) -> int64

struct Source:
    def read(self) -> int64:
        return 42

def from_coercion() -> Optional[Readable]:
    Readable item = Source()
    return Optional.Some(item)

def from_parameter(Readable item) -> Optional[Readable]:
    return Optional.Some(item)

def from_reference(str item) -> Optional[str]:
    return Optional.Some(item)
"#,
    );
    assert!(parse.is_empty() && lex.is_empty(), "{parse:?} {lex:?}");
    let errors = zapc_sema::check(&ast);
    assert!(errors.is_empty(), "{errors:?}");
    let (module, errors) = lower_module(&ast);
    assert!(errors.is_empty(), "{errors:?}");
    let fat_sid = module
        .interfaces
        .iter()
        .find(|i| i.name == "Readable")
        .unwrap()
        .fat_sid;
    for (name, expected_copies) in [
        ("from_coercion", 1),
        ("from_parameter", 1),
        ("from_reference", 0),
    ] {
        let f = module.funcs.iter().find(|f| f.name == name).unwrap();
        let insts = f.blocks.iter().flat_map(|b| &b.insts);
        let allocations: Vec<_> = insts
            .filter_map(|inst| match inst {
                Inst::StructNew { sid, .. } => Some(*sid),
                _ => None,
            })
            .collect();
        assert_eq!(
            allocations.iter().filter(|&&sid| sid == fat_sid).count(),
            expected_copies,
            "{name} must copy stack-backed pairs to the heap"
        );
        if name == "from_reference" {
            assert!(
                allocations.is_empty(),
                "plain references need no allocation"
            );
        }
    }
}

/// Per-function counts of `StructNew` (of `sid`, or of any struct when `None`)
/// and `IsNull` in lowered `src`.
fn copy_shape(src: &str, names: &[&str], sid_of: Option<&str>) -> Vec<(String, usize, usize)> {
    use zapc_ir::Inst;
    let (ast, parse, lex) = parse_str(src);
    assert!(parse.is_empty() && lex.is_empty(), "{parse:?} {lex:?}");
    let errors = zapc_sema::check(&ast);
    assert!(errors.is_empty(), "{errors:?}");
    let (module, errors) = lower_module(&ast);
    assert!(errors.is_empty(), "{errors:?}");
    let fat = sid_of.map(|iface| {
        module
            .interfaces
            .iter()
            .find(|i| i.name == iface)
            .unwrap()
            .fat_sid
    });
    names
        .iter()
        .map(|name| {
            let f = module
                .funcs
                .iter()
                .find(|f| f.name == *name)
                .unwrap_or_else(|| panic!("no fn {name}"));
            let insts: Vec<_> = f.blocks.iter().flat_map(|b| &b.insts).collect();
            let news = insts
                .iter()
                .filter(
                    |i| matches!(i, Inst::StructNew { sid, .. } if fat.map_or(true, |s| *sid == s)),
                )
                .count();
            let nulls = insts
                .iter()
                .filter(|i| matches!(i, Inst::IsNull { .. }))
                .count();
            (name.to_string(), news, nulls)
        })
        .collect()
}

const NULLABLE_IFACE: &str = r#"interface Readable:
    def read(self) -> int64

struct Source:
    def read(self) -> int64:
        return 42

struct Holder:
    Readable item
    Optional[Readable] maybe = None

enum Maybe:
    Just(Readable r)
    Nothing

def explicit_some(Readable item) -> Optional[Readable]:
    return Optional.Some(item)

def explicit_some_null() -> Optional[Readable]:
    Readable item = None
    return Optional.Some(item)

def implicit_wrap(Readable item) -> Optional[Readable]:
    return item

def implicit_wrap_null() -> Optional[Readable]:
    Readable item = None
    return item

def field_store(Readable item) -> Holder:
    return Holder(item=item)

def field_store_null() -> Holder:
    Readable item = None
    return Holder(item=item)

def optional_field_store(Holder h, Readable item):
    h.maybe = item

def user_niche(Readable item) -> Maybe:
    return Maybe.Just(item)

def wrap[T](T x) -> Optional[T]:
    return Optional.Some(x)

def generic_wrap(Readable item) -> Optional[Readable]:
    return wrap(item)
"#;

/// #2552/#2566: every heap copy of an interface pair is null-guarded, so a null
/// interface stays null in a field and stays `None` in an Optional (explicit
/// `Optional.Some`, implicit wrap, user niche enum, generic `T`).
#[test]
fn every_interface_pair_copy_is_null_guarded() {
    let names = [
        "explicit_some",
        "explicit_some_null",
        "implicit_wrap",
        "implicit_wrap_null",
        "field_store",
        "field_store_null",
        "optional_field_store",
        "user_niche",
        "wrap$Readable",
    ];
    for (name, copies, guards) in copy_shape(NULLABLE_IFACE, &names, Some("Readable")) {
        assert_eq!(copies, 1, "{name}: one heap copy of the interface pair");
        assert!(guards >= 1, "{name}: the copy must be null-guarded (#2566)");
    }
    // The generic caller passes the pair by value; `wrap$Readable` owns the copy.
    let [(_, copies, _)] = copy_shape(NULLABLE_IFACE, &["generic_wrap"], Some("Readable"))[..]
    else {
        unreachable!()
    };
    assert_eq!(
        copies, 0,
        "generic_wrap: the instantiation copies, not the caller"
    );
}

/// An inline tuple returned by value lives in a reused spill, so a niche
/// payload of one is copied (guarded: a tuple reference may be null). A value
/// struct can never be null (D-0014), so its copy is unconditional, and a plain
/// reference needs no copy at all.
#[test]
fn niche_payload_copy_by_kind() {
    let src = r#"value struct Point:
    int64 x
    int64 y

struct Ref:
    int64 n = 0

def pair() -> (int64, str):
    return (1, "a")

def pt() -> Point:
    return Point(x=1, y=2)

def tuple_payload() -> Optional[(int64, str)]:
    return Optional.Some(pair())

def value_payload() -> Optional[Point]:
    Point p = pt()
    return Optional.Some(p)

def ref_payload(Ref r) -> Optional[Ref]:
    return Optional.Some(r)
"#;
    let shape = copy_shape(
        src,
        &["tuple_payload", "value_payload", "ref_payload"],
        None,
    );
    let [(_, tuple_new, tuple_null), (_, value_new, value_null), (_, ref_new, _)] = shape[..]
    else {
        unreachable!()
    };
    assert!(tuple_new >= 1 && tuple_null >= 1, "{shape:?}");
    assert!(value_new >= 1 && value_null == 0, "{shape:?}");
    assert_eq!(ref_new, 0, "{shape:?}");
}
