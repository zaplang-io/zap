//! A program's own definitions shadow a built-in of the same name, as in Python
//! — lowering (ZIR) checks for #2458 and #2457
//! (decisions/lang/2458-program-names-shadow-builtins.md).
//!
//! A program definition whose name is reserved (a built-in callable, a runtime
//! seam `zap_*`, a prelude function) is renamed `__zr_<name>` in the program's
//! own items, together with every reference to it. These checks pin, at the
//! ZIR level, that:
//!
//! * the program's calls, function values, f-string fields, comprehensions and
//!   `for` headers reach the renamed user definition, never the built-in;
//! * the injected prelude keeps calling the real built-in;
//! * a local or parameter named like a built-in is called as a value;
//! * no compiler-generated string (reflection, `repr`, messages) shows the
//!   internal name;
//! * a user `zap_str_concat` no longer replaces the runtime seam (#2457).
//!
//! Host-only (no LLVM); the end-to-end values are pinned by the
//! `builtin_shadowing` golden on the LLVM CI matrix, and the linkage of a
//! shadowing `open` by `tests_codegen_ir.rs`.

use zapc_ir::{lower_module, Func, Inst, Module};
use zapc_syntax::parser::parse_str;

/// Parse + lower `src`, asserting no lex/parse/lower errors, returning the ZIR.
#[track_caller]
fn lower_ok(src: &str) -> Module {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
    let (module, errs) = lower_module(&ast);
    assert!(errs.is_empty(), "lower errors: {errs:?}");
    module
}

fn names(m: &Module) -> Vec<&str> {
    m.funcs.iter().map(|f| f.name.as_str()).collect()
}

#[track_caller]
fn func<'m>(m: &'m Module, name: &str) -> &'m Func {
    m.funcs
        .iter()
        .find(|f| f.name == name)
        .unwrap_or_else(|| panic!("no function `{name}` in module; have: {:?}", names(m)))
}

fn has_func(m: &Module, name: &str) -> bool {
    m.funcs.iter().any(|f| f.name == name)
}

/// Direct call targets (`Call` / `Invoke`) in `f`, in order.
fn callees(f: &Func) -> Vec<&str> {
    f.blocks
        .iter()
        .flat_map(|b| &b.insts)
        .filter_map(|inst| match inst {
            Inst::Call { func, .. } | Inst::Invoke { func, .. } => Some(func.as_str()),
            _ => None,
        })
        .collect()
}

fn calls(f: &Func, sym: &str) -> bool {
    callees(f).contains(&sym)
}

fn closure_calls(f: &Func) -> usize {
    f.blocks
        .iter()
        .flat_map(|b| &b.insts)
        .filter(|inst| matches!(inst, Inst::CallClosure { .. }))
        .count()
}

fn string_consts(m: &Module) -> Vec<String> {
    m.funcs
        .iter()
        .flat_map(|f| &f.blocks)
        .flat_map(|b| &b.insts)
        .filter_map(|inst| match inst {
            Inst::StrConst { bytes, .. } => Some(String::from_utf8_lossy(bytes).into_owned()),
            _ => None,
        })
        .collect()
}

/// The built-in `len` entry points lowering emits for a `str` argument.
const BUILTIN_STR_LEN: &[&str] = &["zap_str_len_cp", "zap_str_len"];

fn calls_builtin_str_len(f: &Func) -> bool {
    BUILTIN_STR_LEN.iter().any(|s| calls(f, s))
}

// ---- top-level functions ---------------------------------------------------

#[test]
fn issue_repro_user_len_is_called_not_the_builtin() {
    // The #2458 repro: `print(len("ab"))` printed 2 (the built-in).
    let m = lower_ok(
        "def len(str s) -> int64:\n    return 99\n\ndef main():\n    print(len(\"ab\"))\n",
    );
    assert!(has_func(&m, "__zr_len"), "{:?}", names(&m));
    assert!(
        !has_func(&m, "len"),
        "the program's len is renamed: {:?}",
        names(&m)
    );
    let main = func(&m, "main");
    assert!(calls(main, "__zr_len"), "{:?}", callees(main));
    assert!(!calls_builtin_str_len(main), "{:?}", callees(main));
}

#[test]
fn user_open_is_called_not_the_builtin() {
    // `open("abc")` lowered to `zap_io_open("abc", "r")` and raised at run time.
    let m = lower_ok(
        "def open(str p) -> int64:\n    return 5\n\ndef main():\n    print(open(\"abc\"))\n",
    );
    let main = func(&m, "main");
    assert!(calls(main, "__zr_open"), "{:?}", callees(main));
    assert!(!calls(main, "zap_io_open"), "{:?}", callees(main));
    assert!(
        !has_func(&m, "open"),
        "no program symbol may be named `open` (libc)"
    );
}

