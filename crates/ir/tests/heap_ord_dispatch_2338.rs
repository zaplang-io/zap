//! `heap[T]` holding an ordered value struct — lowering (ZIR) checks for
//! zaplang-io/zap#2338.
//!
//! Before #2338 the heap ordered its elements by their raw `i64`/`str`/`f64`
//! word and rejected `Elem::Struct` at lowering (`heap_elem_of` /
//! `heap_orderable`), so an ordered `value struct` — one with `@derive(Ord)` or
//! a hand-written `__cmp__` (D-0047) — could not be a heap element even though
//! its `< <= > >=` operators work and `list[T].sort()` orders it (#2329). This
//! is the `heap[T]` sibling of #2329.
//!
//! The fix threads the element type's `__cmp__` comparator function pointer into
//! the heap: `heap[T]()` / `heap[T](xs)` lower to `zap_heap_new_cmp` /
//! `zap_heap_from_list_cmp` carrying the comparator, and `heap.nlargest` /
//! `nsmallest` without a key= over a struct list to `zap_heap_topk_cmp`. Because
//! `push` / `pushpop` / `replace` sift through that comparator (a hand-written
//! `__cmp__` may raise), they lower to an `Invoke`. A value struct WITHOUT
//! `__cmp__` still errors with an actionable "@derive(Ord)" message.
//!
//! Host-only (no LLVM): `lower_module` runs mono + lowering, so these assert the
//! emitted ZIR calls and the comparator address. The actual runtime ordering is
//! proven by the `heap_ord` golden on the LLVM CI matrix.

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

fn invokes(m: &Module, sym: &str) -> bool {
    m.funcs.iter().any(|f| {
        f.blocks.iter().any(|b| {
            b.insts
                .iter()
                .any(|i| matches!(i, Inst::Invoke { func, .. } if func == sym))
        })
    })
}

fn takes_addr_of(m: &Module, sym: &str) -> bool {
    m.funcs.iter().any(|f| {
        f.blocks.iter().any(|b| {
            b.insts
                .iter()
                .any(|i| matches!(i, Inst::FuncAddr { func, .. } if func == sym))
        })
    })
}

const PT: &str = "@derive(Ord)\nvalue struct Pt:\n    int64 x\n    int64 y\n\n";

#[test]
fn empty_heap_construction_threads_the_cmp_comparator() {
    // `heap[Pt]()` builds a comparator heap carrying the element `__cmp__`, NOT
    // the word-compare `zap_heap_new`.
    let m = lower_ok(&format!(
        "{PT}def main():\n    auto h = heap[Pt]()\n    h.push(Pt(x=2, y=0))\n    print(len(h))\n"
    ));
    assert!(
        calls(&m, "zap_heap_new_cmp"),
        "struct heap construction must route through the comparator runtime; called: {:?}",
        called_symbols(&m)
    );
    assert!(
        !calls(&m, "zap_heap_new"),
        "struct heap construction must NOT use the word-compare zap_heap_new"
    );
    assert!(
        takes_addr_of(&m, "Pt____cmp__"),
        "the element type's __cmp__ must be handed to the heap as a comparator"
    );
    assert!(
        invokes(&m, "zap_heap_push_ptr"),
        "a struct push sifts through __cmp__ (may raise) so it must be invoked"
    );
}

#[test]
fn heapify_construction_threads_the_cmp_comparator() {
    // `heap[Pt](xs)` (O(n) heapify) threads the comparator into
    // `zap_heap_from_list_cmp`.
    let m = lower_ok(&format!(
        "{PT}def main():\n    \
         list[Pt] xs = [Pt(x=2, y=0), Pt(x=1, y=9)]\n    \
         auto h = heap[Pt](xs)\n    print(len(h))\n"
    ));
    assert!(calls(&m, "zap_heap_from_list_cmp"));
    assert!(!calls(&m, "zap_heap_from_list"));
    assert!(takes_addr_of(&m, "Pt____cmp__"));
}

#[test]
fn max_heap_construction_threads_the_cmp_comparator() {
    // `cmp="max"` still goes through the comparator path (dir flips inside).
    let m = lower_ok(&format!(
        "{PT}def main():\n    auto h = heap[Pt](cmp=\"max\")\n    h.push(Pt(x=1, y=0))\n    print(len(h))\n"
    ));
    assert!(calls(&m, "zap_heap_new_cmp"));
    assert!(takes_addr_of(&m, "Pt____cmp__"));
}

