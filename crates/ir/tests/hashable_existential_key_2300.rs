//! `Hashable` as an existential hashed collection key — lowering (ZIR) shape for
//! zaplang-io/zap#2300 (ADR `decisions/lang/2300-hashable-existential-key.md`).
//!
//! Host-only (parse + lower, no LLVM). Pins the lowered IR of a heterogeneous
//! `set[Hashable]` / `dict[Hashable, _]`:
//!
//!   * The three built-in capability interfaces used as a key are registered as
//!     real IR `InterfaceLayout`s (they are not AST items), and a uniform
//!     `$hashbox` reference struct + its synthesized `__hash__`/`__eq__` dunders
//!     are reserved — so `resolve_ty("Hashable")` and the key itable exist.
//!   * A bare scalar / str key is **boxed** into the fat pointer: `IfaceMake`
//!     builds the `{data, itable}` pair over a `$hashbox` instance, then the
//!     element is heap-boxed into the one-word key cell. Every primitive boxes
//!     through the SAME `$hashbox` concrete layout, so `1`, `1.0`, `True` share
//!     one itable (the runtime numeric-key normalization then collapses them).
//!   * The key op routes through the `fn`-keyed runtime entry points
//!     (`zap_set_add_fn` / `zap_dict_set_fn_*` / `zap_set_contains_fn` / …) with
//!     the module-wide `$ifacekey$<iid>$hash` / `$ifacekey$<iid>$eq` trampoline
//!     as the trailing hash/eq function pointers.
//!   * The ordered containers `heap` / `oset` have no fn-keyed slot yet, so an
//!     interface element is rejected in lowering (the `heap[Comparable]` /
//!     `oset[Hashable]` follow-up); a non-`Hashable` interface key is likewise
//!     rejected as the backstop to the "keys stay exact" rule.

use zapc_ir::{lower_module, Inst};
use zapc_syntax::parser::parse_str;

struct Lowered {
    insts: Vec<Inst>,
    func_names: Vec<String>,
    struct_names: Vec<String>,
    iface_names: Vec<String>,
}

#[track_caller]
fn lower_main(src: &str) -> Lowered {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
    let (module, errs) = lower_module(&ast);
    assert!(errs.is_empty(), "unexpected lower errors: {errs:?}");
    let main = module
        .funcs
        .iter()
        .find(|f| f.is_main)
        .expect("a lowered program has a `main`");
    Lowered {
        insts: main.blocks.iter().flat_map(|b| b.insts.clone()).collect(),
        func_names: module.funcs.iter().map(|f| f.name.clone()).collect(),
        struct_names: module.structs.iter().map(|s| s.name.clone()).collect(),
        iface_names: module.interfaces.iter().map(|i| i.name.clone()).collect(),
    }
}

#[track_caller]
fn lower_err(src: &str) -> String {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
    let (_module, errs) = lower_module(&ast);
    assert!(!errs.is_empty(), "expected a lowering error for {src:?}");
    errs.iter()
        .map(|e| e.message.clone())
        .collect::<Vec<_>>()
        .join("\n")
}

fn count_ifacemake(insts: &[Inst]) -> usize {
    insts
        .iter()
        .filter(|i| matches!(i, Inst::IfaceMake { .. }))
        .count()
}

fn ifacemake_concrete_sids(insts: &[Inst]) -> Vec<u32> {
    insts
        .iter()
        .filter_map(|i| match i {
            Inst::IfaceMake { concrete_sid, .. } => Some(*concrete_sid),
            _ => None,
        })
        .collect()
}

fn calls_named<'a>(insts: &'a [Inst], needle: &str) -> Vec<&'a str> {
    insts
        .iter()
        .filter_map(|i| match i {
            Inst::Call { func, .. } | Inst::Invoke { func, .. } if func.contains(needle) => {
                Some(func.as_str())
            }
            _ => None,
        })
        .collect()
}

// ---- the capability machinery is registered on demand -------------------