#[test]
fn user_close_range_print_are_called() {
    let m = lower_ok(
        "def close(int64 fd) -> int64:\n    return fd + 1\n\n\
         def range(int64 n) -> list[int64]:\n    return [100, n]\n\n\
         def print(str s):\n    pass\n\n\
         def main():\n    int64 c = close(3)\n    for i in range(3):\n        int64 j = i\n    print(\"hi\")\n",
    );
    let main = func(&m, "main");
    for sym in ["__zr_close", "__zr_range", "__zr_print"] {
        assert!(calls(main, sym), "{sym}: {:?}", callees(main));
    }
    assert!(!calls(main, "zap_chan_close"), "{:?}", callees(main));
    assert!(!calls(main, "zap_range_new"), "{:?}", callees(main));
}

#[test]
fn function_value_and_key_argument_name_the_user_function() {
    let m = lower_ok(
        "def len(str s) -> int64:\n    return 99\n\n\
         def main():\n    list[str] xs = [\"bb\", \"a\"]\n    print(sorted(xs, key=len))\n    auto f = len\n    print(f(\"x\"))\n",
    );
    // Both function values are the user's thunk, and the key closure's body
    // calls the user function.
    assert!(has_func(&m, "__zr_len$fnval"), "{:?}", names(&m));
    for f in &m.funcs {
        assert!(
            !calls_builtin_str_len(f) || !f.name.starts_with("$closure"),
            "{}",
            f.name
        );
    }
}

#[test]
fn fstring_field_and_comprehension_reach_the_user_function() {
    let m = lower_ok(
        "def len(str s) -> int64:\n    return 99\n\n\
         def main():\n    print(f\"{len('ab')}\")\n    print([len(x) for x in [\"a\"]])\n",
    );
    let main = func(&m, "main");
    let n = callees(main).iter().filter(|c| **c == "__zr_len").count();
    assert_eq!(n, 2, "{:?}", callees(main));
    assert!(!calls_builtin_str_len(main), "{:?}", callees(main));
}

#[test]
fn lambda_parameter_shadows_only_inside_the_lambda() {
    let m = lower_ok(
        "def len(str s) -> int64:\n    return 99\n\n\
         def main():\n    fn(int64) -> int64 g = lambda len: len + 1\n    print(g(1))\n    print(len(\"ab\"))\n",
    );
    let main = func(&m, "main");
    assert!(calls(main, "__zr_len"), "{:?}", callees(main));
}

#[test]
fn prelude_keeps_calling_the_builtin() {
    // The statistics prelude calls `len(...)` on its lists; a user `len` must
    // not capture those calls.
    let m = lower_ok(
        "import statistics\n\ndef len(int64 x) -> int64:\n    return x\n\n\
         def main():\n    print(statistics.mean([1.0, 2.0]))\n    print(statistics.median([3.0, 1.0, 2.0]))\n    print(len(3))\n",
    );
    for f in &m.funcs {
        if f.name == "main" {
            continue;
        }
        assert!(
            !calls(f, "__zr_len"),
            "prelude/stdlib function `{}` calls the user len",
            f.name
        );
    }
    assert!(calls(func(&m, "main"), "__zr_len"));
}

#[test]
fn program_without_a_shadowing_name_is_unchanged() {
    let m =
        lower_ok("def main():\n    print(len(\"ab\"))\n    for i in range(2):\n        print(i)\n");
    assert!(
        m.funcs.iter().all(|f| !f.name.starts_with("__zr_")),
        "{:?}",
        names(&m)
    );
    assert!(calls_builtin_str_len(func(&m, "main")));
}

#[test]
fn module_level_variable_named_like_a_builtin() {
    let m = lower_ok("int64 len = 3\n\ndef main():\n    print(len + 1)\n");
    assert!(
        m.globals.iter().any(|g| g.name.contains("__zr_len")),
        "globals renamed"
    );
}

// ---- types -------------------------------------------------------------------

#[test]
fn user_struct_named_range_is_constructed() {
    let m = lower_ok(
        "struct range:\n    int64 n\n\ndef main():\n    auto r = range(n=3)\n    print(r.n)\n    print(r)\n",
    );
    assert!(m.structs.iter().any(|s| s.name == "__zr_range"));
    let main = func(&m, "main");
    assert!(!calls(main, "zap_range_new"), "{:?}", callees(main));
}

#[test]
fn user_enum_named_open_is_used() {
    let m =
        lower_ok("enum open:\n    A\n    B\n\ndef main():\n    auto o = open.B\n    print(o)\n");
    assert!(!calls(func(&m, "main"), "zap_io_open"));
}

