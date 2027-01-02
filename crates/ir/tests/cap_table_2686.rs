//! Stores through an advanced subscript, as lowering reads them (epic #2645):
//! an index array combined with other axes (`m[ix, 0:1] = v`, #2686), a lone
//! index array or mask (#2690), their augmented and chained forms (#2689),
//! and the mask shape check of a mixed subscript (#2691).
//!
//! These pin the LOWERED code: every advanced store, whatever its parts, goes
//! through ONE selection (`fancy_select`) that a read of the same subscript
//! builds, written by `zap_array_fancy_assign_scalar` (a numeric scalar) or
//! `zap_array_fancy_assign_array` (a value array, NumPy-broadcast), both
//! `invoke`s (IndexError / ValueError); an `OP=` reads the selection once
//! (`zap_array_fancy`), combines, and writes it back through the SAME spec,
//! so each index is evaluated once; a mask part is shape-checked
//! (`zap_array_mask_axes_check`) before `zap_array_nonzero_axis` expands it;
//! the retired per-kind scatter kernels are never called. Runtime values
//! (NumPy semantics) are pinned by the `cap_range_fancy_2662` golden.

use zapc_ir::{lower_module, Func, Inst, Module, Value};
use zapc_syntax::parser::parse_str;

fn parse(src: &str) -> zapc_syntax::ast::Module {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}\n{src}");
    ast
}

#[track_caller]
fn lower_ok(src: &str) -> Module {
    let (module, errs) = lower_module(&parse(src));
    assert!(errs.is_empty(), "lower errors: {errs:?}\n{src}");
    module
}

#[track_caller]
fn func<'m>(m: &'m Module, name: &str) -> &'m Func {
    m.funcs
        .iter()
        .find(|f| f.name == name)
        .unwrap_or_else(|| panic!("no function `{name}` in the module"))
}

/// Every runtime call in `main`, as `(callee, args, is_invoke)`.
fn main_calls(src: &str) -> Vec<(String, Vec<Value>, bool)> {
    let m = lower_ok(src);
    let mut out = Vec::new();
    for b in &func(&m, "main").blocks {
        for inst in &b.insts {
            match inst {
                Inst::Call { func, args, .. } => out.push((func.clone(), args.clone(), false)),
                Inst::Invoke { func, args, .. } => out.push((func.clone(), args.clone(), true)),
                _ => {}
            }
        }
    }
    out
}

fn names(c: &[(String, Vec<Value>, bool)]) -> Vec<String> {
    c.iter().map(|(n, _, _)| n.clone()).collect()
}

fn count(c: &[(String, Vec<Value>, bool)], want: &str) -> usize {
    c.iter().filter(|(n, _, _)| n == want).count()
}

fn main_of(decls: &str, body: &str) -> String {
    let mut s = String::from("def main():\n");
    for line in decls.lines().chain(body.lines()) {
        s.push_str("    ");
        s.push_str(line);
        s.push('\n');
    }
    s
}

const DECLS: &str = "auto a = array[i64]([1, 2, 3])\n\
                     auto m = array[i64]([[1, 2, 3], [4, 5, 6], [7, 8, 9]])\n\
                     auto t = array[i64]([[[0, 1], [2, 3]], [[4, 5], [6, 7]]])\n\
                     auto f = array[f64]([0.5, 1.5, 2.5])\n\
                     auto ix = array[i64]([0, 2])\n\
                     auto jx = array[i64]([1, 0])\n\
                     auto mk = array[bool]([True, False, True])\n\
                     auto mk2 = array[bool]([[True, False, True], [False, True, False], [True, True, True]])\n\
                     auto v2 = array[i64]([7, 8])";

