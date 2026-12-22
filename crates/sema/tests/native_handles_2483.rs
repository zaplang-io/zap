//! Opaque native handles and prelude-only internals for `zlib`, `gzip`,
//! `process`, `http`, `threading`, `sync`, `datetime`, `time`, `url`, `fs`,
//! `yaml` and `ffi` (zaplang-io/zap#2483,
//! decisions/stdlib/2483-opaque-native-handles.md).
//!
//! Host-only (parse + sema, no LLVM). These pin the compile-time contract:
//!
//! * every native handle is a distinct opaque type (`zlib.CompressHandle`,
//!   `zlib.DecompressHandle`, `gzip.Codec`, `threading.ThreadHandle`,
//!   `http.Response`, `http.Request`, `http.ResponseWriter`, `http.Pool`,
//!   `process.PopenHandle`) that `bytes` / `int64` / another kind cannot stand in
//!   for, and that cannot be indexed, sliced, measured, printed, concatenated,
//!   iterated or used in arithmetic;
//! * the `module._name` internals are prelude-only ("module 'x' has no function
//!   '_…'" from user code), except the documented test hooks and helpers;
//! * the ordinary public surfaces built on those handles still type-check.
//!
//! The tests are intent documentation: every kind, every misuse and every gated
//! name is enumerated, not sampled.

use zapc_sema::check_str;

#[track_caller]
fn sema_errors(src: &str) -> Vec<(String, String)> {
    let (terrs, perrs, lerrs) = check_str(src);
    assert!(lerrs.is_empty(), "unexpected lex errors: {lerrs:?}");
    assert!(
        perrs.is_empty(),
        "unexpected parse errors: {perrs:?}\n{src}"
    );
    terrs
        .into_iter()
        .map(|e| (e.code.to_string(), e.message))
        .collect()
}

#[track_caller]
fn assert_ok(src: &str) {
    let errs = sema_errors(src);
    assert!(
        errs.is_empty(),
        "expected no sema errors, got: {errs:?}\n{src}"
    );
}

#[track_caller]
fn assert_code(src: &str, code: &str) {
    let errs = sema_errors(src);
    assert!(
        errs.iter().any(|(c, _)| c == code),
        "expected a {code} error, got: {errs:?}\n{src}"
    );
}

#[track_caller]
fn assert_some_error(src: &str) {
    let errs = sema_errors(src);
    assert!(!errs.is_empty(), "expected at least one sema error\n{src}");
}

#[track_caller]
fn assert_message(src: &str, needle: &str) {
    let errs = sema_errors(src);
    assert!(
        errs.iter().any(|(_, m)| m.contains(needle)),
        "expected an error containing {needle:?}, got: {errs:?}\n{src}"
    );
}

/// Every handle spelling (#2483).
const KINDS: [&str; 9] = [
    "zlib.CompressHandle",
    "zlib.DecompressHandle",
    "gzip.Codec",
    "threading.ThreadHandle",
    "http.Response",
    "http.Request",
    "http.ResponseWriter",
    "http.Pool",
    "process.PopenHandle",
];

/// The module each kind belongs to (imported so the prelude surface is there).
fn import_for(kind: &str) -> String {
    format!("import {}\n", kind.split('.').next().unwrap())
}

// ---------------------------------------------------------------------------
// Each kind is spellable and flows between slots of its own kind.
// ---------------------------------------------------------------------------

#[test]
fn every_kind_is_spellable_and_flows_to_its_own_kind() {
    for kind in KINDS {
        let src = format!(
            "{}def keep_handle({kind} h) -> {kind}:\n    {kind} same = h\n    return same\n",
            import_for(kind)
        );
        assert_ok(&src);
    }
}

#[test]
fn every_kind_has_identity() {
    for kind in KINDS {
        let src = format!(
            "{}def same({kind} a, {kind} b) -> bool:\n    return a is b\n",
            import_for(kind)
        );
        assert_ok(&src);
    }
}

#[test]
fn every_kind_flows_through_a_list_of_its_own_kind() {
    for kind in KINDS {
        let src = format!(
            "{}def keep({kind} h) -> list[{kind}]:\n    list[{kind}] out = [h]\n    return out\n",
            import_for(kind)
        );
        assert_ok(&src);
    }
}

// ---------------------------------------------------------------------------
// A handle is not data: every data operation is rejected, for every kind.
// ---------------------------------------------------------------------------

#[test]
fn len_of_every_kind_is_error() {
    for kind in KINDS {
        let src = format!(
            "{}def f({kind} h) -> int64:\n    return len(h)\n",
            import_for(kind)
        );
        assert_code(&src, "ZAP4024");
        assert_message(&src, "has no len()");
    }
}

