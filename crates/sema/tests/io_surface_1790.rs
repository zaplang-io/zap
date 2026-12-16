//! Sema surface of the stdlib(io) epic #1790 sub-issues fixed in its first PR:
//! #1792 (File / TempFile positioning and capability queries, io.SEEK_*),
//! #1793 (open() modes and keywords), #1800 (Writer.closed, `with` checks) and
//! #1807 (LineReader close_ / closed / `with`). Runtime behaviour is pinned by
//! the goldens io_seek_truncate / io_open_modes / io_writer_safety /
//! io_line_reader_close / io_broken_pipe and crates/driver/tests/io_process_1790.rs.

use zapc_sema::check_str;

#[track_caller]
fn errors(src: &str) -> Vec<(String, String)> {
    let (terrs, perrs, lerrs) = check_str(src);
    assert!(lerrs.is_empty(), "unexpected lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "unexpected parse errors: {perrs:?}");
    terrs
        .into_iter()
        .map(|e| (e.code.to_string(), e.message))
        .collect()
}

#[track_caller]
fn ok(body: &str) {
    let src = format!("import fs\nimport io\n\ndef f():\n{body}\n");
    let errs = errors(&src);
    assert!(
        errs.is_empty(),
        "expected no errors for:\n{src}\ngot: {errs:?}"
    );
}

#[track_caller]
fn rejects(body: &str, code: &str) {
    let src = format!("import fs\nimport io\n\ndef f():\n{body}\n");
    let errs = errors(&src);
    assert!(
        errs.iter().any(|(c, _)| c == code),
        "expected {code} for:\n{src}\ngot: {errs:?}"
    );
}

#[test]
fn file_positioning_surface_type_checks() {
    ok("    auto f = open(\"/tmp/x\", \"r+\")\n    \
        int64 a = f.seek(0)\n    \
        int64 b = f.seek(-1, io.SEEK_END)\n    \
        int64 c = f.seek(offset=2, whence=io.SEEK_CUR)\n    \
        int64 d = f.tell()\n    \
        int64 e = f.truncate()\n    \
        int64 g = f.truncate(10)\n    \
        int64 h = f.truncate(None)\n    \
        int64 i = f.truncate(size=3)\n    \
        bool s = f.seekable()\n    \
        bool r = f.readable()\n    \
        bool w = f.writable()\n    \
        bool c2 = f.closed()\n");
    // a str is not an Optional[int64] (core fix zaplang-io/zap#2468)
    rejects(
        "    auto f = open(\"/tmp/x\")\n    int64 e = f.truncate(\"3\")\n",
        "ZAP4021",
    );
    rejects(
        "    auto f = open(\"/tmp/x\")\n    str s = f.seekable()\n",
        "ZAP4001",
    );
}

#[test]
fn temp_file_shares_the_positioning_surface() {
    ok("    auto t = fs.temp_file()\n    \
        int64 a = t.truncate()\n    \
        int64 b = t.truncate(4)\n    \
        bool s = t.seekable()\n    \
        bool r = t.readable()\n    \
        bool w = t.writable()\n    \
        bool c = t.closed()\n    \
        with t as u:\n        \
            u.write(\"x\")\n");
}

#[test]
fn writer_closed_and_with() {
    ok("    auto w = io.writer(io.open(\"/tmp/x\", \"w\"))\n    \
        bool c = w.closed()\n    \
        with w as w2:\n        \
            w2.write(\"x\")\n");
    rejects(
        "    auto w = io.writer(io.open(\"/tmp/x\", \"w\"))\n    int64 c = w.closed()\n",
        "ZAP4001",
    );
}

#[test]
fn line_reader_close_and_with() {
    ok("    auto r = fs.open_reader(\"/tmp/x\")\n    \
        r.close_()\n    \
        bool c = r.closed()\n    \
        with fs.open_reader(\"/tmp/x\") as r2:\n        \
            for line in r2:\n            \
                print(line)\n    \
        with io.lines(io.reader(0)) as r3:\n        \
            for line in r3:\n            \
                print(line)\n");
    rejects(
        "    auto r = fs.open_reader(\"/tmp/x\")\n    int64 c = r.closed()\n",
        "ZAP4001",
    );
}

#[test]
fn io_constants_have_python_values_in_type_int64() {
    ok("    int64 a = io.SEEK_SET + io.SEEK_CUR + io.SEEK_END + io.DEFAULT_BUFFER_SIZE\n");
    rejects("    str a = io.SEEK_SET\n", "ZAP4001");
}
