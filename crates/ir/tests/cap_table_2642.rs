//! Lowering's side of the capability table's subscript rows (#2642,
//! Discussion #2637, epic #2645): load `c[i]`, store `c[i] = v` (and the
//! write of `c[i] OP= v`), `del c[i]`.
//!
//! Lowering repeats sema's lookup on its concrete ZIR type, then emits the
//! strategy the cell names. These host-side checks (no LLVM, no sema) pin the
//! SHAPE of every `Lower` cell's emitted code — the runtime entry point,
//! whether it is an `invoke` (an `IndexError` / `KeyError` unwind edge), the
//! dunder symbol — and that a `Reject` cell is a located error naming the
//! source type. The front-end cells are pinned by
//! `crates/sema/tests/cap_table_2642.rs`; byte-identical `zap ir` for the
//! corpus was checked when the rows landed; the printed values are pinned end
//! to end by the `cap_subscript_2642` golden on CI.

use zapc_ir::{lower_module, Func, Inst, Module};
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
fn lower_err(src: &str) -> zapc_ir::LowerError {
    let (_, errs) = zapc_ir::without_backstop_assertions(|| lower_module(&parse(src)));
    assert!(!errs.is_empty(), "expected a lowering error\n{src}");
    errs.into_iter().next().unwrap()
}

#[track_caller]
fn func<'m>(m: &'m Module, name: &str) -> &'m Func {
    m.funcs
        .iter()
        .find(|f| f.name == name)
        .unwrap_or_else(|| panic!("no function `{name}` in the module"))
}