#[test]
fn index_of_every_kind_is_error() {
    for kind in KINDS {
        let src = format!("{}def f({kind} h):\n    auto b = h[0]\n", import_for(kind));
        assert_code(&src, "ZAP4024");
        assert_message(&src, &format!("a {kind} handle cannot be indexed"));
    }
}

#[test]
fn slice_of_every_kind_is_error() {
    for kind in KINDS {
        let src = format!(
            "{}def f({kind} h):\n    auto b = h[0:1]\n",
            import_for(kind)
        );
        assert_code(&src, "ZAP4024");
        assert_message(&src, &format!("a {kind} handle cannot be sliced"));
    }
}

#[test]
fn print_of_every_kind_is_error() {
    for kind in KINDS {
        let src = format!("{}def f({kind} h):\n    print(h)\n", import_for(kind));
        assert_code(&src, "ZAP4024");
        assert_message(&src, "a handle has no textual form");
    }
}

#[test]
fn str_and_fstring_of_every_kind_are_errors() {
    for kind in KINDS {
        assert_some_error(&format!(
            "{}def f({kind} h) -> str:\n    return str(h)\n",
            import_for(kind)
        ));
        assert_some_error(&format!(
            "{}def f({kind} h) -> str:\n    return f\"{{h}}\"\n",
            import_for(kind)
        ));
    }
}

#[test]
fn concatenation_of_every_kind_is_error() {
    for kind in KINDS {
        assert_some_error(&format!(
            "{}def f({kind} h):\n    auto x = h + h\n",
            import_for(kind)
        ));
        assert_some_error(&format!(
            "{}def f({kind} h):\n    auto x = h + b\"x\"\n",
            import_for(kind)
        ));
    }
}

#[test]
fn arithmetic_on_every_kind_is_error() {
    // The pool / subprocess handles are int64 words at the IR level; they must
    // still not take part in arithmetic (an offset address is a forged handle).
    for kind in KINDS {
        for op in ["+", "-", "*"] {
            assert_some_error(&format!(
                "{}def f({kind} h):\n    auto x = h {op} 1\n",
                import_for(kind)
            ));
        }
    }
}

#[test]
fn iteration_of_every_kind_is_error() {
    for kind in KINDS {
        assert_some_error(&format!(
            "{}def f({kind} h):\n    for b in h:\n        print(b)\n",
            import_for(kind)
        ));
    }
}

#[test]
fn no_kind_is_assignable_to_or_from_data() {
    for kind in KINDS {
        for data in ["bytes", "str", "int64", "bytearray", "bool", "float64"] {
            assert_code(
                &format!("{}def f({kind} h):\n    {data} d = h\n", import_for(kind)),
                "ZAP4001",
            );
            assert_code(
                &format!("{}def f({data} d):\n    {kind} h = d\n", import_for(kind)),
                "ZAP4001",
            );
        }
    }
}

#[test]
fn no_kind_is_assignable_to_another_kind() {
    for from in KINDS {
        for to in KINDS {
            if from == to {
                continue;
            }
            let src = format!(
                "{}{}def f({from} h):\n    {to} other = h\n",
                import_for(from),
                import_for(to)
            );
            assert_code(&src, "ZAP4001");
        }
    }
}

#[test]
fn native_handles_are_distinct_from_net_tls_and_crypto_handles() {
    for kind in KINDS {
        for other in ["net.Socket", "net.Listener", "tls.Conn", "tls.Context"] {
            assert_code(
                &format!(
                    "{}import net\nimport tls\ndef f({kind} h):\n    {other} o = h\n",
                    import_for(kind)
                ),
                "ZAP4001",
            );
            assert_code(
                &format!(
                    "{}import net\nimport tls\ndef f({other} o):\n    {kind} h = o\n",
                    import_for(kind)
                ),
                "ZAP4001",
            );
        }
    }
}

#[test]
fn a_bytes_literal_cannot_initialise_a_handle() {
    for kind in KINDS {
        assert_code(
            &format!("{}def main():\n    {kind} h = b\"abc\"\n", import_for(kind)),
            "ZAP4001",
        );
    }
}

#[test]
fn a_function_returning_a_handle_cannot_return_bytes() {
    for kind in KINDS {
        assert_some_error(&format!(
            "{}def forge() -> {kind}:\n    return b\"abc\"\n",
            import_for(kind)
        ));
    }
}

