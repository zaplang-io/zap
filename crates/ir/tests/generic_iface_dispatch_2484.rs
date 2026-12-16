//! #2484: a generic interface used as a value type gets its own dispatch table
//! per instantiation. Monomorphization emits `Sink[int64]` as the concrete
//! interface `Sink$int64` (the type parameters substituted into every method
//! signature), so an interface value's slot signatures are the real parameter
//! and return types instead of one erased `ptr` signature shared by every
//! instantiation. Before, `Sink[int64] s; s.put(1)` failed in lowering
//! ("value of type `int64` cannot be used as `str`"), and a `float64` slot
//! would have been called with the wrong register class. Host-only (parse +
//! mono + lower, no LLVM).

use zapc_ir::lower_module;
use zapc_ir_core::{Func, Inst, InterfaceLayout, Module, Ty};
use zapc_syntax::parser::parse_str;

#[track_caller]
fn lower_ok(src: &str) -> Module {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty() && perrs.is_empty(), "{perrs:?} {lerrs:?}");
    let (module, errs) = lower_module(&ast);
    assert!(errs.is_empty(), "lower errors: {errs:?}");
    module
}

fn func<'m>(m: &'m Module, name: &str) -> &'m Func {
    m.funcs
        .iter()
        .find(|f| f.name == name)
        .unwrap_or_else(|| panic!("no function {name}"))
}

#[track_caller]
fn iface<'m>(m: &'m Module, name: &str) -> (u32, &'m InterfaceLayout) {
    let names: Vec<&str> = m.interfaces.iter().map(|i| i.name.as_str()).collect();
    let (iid, i) = m
        .interfaces
        .iter()
        .enumerate()
        .find(|(_, i)| i.name == name)
        .unwrap_or_else(|| panic!("no interface {name}; have {names:?}"));
    (iid as u32, i)
}

/// `(params, ret)` of method `method` of interface `name`.
#[track_caller]
fn slot(m: &Module, name: &str, method: &str) -> (Vec<Ty>, Ty) {
    let (_, i) = iface(m, name);
    let s = i
        .methods
        .iter()
        .find(|s| s.name == method)
        .unwrap_or_else(|| panic!("{name} has no slot {method}"));
    (s.params.clone(), s.ret)
}

/// `(iid, method slot)` of every dispatch in `f`, in order.
fn dispatches(f: &Func) -> Vec<(u32, u32)> {
    f.blocks
        .iter()
        .flat_map(|b| b.insts.iter())
        .filter_map(|i| match i {
            Inst::IfaceCall { iid, method, .. } | Inst::IfaceInvoke { iid, method, .. } => {
                Some((*iid, *method))
            }
            _ => None,
        })
        .collect()
}

/// The interface id of every `IfaceMake` in `f`.
fn makes(f: &Func) -> Vec<u32> {
    f.blocks
        .iter()
        .flat_map(|b| b.insts.iter())
        .filter_map(|i| match i {
            Inst::IfaceMake { iid, .. } => Some(*iid),
            _ => None,
        })
        .collect()
}

const SINK: &str = "\
interface Sink[E]:
    def put(self, E v) -> int64

struct IntSink:
    int64 base

    def put(self, int64 v) -> int64:
        return self.base + v

struct StrSink:
    def put(self, str v) -> int64:
        return len(v)

struct FloatSink:
    def put(self, float64 v) -> int64:
        return int64(v)
";

#[test]
fn issue_repro_lowers_through_the_instance_table() {
    let m = lower_ok(&format!(
        "{SINK}\ndef main():\n    Sink[int64] s = IntSink(1)\n    print(s.put(1))\n"
    ));
    let (iid, _) = iface(&m, "Sink$int64");
    assert_eq!(slot(&m, "Sink$int64", "put"), (vec![Ty::I64], Ty::I64));
    let main = func(&m, "main");
    assert_eq!(makes(main), vec![iid]);
    assert_eq!(dispatches(main), vec![(iid, 0)]);
}