#[test]
fn capability_iface_and_hashbox_are_registered_when_used() {
    let m = lower_main(
        "def main():\n\
        \x20   set[Hashable] s = set[Hashable]()\n\
        \x20   s.add(1)\n",
    );
    assert!(
        m.iface_names.iter().any(|n| n == "Hashable"),
        "the `Hashable` capability is registered as an IR interface: {:?}",
        m.iface_names
    );
    assert!(
        m.struct_names.iter().any(|n| n == "$hashbox"),
        "the uniform `$hashbox` key box is reserved: {:?}",
        m.struct_names
    );
    for dunder in ["$hashbox____hash__", "$hashbox____eq__"] {
        assert!(
            m.func_names.iter().any(|n| n == dunder),
            "the synthesized `{dunder}` is generated: {:?}",
            m.func_names
        );
    }
    assert!(
        m.func_names
            .iter()
            .any(|n| n.starts_with("$ifacekey$") && n.ends_with("$hash")),
        "the key hash trampoline is generated: {:?}",
        m.func_names
    );
    assert!(
        m.func_names
            .iter()
            .any(|n| n.starts_with("$ifacekey$") && n.ends_with("$eq")),
        "the key eq trampoline is generated: {:?}",
        m.func_names
    );
}

#[test]
fn a_program_without_capability_keys_reserves_nothing() {
    // The registration is gated on a capability key actually being used, so an
    // ordinary program carries neither `$hashbox` nor the capability interfaces
    // (the id-shift-safety invariant that keeps every golden stable).
    let m = lower_main("def main():\n    set[int64] s = {1, 2, 3}\n    print(len(s))\n");
    assert!(!m.struct_names.iter().any(|n| n == "$hashbox"));
    assert!(!m.iface_names.iter().any(|n| n == "Hashable"));
}

// ---- scalar / str keys box through one shared `$hashbox` itable ---------

#[test]
fn set_add_boxes_scalar_and_str_keys_via_hashbox() {
    let m = lower_main(
        "def main():\n\
        \x20   set[Hashable] s = set[Hashable]()\n\
        \x20   s.add(1)\n\
        \x20   s.add(\"a\")\n\
        \x20   s.add(3.0)\n",
    );
    // Three heterogeneous keys → three `IfaceMake` boxes, and every one targets
    // the SAME `$hashbox` concrete layout (so int / str / float share one itable
    // — the runtime numeric normalization makes `1`/`1.0`/`True` one key).
    assert_eq!(count_ifacemake(&m.insts), 3, "one IfaceMake per boxed key");
    let sids = ifacemake_concrete_sids(&m.insts);
    assert!(
        sids.windows(2).all(|w| w[0] == w[1]),
        "all primitive keys box through one `$hashbox` layout: {sids:?}"
    );
    // The adds route through the `fn`-keyed runtime entry point.
    assert_eq!(
        calls_named(&m.insts, "zap_set_add_fn").len(),
        3,
        "each add uses the fn-keyed set entry point"
    );
}

#[test]
fn set_membership_uses_fn_keyed_contains() {
    let m = lower_main(
        "def main():\n\
        \x20   set[Hashable] s = set[Hashable]()\n\
        \x20   s.add(1)\n\
        \x20   auto hit = 1 in s\n",
    );
    assert!(
        !calls_named(&m.insts, "zap_set_contains_fn").is_empty(),
        "`k in set[Hashable]` probes via the fn-keyed contains entry point"
    );
}

#[test]
fn set_hashable_literal_is_heterogeneous() {
    // The expected-type thread lets the literal hold keys of different concrete
    // types; each boxes via `$hashbox`.
    let m = lower_main("def main():\n    set[Hashable] s = {1, \"a\", 3.0, True}\n");
    assert_eq!(count_ifacemake(&m.insts), 4);
    assert_eq!(calls_named(&m.insts, "zap_set_add_fn").len(), 4);
}

// ---- dict[Hashable, _] key ops ------------------------------------------

#[test]
fn dict_subscript_set_get_del_are_fn_keyed_and_box_the_key() {
    let m = lower_main(
        "def main():\n\
        \x20   dict[Hashable, int64] d = dict[Hashable, int64]()\n\
        \x20   d[1] = 10\n\
        \x20   d[\"a\"] = 20\n\
        \x20   auto v = d[1]\n\
        \x20   auto hit = \"a\" in d\n\
        \x20   del d[1]\n",
    );
    assert!(
        !calls_named(&m.insts, "zap_dict_set_fn_").is_empty(),
        "`d[k] = v` uses the fn-keyed dict set entry point"
    );
    assert!(
        !calls_named(&m.insts, "zap_dict_index_fn_").is_empty(),
        "`d[k]` read uses the fn-keyed dict index entry point"
    );
    assert!(
        !calls_named(&m.insts, "zap_dict_contains_fn").is_empty(),
        "`k in d` uses the fn-keyed dict contains entry point"
    );
    assert!(
        !calls_named(&m.insts, "zap_dict_del_fn").is_empty(),
        "`del d[k]` uses the fn-keyed dict del entry point"
    );
    // Every key (two stores, one read, one contains, one del) boxes via
    // `IfaceMake` into the `$hashbox` layout.
    let sids = ifacemake_concrete_sids(&m.insts);
    assert!(
        !sids.is_empty() && sids.windows(2).all(|w| w[0] == w[1]),
        "dict keys box through one `$hashbox` layout: {sids:?}"
    );
}