// ---------------------------------------------------------------------------
// The reproduction from the issue: each line is now a compile error.
// ---------------------------------------------------------------------------

#[test]
fn issue_reproduction_lines_are_each_rejected() {
    for line in [
        "auto a = zlib._compressobj_compress(b\"abc\", b\"x\")",
        "auto c = gzip._codec_read(b\"abc\", 4)",
        "auto s = http.status(b\"not a response\")",
        "auto p = process._popen_poll(b\"abc\")",
    ] {
        let src = format!(
            "import zlib\nimport gzip\nimport process\nimport http\n\ndef main():\n    {line}\n"
        );
        assert_some_error(&src);
    }
    // The internals report the uniform unknown-function error.
    assert_message(
        "import zlib\ndef main():\n    auto a = zlib._compressobj_compress(b\"abc\", b\"x\")\n",
        "module 'zlib' has no function '_compressobj_compress'",
    );
    assert_message(
        "import gzip\ndef main():\n    auto c = gzip._codec_read(b\"abc\", 4)\n",
        "module 'gzip' has no function '_codec_read'",
    );
    assert_message(
        "import process\ndef main():\n    auto p = process._popen_poll(b\"abc\")\n",
        "module 'process' has no function '_popen_poll'",
    );
    assert_code(
        "import http\ndef main():\n    auto s = http.status(b\"not a response\")\n",
        "ZAP4021",
    );
}

// ---------------------------------------------------------------------------
// Prelude-only internals: every `_*` name, from user code, is unknown.
// ---------------------------------------------------------------------------