#[test]
fn pop_and_peek_over_a_struct_heap_use_the_ptr_entry_points() {
    // pop/peek read the root as a pointer word (struct element) and already
    // carry the empty-heap IndexError unwind edge.
    let m = lower_ok(&format!(
        "{PT}def main():\n    auto h = heap[Pt]()\n    h.push(Pt(x=1, y=0))\n    \
         auto top = h.peek()\n    auto popped = h.pop()\n    print(str(top.x + popped.x))\n"
    ));
    assert!(invokes(&m, "zap_heap_pop_ptr"));
    assert!(invokes(&m, "zap_heap_peek_ptr"));
}

#[test]
fn replace_and_pushpop_over_a_struct_heap_are_invoked() {
    // replace/pushpop sift through __cmp__, so both must be invoked (replace
    // also for its empty-heap IndexError).
    let m = lower_ok(&format!(
        "{PT}def main():\n    auto h = heap[Pt]([Pt(x=1, y=0)])\n    \
         auto a = h.replace(Pt(x=5, y=0))\n    \
         auto b = h.pushpop(Pt(x=0, y=0))\n    print(str(a.x + b.x))\n"
    ));
    assert!(invokes(&m, "zap_heap_replace_ptr"));
    assert!(invokes(&m, "zap_heap_pushpop_ptr"));
}

#[test]
fn nlargest_nsmallest_over_a_struct_list_use_the_cmp_topk() {
    // Without a key=, `heap.nlargest` / `nsmallest` over a `list[Pt]` order by
    // the element `__cmp__` via `zap_heap_topk_cmp`.
    let m = lower_ok(&format!(
        "{PT}def main():\n    \
         list[Pt] xs = [Pt(x=2, y=0), Pt(x=1, y=9), Pt(x=3, y=0)]\n    \
         auto top = heap.nlargest(2, xs)\n    \
         auto bot = heap.nsmallest(2, xs)\n    print(str(len(top) + len(bot)))\n"
    ));
    assert!(
        calls(&m, "zap_heap_topk_cmp"),
        "struct nlargest/nsmallest must route through the comparator topk; called: {:?}",
        called_symbols(&m)
    );
    assert!(!calls(&m, "zap_heap_topk"));
    assert!(takes_addr_of(&m, "Pt____cmp__"));
}

#[test]
fn hand_written_cmp_struct_heap_dispatches_to_comparator() {
    let hand = "value struct W:\n    int64 v\n    \
                def __cmp__(self, W o) -> int64:\n        \
                if self.v < o.v:\n            return -1\n        \
                if self.v > o.v:\n            return 1\n        \
                return 0\n\n";
    let m = lower_ok(&format!(
        "{hand}def main():\n    auto h = heap[W]()\n    h.push(W(v=2))\n    print(len(h))\n"
    ));
    assert!(calls(&m, "zap_heap_new_cmp"));
    assert!(takes_addr_of(&m, "W____cmp__"));
}

#[test]
fn scalar_heap_still_uses_the_word_construction() {
    // Regression guard: an int64 heap keeps the word-compare path.
    let m =
        lower_ok("def main():\n    auto h = heap[int64]()\n    h.push(3)\n    print(h.pop())\n");
    assert!(calls(&m, "zap_heap_new"));
    assert!(!calls(&m, "zap_heap_new_cmp"));
}

#[test]
fn unordered_value_struct_heap_errors_with_an_actionable_message() {
    let plain = "value struct P:\n    int64 x\n\n";
    lower_err_contains(
        &format!("{plain}def main():\n    auto h = heap[P]()\n    print(len(h))\n"),
        "@derive(Ord)",
    );
}

#[test]
fn tuple_heap_element_uses_a_generated_comparator() {
    let m = lower_ok("def main():\n    auto h = heap[(int64, int64)]()\n    h.push((1, 2))\n");
    assert!(calls(&m, "zap_heap_new_cmp"));
    let comparator = m
        .funcs
        .iter()
        .find(|f| f.name.starts_with("$heap_tuple_cmp"))
        .unwrap();
    assert!(takes_addr_of(&m, &comparator.name));
    lower_err_contains(
        "def main():\n    auto h = heap[(int64, list[int64])]()\n",
        "heap cannot order tuple component list[int64]",
    );
}

#[test]
fn unordered_named_tuple_component_reports_its_type() {
    let plain = "value struct Unordered:\n    str label\n\n";
    let body = "def main():\n    auto h = heap[(int64, (str, Unordered))]()\n";
    lower_err_contains(
        &format!("{plain}{body}"),
        "heap cannot order tuple component Unordered",
    );
}
