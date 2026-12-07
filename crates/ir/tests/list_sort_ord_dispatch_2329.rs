//! `sort()` / `sorted()` and iterable `min()` / `max()` on an ordered value
//! struct — lowering (ZIR) checks for zaplang-io/zap#2329.
//!
//! Before #2329 the list sort/reduce lowering ordered elements by their raw
//! `i64` / `str` word and rejected `Elem::Struct` outright ("… is not orderable;
//! pass key= …" for sort, "min()/max() cannot order elements of kind Struct(..)"
//! for min/max). An ordered `value struct` — one with `@derive(Ord)` or a
//! hand-written `__cmp__` (D-0047) — could not be sorted or reduced directly,
//! even though its `< <= > >=` operators work, so `list[Uuid]` / `list[Date]` /
//! `list[Time]` all failed.
//!
//! The fix dispatches to the element type's `__cmp__` comparator, matching the
//! binary operators and CPython. `sort()` / `sorted()` thread the struct's
//! `__cmp__` function pointer into a new runtime `zap_list_sort_cmp` (instead of
//! the word-compare `zap_list_sort_by`), and `min()` / `max()` call `__cmp__` in
//! the compiled reduce loop. `key=` stays an optional projection, not a
//! requirement for an already-ordered type, and a value struct WITHOUT `__cmp__`
//! still errors with an actionable "add @derive(Ord) … or pass key=" message.
//!
//! Host-only (no LLVM): `lower_module` runs mono + lowering, so these assert the
//! emitted ZIR calls. The actual runtime ordering is proven by the
//! `list_sort_ord` golden on the LLVM CI matrix.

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

fn lower_err_contains(src: &str, needle: &str) {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
    let (_module, errs) = lower_module(&ast);
    assert!(!errs.is_empty(), "expected a lowering error, got none");
    let joined = errs
        .iter()
        .map(|e| format!("{e:?}"))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        joined.contains(needle),
        "expected a lowering error containing {needle:?}, got:\n{joined}"
    );
}

/// Every `Call`/`Invoke` target symbol in the module.
fn called_symbols(m: &Module) -> Vec<String> {
    let mut out = Vec::new();
    for f in &m.funcs {
        for b in &f.blocks {
            for inst in &b.insts {
                match inst {
                    Inst::Call { func, .. } | Inst::Invoke { func, .. } => out.push(func.clone()),
                    _ => {}
                }
            }
        }
    }
    out
}

fn calls(m: &Module, sym: &str) -> bool {
    called_symbols(m).iter().any(|s| s == sym)
}

/// Whether the module takes the address of a function symbol (a comparator
/// handed to the runtime).
fn takes_addr_of(m: &Module, sym: &str) -> bool {
    m.funcs.iter().any(|f| {
        f.blocks.iter().any(|b| {
            b.insts
                .iter()
                .any(|i| matches!(i, Inst::FuncAddr { func, .. } if func == sym))
        })
    })
}

/// A minimal ordered value struct and a `list[Pt]` prelude.
const PT: &str = "@derive(Ord)\nvalue struct Pt:\n    int64 x\n    int64 y\n\n";

#[test]
fn sort_in_place_dispatches_to_cmp_comparator() {
    // `xs.sort()` on an ordered value struct threads the struct's `__cmp__`
    // comparator into `zap_list_sort_cmp`, NOT the word-compare `zap_list_sort_by`.
    let m = lower_ok(&format!(
        "{PT}def main():\n    list[Pt] xs = [Pt(x=2, y=0), Pt(x=1, y=9)]\n    xs.sort()\n"
    ));
    assert!(
        calls(&m, "zap_list_sort_cmp"),
        "struct sort must route through the comparator runtime"
    );
    assert!(
        !calls(&m, "zap_list_sort_by"),
        "struct sort must NOT use the word-compare runtime"
    );
    assert!(
        takes_addr_of(&m, "Pt____cmp__"),
        "the element type's __cmp__ must be handed to the sort as a comparator"
    );
}

#[test]
fn sorted_copy_dispatches_to_cmp_comparator() {
    // `sorted(xs)` copies first, then sorts the copy by `__cmp__`.
    let m = lower_ok(&format!(
        "{PT}def main():\n    list[Pt] xs = [Pt(x=2, y=0), Pt(x=1, y=9)]\n    auto ys = sorted(xs)\n"
    ));
    assert!(
        calls(&m, "zap_list_copy"),
        "sorted() copies the input first"
    );
    assert!(
        calls(&m, "zap_list_sort_cmp"),
        "sorted() of structs must route through the comparator runtime"
    );
    assert!(!calls(&m, "zap_list_sort_by"));
    assert!(takes_addr_of(&m, "Pt____cmp__"));
}

#[test]
fn sort_reverse_still_uses_cmp_comparator() {
    // `reverse=True` is a flag into the same comparator sort.
    let m = lower_ok(&format!(
        "{PT}def main():\n    list[Pt] xs = [Pt(x=2, y=0), Pt(x=1, y=9)]\n    xs.sort(reverse=True)\n"
    ));
    assert!(calls(&m, "zap_list_sort_cmp"));
    assert!(!calls(&m, "zap_list_sort_by"));
    assert!(takes_addr_of(&m, "Pt____cmp__"));
}