/// `(module, name, argument list)` for every gated internal. The arguments are
/// plausible values: the rejection must not depend on them.
const GATED: &[(&str, &str, &str)] = &[
    // zlib (11)
    ("zlib", "_compressobj_new", "6, 8, 15, 8, 0, b\"\""),
    ("zlib", "_decompressobj_new", "15, b\"\""),
    ("zlib", "_compressobj_compress", "b\"h\", b\"data\""),
    ("zlib", "_compressobj_flush", "b\"h\", 4"),
    ("zlib", "_compressobj_copy", "b\"h\""),
    ("zlib", "_decompressobj_decompress", "b\"h\", b\"data\", 0"),
    ("zlib", "_decompressobj_flush", "b\"h\", 0"),
    ("zlib", "_decompressobj_copy", "b\"h\""),
    ("zlib", "_decompressobj_unused_data", "b\"h\""),
    ("zlib", "_decompressobj_unconsumed_tail", "b\"h\""),
    ("zlib", "_decompressobj_eof", "b\"h\""),
    // gzip (10)
    ("gzip", "_codec_new", "False, 9, \"f\", 0, 0"),
    ("gzip", "_codec_read", "b\"h\", 4"),
    ("gzip", "_codec_write", "b\"h\", b\"x\", 0"),
    ("gzip", "_codec_member_name", "b\"h\""),
    ("gzip", "_codec_done", "b\"h\""),
    ("gzip", "_codec_needs_input", "b\"h\""),
    ("gzip", "_codec_mtime", "b\"h\""),
    ("gzip", "_codec_close", "b\"h\""),
    ("gzip", "_codec_feed", "b\"h\", b\"x\""),
    ("gzip", "_codec_rewind", "b\"h\""),
    // process (19)
    (
        "process",
        "_popen_spawn",
        "[\"true\"], {}, False, \"\", -4, -4, -4, \"\", [], 0, -1, False",
    ),
    ("process", "_popen_write", "1, b\"x\""),
    ("process", "_popen_close_stream", "1, 0"),
    ("process", "_popen_close", "1"),
    ("process", "_popen_read", "1, 1, 10"),
    ("process", "_popen_read1", "1, 1, 10"),
    ("process", "_popen_readline", "1, 1, -1"),
    ("process", "_popen_fileno", "1, 1"),
    ("process", "_popen_piped", "1, 1"),
    (
        "process",
        "_popen_communicate",
        "1, b\"\", False, 0.0, False",
    ),
    ("process", "_popen_take", "1, 1"),
    ("process", "_popen_poll", "1"),
    ("process", "_popen_exited", "1"),
    ("process", "_popen_wait", "1, 0.0, False"),
    ("process", "_popen_returncode", "1"),
    ("process", "_popen_pid", "1"),
    ("process", "_popen_signal", "1, 9"),
    (
        "process",
        "_run",
        "[\"x\"], {}, False, \"\", 0.0, False, b\"\", False, -4, -4, -4, \"\", [], 0, -1",
    ),
    (
        "process",
        "_run_shell",
        "\"x\", {}, False, \"\", 0.0, False, b\"\", False, -4, -4, -4, \"\", [], 0, -1",
    ),
    // http (9)
    ("http", "_pool_new", "8"),
    ("http", "_pool_new_insecure", "8"),
    ("http", "_pool_new_tls", "8, b\"\""),
    (
        "http",
        "_pool_do",
        "1, \"GET\", \"u\", \"\", {}, 0, 0, 0, 0",
    ),
    (
        "http",
        "_pool_do_l",
        "1, \"GET\", \"u\", \"\", [], 0, 0, 0, 0",
    ),
    ("http", "_pool_close", "1"),
    ("http", "_stream_pool", "1, \"GET\", \"u\", \"\", {}, 0"),
    ("http", "_pool_set_source", "1, (\"127.0.0.1\", 0)"),
    ("http", "_pool_set_proxy", "1, 1, \"http://p\""),
    // threading (28)
    ("threading", "_await_entry", "b\"h\""),
    ("threading", "_cond_acquire_timeout", "b\"h\", 1.0"),
    ("threading", "_cond_wait_timeout", "b\"h\", 1.0"),
    ("threading", "_current", ""),
    ("threading", "_daemon", "b\"h\""),
    ("threading", "_enter", "b\"h\", b\"t\""),
    ("threading", "_enumerate", ""),
    ("threading", "_finish", "b\"h\""),
    ("threading", "_has_main", ""),
    ("threading", "_ident", "b\"h\""),
    ("threading", "_install_main", "b\"h\", b\"t\""),
    ("threading", "_is_alive", "b\"h\""),
    ("threading", "_join", "b\"h\""),
    ("threading", "_join_timeout", "b\"h\", 1.0"),
    ("threading", "_load_main", ""),
    ("threading", "_local_clear", "b\"h\""),
    ("threading", "_local_key", "b\"h\""),
    ("threading", "_lock_locked", "b\"h\""),
    ("threading", "_lock_release", "b\"h\""),
    ("threading", "_native_id", "b\"h\""),
    ("threading", "_pin", ""),
    ("threading", "_register", "b\"h\""),
    ("threading", "_rlock_locked", "b\"h\""),
    ("threading", "_rlock_timeout", "b\"h\", 1.0"),
    ("threading", "_sem_release", "b\"h\", 1"),
    ("threading", "_set_daemon", "b\"h\", True"),
    ("threading", "_unpin", ""),
    ("threading", "_validate_timeout", "1.0"),
    // sync (11)
    ("sync", "_cond_acquire_timeout", "b\"h\", 1.0"),
    ("sync", "_cond_wait_timeout", "b\"h\", 1.0"),
    ("sync", "_mutex_locked", "b\"h\""),
    ("sync", "_mutex_release", "b\"h\""),
    ("sync", "_rlock_locked", "b\"h\""),
    ("sync", "_rlock_timeout", "b\"h\", 1.0"),
    ("sync", "_rw_rlock", "b\"h\""),
    ("sync", "_rw_runlock", "b\"h\""),
    ("sync", "_rw_wlock", "b\"h\""),
    ("sync", "_rw_wunlock", "b\"h\""),
    ("sync", "_sem_release", "b\"h\", 1"),
    // datetime (4)
    ("datetime", "_date_add", "1, 2"),
    ("datetime", "_date_diff", "1, 2"),
    ("datetime", "_dt_cmp", "1, 2"),
    ("datetime", "_dt_hash", "1"),
    // time (4)
    ("time", "_dur_str", "1"),
    ("time", "_td_days", "1"),
    ("time", "_td_micros", "1"),
    ("time", "_td_seconds", "1"),
    // url (5)
    ("url", "_lower", "\"A\""),
    ("url", "_ui_has", "\"a@b\""),
    ("url", "_ui_has_pass", "\"a@b\""),
    ("url", "_ui_pass", "\"a@b\""),
    ("url", "_ui_user", "\"a@b\""),
    // fs (2 gated)
    ("fs", "_rmtree_quiet", "\"/tmp/x\""),
    ("fs", "_unlink_quiet", "\"/tmp/x\""),
    // yaml (2)
    ("yaml", "_lex", "\"a: 1\", 0"),
    ("yaml", "_quote", "\"x\", 0, 0, 0, 0"),
    // ffi (6)
    ("ffi", "_alloc_bytes", "1"),
    ("ffi", "_alloc_count", "1"),
    ("ffi", "_alloc_live", "1"),
    ("ffi", "_alloc_set_limit", "1, 2"),
    ("ffi", "_arena_alloc_count", "1"),
    ("ffi", "_arena_alloc_reserved", "1"),
];