/// Every runtime call in `f`, as `(callee, is_invoke)`.
fn calls(f: &Func) -> Vec<(String, bool)> {
    let mut out = Vec::new();
    for b in &f.blocks {
        for inst in &b.insts {
            match inst {
                Inst::Call { func, .. } => out.push((func.clone(), false)),
                Inst::Invoke { func, .. } => out.push((func.clone(), true)),
                _ => {}
            }
        }
    }
    out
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

/// `src` lowers and `main` calls `func`, as an `invoke` when `invoke`.
#[track_caller]
fn assert_call(src: &str, want: &str, invoke: bool) {
    let m = lower_ok(src);
    let got = calls(func(&m, "main"));
    assert!(
        got.iter().any(|(c, i)| c == want && *i == invoke),
        "expected {} to {want}, got {got:?}\n{src}",
        if invoke { "an invoke" } else { "a plain call" }
    );
}

/// `src` lowers and `main` calls the user function / dunder `name` (a call
/// into user code may raise, so it is an `invoke` or a call).
#[track_caller]
fn assert_calls_fn(src: &str, name: &str) {
    let m = lower_ok(src);
    let got = calls(func(&m, "main"));
    assert!(
        got.iter().any(|(c, _)| c == name),
        "expected a call to {name}, got {got:?}\n{src}"
    );
}

#[track_caller]
fn assert_err(src: &str, needles: &[&str]) -> zapc_ir::LowerError {
    let e = lower_err(src);
    for n in needles {
        assert!(e.message.contains(n), "message should mention `{n}`: {e:?}");
    }
    assert!(!e.message.contains('$'), "a mangled name leaked: {e:?}");
    e
}

const GRID: &str = "\
struct Grid:
    list[int64] xs
    def __getitem__(self, int64 i) -> int64:
        return self.xs[i]
    def __setitem__(self, int64 i, int64 v):
        self.xs[i] = v
    def __delitem__(self, int64 i):
        self.xs.pop(i)
struct Writer:
    list[int64] xs
    def __setitem__(self, int64 i, int64 v):
        self.xs[i] = v
struct Reader:
    def __getitem__(self, int64 key) -> int64:
        return key
struct Plain:
    int64 x
";

fn with_grid(decls: &str, body: &str) -> String {
    format!("{GRID}{}", main_of(decls, body))
}

// --- load ---------------------------------------------------------------------

#[test]
fn load_runtime_cells_raise_through_an_invoke() {
    // Every positional read raises a catchable IndexError / KeyError, so it
    // must be an `invoke` inside a `try` (#383, #1566, #2174).
    for (decl, expr, rt) in [
        ("list[int64] xs = [1, 2]", "xs[0]", "zap_list_get_i64"),
        (
            "tuple[int64] t = tuple[int64]([1, 2])",
            "t[1]",
            "zap_list_get_i64",
        ),
        (
            "deque[int64] q = deque[int64]([1])",
            "q[0]",
            "zap_deque_get_i64",
        ),
        (
            "dict[str, int64] d = {\"a\": 1}",
            "d[\"a\"]",
            "zap_dict_index_str_i64",
        ),
        ("str s = \"abc\"", "s[0]", "zap_str_index"),
        ("bytes b = b\"ab\"", "b[1]", "zap_bytes_index"),
        ("auto ba = bytearray(b\"ab\")", "ba[0]", "zap_bytearray_get"),
        ("auto r = range(5)", "r[2]", "zap_range_get"),
    ] {
        let src = main_of(decl, &format!("print({expr})"));
        assert_call(&src, rt, true);
    }
}

#[test]
fn load_tuple_field_is_a_field_read() {
    let m = lower_ok(&main_of("auto t = (1, \"a\")", "print(t[1])"));
    let f = func(&m, "main");
    assert!(
        f.blocks
            .iter()
            .flat_map(|b| &b.insts)
            .any(|i| matches!(i, Inst::FieldGet { idx: 1, .. })),
        "a constant tuple index reads its field"
    );
}

#[test]
fn load_tuple_index_rules_are_kept() {
    assert_err(
        &main_of("auto t = (1, 2)", "print(t[5])"),
        &["out of range"],
    );
    assert_err(
        &main_of("auto t = (1, 2)\nint64 i = 0", "print(t[i])"),
        &["compile-time-constant"],
    );
}

#[test]
fn load_struct_calls_getitem() {
    assert_calls_fn(
        &with_grid("Grid g = Grid([1])", "print(g[0])"),
        "Grid____getitem__",
    );
}

#[test]
fn load_integer_index_kinds_lower() {
    for idx in ["0", "int32(0)", "uint8(0)", "True"] {
        assert_call(
            &main_of("list[int64] xs = [1]", &format!("print(xs[{idx}])")),
            "zap_list_get_i64",
            true,
        );
    }
    // A `uint64` index goes through `zap_uindex` so a huge value is never a
    // from-the-end offset (#552).
    assert_call(
        &main_of("list[int64] xs = [1]\nuint64 u = uint64(0)", "print(xs[u])"),
        "zap_uindex",
        false,
    );
}

#[test]
fn load_non_integer_index_is_a_located_error() {
    for (decl, base) in [
        ("list[int64] xs = [1]", "xs"),
        ("str s = \"ab\"", "s"),
        ("bytes b = b\"ab\"", "b"),
        ("auto ba = bytearray(b\"ab\")", "ba"),
        ("deque[int64] q = deque[int64]([1])", "q"),
        ("auto r = range(3)", "r"),
    ] {
        let src = main_of(decl, &format!("print({base}[\"k\"])"));
        let e = assert_err(&src, &["indices must be integers", "not str"]);
        let at = src.rfind("\"k\"").unwrap();
        assert_eq!(e.span.map(|s| s.start as usize), Some(at), "{e:?}");
    }
}

#[test]
fn load_optional_container_is_a_located_error() {
    let src = main_of("Optional[list[int64]] a = [1]", "print(a[0])");
    let e = assert_err(&src, &["possibly-None"]);
    assert!(e.span.is_some(), "{e:?}");
}

#[test]
fn load_struct_without_getitem_is_a_located_error() {
    for (decl, base, ty) in [
        ("Plain p = Plain(1)", "p", "Plain"),
        ("Writer w = Writer([1])", "w", "Writer"),
    ] {
        let src = with_grid(decl, &format!("print({base}[0])"));
        let e = assert_err(&src, &[ty, "__getitem__"]);
        assert!(e.span.is_some(), "{e:?}");
    }
}

#[test]
fn load_views_read_their_window_not_field_0() {
    // `v[0]` read field 0 of the view's layout (the whole backing string);
    // since #2668 it reads the window (cap_table_views_2668 covers it).
    let sv = main_of("str s = \"abc\"\nstrview v = s.view()", "print(v[0])");
    let bv = main_of("bytes b = b\"abc\"\nbytesview v = b.view()", "print(v[0])");
    for (src, rt) in [(sv, "zap_strview_index"), (bv, "zap_bytesview_index")] {
        let m = lower_ok(&src);
        let got = calls(func(&m, "main"));
        assert!(got.iter().any(|(c, i)| c == rt && *i), "{got:?}");
    }
}

#[test]
fn load_non_subscriptable_is_a_located_error() {
    for decl in ["set[int64] s = {1}", "heap[int64] s = heap[int64]()"] {
        let src = main_of(decl, "print(s[0])");
        let e = assert_err(&src, &["not subscriptable"]);
        assert!(e.span.is_some(), "{e:?}");
    }
}

// --- store ----------------------------------------------------------------

#[test]
fn store_runtime_cells() {
    for (decl, stmt, rt, invoke) in [
        (
            "list[int64] xs = [1]",
            "xs[0] = 5",
            "zap_list_set_i64",
            false,
        ),
        (
            "deque[int64] q = deque[int64]([1])",
            "q[0] = 5",
            "zap_deque_set_i64",
            true,
        ),
        (
            "dict[str, int64] d = {}",
            "d[\"a\"] = 1",
            "zap_dict_set_str_i64",
            false,
        ),
        (
            "auto ba = bytearray(b\"ab\")",
            "ba[0] = 65",
            "zap_bytearray_set",
            true,
        ),
        (
            "auto a = array[f64]([1.0])",
            "a[0] = 5.0",
            "zap_array_set_f64",
            true,
        ),
    ] {
        assert_call(&main_of(decl, stmt), rt, invoke);
    }
}

#[test]
fn store_struct_calls_setitem_even_without_getitem() {
    assert_calls_fn(
        &with_grid("Writer w = Writer([1])", "w[0] = 5"),
        "Writer____setitem__",
    );
}

#[test]
fn store_chained_bytearray_target_lowers() {
    // A chained target re-uses the evaluated value: the bytearray cell is
    // lowered there too, not only for a single target.
    let src = main_of("auto ba = bytearray(b\"ab\")", "ba[0] = ba[1] = 65");
    let m = lower_ok(&src);
    let n = calls(func(&m, "main"))
        .iter()
        .filter(|(c, i)| c == "zap_bytearray_set" && *i)
        .count();
    assert_eq!(n, 2, "both targets store through zap_bytearray_set");
}

#[test]
fn store_rejects_are_located() {
    for (decl, stmt, needle) in [
        ("str s = \"ab\"", "s[0] = \"c\"", "immutable"),
        ("auto t = (1, 2)", "t[0] = 3", "immutable"),
        (
            "tuple[int64] t = tuple[int64]([1])",
            "t[0] = 3",
            "immutable",
        ),
        ("auto r = range(3)", "r[0] = 1", "immutable"),
        (
            "set[int64] s = {1}",
            "s[0] = 1",
            "does not support item assignment",
        ),
        ("Optional[list[int64]] a = [1]", "a[0] = 2", "possibly-None"),
    ] {
        let e = assert_err(&main_of(decl, stmt), &[needle]);
        assert!(e.span.is_some(), "{e:?}");
    }
    let e = assert_err(
        &with_grid("Reader rd = Reader()", "rd[0] = 1"),
        &["__setitem__"],
    );
    assert!(e.span.is_some(), "{e:?}");
}

#[test]
fn store_non_integer_index_is_a_located_error() {
    for (decl, base) in [
        ("list[int64] xs = [1]", "xs"),
        ("deque[int64] q = deque[int64]([1])", "q"),
        ("auto ba = bytearray(b\"ab\")", "ba"),
    ] {
        assert_err(
            &main_of(decl, &format!("{base}[\"k\"] = 1")),
            &["indices must be integers"],
        );
    }
    assert_err(
        &main_of("auto a = array[f64]([1.0])", "a[\"k\"] = 1.0"),
        &["array indices must be integers"],
    );
}

// --- augmented assignment --------------------------------------------------

#[test]
fn aug_deque_reads_and_writes_the_slot() {
    // New in #2642: the table admits `q[i] OP= v` (load and store both lower).
    let src = main_of("deque[int64] q = deque[int64]([1, 2])", "q[0] += 5");
    assert_call(&src, "zap_deque_get_i64", true);
    assert_call(&src, "zap_deque_set_i64", true);
}

#[test]
fn aug_bytearray_reads_and_writes_the_slot() {
    let src = main_of("auto ba = bytearray(b\"ab\")", "ba[0] += 1");
    assert_call(&src, "zap_bytearray_get", true);
    assert_call(&src, "zap_bytearray_set", true);
}

#[test]
fn aug_existing_cells_are_unchanged() {
    assert_call(
        &main_of("list[int64] xs = [1]", "xs[0] += 1"),
        "zap_list_set_i64",
        false,
    );
    assert_call(
        &main_of("dict[str, int64] d = {\"a\": 1}", "d[\"a\"] += 1"),
        "zap_dict_index_str_i64",
        true,
    );
    let src = with_grid("Grid g = Grid([1])", "g[0] += 1");
    assert_calls_fn(&src, "Grid____getitem__");
    assert_calls_fn(&src, "Grid____setitem__");
}

#[test]
fn aug_without_setitem_is_a_located_error() {
    let e = assert_err(
        &with_grid("Reader v = Reader()", "v[0] += 1"),
        &["__setitem__"],
    );
    assert!(e.span.is_some(), "{e:?}");
}

#[test]
fn aug_on_immutable_is_a_located_error() {
    assert_err(&main_of("str s = \"ab\"", "s[0] += \"c\""), &["immutable"]);
}

// --- del --------------------------------------------------------------------

#[test]
fn del_runtime_cells() {
    for (decl, stmt, rt) in [
        ("list[int64] xs = [1]", "del xs[0]", "zap_list_del_at"),
        (
            "deque[int64] q = deque[int64]([1])",
            "del q[0]",
            "zap_deque_del",
        ),
    ] {
        assert_call(&main_of(decl, stmt), rt, true);
    }
    assert_calls_fn(
        &with_grid("Grid g = Grid([1])", "del g[0]"),
        "Grid____delitem__",
    );
}

#[test]
fn del_rejects_are_located() {
    for (decl, base, needle) in [
        ("str s = \"ab\"", "s", "does not support item deletion"),
        (
            "auto ba = bytearray(b\"ab\")",
            "ba",
            "does not support item deletion",
        ),
        (
            "auto a = array[f64]([1.0])",
            "a",
            "does not support item deletion",
        ),
        ("auto t = (1, 2)", "t", "does not support item deletion"),
        ("Optional[list[int64]] o = [1]", "o", "possibly-None"),
    ] {
        let e = assert_err(&main_of(decl, &format!("del {base}[0]")), &[needle]);
        assert!(e.span.is_some(), "{e:?}");
    }
    let e = assert_err(
        &with_grid("Reader rd = Reader()", "del rd[0]"),
        &["__delitem__"],
    );
    assert!(e.span.is_some(), "{e:?}");
}

#[test]
fn del_non_integer_index_is_a_located_error() {
    assert_err(
        &main_of("list[int64] xs = [1]", "del xs[\"k\"]"),
        &["indices must be integers"],
    );
}
