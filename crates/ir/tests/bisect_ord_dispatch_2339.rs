//! `bisect` over an ordered value struct — lowering (ZIR) checks for
//! zaplang-io/zap#2339.
//!
//! Before #2339 the bisect lowering ordered a sorted `list[T]` by the raw
//! `i64`/`f64`/`ptr` word and rejected `Elem::Struct` outright ("bisect over a
//! list of this element type is not supported (only integers, float64, str, or
//! char)"). An ordered `value struct` — one with `@derive(Ord)` or a
//! hand-written `__cmp__` (D-0047) — could not be searched/inserted even though
//! its `< <= > >=` operators work and `list[T].sort()` orders it (#2329). This
//! is the `bisect` sibling of #2329.
//!
//! The fix threads the element type's `__cmp__` comparator function pointer into
//! new `zap_bisect_*_fn` runtime entry points (the counterpart of the
//! word-compare `_i64`/`_ptr`/`_f64`), matching the binary operators and
//! CPython's `bisect` over comparable objects. A value struct WITHOUT `__cmp__`
//! still errors with an actionable "add @derive(Ord)" message.
//!
//! Host-only (no LLVM): `lower_module` runs mono + lowering, so these assert the
//! emitted ZIR calls and the comparator address. The actual runtime ordering is
//! proven by the `bisect_ord` golden on the LLVM CI matrix.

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

/// Whether the comparator runtime is reached through an `Invoke` (an unwind
/// edge), not a plain `Call`: a hand-written `__cmp__` may raise, so the
/// struct-comparator bisect must carry the edge for a surrounding `try`.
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

/// An ordered value struct and a sorted `list[Pt]` prelude.
const PT: &str = "@derive(Ord)\nvalue struct Pt:\n    int64 x\n    int64 y\n\n";

#[test]
fn bisect_left_dispatches_to_cmp_comparator() {
    let m = lower_ok(&format!(
        "import bisect\n\n{PT}def main():\n    \
         list[Pt] xs = [Pt(x=1, y=0), Pt(x=3, y=0)]\n    \
         auto i = bisect.bisect_left(xs, Pt(x=2, y=0))\n    \
         print(i)\n"
    ));
    assert!(
        calls(&m, "zap_bisect_left_fn"),
        "struct bisect_left must route through the comparator runtime; called: {:?}",
        called_symbols(&m)
    );
    assert!(
        !calls(&m, "zap_bisect_left_ptr") && !calls(&m, "zap_bisect_left_i64"),
        "struct bisect_left must NOT use a word-compare runtime"
    );
    assert!(
        takes_addr_of(&m, "Pt____cmp__"),
        "the element type's __cmp__ must be handed to bisect as a comparator"
    );
    assert!(
        invokes(&m, "zap_bisect_left_fn"),
        "the comparator bisect must be invoked (may raise from a hand-written __cmp__)"
    );
}

#[test]
fn bisect_right_dispatches_to_cmp_comparator() {
    let m = lower_ok(&format!(
        "import bisect\n\n{PT}def main():\n    \
         list[Pt] xs = [Pt(x=1, y=0), Pt(x=3, y=0)]\n    \
         auto i = bisect.bisect_right(xs, Pt(x=2, y=0))\n    \
         print(i)\n"
    ));
    assert!(calls(&m, "zap_bisect_right_fn"));
    assert!(!calls(&m, "zap_bisect_right_ptr"));
    assert!(takes_addr_of(&m, "Pt____cmp__"));
}

#[test]
fn insort_left_dispatches_to_cmp_comparator() {
    let m = lower_ok(&format!(
        "import bisect\n\n{PT}def main():\n    \
         list[Pt] xs = [Pt(x=1, y=0), Pt(x=3, y=0)]\n    \
         bisect.insort_left(xs, Pt(x=2, y=0))\n"
    ));
    assert!(calls(&m, "zap_bisect_insort_left_fn"));
    assert!(!calls(&m, "zap_bisect_insort_left_ptr"));
    assert!(takes_addr_of(&m, "Pt____cmp__"));
}

#[test]
fn insort_right_dispatches_to_cmp_comparator() {
    let m = lower_ok(&format!(
        "import bisect\n\n{PT}def main():\n    \
         list[Pt] xs = [Pt(x=1, y=0), Pt(x=3, y=0)]\n    \
         bisect.insort_right(xs, Pt(x=2, y=0))\n"
    ));
    assert!(calls(&m, "zap_bisect_insort_right_fn"));
    assert!(!calls(&m, "zap_bisect_insort_right_ptr"));
    assert!(takes_addr_of(&m, "Pt____cmp__"));
}

#[test]
fn insort_boxes_a_returned_value_struct_before_inserting() {
    let module = lower_ok(&format!(
        "import bisect\n\n{PT}def make() -> Pt:\n    return Pt(x=2, y=0)\n\n\
         def main():\n    list[Pt] xs = []\n    bisect.insort(xs, make())\n"
    ));
    let main = module.funcs.iter().find(|func| func.is_main).unwrap();
    let insts = || main.blocks.iter().flat_map(|block| &block.insts);
    let inserted = insts()
        .find_map(|inst| match inst {
            Inst::Call { func, args, .. } | Inst::Invoke { func, args, .. }
                if func == "zap_bisect_insort_right_fn" =>
            {
                Some(args[1])
            }
            _ => None,
        })
        .expect("insort must take the comparator path");
    assert!(
        insts().any(|inst| matches!(inst, Inst::StructNew { dest, .. } if *dest == inserted)),
        "the inserted value must outlive the caller's return spill"
    );
}

#[test]
fn hand_written_cmp_struct_dispatches_to_comparator() {
    // A hand-written `__cmp__` (no @derive(Ord)) is equally accepted — bisect
    // uses the same `lookup_dunder`/`struct_has_dunder` test the operators use.
    let hand = "value struct W:\n    int64 v\n    \
                def __cmp__(self, W o) -> int64:\n        \
                if self.v < o.v:\n            return -1\n        \
                if self.v > o.v:\n            return 1\n        \
                return 0\n\n";
    let m = lower_ok(&format!(
        "import bisect\n\n{hand}def main():\n    \
         list[W] xs = [W(v=1), W(v=3)]\n    \
         auto i = bisect.bisect_left(xs, W(v=2))\n    \
         print(i)\n"
    ));
    assert!(calls(&m, "zap_bisect_left_fn"));
    assert!(takes_addr_of(&m, "W____cmp__"));
}

#[test]
fn scalar_bisect_still_uses_the_word_comparator() {
    // Regression guard: an `int64`/`str` element keeps the word-compare path —
    // the struct dispatch is additive, not a replacement.
    let m = lower_ok(
        "import bisect\n\ndef main():\n    \
         list[int64] xs = [1, 3, 5]\n    \
         auto i = bisect.bisect_left(xs, 4)\n    \
         print(i)\n",
    );
    assert!(calls(&m, "zap_bisect_left_i64"));
    assert!(!calls(&m, "zap_bisect_left_fn"));
}

#[test]
fn unordered_value_struct_errors_with_an_actionable_message() {
    // A value struct with NO `__cmp__` still cannot be bisected; the error names
    // @derive(Ord) as the fix (not just "not supported").
    let plain = "value struct P:\n    int64 x\n\n";
    lower_err_contains(
        &format!(
            "import bisect\n\n{plain}def main():\n    \
             list[P] xs = [P(x=1), P(x=3)]\n    \
             auto i = bisect.bisect_left(xs, P(x=2))\n    \
             print(i)\n"
        ),
        "@derive(Ord)",
    );
}