#[test]
fn min_max_dispatch_to_cmp() {
    // `min(xs)` / `max(xs)` call the element `__cmp__` in the reduce loop. The
    // derived `__cmp__` may raise (a hand-written one can), so the call is an
    // `invoke`, reached through the operator dispatch (`call_dunder`).
    for b in ["min", "max"] {
        let m = lower_ok(&format!(
            "{PT}def main():\n    list[Pt] xs = [Pt(x=2, y=0), Pt(x=1, y=9)]\n    auto r = {b}(xs)\n"
        ));
        let invokes_cmp = m.funcs.iter().any(|f| {
            f.blocks.iter().any(|b| {
                b.insts
                    .iter()
                    .any(|i| matches!(i, Inst::Invoke { func, .. } if func == "Pt____cmp__"))
            })
        });
        assert!(
            invokes_cmp,
            "{b}() of an ordered struct must invoke the element __cmp__"
        );
    }
}

#[test]
fn min_max_with_default_dispatch_to_cmp() {
    // The `default=` empty-sequence fallback does not change the comparator path.
    let m = lower_ok(&format!(
        "{PT}def main():\n    list[Pt] xs = [Pt(x=2, y=0)]\n    auto r = min(xs, default=Pt(x=0, y=0))\n"
    ));
    let invokes_cmp = m.funcs.iter().any(|f| {
        f.blocks.iter().any(|b| {
            b.insts
                .iter()
                .any(|i| matches!(i, Inst::Invoke { func, .. } if func == "Pt____cmp__"))
        })
    });
    assert!(invokes_cmp, "min(default=) must still order by __cmp__");
}

#[test]
fn sort_with_key_projection_still_uses_word_compare() {
    // `key=` projecting to an int is orthogonal: it still builds a parallel key
    // list and sorts by word (`zap_list_sort_by`), never the struct comparator.
    let m = lower_ok(&format!(
        "{PT}def px(Pt p) -> int64:\n    return p.x\n\n\
         def main():\n    list[Pt] xs = [Pt(x=2, y=0), Pt(x=1, y=9)]\n    xs.sort(key=px)\n"
    ));
    assert!(
        calls(&m, "zap_list_sort_by"),
        "a key= projection sorts by the projected word"
    );
    assert!(
        !calls(&m, "zap_list_sort_cmp"),
        "a key= projection does not use the struct comparator"
    );
}

#[test]
fn hand_written_cmp_is_also_dispatched() {
    // Not only `@derive(Ord)`: a hand-written `__cmp__` is the same comparator.
    let m = lower_ok(
        "value struct Money:\n    int64 cents\n\n    \
         def __cmp__(self, Money other) -> int64:\n        \
         if self.cents < other.cents:\n            return -1\n        \
         if self.cents > other.cents:\n            return 1\n        return 0\n\n\
         def main():\n    list[Money] xs = [Money(cents=3), Money(cents=1)]\n    xs.sort()\n",
    );
    assert!(calls(&m, "zap_list_sort_cmp"));
    assert!(takes_addr_of(&m, "Money____cmp__"));
}

// ----- negatives: an unordered value struct still errors clearly -----

#[test]
fn sort_without_cmp_errors_actionably() {
    // A value struct with no `__cmp__` (and no `@derive(Ord)`) is not orderable;
    // the error names `@derive(Ord)` and the `key=` escape hatch.
    lower_err_contains(
        "value struct Bare:\n    int64 a\n\n\
         def main():\n    list[Bare] xs = [Bare(a=2), Bare(a=1)]\n    xs.sort()\n",
        "@derive(Ord)",
    );
}

#[test]
fn full_user_struct_program_lowers_cleanly() {
    // A combined exercise of every ordered-struct path on a plain `@derive(Ord)`
    // user struct — in-place `sort()`, `sorted(reverse=True)`, `min`/`max`,
    // `min(default=)`, an empty list, and a caught `max([])` ValueError — lowers
    // without error on the host. The runtime VALUES are asserted by the
    // `list_sort_ord` golden; this guards that the whole shape still compiles.
    lower_ok(
        "@derive(Ord)\nvalue struct Pt:\n    int64 x\n    int64 y\n\n\
         def main():\n    \
         list[Pt] xs = [Pt(x=2, y=0), Pt(x=1, y=9), Pt(x=1, y=0)]\n    \
         xs.sort()\n    \
         auto ys = sorted(xs, reverse=True)\n    \
         auto lo = min(xs)\n    \
         auto hi = max(xs)\n    \
         print(str(lo.x) + str(hi.x) + str(len(ys)))\n    \
         list[Pt] empty = []\n    \
         auto d = min(empty, default=Pt(x=7, y=7))\n    \
         print(str(d.x))\n    \
         try:\n        \
         auto bad = max(empty)\n        \
         print(\"no raise\")\n    \
         except ValueError:\n        \
         print(\"caught\")\n",
    );
}

#[test]
fn min_without_cmp_errors_actionably() {
    lower_err_contains(
        "value struct Bare:\n    int64 a\n\n\
         def main():\n    list[Bare] xs = [Bare(a=2), Bare(a=1)]\n    auto r = min(xs)\n",
        "@derive(Ord)",
    );
}