#[test]
fn each_instantiation_has_its_own_slot_signature() {
    let m = lower_ok(&format!(
        "{SINK}\ndef main():\n    Sink[int64] a = IntSink(1)\n    Sink[str] b = StrSink()\n    \
         Sink[float64] c = FloatSink()\n    print(a.put(1), b.put(\"xy\"), c.put(2.5))\n"
    ));
    assert_eq!(slot(&m, "Sink$int64", "put").0, vec![Ty::I64]);
    assert_eq!(slot(&m, "Sink$str", "put").0, vec![Ty::Ptr]);
    assert_eq!(slot(&m, "Sink$float64", "put").0, vec![Ty::F64]);
    let ids: Vec<u32> = ["Sink$int64", "Sink$str", "Sink$float64"]
        .iter()
        .map(|n| iface(&m, n).0)
        .collect();
    let main = func(&m, "main");
    assert_eq!(makes(main), ids);
    assert_eq!(
        dispatches(main),
        ids.iter().map(|i| (*i, 0)).collect::<Vec<_>>()
    );
}

#[test]
fn one_instantiation_is_emitted_once() {
    let m = lower_ok(&format!(
        "{SINK}\ndef f(Sink[int64] s) -> int64:\n    return s.put(2)\n\n\
         def main():\n    Sink[int64] a = IntSink(1)\n    Sink[int64] b = IntSink(2)\n    print(f(a), f(b))\n"
    ));
    let n = m
        .interfaces
        .iter()
        .filter(|i| i.name == "Sink$int64")
        .count();
    assert_eq!(n, 1);
    let (iid, _) = iface(&m, "Sink$int64");
    assert_eq!(dispatches(func(&m, "f")), vec![(iid, 0)]);
}

#[test]
fn a_type_parameter_return_is_the_instantiated_type() {
    let m = lower_ok(
        "interface Source[E]:\n    def get(self) -> E\n\n\
         struct FloatSrc:\n    float64 x\n\n    def get(self) -> float64:\n        return self.x\n\n\
         struct StrSrc:\n    def get(self) -> str:\n        return \"s\"\n\n\
         def make() -> Source[float64]:\n    return FloatSrc(2.5)\n\n\
         def main():\n    Source[float64] f = FloatSrc(1.5)\n    float64 y = f.get() + make().get()\n    \
         Source[str] t = StrSrc()\n    print(y, t.get() + \"!\")\n",
    );
    assert_eq!(slot(&m, "Source$float64", "get"), (vec![], Ty::F64));
    assert_eq!(slot(&m, "Source$str", "get"), (vec![], Ty::Ptr));
    assert_eq!(
        func(&m, "make").ret,
        Ty::Struct(iface(&m, "Source$float64").1.fat_sid)
    );
}

#[test]
fn several_parameters_defaults_and_keywords() {
    let m = lower_ok(
        "interface Store[K, V]:\n    def set(self, K k, V v, int64 times = 1) -> V\n\n\
         struct Mem:\n    dict[str, float64] d\n\n    \
         def set(self, str k, float64 v, int64 times = 1) -> float64:\n        \
         self.d[k] = v * float64(times)\n        return self.d[k]\n\n\
         def main():\n    Store[str, float64] st = Mem({})\n    \
         print(st.set(\"a\", 2.0), st.set(\"b\", 1.5, times=4), st.set(v=1.0, k=\"c\"))\n",
    );
    assert_eq!(
        slot(&m, "Store$str$float64", "set"),
        (vec![Ty::Ptr, Ty::F64, Ty::I64], Ty::F64)
    );
    let (iid, _) = iface(&m, "Store$str$float64");
    assert_eq!(dispatches(func(&m, "main")), vec![(iid, 0); 3]);
}

#[test]
fn nested_generic_types_in_a_signature_are_instantiated() {
    let m = lower_ok(
        "interface Feed[E]:\n    def all(self) -> list[E]\n    def first(self) -> Optional[E]\n\n\
         struct F:\n    def all(self) -> list[int64]:\n        return [1]\n\n    \
         def first(self) -> Optional[int64]:\n        return 1\n\n\
         def main():\n    Feed[int64] f = F()\n    print(len(f.all()), f.first() is not None)\n",
    );
    let (_, ret) = slot(&m, "Feed$int64", "all");
    assert!(matches!(ret, Ty::List(_)), "all -> {ret:?}");
    let (_, ret) = slot(&m, "Feed$int64", "first");
    let Ty::Struct(sid) = ret else {
        panic!("first -> {ret:?}")
    };
    assert_eq!(m.structs[sid as usize].name, "Optional$int64");
}