#[test]
fn dict_hashable_literal_and_get() {
    let m = lower_main(
        "def main():\n\
        \x20   dict[Hashable, int64] d = {1: 10, \"a\": 20}\n\
        \x20   Optional[int64] v = d.get(1)\n\
        \x20   print(v.unwrap_or(0))\n",
    );
    assert!(!calls_named(&m.insts, "zap_dict_set_fn_").is_empty());
    assert!(
        !calls_named(&m.insts, "zap_dict_contains_fn").is_empty(),
        "dict.get presence-probes via the fn-keyed contains entry point"
    );
}

// ---- a struct key is scoped out (primitive keys only, this PR) ----------

#[test]
fn struct_capability_key_rejected_in_lowering() {
    // SCOPE (#2300): the capability existential key is implemented for the bare
    // `$hashbox`-boxable primitives. A value struct conforms to `Hashable`, but
    // boxing it into a capability fat pointer would need its auto-derived
    // `__hash__`/`__eq__` exposed as interface-dispatchable itable methods (a
    // tracked follow-up). Sema admits `set.add` loosely, so lowering is the
    // backstop: it rejects the struct key cleanly (`conforms_to_iface_elem`
    // returns false for a struct into a capability element) rather than boxing
    // it and crashing codegen (`'Point____hash__' not implemented`).
    let msg = lower_err(
        "struct Point:\n    int64 x\n    int64 y\n\n\
        def main():\n\
        \x20   set[Hashable] s = set[Hashable]()\n\
        \x20   s.add(Point(1, 2))\n",
    );
    assert!(
        !msg.is_empty(),
        "a struct key into a capability `set[Hashable]` is rejected in lowering: {msg}"
    );
}

#[test]
fn scalar_capability_key_still_boxes_through_hashbox() {
    // The in-scope counterpart: a bare scalar key boxes into `$hashbox` and uses
    // the fn-keyed entry point (the mechanism the struct case is scoped out of).
    let m = lower_main(
        "def main():\n\
        \x20   set[Hashable] s = set[Hashable]()\n\
        \x20   s.add(7)\n\
        \x20   s.add(\"a\")\n",
    );
    assert_eq!(
        calls_named(&m.insts, "zap_set_add_fn").len(),
        2,
        "both scalar keys use the fn-keyed entry point"
    );
    // Each scalar key is widened into a capability fat pointer (`IfaceMake`); the
    // `$hashbox` carrier is the concrete type behind both (checked structurally
    // in `capability_iface_and_hashbox_are_registered_when_used`).
    assert!(
        count_ifacemake(&m.insts) >= 2,
        "both scalar keys box through a capability fat pointer: {} IfaceMake(s)",
        count_ifacemake(&m.insts)
    );
}

// ---- ordered containers and non-`Hashable` interfaces are rejected ------

#[test]
fn oset_hashable_rejected_in_lowering() {
    let msg = lower_err("def main():\n    oset[Hashable] s = oset[Hashable]()\n");
    assert!(
        msg.contains("oset") && msg.contains("not supported"),
        "oset[Hashable] construction is rejected: {msg}"
    );
}

#[test]
fn heap_hashable_rejected_in_lowering() {
    let msg = lower_err("def main():\n    heap[Hashable] h = heap[Hashable]()\n");
    assert!(
        msg.to_lowercase().contains("heap") || msg.contains("not supported"),
        "heap[Hashable] construction is rejected: {msg}"
    );
}

#[test]
fn non_hashable_interface_set_key_rejected_in_lowering() {
    // A plain interface's itable carries no `__hash__`/`__eq__`, so the key
    // trampoline cannot be synthesized — the backstop to the "keys stay exact"
    // rule for a non-`Hashable` interface.
    let msg = lower_err(
        "interface Drawable:\n    def draw(self) -> int64\n\n\
        struct Sq:\n    int64 n\n    def draw(self) -> int64:\n        return self.n\n\n\
        def main():\n\
        \x20   set[Drawable] s = set[Drawable]()\n\
        \x20   s.add(Sq(1))\n",
    );
    assert!(
        !msg.is_empty(),
        "a non-Hashable interface key is rejected: {msg}"
    );
}
