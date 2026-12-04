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

// ===========================================================================
// #1781 — Stat snapshot new fields, lstat/fstat, DirEntry fields + methods
// ===========================================================================

#[test]
fn stat_exposes_the_new_fields() {
    assert_ok(&prog(
        "    Stat st = fs.stat(\".\")\n\
         \x20   int64 a = st.atime\n\
         \x20   int64 mn = st.mtime_ns\n\
         \x20   int64 cn = st.ctime_ns\n\
         \x20   int64 an = st.atime_ns\n\
         \x20   int64 ino = st.ino\n\
         \x20   int64 dev = st.dev\n\
         \x20   int64 nl = st.nlink\n\
         \x20   int64 u = st.uid\n\
         \x20   int64 g = st.gid\n",
    ));
}

#[test]
fn stat_keeps_the_original_fields() {
    assert_ok(&prog(
        "    Stat st = fs.stat(\".\")\n\
         \x20   int64 s = st.size\n\
         \x20   int64 m = st.mode\n\
         \x20   int64 mt = st.mtime\n",
    ));
    assert_ok(&prog(
        "    Stat st = fs.stat(\".\")\n    if st.is_dir:\n        print(\"d\")\n",
    ));
}

#[test]
fn os_stat_follow_symlinks_kwarg_and_lstat() {
    assert_ok(&prog("    Stat st = os.stat(\".\")\n"));
    assert_ok(&prog("    Stat st = os.stat(\".\", follow_symlinks=False)\n"));
    assert_ok(&prog("    Stat st = os.lstat(\".\")\n"));
    assert_ok(&prog("    Stat st = fs.stat(\".\", follow_symlinks=True)\n"));
    assert_ok(&prog("    Stat st = fs.lstat(\".\")\n"));
}

#[test]
fn os_stat_follow_symlinks_must_be_bool() {
    assert_code(&prog("    Stat st = os.stat(\".\", follow_symlinks=3)\n"), "ZAP4022");
}

#[test]
fn os_fstat_takes_a_fd() {
    assert_ok(&prog("    Stat st = os.fstat(3)\n"));
    assert_code(&prog("    Stat st = os.fstat(\".\")\n"), "ZAP4021");
}

#[test]
fn direntry_new_fields_and_methods() {
    assert_ok(
        "def f():\n\
         \x20   for e in fs.scandir(\".\"):\n\
         \x20       str p = e.path\n\
         \x20       Stat s = e.stat()\n\
         \x20       int64 ino = e.inode()\n\
         \x20       if e.is_symlink:\n\
         \x20           print(p)\n",
    );
}

#[test]
fn direntry_keeps_name_and_type_fields() {
    assert_ok(
        "def f():\n\
         \x20   for e in fs.scandir(\".\"):\n\
         \x20       str n = e.name\n\
         \x20       if e.is_dir:\n\
         \x20           print(n)\n\
         \x20       if e.is_file:\n\
         \x20           print(n)\n",
    );
}

// ===========================================================================
// #1780 — permission / ownership / link / timestamp
// ===========================================================================

#[test]
fn os_access_flags_are_int_consts() {
    assert_ok(&prog("    int64 m = os.F_OK\n"));
    assert_ok(&prog("    int64 m = os.R_OK | os.W_OK | os.X_OK\n"));
}

#[test]
fn os_access_returns_bool() {
    assert_ok(&prog("    if os.access(\".\", os.R_OK):\n        print(\"ok\")\n"));
}

#[test]
fn os_perm_link_fns_type_check() {
    assert_ok(&prog("    os.chmod(\"f\", 493)\n"));
    assert_ok(&prog("    os.chown(\"f\", 0, 0)\n"));
    assert_ok(&prog("    os.symlink(\"a\", \"b\")\n"));
    assert_ok(&prog("    os.link(\"a\", \"b\")\n"));
    assert_ok(&prog("    str t = os.readlink(\"b\")\n"));
    assert_ok(&prog("    os.truncate(\"f\", 0)\n"));
    assert_ok(&prog("    int64 prev = os.umask(18)\n"));
}

#[test]
fn os_chmod_mode_must_be_int() {
    assert_code(&prog("    os.chmod(\"f\", \"755\")\n"), "ZAP4021");
}

#[test]
fn os_utime_accepts_one_or_three_args() {
    assert_ok(&prog("    os.utime(\"f\")\n"));
    assert_ok(&prog("    os.utime(\"f\", 100, 200)\n"));
}

#[test]
fn os_utime_rejects_two_args() {
    assert_code(&prog("    os.utime(\"f\", 100)\n"), "ZAP4025");
}

#[test]
fn os_readlink_result_is_str() {
    assert_code(&prog("    int64 x = os.readlink(\"b\")\n"), "ZAP4001");
}