#[test]
fn values_in_collections_fields_and_parameters() {
    let m = lower_ok(&format!(
        "{SINK}\nstruct Holder:\n    Sink[int64] sink\n\n\
         def feed(Sink[int64] s, int64 n) -> int64:\n    return s.put(n)\n\n\
         def main():\n    list[Sink[int64]] ks = [IntSink(10), IntSink(20)]\n    \
         for k in ks:\n        print(k.put(5))\n    Holder h = Holder(IntSink(100))\n    \
         print(h.sink.put(1), feed(ks[0], 41))\n"
    ));
    let (iid, i) = iface(&m, "Sink$int64");
    let holder = m.structs.iter().find(|s| s.name == "Holder").unwrap();
    assert_eq!(holder.fields, vec![Ty::Struct(i.fat_sid)]);
    let main = func(&m, "main");
    assert!(dispatches(main).iter().all(|d| *d == (iid, 0)));
    assert_eq!(dispatches(main).len(), 2);
    assert_eq!(dispatches(func(&m, "feed")), vec![(iid, 0)]);
}

#[test]
fn a_generic_struct_field_of_interface_type() {
    let m = lower_ok(&format!(
        "{SINK}\nstruct Wrap[T]:\n    Sink[T] s\n\n    def go(self, T v) -> int64:\n        return self.s.put(v)\n\n\
         def main():\n    Wrap[int64] w = Wrap[int64](IntSink(1))\n    print(w.go(3))\n"
    ));
    let (iid, i) = iface(&m, "Sink$int64");
    let w = m.structs.iter().find(|s| s.name == "Wrap$int64").unwrap();
    assert_eq!(w.fields, vec![Ty::Struct(i.fat_sid)]);
    assert_eq!(dispatches(func(&m, "Wrap$int64__go")), vec![(iid, 0)]);
}

#[test]
fn a_generic_supertype_is_instantiated_and_folded() {
    let m = lower_ok(
        "interface Source[E]:\n    def get(self) -> E\n\n\
         interface Bag[E]: Source[E]\n    def size(self) -> int64\n\n\
         struct IB:\n    int64 v\n\n    def get(self) -> int64:\n        return self.v\n\n    \
         def size(self) -> int64:\n        return 1\n\n\
         def main():\n    Bag[int64] b = IB(4)\n    print(b.get(), b.size())\n",
    );
    let (_, bag) = iface(&m, "Bag$int64");
    let names: Vec<&str> = bag.methods.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, vec!["size", "get"]);
    assert_eq!(slot(&m, "Bag$int64", "get"), (vec![], Ty::I64));
    // The supertype's own instance exists too (a `Bag[int64]` is a `Source[int64]`).
    assert_eq!(slot(&m, "Source$int64", "get"), (vec![], Ty::I64));
}

#[test]
fn a_bounded_type_parameter_still_dispatches_statically() {
    let m = lower_ok(&format!(
        "{SINK}\ndef feed[X: Sink[int64]](X s) -> int64:\n    return s.put(1)\n\n\
         def main():\n    print(feed(IntSink(1)))\n"
    ));
    assert!(m.funcs.iter().all(|f| dispatches(f).is_empty()));
    assert!(!m.interfaces.iter().any(|i| i.name.starts_with("Sink$")));
}

#[test]
fn an_unused_generic_interface_emits_no_instance() {
    let m = lower_ok(&format!(
        "{SINK}\ndef main():\n    print(IntSink(1).put(2))\n"
    ));
    assert!(!m.interfaces.iter().any(|i| i.name.contains('$')));
}

#[test]
fn a_non_generic_interface_is_unchanged() {
    let m = lower_ok(
        "interface Shape:\n    def area(self) -> float64\n\n\
         struct Sq:\n    float64 s\n\n    def area(self) -> float64:\n        return self.s * self.s\n\n\
         def main():\n    Shape x = Sq(2.0)\n    print(x.area())\n",
    );
    assert_eq!(slot(&m, "Shape", "area"), (vec![], Ty::F64));
    let (iid, _) = iface(&m, "Shape");
    assert_eq!(dispatches(func(&m, "main")), vec![(iid, 0)]);
}