#[test]
fn every_internal_is_unknown_from_user_code() {
    for (module, name, args) in GATED {
        let src = format!("import {module}\ndef main():\n    {module}.{name}({args})\n");
        let errs = sema_errors(&src);
        let want = format!("module '{module}' has no function '{name}'");
        assert!(
            errs.iter().any(|(c, m)| c == "ZAP3003" && m == &want),
            "{module}.{name}: expected ZAP3003 {want:?}, got {errs:?}"
        );
    }
}

#[test]
fn every_internal_is_unknown_with_no_arguments_too() {
    // The gate does not depend on the argument list (no arity error first).
    for (module, name, _) in GATED {
        let src = format!("import {module}\ndef main():\n    {module}.{name}()\n");
        assert_message(&src, &format!("module '{module}' has no function '{name}'"));
    }
}

#[test]
fn every_internal_is_unknown_inside_a_user_struct_method() {
    for (module, name, args) in GATED {
        assert_message(
            &format!(
                "import {module}\nstruct S:\n    int64 x\n\n    def go(self):\n        {module}.{name}({args})\n"
            ),
            &format!("module '{module}' has no function '{name}'"),
        );
    }
}

#[test]
fn a_user_function_named_like_a_prelude_helper_is_not_internal() {
    // Being called `__something` does not make user code compiler-internal.
    assert_message(
        "import zlib\ndef __zlib_helper():\n    zlib._compressobj_copy(b\"h\")\n",
        "module 'zlib' has no function '_compressobj_copy'",
    );
}

// ---------------------------------------------------------------------------
// Documented exceptions: test hooks / helpers that stay callable from user code.
// ---------------------------------------------------------------------------

#[test]
fn os_exit_stays_public() {
    // `os._exit` is CPython's public API, not an internal.
    assert_ok("import os\ndef main():\n    os._exit(0)\n");
}

#[test]
fn runtime_test_hooks_stay_callable() {
    for name in [
        "_ffi_aba_selftest",
        "_ffi_array_pin_selftest",
        "_ffi_cstr_selftest",
        "_ffi_errno_capture_selftest",
        "_ffi_finalizer_selftest",
        "_ffi_leaf_selftest",
        "_ffi_onfinalize_selftest",
        "_ffi_root_selftest",
    ] {
        let errs = sema_errors(&format!(
            "import runtime\ndef main():\n    runtime.{name}()\n"
        ));
        assert!(
            !errs.iter().any(|(c, _)| c == "ZAP3003"),
            "runtime.{name} must stay callable: {errs:?}"
        );
    }
    let errs = sema_errors("import runtime\ndef main():\n    runtime._syscall_sleep_ns(1000)\n");
    assert!(!errs.iter().any(|(c, _)| c == "ZAP3003"), "{errs:?}");
}

#[test]
fn tls_test_servers_stay_callable() {
    for name in ["_test_server", "_test_mtls_server"] {
        let errs = sema_errors(&format!("import tls\ndef main():\n    tls.{name}()\n"));
        assert!(
            !errs
                .iter()
                .any(|(_, m)| m.contains(&format!("has no function '{name}'"))),
            "tls.{name} must stay callable: {errs:?}"
        );
    }
}