/// `body` lowers to exactly one `want` store, as an `invoke`, and none of the
/// retired kernels.
#[track_caller]
fn assert_fancy_store(body: &str, want: &str) {
    let src = main_of(DECLS, body);
    let c = main_calls(&src);
    let hits: Vec<_> = c.iter().filter(|(n, _, _)| n == want).collect();
    assert_eq!(hits.len(), 1, "{body}: {:?}", names(&c));
    assert!(hits[0].2, "{body}: {want} must be an invoke");
    for retired in [
        "zap_array_scatter_scalar",
        "zap_array_scatter_array",
        "zap_array_mask_assign_scalar",
        "zap_array_mask_assign_array",
    ] {
        assert_eq!(count(&c, retired), 0, "{body}: {retired} is retired");
    }
}

// --- every advanced subscript shape is one selection store --------------------

#[test]
fn scalar_stores_through_every_advanced_shape() {
    for body in [
        // #2686: an index array with a slice, an integer, a full axis, or
        // another index array, in any position.
        "m[ix, 0:1] = 5",
        "m[ix, 1:] = 5",
        "m[ix, ::-1] = 5",
        "m[0:2, ix] = 5",
        "m[:, ix] = 5",
        "m[ix, 0] = 5",
        "m[1, ix] = 5",
        "m[-1, ix] = 5",
        "m[ix, jx] = 5",
        "t[ix[0:1], 0:2, jx] = 5",
        "t[0, ix[0:1], 1:] = 5",
        // #2690: a lone index array (1-D and N-D targets) or mask.
        "a[ix] = 5",
        "m[ix] = 5",
        "a[mk] = 5",
        "m[mk2] = 5",
        "a[a > 1] = 0",
        // #2691: a mask with other axes.
        "m[mk, 0] = 5",
        "m[0:2, mk] = 5",
        // Float, bool and unsigned scalars.
        "a[ix] = 2.5",
        "f[ix] = 1",
        "a[ix] = True",
    ] {
        assert_fancy_store(body, "zap_array_fancy_assign_scalar");
    }
}

#[test]
fn array_stores_through_every_advanced_shape() {
    for body in [
        "m[ix, 0:2] = array[i64]([[1, 2], [3, 4]])",
        "m[ix, 0:2] = v2",
        "m[:, ix] = array[i64]([[1], [2], [3]])",
        "m[ix, jx] = v2",
        "m[ix] = array[i64]([9, 8, 7])",
        "a[ix] = v2",
        "a[ix] = a[jx]",
        "a[mk] = v2",
        "a[ix] = a",
        "m[mk, 0] = v2",
        "f[ix] = v2",
        "a[ix] = f[0:2]",
    ] {
        assert_fancy_store(body, "zap_array_fancy_assign_array");
    }
}

#[test]
fn a_store_and_a_read_of_the_same_subscript_build_the_same_spec_shape() {
    // The store passes (array, spec, ndim, index arrays, ...); the read
    // passes (array, spec, ndim, index arrays). The rank argument is the
    // array's static rank as a constant in both.
    let c = main_calls(&main_of(DECLS, "print(m[ix, 0:1].size)\nm[ix, 0:1] = 5"));
    let read: Vec<_> = c
        .iter()
        .filter(|(n, _, _)| n == "zap_array_fancy")
        .collect();
    let store: Vec<_> = c
        .iter()
        .filter(|(n, _, _)| n == "zap_array_fancy_assign_scalar")
        .collect();
    assert_eq!((read.len(), store.len()), (1, 1), "{:?}", names(&c));
    assert_eq!(read[0].1.len(), 4);
    assert_eq!(
        store[0].1.len(),
        7,
        "(arr, spec, ndim, adv, si, sf, is_float)"
    );
    let a = main_calls(&main_of(DECLS, "m[ix, 0:1] = v2"));
    let s: Vec<_> = a
        .iter()
        .filter(|(n, _, _)| n == "zap_array_fancy_assign_array")
        .collect();
    assert_eq!(s[0].1.len(), 5, "(arr, spec, ndim, adv, value)");
}

// --- OP= and chained stores (#2689) -------------------------------------------

