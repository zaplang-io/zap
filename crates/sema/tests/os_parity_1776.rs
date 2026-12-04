//! `os` Python-parity epic #1776 — host sema coverage (parse + type-check, no
//! LLVM). Each sub-issue (#1780/#1781/#1782/#1783/#1784/#1789) has a section.
//! Return types are asserted structurally: a value bound into a typed local
//! type-checks only when the function's declared result type matches, so an
//! `assert_ok` over `<T> v = os.f(...)` pins the result type to `T`, and a
//! deliberate mismatch pins it the other way. Runtime behaviour (actual syscall
//! results, platform gating, error paths) is exercised by the goldens under the
//! full-program CI matrix.

use zapc_sema::check_str;

#[track_caller]
fn sema_errors(src: &str) -> Vec<(String, String)> {
    let (terrs, perrs, lerrs) = check_str(src);
    assert!(lerrs.is_empty(), "unexpected lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "unexpected parse errors: {perrs:?}");
    terrs
        .into_iter()
        .map(|e| (e.code.to_string(), e.message))
        .collect()
}

#[track_caller]
fn assert_ok(src: &str) {
    let errs = sema_errors(src);
    assert!(errs.is_empty(), "expected no sema errors, got: {errs:?}");
}

#[track_caller]
fn assert_code(src: &str, code: &str) {
    let errs = sema_errors(src);
    assert!(
        errs.iter().any(|(c, _)| c == code),
        "expected a {code} error, got: {errs:?}",
    );
}

fn prog(body: &str) -> String {
    format!("def f():\n{body}\n")
}

// ===========================================================================
// #1784 — constants + system queries
// ===========================================================================

#[test]
fn os_string_constants_are_str() {
    assert_ok(&prog("    str a = os.sep\n"));
    assert_ok(&prog("    str a = os.name\n"));
    assert_ok(&prog("    str a = os.extsep\n"));
    assert_ok(&prog("    str a = os.pathsep\n"));
    assert_ok(&prog("    str a = os.linesep\n"));
    assert_ok(&prog("    str a = os.curdir\n"));
    assert_ok(&prog("    str a = os.pardir\n"));
    assert_ok(&prog("    str a = os.devnull\n"));
    assert_ok(&prog("    str a = os.defpath\n"));
}

#[test]
fn os_sep_const_composes_in_an_expression() {
    // The Python spelling `os.sep` (no call) used to fail with the misleading
    // "unknown name 'os'"; as a const it now composes directly.
    assert_ok(&prog("    str p = \"a\" + os.sep + \"b\"\n"));
}

#[test]
fn os_sep_call_form_still_works() {
    // Backcompat: the legacy `os.sep()` call form is retained (the const is
    // canonical, the call deprecated).
    assert_ok(&prog("    str a = os.sep()\n"));
}

#[test]
fn os_string_const_type_mismatch_is_flagged() {
    assert_code(&prog("    int64 x = os.sep\n"), "ZAP4001");
}

#[test]
fn os_cpu_count_is_int64() {
    assert_ok(&prog("    int64 n = os.cpu_count()\n"));
    assert_ok(&prog("    int64 n = os.process_cpu_count()\n"));
}

#[test]
fn os_urandom_is_bytes() {
    assert_ok(&prog("    bytes b = os.urandom(16)\n"));
}

#[test]
fn os_urandom_rejects_a_str_size() {
    assert_code(&prog("    bytes b = os.urandom(\"x\")\n"), "ZAP4021");
}

#[test]
fn os_uname_is_a_result_struct() {
    assert_ok(&prog(
        "    UnameResult u = os.uname()\n    str s = u.sysname\n    str m = u.machine\n",
    ));
}

#[test]
fn os_get_terminal_size_struct_and_kwarg() {
    assert_ok(&prog(
        "    TerminalSize t = os.get_terminal_size()\n    int64 c = t.columns\n    int64 l = t.lines\n",
    ));
    // The optional `fd` binds by name (seam kwargs).
    assert_ok(&prog("    TerminalSize t = os.get_terminal_size(fd=2)\n"));
}

#[test]
fn os_altsep_is_absent_with_a_module_aware_error() {
    // Python's os.altsep is None on POSIX; Zap omits it. A missing attribute
    // must name the module and attribute, not report "unknown name 'os'".
    let errs = sema_errors(&prog("    auto x = os.altsep\n"));
    assert!(
        errs.iter()
            .any(|(c, m)| c == "ZAP3003" && m.contains("os") && m.contains("altsep")),
        "expected a module-aware ZAP3003 for os.altsep, got: {errs:?}",
    );
}

#[test]
fn os_misspelled_attribute_names_the_module() {
    let errs = sema_errors(&prog("    auto x = os.linsep\n"));
    assert!(
        errs.iter()
            .any(|(c, m)| c == "ZAP3003" && m.contains("os") && m.contains("linsep")),
        "expected a module-aware ZAP3003 for os.linsep, got: {errs:?}",
    );
}

#[test]
fn os_unknown_function_still_reports_zap3003() {
    assert_code(&prog("    auto x = os.nope_fn()\n"), "ZAP3003");
}