#[test]
fn fs_pathlib_helpers_stay_callable() {
    // Called by the bundled pure-Zap `pathlib` module (checked as user code);
    // pure str functions with no handle.
    for name in ["_path_parts", "_purepath_norm"] {
        let errs = sema_errors(&format!("import fs\ndef main():\n    fs.{name}(\"a/b\")\n"));
        assert!(
            !errs.iter().any(|(c, _)| c == "ZAP3003"),
            "fs.{name} must stay callable: {errs:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// Forging a handle through a prelude struct's handle field is rejected.
// ---------------------------------------------------------------------------

#[test]
fn prelude_structs_cannot_be_built_from_a_forged_handle() {
    for src in [
        "import zlib\ndef main():\n    auto c = Compress(_h=b\"abc\")\n",
        "import zlib\ndef main():\n    auto d = Decompress(_h=b\"abc\")\n",
        "import process\ndef main():\n    auto p = Popen(_h=12345)\n",
        "import http\ndef main():\n    auto c = HttpClient(_pool=1, _max_redirects=1, _follow=True, _timeout=0, _max_response_bytes=0)\n",
        "import threading\ndef t():\n    pass\n\ndef main():\n    auto th = Thread(_target=t, _handle=b\"abc\", name=\"x\")\n",
    ] {
        assert_some_error(src);
    }
}

#[test]
fn a_handle_field_cannot_be_overwritten_with_data() {
    for src in [
        "import zlib\ndef main():\n    auto c = zlib.compressobj()\n    c._h = b\"abc\"\n",
        "import zlib\ndef main():\n    auto d = zlib.decompressobj()\n    d._h = b\"abc\"\n",
        "import process\ndef main():\n    auto p = process.Popen([\"true\"])\n    p._h = 1\n",
        "import http\ndef main():\n    auto c = http.Client()\n    c._pool = 0\n",
        "import threading\ndef t():\n    pass\n\ndef main():\n    auto th = threading.Thread(target=t)\n    th._handle = b\"\"\n",
    ] {
        assert_code(src, "ZAP4001");
    }
}

#[test]
fn a_handle_field_cannot_be_swapped_across_kinds() {
    assert_code(
        "import zlib\ndef main():\n    auto c = zlib.compressobj()\n    auto d = zlib.decompressobj()\n    d._h = c._h\n",
        "ZAP4001",
    );
    assert_code(
        "import zlib\ndef main():\n    auto c = zlib.compressobj()\n    auto d = zlib.decompressobj()\n    c._h = d._h\n",
        "ZAP4001",
    );
}

#[test]
fn a_handle_field_reads_back_as_its_kind() {
    assert_code(
        "import zlib\ndef main():\n    auto c = zlib.compressobj()\n    bytes b = c._h\n",
        "ZAP4001",
    );
    assert_some_error(
        "import process\ndef main():\n    auto p = process.Popen([\"true\"])\n    int64 n = p._h + 1\n",
    );
    assert_code(
        "import process\ndef main():\n    auto p = process.Popen([\"true\"])\n    int64 n = p._h\n",
        "ZAP4001",
    );
}

// ---------------------------------------------------------------------------
// http: each accessor takes exactly its handle kind.
// ---------------------------------------------------------------------------

/// `(function, kind index of the handle argument, extra arguments)`.
const RESPONSE_FNS: &[(&str, &str)] = &[
    ("status", ""),
    ("body", ""),
    ("body_bytes", ""),
    ("final_url", ""),
    ("redirects", ""),
    ("headers", ""),
    ("body_reader", ""),
    ("header", ", \"a\""),
    ("header_opt", ", \"a\""),
    ("header_all", ", \"a\""),
];

const REQUEST_FNS: &[(&str, &str)] = &[
    ("method", ""),
    ("path", ""),
    ("req_headers", ""),
    ("req_body", ""),
    ("req_body_bytes", ""),
    ("req_version", ""),
    ("keep_alive", ""),
    ("req_body_reader", ""),
    ("req_header", ", \"a\""),
    ("req_header_opt", ", \"a\""),
    ("req_header_all", ", \"a\""),
];

const CONN_FNS: &[(&str, &str)] = &[
    ("read_request", ""),
    ("read_request_stream", ""),
    ("peer_address", ""),
    ("respond", ", 200, \"ok\""),
    ("begin_response", ", 200"),
    ("send_error", ", 404"),
];

const WRITER_FNS: &[(&str, &str)] = &[("write_chunk", ", \"x\""), ("end_response", "")];

/// A value of each argument shape, as a parameter declaration.
const WRONG: &[&str] = &[
    "bytes",
    "str",
    "int64",
    "http.Response",
    "http.Request",
    "http.ResponseWriter",
    "http.Pool",
    "net.Listener",
    "tls.Listener",
    "zlib.CompressHandle",
];

fn http_call_with(param: &str, func: &str, extra: &str) -> String {
    format!("import http\nimport net\nimport tls\nimport zlib\ndef f({param} h):\n    http.{func}(h{extra})\n")
}

#[test]
fn response_accessors_accept_only_a_response() {
    for (func, extra) in RESPONSE_FNS {
        assert_ok(&http_call_with("http.Response", func, extra));
        for wrong in WRONG.iter().filter(|w| **w != "http.Response") {
            assert_code(&http_call_with(wrong, func, extra), "ZAP4021");
        }
    }
}

#[test]
fn request_accessors_accept_only_a_request() {
    for (func, extra) in REQUEST_FNS {
        assert_ok(&http_call_with("http.Request", func, extra));
        for wrong in WRONG.iter().filter(|w| **w != "http.Request") {
            assert_code(&http_call_with(wrong, func, extra), "ZAP4021");
        }
    }
}

#[test]
fn connection_functions_accept_only_a_connection() {
    for (func, extra) in CONN_FNS {
        assert_ok(&http_call_with("net.Socket", func, extra));
        assert_ok(&http_call_with("tls.Conn", func, extra));
        for wrong in WRONG {
            assert_code(&http_call_with(wrong, func, extra), "ZAP4021");
        }
    }
}

#[test]
fn writer_functions_accept_only_a_response_writer() {
    for (func, extra) in WRITER_FNS {
        assert_ok(&http_call_with("http.ResponseWriter", func, extra));
        for wrong in WRONG.iter().filter(|w| **w != "http.ResponseWriter") {
            assert_code(&http_call_with(wrong, func, extra), "ZAP4021");
        }
    }
}

#[test]
fn keyword_bound_handle_arguments_are_checked() {
    // The binder normalizes the keyword to its slot; the slot is still checked.
    assert_message(
        "import http\ndef main():\n    http.header(resp=b\"x\", name=\"a\")\n",
        "expected http.Response",
    );
    assert_message(
        "import http\ndef main():\n    http.header(name=\"a\", resp=b\"x\")\n",
        "expected http.Response",
    );
}

#[test]
fn http_constructors_return_their_handle_kind() {
    for (call, kind) in [
        ("http.get(\"http://a/\")", "http.Response"),
        ("http.post(\"http://a/\", \"b\")", "http.Response"),
        ("http.put(\"http://a/\", \"b\")", "http.Response"),
        ("http.patch(\"http://a/\", \"b\")", "http.Response"),
        ("http.delete(\"http://a/\")", "http.Response"),
        ("http.head(\"http://a/\")", "http.Response"),
        ("http.options(\"http://a/\")", "http.Response"),
        ("http.request(\"GET\", \"http://a/\")", "http.Response"),
        ("http.stream(\"GET\", \"http://a/\", \"\")", "http.Response"),
        ("http.Client().get(\"http://a/\")", "http.Response"),
        ("http.Client().post(\"http://a/\", \"b\")", "http.Response"),
        (
            "http.Client().request(\"GET\", \"http://a/\")",
            "http.Response",
        ),
        (
            "http.Client().stream(\"GET\", \"http://a/\")",
            "http.Response",
        ),
        ("http.read_request(c)", "http.Request"),
        ("http.read_request_stream(c)", "http.Request"),
        ("http.begin_response(c, 200)", "http.ResponseWriter"),
    ] {
        let src = format!("import http\nimport net\ndef f(net.Socket c):\n    {kind} h = {call}\n");
        assert_ok(&src);
        // ...and never `bytes`.
        let src = format!("import http\nimport net\ndef f(net.Socket c):\n    bytes h = {call}\n");
        assert_code(&src, "ZAP4001");
    }
}

#[test]
fn a_response_cannot_be_used_as_a_request_or_writer() {
    assert_code(
        "import http\ndef main():\n    auto r = http.get(\"http://a/\")\n    auto m = http.method(r)\n",
        "ZAP4021",
    );
    assert_code(
        "import http\ndef main():\n    auto r = http.get(\"http://a/\")\n    http.end_response(r)\n",
        "ZAP4021",
    );
    assert_code(
        "import http\nimport net\ndef f(net.Socket c):\n    auto q = http.read_request(c)\n    auto s = http.status(q)\n",
        "ZAP4021",
    );
    assert_code(
        "import http\nimport net\ndef f(net.Socket c):\n    auto q = http.read_request(c)\n    http.respond(q, 200, \"x\")\n",
        "ZAP4021",
    );
}

// ---------------------------------------------------------------------------
// Positive: the public surfaces built on these handles still type-check.
// ---------------------------------------------------------------------------

#[test]
fn zlib_streaming_objects_type_check() {
    assert_ok(
        "import zlib\ndef main():\n    \
         auto c = zlib.compressobj()\n    \
         auto out = c.compress(b\"abc\") + c.flush()\n    \
         auto c2 = c.copy()\n    \
         auto d = zlib.decompressobj()\n    \
         auto back = d.decompress(out, 0) + d.flush()\n    \
         auto d2 = d.copy()\n    \
         bool done = d.eof\n    \
         bytes rest = d.unused_data\n",
    );
}

#[test]
fn gzip_file_objects_type_check() {
    assert_ok(
        "import gzip\ndef main():\n    \
         auto f = gzip.open(\"/tmp/x.gz\", \"wb\")\n    \
         f.write(b\"abc\")\n    \
         f.close_()\n    \
         auto g = gzip.GzipFile(\"/tmp/x.gz\", \"rb\")\n    \
         bytes data = g.read()\n",
    );
}

#[test]
fn process_popen_type_checks() {
    assert_ok(
        "import process\ndef main():\n    \
         auto p = process.Popen([\"cat\"], stdin=process.PIPE, stdout=process.PIPE)\n    \
         auto n = p.write(b\"x\")\n    \
         p.close_stdin()\n    \
         bytes out = p.read_stdout_all()\n    \
         int64 rc = p.wait()\n    \
         int64 pid = p.pid()\n",
    );
    // #2054: a text-mode Popen (`TextPopen`) writes and reads `str`.
    assert_ok(
        "import process\ndef main():\n    \
         auto p = process.Popen([\"cat\"], stdin=process.PIPE, stdout=process.PIPE, text=True)\n    \
         auto n = p.write(\"x\")\n    \
         p.close_stdin()\n    \
         str out = p.read_stdout_all()\n",
    );
}

#[test]
fn threading_thread_type_checks() {
    assert_ok(
        "import threading\ndef work():\n    pass\n\ndef main():\n    \
         auto t = threading.Thread(target=work, name=\"w\")\n    \
         t.start()\n    \
         t.join()\n    \
         bool alive = t.is_alive()\n    \
         auto cur = threading.current_thread()\n    \
         auto all = threading.enumerate()\n",
    );
}

#[test]
fn threading_and_sync_lock_wrappers_type_check() {
    assert_ok(
        "import threading\nimport sync\ndef main():\n    \
         auto l = threading.Lock()\n    \
         l.acquire()\n    \
         bool held = l.locked()\n    \
         l.release()\n    \
         auto r = threading.RLock()\n    \
         r.acquire()\n    \
         r.release()\n    \
         auto s = threading.Semaphore(2)\n    \
         s.acquire()\n    \
         s.release()\n    \
         auto c = threading.Condition()\n    \
         auto m = sync.Mutex()\n    \
         sync.lock(m)\n    \
         sync.unlock(m)\n",
    );
}

#[test]
fn http_client_and_server_flows_type_check() {
    assert_ok(
        "import http\nimport net\ndef serve(net.Socket c):\n    \
         http.Request q = http.read_request(c)\n    \
         auto m = http.method(q)\n    \
         auto p = http.path(q)\n    \
         auto h = http.req_header(q, \"Host\")\n    \
         auto b = http.req_body(q)\n    \
         bool ka = http.keep_alive(q)\n    \
         http.respond(c, 200, \"ok\", {\"A\": \"b\"})\n\n\
         def stream(net.Socket c):\n    \
         http.ResponseWriter w = http.begin_response(c, 200)\n    \
         http.write_chunk(w, \"x\")\n    \
         http.end_response(w)\n\n\
         def main():\n    \
         http.Response r = http.get(\"http://a/\")\n    \
         int64 s = http.status(r)\n    \
         str body = http.body(r)\n    \
         bytes raw = http.body_bytes(r)\n    \
         auto hs = http.headers(r)\n    \
         with http.Client() as client:\n        \
         auto r2 = client.get(\"http://a/\")\n        \
         int64 s2 = http.status(r2)\n        \
         auto r3 = client.stream(\"GET\", \"http://a/\")\n        \
         auto rd = http.body_reader(r3)\n",
    );
}

#[test]
fn http_client_construction_variants_type_check() {
    assert_ok(
        "import http\nimport tls\ndef main():\n    \
         auto a = http.Client()\n    \
         auto b = http.Client(verify=False)\n    \
         auto c = http.Client(tls_context=tls.create_default_context())\n    \
         auto d = http.Client(source_address=(\"127.0.0.1\", 0), proxy=\"\")\n    \
         a.shutdown()\n",
    );
}

#[test]
fn datetime_time_url_yaml_ffi_public_surfaces_type_check() {
    assert_ok(
        "import datetime\nimport time\nimport url\nimport yaml\ndef main():\n    \
         auto a = datetime.now()\n    \
         auto b = datetime.now()\n    \
         bool lt = a < b\n    \
         auto d = time.seconds(1)\n    \
         str s = str(d)\n    \
         int64 days = d.days()\n    \
         auto u = url.parse(\"http://user:pw@host/p\")\n    \
         auto who = u.username()\n    \
         auto j = yaml.load(\"a: 1\")\n",
    );
    assert_ok(
        "import ffi\ndef main():\n    \
         auto a = ffi.allocator()\n    \
         a.set_limit(0)\n    \
         int64 n = a.live_bytes()\n",
    );
}