#[test]
fn augmented_stores_read_once_and_write_back_through_the_same_selection() {
    for body in [
        "a[ix] += 1",
        "a[ix] -= a[jx]",
        "a[mk] *= 10",
        "m[ix] += 1",
        "m[ix, 0:1] += 1",
        "m[0, ix] -= v2",
        "m[ix, jx] *= 2",
        "m[mk, 0] += 1",
        "f[ix] /= 2.0",
        "m[ix, 0:1] *= 2.5",
    ] {
        let c = main_calls(&main_of(DECLS, body));
        let reads: Vec<_> = c
            .iter()
            .filter(|(n, _, _)| n == "zap_array_fancy")
            .collect();
        let writes: Vec<_> = c
            .iter()
            .filter(|(n, _, _)| n == "zap_array_fancy_assign_array")
            .collect();
        assert_eq!(reads.len(), 1, "{body}: {:?}", names(&c));
        assert_eq!(writes.len(), 1, "{body}: {:?}", names(&c));
        assert!(reads[0].2 && writes[0].2, "{body}: both raise");
        // The same array, spec, rank and index-array list: each index is
        // evaluated exactly once.
        assert_eq!(reads[0].1[..4], writes[0].1[..4], "{body}");
    }
}

#[test]
fn an_augmented_store_evaluates_its_index_once() {
    // The index expression builds a fresh array: one build for read + write.
    let base = count(&main_calls(&main_of(DECLS, "")), "zap_array_new");
    let c = main_calls(&main_of(DECLS, "a[array[i64]([0, 0])] += 1"));
    assert_eq!(count(&c, "zap_array_fancy"), 1, "{:?}", names(&c));
    // The `+ 1` combine may allocate its own result; the index is built once.
    let built = count(&c, "zap_array_new") - base;
    let c2 = main_calls(&main_of(DECLS, "auto k = array[i64]([0, 0])\na[k] += 1"));
    assert_eq!(
        built,
        count(&c2, "zap_array_new") - base,
        "an inline index array is built exactly as often as a named one"
    );
}

#[test]
fn chained_stores_through_advanced_subscripts() {
    let c = main_calls(&main_of(DECLS, "a[ix] = m[ix, 0] = 3"));
    assert_eq!(
        count(&c, "zap_array_fancy_assign_scalar"),
        2,
        "{:?}",
        names(&c)
    );
    let c = main_calls(&main_of(DECLS, "a[mk] = a[ix] = v2"));
    assert_eq!(
        count(&c, "zap_array_fancy_assign_array"),
        2,
        "{:?}",
        names(&c)
    );
}

// --- mask parts are shape-checked (#2691) -------------------------------------

#[test]
fn every_mask_part_is_checked_before_it_is_expanded() {
    for (body, checks) in [
        ("a[mk] = 0", 1),
        ("m[mk2] = 0", 1),
        ("m[mk, 0] = 0", 1),
        ("m[0:2, mk] = 0", 1),
        ("m[mk, mk] = 0", 2),
        ("a[mk] += 1", 1),
        // Reads of a mixed subscript are checked too.
        ("print(m[mk, 0].size)", 1),
        ("print(m[0, mk].size)", 1),
    ] {
        let c = main_calls(&main_of(DECLS, body));
        assert_eq!(count(&c, "zap_array_mask_axes_check"), checks, "{body}");
        let first_check = c
            .iter()
            .position(|(n, _, _)| n == "zap_array_mask_axes_check")
            .unwrap();
        let first_expand = c
            .iter()
            .position(|(n, _, _)| n == "zap_array_nonzero_axis")
            .unwrap();
        assert!(first_check < first_expand, "{body}: check before expand");
        assert!(
            c.iter()
                .filter(|(n, _, _)| n == "zap_array_mask_axes_check")
                .all(|(_, _, inv)| *inv),
            "{body}: the check raises IndexError"
        );
    }
    // A lone mask READ keeps `zap_array_mask_select` (it checks its own shape).
    let c = main_calls(&main_of(DECLS, "print(a[mk].size)"));
    assert_eq!(count(&c, "zap_array_mask_select"), 1);
    assert_eq!(count(&c, "zap_array_mask_axes_check"), 0);
}

// --- what did not change -------------------------------------------------------

