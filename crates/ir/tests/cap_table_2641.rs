//! Lowering's side of the capability table's `len` and `in` rows (#2641,
//! Discussion #2637, epic #2645).
//!
//! Lowering repeats sema's table lookup on its own concrete ZIR type
//! (`FnLower::cap_shape`) and emits the strategy the cell names. These
//! host-side checks (no LLVM, no sema) pin the SHAPE of every `Lower` cell's
//! emitted code — the runtime entry point, `throws` (an `invoke`), the
//! dunder symbol — and that a `Reject` cell is a located error. The front-end
//! cells are pinned by `crates/sema/tests/cap_table_2641.rs`; byte-identical
//! `zap ir` for existing programs was checked across the corpus when the table
//! landed; the printed values are pinned end to end by the `cap_len_in_2641`
//! golden on CI.

use zapc_ir::{lower_module, Func, Inst, Module};
use zapc_syntax::parser::parse_str;

fn parse(src: &str) -> zapc_syntax::ast::Module {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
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

fn callees(f: &Func) -> Vec<String> {
    calls(f).into_iter().map(|(c, _)| c).collect()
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

#[track_caller]
fn assert_calls(src: &str, want: &[&str]) -> Module {
    let m = lower_ok(src);
    let got = callees(func(&m, "main"));
    for w in want {
        assert!(
            got.iter().any(|c| c == w),
            "expected a call to {w}, got {got:?}\n{src}"
        );
    }
    m
}

#[track_caller]
fn assert_no_call(src: &str, unwanted: &str) {
    let m = lower_ok(src);
    let got = callees(func(&m, "main"));
    assert!(
        !got.iter().any(|c| c == unwanted),
        "unexpected call to {unwanted}: {got:?}\n{src}"
    );
}

// --- len --------------------------------------------------------------------

#[test]
fn len_runtime_cells() {
    for (decl, arg, rt) in [
        ("list[int64] xs = [1, 2]", "xs", "zap_list_len"),
        ("tuple[int64] t = tuple[int64]([1, 2])", "t", "zap_list_len"),
        ("dict[str, int64] d = {\"a\": 1}", "d", "zap_dict_len"),
        ("set[int64] s = {1}", "s", "zap_set_len"),
        ("heap[int64] h = heap[int64]()", "h", "zap_heap_len"),
        ("deque[int64] q = deque[int64]()", "q", "zap_deque_len"),
        ("oset[int64] s = oset[int64]()", "s", "zap_oset_len"),
        ("str s = \"héllo\"", "s", "zap_str_len_cp"),
        ("bytes b = b\"ab\"", "b", "zap_str_len"),
        ("auto ba = bytearray(b\"ab\")", "ba", "zap_bytearray_len"),
    ] {
        let src = main_of(decl, &format!("print(len({arg}))"));
        let m = assert_calls(&src, &[rt]);
        // Only `range`'s length can raise; every other runtime length is a
        // plain call.
        let f = func(&m, "main");
        assert!(
            calls(f).iter().any(|(c, inv)| c == rt && !inv),
            "{rt} must be a plain call: {:?}",
            calls(f)
        );
    }
}

#[test]
fn len_array_is_a_runtime_call() {
    assert_calls(
        &main_of("auto a = array[f64]([1.0, 2.0])", "print(len(a))"),
        &["zap_array_len"],
    );
}

#[test]
fn len_range_keeps_its_unwind_edge() {
    // `zap_range_len` raises OverflowError for a range longer than int64: the
    // strategy carries `throws`, so it must be an `invoke` inside a `try`.
    let src = "\
def main():
    try:
        print(len(range(10)))
    except OverflowError:
        print(\"big\")
";
    let m = lower_ok(src);
    let f = func(&m, "main");
    assert!(
        calls(f).iter().any(|(c, inv)| c == "zap_range_len" && *inv),
        "zap_range_len must be an invoke: {:?}",
        calls(f)
    );
}

#[test]
fn len_strview_counts_codepoints_without_allocating() {
    let src = main_of("str s = \"héllo\"\nstrview v = s.view()", "print(len(v))");
    let m = assert_calls(&src, &["zap_strview_cp_count"]);
    assert!(!callees(func(&m, "main"))
        .iter()
        .any(|c| c == "zap_str_len_cp"));
}

#[test]
fn len_bytesview_reads_the_length_field() {
    let src = main_of(
        "bytes b = b\"hello\"\nbytesview v = b.view()",
        "print(len(v))",
    );
    let m = lower_ok(&src);
    let got = callees(func(&m, "main"));
    for c in ["zap_str_len", "zap_strview_cp_count", "zap_str_len_cp"] {
        assert!(
            !got.iter().any(|x| x == c),
            "bytesview len must not call {c}: {got:?}"
        );
    }
}

#[test]
fn len_tuple_is_its_static_arity() {
    let src = main_of("auto t = (1, \"a\", 2.0)", "int64 n = len(t)\nprint(n)");
    let m = lower_ok(&src);
    let f = func(&m, "main");
    let has_three = f
        .blocks
        .iter()
        .flat_map(|b| &b.insts)
        .any(|i| matches!(i, Inst::IConst { val: 3, .. }));
    assert!(
        has_three,
        "len((1, \"a\", 2.0)) must fold to the constant 3"
    );
}

#[test]
fn len_struct_calls_its_dunder() {
    let src = "\
struct Sized:
    int64 n
    def __len__(self) -> int64:
        return self.n
def main():
    Sized s = Sized(3)
    print(len(s))
";
    assert_calls(src, &["Sized____len__"]);
}

#[test]
fn len_data_enum_calls_its_dunder() {
    let src = "\
enum Shape:
    Circle(float64 r)
    Square(float64 s)
    def __len__(self) -> int64:
        return 4
def main():
    Shape s = Shape.Circle(1.0)
    print(len(s))
";
    assert_calls(src, &["Shape____len__"]);
}

#[test]
fn len_exception_is_its_message_length() {
    let src = "\
def main():
    ValueError e = ValueError(\"bad\")
    print(len(e))
";
    assert_calls(src, &["zap_str_len_cp"]);
}

#[test]
fn len_reject_cells_are_located_errors() {
    for (decl, arg, needle) in [
        ("int64 x = 5", "x", "has no len()"),
        ("float64 x = 1.0", "x", "has no len()"),
    ] {
        let src = main_of(decl, &format!("print(len({arg}))"));
        let e = lower_err(&src);
        assert!(e.message.contains(needle), "{}", e.message);
        let span = e.span.expect("a cap rejection is located");
        let at = src.rfind(&format!("len({arg})")).unwrap() + 4;
        assert_eq!(
            (span.start as usize, span.end as usize),
            (at, at + arg.len())
        );
    }
}

#[test]
fn len_struct_without_dunder_is_a_located_error() {
    let src = "\
struct Plain:
    int64 x
def main():
    Plain p = Plain(1)
    print(len(p))
";
    let e = lower_err(src);
    assert!(e.message.contains("has no len()"), "{}", e.message);
    assert!(e.message.contains("'__len__'"), "{}", e.message);
    assert!(e.span.is_some());
}

#[test]
fn len_optional_is_a_located_error() {
    let src = main_of("Optional[list[int64]] a = [1]", "print(len(a))");
    let e = lower_err(&src);
    assert!(e.message.contains("possibly-None"), "{}", e.message);
    assert!(e.message.contains("unwrap it first"), "{}", e.message);
    assert!(e.span.is_some());
}

#[test]
fn len_arity_backstop() {
    let e = lower_err(&main_of("", "print(len(\"a\", \"b\"))"));
    assert!(
        e.message.contains("len() takes exactly one argument"),
        "{}",
        e.message
    );
}

#[test]
fn len_as_a_key_function_still_lowers() {
    // `key=len` synthesizes `len($heap_key_item)`, which reuses the source
    // span of `len`: the agreement assertion must not look at it.
    let src = main_of(
        "list[str] xs = [\"bb\", \"a\"]",
        "print(sorted(xs, key=len))",
    );
    lower_ok(&src);
}

// --- in -------------------------------------------------------------------

#[test]
fn in_runtime_cells() {
    for (decl, expr, rt) in [
        ("str s = \"hello\"", "\"ell\" in s", "zap_str_contains"),
        ("bytes b = b\"abc\"", "b\"bc\" in b", "zap_str_contains"),
        ("bytes b = b\"abc\"", "97 in b", "zap_bytes_index"),
        (
            "auto ba = bytearray(b\"abc\")",
            "97 in ba",
            "zap_bytearray_get",
        ),
        ("list[int64] xs = [1, 2]", "1 in xs", "zap_list_get_i64"),
        (
            "tuple[int64] t = tuple[int64]([1, 2])",
            "1 in t",
            "zap_list_get_i64",
        ),
        (
            "deque[int64] q = deque[int64]()",
            "1 in q",
            "zap_deque_items",
        ),
        (
            "dict[str, int64] d = {\"a\": 1}",
            "\"a\" in d",
            "zap_dict_contains_str",
        ),
        ("set[int64] s = {1}", "1 in s", "zap_set_contains_i64"),
        (
            "heap[int64] h = heap[int64]()",
            "1 in h",
            "zap_heap_probe_i64",
        ),
        ("auto r = range(10)", "5 in r", "zap_range_contains"),
        (
            "str s = \"hello\"\nstrview v = s.view()",
            "\"ell\" in v",
            "zap_strview_contains",
        ),
        (
            "bytes b = b\"hello\"\nbytesview v = b.view()",
            "b\"ell\" in v",
            "zap_strview_contains",
        ),
    ] {
        assert_calls(&main_of(decl, &format!("print({expr})")), &[rt]);
        let not_in = expr.replacen(" in ", " not in ", 1);
        assert_calls(&main_of(decl, &format!("print({not_in})")), &[rt]);
    }
}

#[test]
fn in_oset_probes_the_oset() {
    let m = lower_ok(&main_of("oset[int64] s = oset[int64]()", "print(1 in s)"));
    let got = callees(func(&m, "main"));
    assert!(
        got.iter().any(|c| c.starts_with("zap_oset_contains")),
        "{got:?}"
    );
}

#[test]
fn in_range_integer_probe_is_constant_time() {
    // An integer probe is O(1) arithmetic, never a scan of the range.
    let src = main_of("auto r = range(0, 1000000000)", "print(999999999 in r)");
    let m = assert_calls(&src, &["zap_range_contains"]);
    let got = callees(func(&m, "main"));
    assert!(!got.iter().any(|c| c == "zap_range_get"), "{got:?}");
}

#[test]
fn in_range_unsigned_probe_marks_its_sign() {
    let src = main_of("auto r = range(10)\nuint64 u = uint64(3)", "print(u in r)");
    let m = lower_ok(&src);
    let f = func(&m, "main");
    let insts: Vec<&Inst> = f.blocks.iter().flat_map(|b| &b.insts).collect();
    let call_args = insts.iter().find_map(|i| match i {
        Inst::Call { func, args, .. } if func == "zap_range_contains" => Some(args.clone()),
        _ => None,
    });
    let args = call_args.expect("a zap_range_contains call");
    assert_eq!(args.len(), 3);
    let flag = insts.iter().find_map(|i| match i {
        Inst::IConst { dest, val, .. } if *dest == args[2] => Some(*val),
        _ => None,
    });
    assert_eq!(flag, Some(1), "a uint64 probe passes x_unsigned = 1");
    let src = main_of("auto r = range(10)\nint64 i = 3", "print(i in r)");
    let m = lower_ok(&src);
    let f = func(&m, "main");
    let insts: Vec<&Inst> = f.blocks.iter().flat_map(|b| &b.insts).collect();
    let args = insts
        .iter()
        .find_map(|i| match i {
            Inst::Call { func, args, .. } if func == "zap_range_contains" => Some(args.clone()),
            _ => None,
        })
        .unwrap();
    let flag = insts.iter().find_map(|i| match i {
        Inst::IConst { dest, val, .. } if *dest == args[2] => Some(*val),
        _ => None,
    });
    assert_eq!(flag, Some(0), "a signed probe passes x_unsigned = 0");
}

#[test]
fn in_range_float_probe_scans_with_equality() {
    let src = main_of("auto r = range(10)", "print(2.5 in r)");
    let m = assert_calls(&src, &["zap_range_get"]);
    let f = func(&m, "main");
    assert!(
        calls(f).iter().any(|(c, inv)| c == "zap_range_len" && *inv),
        "the scan's length call keeps its unwind edge: {:?}",
        calls(f)
    );
    assert!(!callees(f).iter().any(|c| c == "zap_range_contains"));
}

#[test]
fn in_complex_list_compares_elements() {
    let src = main_of(
        "list[complex] xs = [complex(1.0, 2.0)]",
        "print(complex(1.0, 2.0) in xs)",
    );
    assert_calls(&src, &["zap_complex_eq"]);
}

#[test]
fn in_strview_char_probe_widens_the_char() {
    let src = main_of(
        "str s = \"hello\"\nstrview v = s.view()\nchar c = s[1]",
        "print(c in v)",
    );
    assert_calls(&src, &["zap_char_to_str", "zap_strview_contains"]);
}

#[test]
fn in_strview_left_of_a_str() {
    let src = main_of(
        "str s = \"hello\"\nstrview v = s.view()",
        "print(v in \"xhellox\")",
    );
    assert_calls(&src, &["zap_strview_contains", "zap_str_len"]);
}

#[test]
fn in_tuple_compares_each_field() {
    let src = main_of("auto t = (1, 2, 3)\nint64 x = 2", "print(x in t)");
    let m = lower_ok(&src);
    let f = func(&m, "main");
    let field_gets = f
        .blocks
        .iter()
        .flat_map(|b| &b.insts)
        .filter(|i| matches!(i, Inst::FieldGet { .. }))
        .count();
    assert!(
        field_gets >= 3,
        "one field read per element, got {field_gets}"
    );
}

#[test]
fn in_struct_protocols() {
    let src = "\
struct Bag:
    list[int64] xs
    def __contains__(self, int64 x) -> bool:
        return x in self.xs
struct Counter3:
    int64 i
    def __iter__(self) -> Counter3:
        return Counter3(0)
    def __next__(self) -> (int64, bool):
        if self.i >= 3:
            return (0, False)
        self.i += 1
        return (self.i, True)
def main():
    Bag b = Bag([1])
    Counter3 c = Counter3(0)
    print(1 in b, 2 in c, 9 not in c)
";
    assert_calls(src, &["Bag____contains__", "Counter3____next__"]);
}

#[test]
fn in_exception_message_is_a_substring_search() {
    let src = "\
def main():
    ValueError e = ValueError(\"bad\")
    print(\"ba\" in e)
";
    assert_calls(src, &["zap_str_contains"]);
}

#[test]
fn in_reject_cells_are_located_at_the_container() {
    for (decl, expr, container, needle) in [
        ("int64 x = 5", "1 in x", "x", "is not a container"),
        ("int64 x = 5", "1 not in x", "x", "is not a container"),
        (
            "Optional[list[int64]] a = [1]",
            "1 in a",
            "a",
            "possibly-None",
        ),
        (
            "auto a = array[f64]([1.0])",
            "1.0 in a",
            "a",
            "not supported yet",
        ),
    ] {
        let src = main_of(decl, &format!("print({expr})"));
        let e = lower_err(&src);
        assert!(e.message.contains(needle), "{expr}: {}", e.message);
        let span = e.span.expect("located");
        let at = src.rfind(expr).unwrap() + expr.len() - container.len();
        assert_eq!(
            (span.start as usize, span.end as usize),
            (at, at + container.len()),
            "{expr}: {}",
            e.message
        );
    }
}

#[test]
fn in_struct_without_protocol_is_located() {
    let src = "\
struct Plain:
    int64 x
def main():
    Plain p = Plain(1)
    print(1 in p)
";
    let e = lower_err(src);
    assert!(
        e.message.contains("is not iterable") || e.message.contains("operator 'in'"),
        "{}",
        e.message
    );
}

#[test]
fn not_in_negates_the_same_strategy() {
    let m = lower_ok(&main_of("set[int64] s = {1}", "print(1 not in s)"));
    let f = func(&m, "main");
    assert!(callees(f).iter().any(|c| c == "zap_set_contains_i64"));
    let has_not = f
        .blocks
        .iter()
        .flat_map(|b| &b.insts)
        .any(|i| matches!(i, Inst::Un { .. }));
    assert!(has_not, "`not in` negates the membership result");
}

#[test]
fn chained_in_lowers_each_link() {
    let src = main_of(
        "list[int64] xs = [1]\nset[int64] s = {1}",
        "print(0 < 1 in xs, 1 in xs in [xs])",
    );
    assert_calls(&src, &["zap_list_get_i64"]);
}

#[test]
fn in_list_never_calls_set_probe() {
    assert_no_call(
        &main_of("list[int64] xs = [1]", "print(1 in xs)"),
        "zap_set_contains_i64",
    );
}