#[test]
fn generated_strings_show_the_names_as_written() {
    // `repr` prefixes, enum names, null-dereference messages and reflection
    // registrations all name the program's definitions as the user wrote them.
    let m = lower_ok(
        "struct range:\n    int64 n\n\nenum open:\n    A\n    B\n\n\
         def len(str s) -> int64:\n    return 99\n\n\
         def main():\n    auto r = range(n=3)\n    print(r)\n    print(repr(r))\n    print(open.A)\n    print(reflect_sig(\"len\"))\n    print(len(\"x\"))\n",
    );
    let strs = string_consts(&m);
    for s in &strs {
        assert!(
            !s.contains("__zr_"),
            "generated string leaks the internal name: {s:?}"
        );
    }
    assert!(
        strs.iter().any(|s| s == "len"),
        "reflection registers `len`: {strs:?}"
    );
    assert!(
        strs.iter().any(|s| s.starts_with("range(")),
        "repr prefix: {strs:?}"
    );
}

#[test]
fn user_string_literal_containing_the_prefix_is_untouched() {
    let m = lower_ok("def len(str s) -> int64:\n    return 1\n\ndef main():\n    print(\"__zr_len\")\n    print(len(\"a\"))\n");
    assert!(string_consts(&m).iter().any(|s| s == "__zr_len"));
}

// ---- locals and parameters -------------------------------------------------------

#[test]
fn local_function_value_named_len_is_an_indirect_call() {
    let m = lower_ok(
        "def k(str s) -> int64:\n    return 5\n\ndef main():\n    auto len = k\n    print(len(\"ab\"))\n",
    );
    let main = func(&m, "main");
    assert_eq!(closure_calls(main), 1);
    assert!(!calls_builtin_str_len(main), "{:?}", callees(main));
}

#[test]
fn parameter_named_len_is_an_indirect_call() {
    let m = lower_ok(
        "def apply(fn(str) -> int64 len, str s) -> int64:\n    return len(s)\n\n\
         def k(str s) -> int64:\n    return 5\n\ndef main():\n    print(apply(k, \"ab\"))\n",
    );
    let apply = func(&m, "apply");
    assert_eq!(closure_calls(apply), 1);
    assert!(!calls_builtin_str_len(apply), "{:?}", callees(apply));
}

#[test]
fn callable_struct_local_named_max_calls_dunder_call() {
    let m = lower_ok(
        "struct Adder:\n    int64 base\n\n    def __call__(self, int64 x) -> int64:\n        return self.base + x\n\n\
         def main():\n    auto max = Adder(base=1)\n    print(max(2))\n",
    );
    assert!(calls(func(&m, "main"), "Adder____call__"));
}

#[test]
fn local_of_a_non_callable_type_is_rejected() {
    let (ast, _, _) = parse_str("def main():\n    int64 len = 3\n    print(len(\"ab\"))\n");
    let (_, errs) = lower_module(&ast);
    assert!(
        errs.iter()
            .any(|e| format!("{e:?}").contains("not callable")),
        "{errs:?}"
    );
}

// ---- reserved namespaces (#2457) and prelude functions -----------------------------

#[test]
fn user_zap_str_concat_does_not_replace_the_runtime_seam() {
    // The #2457 repro: `x + "b"` called the user `zap_str_concat`.
    let m = lower_ok(
        "def zap_str_concat(str a, str b) -> str:\n    return \"hijacked\"\n\n\
         def main():\n    auto x = \"a\"\n    print(x + \"b\")\n    print(zap_str_concat(\"p\", \"q\"))\n",
    );
    assert!(!has_func(&m, "zap_str_concat"), "{:?}", names(&m));
    assert!(has_func(&m, "__zr_zap_str_concat"));
    let main = func(&m, "main");
    assert!(
        calls(main, "zap_str_concat"),
        "generated concat: {:?}",
        callees(main)
    );
    assert!(
        calls(main, "__zr_zap_str_concat"),
        "explicit call: {:?}",
        callees(main)
    );
}

#[test]
fn user_new_counter_does_not_capture_the_collections_seam() {
    let m = lower_ok(
        "import collections\n\ndef new_counter(int64 x) -> int64:\n    return x\n\n\
         def main():\n    auto c = collections.Counter[str]()\n    c.update([\"a\"])\n    print(new_counter(3))\n",
    );
    let main = func(&m, "main");
    assert!(calls(main, "__zr_new_counter"), "{:?}", callees(main));
    assert!(
        callees(main).iter().any(|c| c.starts_with("new_counter$")),
        "the prelude constructor is still used: {:?}",
        callees(main)
    );
}