#[test]
fn basic_index_stores_keep_their_kernels() {
    for (body, want) in [
        ("m[0, 1] = 7", "zap_array_set_i64"),
        ("a[1] = 7", "zap_array_set_i64"),
        ("m[0] = v2[0]", "zap_array_assign_scalar"),
        ("m[:, 0] = 1", "zap_array_assign_scalar"),
        ("m[0:2, 1:] = 0", "zap_array_assign_scalar"),
        ("a[0:2] = v2", "zap_array_assign_array"),
    ] {
        let c = main_calls(&main_of(DECLS, body));
        assert!(
            names(&c).contains(&want.to_string()),
            "{body}: {:?}",
            names(&c)
        );
        for n in [
            "zap_array_fancy_assign_scalar",
            "zap_array_fancy_assign_array",
        ] {
            assert_eq!(count(&c, n), 0, "{body}");
        }
    }
    // A lone integer-index-array READ keeps the axis-0 gather.
    let c = main_calls(&main_of(DECLS, "print(a[ix].size)"));
    assert_eq!(count(&c, "zap_array_take"), 1);
}

// --- a slice-expression index is a value (#2696) ------------------------------

#[test]
fn a_slice_expression_index_is_an_index_array_not_an_axis_slice() {
    // Before #2696 `ix[0:1]` as an index part was read as the bare slice
    // `0:1`, and `ix` was never evaluated.
    for (body, want, slices_of_ix) in [
        ("print(a[ix[0:1]].size)", "zap_array_take", 1),
        ("a[ix[0:1]] = 9", "zap_array_fancy_assign_scalar", 1),
        ("a[ix[::-1]] = v2", "zap_array_fancy_assign_array", 1),
        ("a[ix[0:1]] += 1", "zap_array_fancy_assign_array", 1),
        ("print(m[ix[0:1], 0].size)", "zap_array_fancy", 1),
        ("m[ix[0:1], 0] = 9", "zap_array_fancy_assign_scalar", 1),
        ("m[0, jx[1:]] = 9", "zap_array_fancy_assign_scalar", 1),
        ("m[ix[0:1], 0:2] = v2", "zap_array_fancy_assign_array", 1),
    ] {
        let c = main_calls(&main_of(DECLS, body));
        assert!(
            names(&c).contains(&want.to_string()),
            "{body}: {:?}",
            names(&c)
        );
        // `ix[a:b]` / `jx[a:]` is a 1-D unit slice of the index array
        // (`zap_array_slice`) or a stepped one (`zap_array_slice_axis`).
        let sl = count(&c, "zap_array_slice") + count(&c, "zap_array_slice_axis");
        assert!(
            sl >= slices_of_ix,
            "{body}: the index's own slice: {:?}",
            names(&c)
        );
    }
    // A bare axis slice in a multi-axis subscript is still a view store.
    let c = main_calls(&main_of(DECLS, "m[0:1, 0] = 9"));
    assert_eq!(count(&c, "zap_array_fancy_assign_scalar"), 0);
    assert_eq!(count(&c, "zap_array_assign_scalar"), 1);
}

#[test]
fn a_non_integer_index_part_of_a_store_is_a_located_error() {
    // Sema does not type-check array index parts yet (#2627); lowering
    // reports the part, not the whole statement.
    for (decl, body, part) in [
        ("float64 x = 0.5", "m[ix, x] = 1", "x"),
        ("float64 x = 0.5", "m[x, 0:1] = 1", "x"),
        ("str k = \"0\"", "m[0:1, k] += 1", "k"),
    ] {
        let src = main_of(&format!("{DECLS}\n{decl}"), body);
        let (_, errs) = zapc_ir::without_backstop_assertions(|| lower_module(&parse(&src)));
        let e = errs
            .first()
            .unwrap_or_else(|| panic!("{body}: expected an error"));
        assert!(
            e.message.contains("array indices must be integers"),
            "{e:?}"
        );
        let at = src.rfind(part).unwrap() as u32;
        assert_eq!(e.span.map(|s| s.start), Some(at), "{body}: {e:?}");
    }
}
