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
    assert_ok(&prog(
        "    Stat st = os.stat(\".\", follow_symlinks=False)\n",
    ));
    assert_ok(&prog("    Stat st = os.lstat(\".\")\n"));
    assert_ok(&prog(
        "    Stat st = fs.stat(\".\", follow_symlinks=True)\n",
    ));
    assert_ok(&prog("    Stat st = fs.lstat(\".\")\n"));
}

#[test]
fn os_stat_follow_symlinks_must_be_bool() {
    assert_code(
        &prog("    Stat st = os.stat(\".\", follow_symlinks=3)\n"),
        "ZAP4022",
    );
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
    assert_ok(&prog(
        "    if os.access(\".\", os.R_OK):\n        print(\"ok\")\n",
    ));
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

// ===========================================================================
// #1782 — file-descriptor operations
// ===========================================================================

#[test]
fn os_open_flag_and_whence_consts_are_int() {
    // Every O_* flag and SEEK_* whence resolves as an int64 const and composes.
    assert_ok(&prog("    int64 f = os.O_RDONLY\n"));
    assert_ok(&prog(
        "    int64 f = os.O_WRONLY | os.O_CREAT | os.O_TRUNC\n",
    ));
    assert_ok(&prog(
        "    int64 f = os.O_RDWR | os.O_APPEND | os.O_EXCL | os.O_NONBLOCK\n",
    ));
    assert_ok(&prog("    int64 f = os.O_SYNC | os.O_CLOEXEC\n"));
    assert_ok(&prog("    int64 w = os.SEEK_SET\n"));
    assert_ok(&prog("    int64 w = os.SEEK_CUR | os.SEEK_END\n"));
}

#[test]
fn os_open_flag_const_type_mismatch_is_flagged() {
    assert_code(&prog("    str f = os.O_RDONLY\n"), "ZAP4001");
}

#[test]
fn os_open_returns_int64_fd() {
    assert_ok(&prog("    int64 fd = os.open(\"f\", os.O_RDONLY)\n"));
    // mode is an optional trailing positional …
    assert_ok(&prog(
        "    int64 fd = os.open(\"f\", os.O_WRONLY | os.O_CREAT, 420)\n",
    ));
    // … and binds by name through the seam.
    assert_ok(&prog(
        "    int64 fd = os.open(\"f\", os.O_WRONLY | os.O_CREAT, mode=420)\n",
    ));
}

#[test]
fn os_open_result_is_not_str() {
    assert_code(
        &prog("    str fd = os.open(\"f\", os.O_RDONLY)\n"),
        "ZAP4001",
    );
}

#[test]
fn os_open_path_must_be_str_and_flags_int() {
    assert_code(&prog("    int64 fd = os.open(5, os.O_RDONLY)\n"), "ZAP4021");
    assert_code(&prog("    int64 fd = os.open(\"f\", \"r\")\n"), "ZAP4021");
}

#[test]
fn os_open_requires_path_and_flags() {
    assert_code(&prog("    int64 fd = os.open(\"f\")\n"), "ZAP4025");
}

#[test]
fn os_read_and_pread_return_bytes() {
    assert_ok(&prog("    bytes b = os.read(3, 64)\n"));
    assert_ok(&prog("    bytes b = os.pread(3, 64, 0)\n"));
    assert_code(&prog("    str b = os.read(3, 64)\n"), "ZAP4001");
}

#[test]
fn os_write_and_pwrite_return_int64() {
    assert_ok(&prog("    int64 n = os.write(3, b\"xy\")\n"));
    assert_ok(&prog("    int64 n = os.pwrite(3, b\"xy\", 0)\n"));
    // the payload is bytes, not str.
    assert_code(&prog("    int64 n = os.write(3, \"xy\")\n"), "ZAP4021");
}

#[test]
fn os_close_and_fsync_are_unit() {
    // `close` is a reserved keyword; os.close(...) must still parse and check.
    assert_ok(&prog("    os.close(3)\n"));
    assert_ok(&prog("    os.fsync(3)\n"));
    // A unit result cannot be bound.
    assert_code(&prog("    int64 x = os.close(3)\n"), "ZAP4001");
}

#[test]
fn os_lseek_returns_int64_with_a_whence() {
    assert_ok(&prog("    int64 off = os.lseek(3, 0, os.SEEK_END)\n"));
    assert_code(
        &prog("    int64 off = os.lseek(3, 0, \"end\")\n"),
        "ZAP4021",
    );
}

#[test]
fn os_pipe_returns_a_pair_of_fds() {
    // Explicit tuple annotation.
    assert_ok(&prog("    (int64, int64) p = os.pipe()\n"));
    // Idiomatic destructuring into the two fd ends.
    assert_ok(&prog(
        "    auto r, w = os.pipe()\n\
         \x20   int64 x = os.dup(r)\n\
         \x20   os.close(w)\n",
    ));
}

#[test]
fn os_dup_and_dup2_return_int64() {
    assert_ok(&prog("    int64 fd2 = os.dup(3)\n"));
    assert_ok(&prog("    int64 fd2 = os.dup2(3, 4)\n"));
}

#[test]
fn os_ftruncate_is_unit_and_isatty_is_bool() {
    assert_ok(&prog("    os.ftruncate(3, 0)\n"));
    assert_ok(&prog("    if os.isatty(1):\n        print(\"tty\")\n"));
    // isatty is a bool, not an int you can bind to int64.
    assert_code(&prog("    int64 x = os.isatty(1)\n"), "ZAP4001");
}

#[test]
fn os_fd_ops_reject_a_str_fd() {
    assert_code(&prog("    bytes b = os.read(\"3\", 8)\n"), "ZAP4021");
    assert_code(&prog("    os.close(\"3\")\n"), "ZAP4021");
    assert_code(
        &prog("    int64 n = os.lseek(\"3\", 0, os.SEEK_SET)\n"),
        "ZAP4021",
    );
}

// ===========================================================================
// #1783 — process identity / signalling / wait
// ===========================================================================

#[test]
fn os_identity_reads_are_int64() {
    assert_ok(&prog("    int64 p = os.getppid()\n"));
    assert_ok(&prog("    int64 u = os.getuid()\n"));
    assert_ok(&prog("    int64 e = os.geteuid()\n"));
    assert_ok(&prog("    int64 g = os.getgid()\n"));
    assert_ok(&prog("    int64 eg = os.getegid()\n"));
    assert_ok(&prog("    int64 s = os.setsid()\n"));
    assert_ok(&prog("    int64 pg = os.getpgid(0)\n"));
}

#[test]
fn os_getppid_result_is_not_str() {
    assert_code(&prog("    str p = os.getppid()\n"), "ZAP4001");
}

#[test]
fn os_getgroups_is_a_list_of_int64() {
    assert_ok(&prog("    list[int64] g = os.getgroups()\n"));
    // not a list[str]
    assert_code(&prog("    list[str] g = os.getgroups()\n"), "ZAP4001");
}

#[test]
fn os_getlogin_is_str() {
    assert_ok(&prog("    str name = os.getlogin()\n"));
    assert_code(&prog("    int64 name = os.getlogin()\n"), "ZAP4001");
}

#[test]
fn os_getpgid_requires_an_int_pid() {
    assert_code(&prog("    int64 pg = os.getpgid(\"self\")\n"), "ZAP4021");
    assert_code(&prog("    int64 pg = os.getpgid()\n"), "ZAP4025");
}

#[test]
fn os_setuid_setgid_are_unit() {
    assert_ok(&prog("    os.setuid(0)\n"));
    assert_ok(&prog("    os.setgid(0)\n"));
    assert_code(&prog("    int64 x = os.setuid(0)\n"), "ZAP4001");
    assert_code(&prog("    os.setuid(\"root\")\n"), "ZAP4021");
}

#[test]
fn os_kill_takes_pid_and_sig() {
    assert_ok(&prog("    os.kill(1234, 15)\n"));
    // sig 0 is the liveness probe.
    assert_ok(&prog("    os.kill(1234, 0)\n"));
    assert_code(&prog("    os.kill(1234)\n"), "ZAP4025");
    assert_code(&prog("    os.kill(1234, \"TERM\")\n"), "ZAP4021");
}

#[test]
fn os_waitpid_returns_pid_and_status() {
    assert_ok(&prog("    (int64, int64) r = os.waitpid(-1, 0)\n"));
    assert_ok(&prog(
        "    auto pid, status = os.waitpid(-1, os.WNOHANG)\n\
         \x20   print(pid)\n\
         \x20   print(status)\n",
    ));
    assert_code(&prog("    auto r = os.waitpid(-1)\n"), "ZAP4025");
}

#[test]
fn os_wnohang_is_an_int_const() {
    assert_ok(&prog("    int64 o = os.WNOHANG\n"));
    assert_code(&prog("    str o = os.WNOHANG\n"), "ZAP4001");
}

#[test]
fn os_exit_and_abort_are_unit() {
    assert_ok(&prog("    os._exit(0)\n"));
    assert_ok(&prog("    os.abort()\n"));
    assert_code(&prog("    os._exit(\"x\")\n"), "ZAP4021");
    assert_code(&prog("    int64 x = os.abort()\n"), "ZAP4001");
}

// ===========================================================================
// #1789 — system / spawn / exec (provided set + omitted-with-hint set)
// ===========================================================================

#[test]
fn os_system_returns_int64_status() {
    assert_ok(&prog("    int64 status = os.system(\"echo hi\")\n"));
    assert_code(
        &prog("    str status = os.system(\"echo hi\")\n"),
        "ZAP4001",
    );
    assert_code(&prog("    int64 status = os.system(42)\n"), "ZAP4021");
}

#[test]
fn os_posix_spawn_returns_pid() {
    assert_ok(&prog(
        "    list[str] argv = [\"ls\", \"-l\"]\n\
         \x20   dict[str, str] env = {}\n\
         \x20   int64 pid = os.posix_spawn(\"/bin/ls\", argv, env)\n",
    ));
    // all three arguments are required (path, argv, env).
    assert_code(
        &prog("    int64 pid = os.posix_spawn(\"/bin/ls\", [\"ls\"])\n"),
        "ZAP4025",
    );
    // argv must be a list[str], env a dict[str,str].
    assert_code(
        &prog("    int64 pid = os.posix_spawn(\"/bin/ls\", \"ls\", {})\n"),
        "ZAP4021",
    );
}

#[test]
fn os_exec_family_is_unit() {
    assert_ok(&prog("    os.execv(\"/bin/ls\", [\"ls\", \"-l\"])\n"));
    assert_ok(&prog("    os.execvp(\"ls\", [\"ls\", \"-l\"])\n"));
    assert_ok(&prog(
        "    dict[str, str] env = {}\n    os.execve(\"/bin/ls\", [\"ls\"], env)\n",
    ));
    // exec* never return a value.
    assert_code(
        &prog("    int64 x = os.execv(\"/bin/ls\", [\"ls\"])\n"),
        "ZAP4001",
    );
    // argv must be list[str].
    assert_code(&prog("    os.execv(\"/bin/ls\", \"ls\")\n"), "ZAP4021");
}

#[test]
fn os_fork_is_omitted_with_a_pointer_to_posix_spawn() {
    let errs = sema_errors(&prog("    int64 p = os.fork()\n"));
    assert!(
        errs.iter().any(|(c, m)| c == "ZAP3003"
            && m.contains("os.fork")
            && (m.contains("posix_spawn") || m.contains("process"))),
        "expected an os.fork hint pointing to the replacement, got: {errs:?}",
    );
}

#[test]
fn os_popen_is_omitted_with_a_pointer_to_process() {
    let errs = sema_errors(&prog("    auto f = os.popen(\"ls\")\n"));
    assert!(
        errs.iter()
            .any(|(c, m)| c == "ZAP3003" && m.contains("os.popen") && m.contains("process")),
        "expected an os.popen hint pointing to process, got: {errs:?}",
    );
}

#[test]
fn os_spawn_and_execl_families_are_omitted_with_hints() {
    for call in [
        "os.spawnv(0, \"/bin/ls\", [\"ls\"])",
        "os.spawnvp(0, \"ls\", [\"ls\"])",
        "os.spawnl(0, \"/bin/ls\", \"ls\")",
        "os.execl(\"/bin/ls\", \"ls\")",
        "os.execlp(\"ls\", \"ls\")",
        "os.execvpe(\"ls\", [\"ls\"], {})",
    ] {
        let src = prog(&format!("    auto x = {call}\n"));
        assert_code(&src, "ZAP3003");
    }
}
