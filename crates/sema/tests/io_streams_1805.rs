//! #1805 (typed io handles) and #1811 (stream interfaces, print(file=any
//! writer)) and #1809 (StringIO / BytesIO) — the compile-time surface of the
//! stdlib(io) epic #1790's second PR. Runtime behaviour is pinned by the goldens
//! io_stringio / io_bytesio / io_stream_interface / sys_streams and
//! crates/driver/tests/io_process_1790.rs.

use zapc_sema::check_str;

#[track_caller]
fn errors(body: &str) -> Vec<(String, String)> {
    let src = format!(
        "import fs\nimport http\nimport io\nimport sys\n\n\
         struct Sink:\n    int64 n\n\n    def write(self, str s) -> int64:\n        return len(s)\n\n    \
         def flush(self):\n        pass\n\n\
         struct WriteOnly:\n    int64 n\n\n    def write(self, str s) -> int64:\n        return 0\n\n\
         def take_writer(TextWriter w):\n    w.write(\"x\")\n\n\
         def take_reader(TextReader r) -> str:\n    return r.readline(-1)\n\n\
         def take_bin_writer(BinaryWriter w):\n    w.write_bytes(b\"x\")\n\n\
         def take_bin_reader(BinaryReader r) -> bytes:\n    return r.read_bytes(-1)\n\n\
         def f():\n{body}\n"
    );
    let (terrs, perrs, lerrs) = check_str(&src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}\n{src}");
    terrs
        .into_iter()
        .map(|e| (e.code.to_string(), e.message))
        .collect()
}

#[track_caller]
fn ok(body: &str) {
    let errs = errors(body);
    assert!(
        errs.is_empty(),
        "expected no errors for:\n{body}\ngot: {errs:?}"
    );
}

#[track_caller]
fn rejects(body: &str, code: &str) {
    let errs = errors(body);
    assert!(
        errs.iter().any(|(c, _)| c == code),
        "expected {code} for:\n{body}\ngot: {errs:?}"
    );
}

// ---- #1805: the handles are distinct opaque types ---------------------------

#[test]
fn bytes_is_not_a_reader_handle() {
    rejects("    print(io.readline(b\"abc\"))\n", "ZAP4021");
    rejects("    print(io.readall(b\"abc\"))\n", "ZAP4021");
    rejects("    print(io.readn(b\"abc\", 3))\n", "ZAP4021");
    rejects("    auto l = io.lines(b\"abc\")\n", "ZAP4021");
    rejects("    auto l = io.lines(\"abc\")\n", "ZAP4021");
    rejects("    http.close_reader(b\"x\")\n", "ZAP4021");
}

#[test]
fn bytes_and_stdin_are_not_output_streams() {
    rejects("    sys.write(b\"x\", \"boom\")\n", "ZAP4021");
    rejects("    sys.write(sys.stdin(), \"hi\")\n", "ZAP4021");
    rejects("    sys.flush(sys.stdin())\n", "ZAP4021");
    rejects("    sys.flush(b\"\")\n", "ZAP4021");
    rejects("    sys.write(1, \"x\")\n", "ZAP4021");
}

#[test]
fn an_output_stream_is_not_a_reader() {
    rejects("    print(io.readline(sys.stdout()))\n", "ZAP4021");
    rejects("    print(io.readline(sys.stderr()))\n", "ZAP4021");
    rejects("    print(io.readline(io.writer(1)))\n", "ZAP4021");
}

#[test]
fn handles_are_not_data() {
    let r = "    auto r = io.reader(0)\n";
    rejects(&format!("{r}    print(r[0])\n"), "ZAP4024");
    rejects(&format!("{r}    auto s = r[0:2]\n"), "ZAP4024");
    rejects(&format!("{r}    print(len(r))\n"), "ZAP4024");
    rejects(&format!("{r}    print(r)\n"), "ZAP4024");
    rejects(&format!("{r}    bytes b = r\n"), "ZAP4001");
    rejects(&format!("{r}    auto c = r + r\n"), "ZAP4012");
    rejects(
        &format!("{r}    for x in r:\n        print(x)\n"),
        "ZAP4070",
    );
    rejects("    for x in io.reader(0):\n        print(x)\n", "ZAP4070");
    rejects("    bytes h = sys.stdout()._h\n", "ZAP4001");
    rejects("    bytes h = open(\"/x\")._h\n", "ZAP4001");
    rejects("    bytes h = io.writer(1)._h\n", "ZAP4001");
    rejects("    bytes h = io.StringIO()._h\n", "ZAP4001");
    rejects("    bytes h = io.BytesIO()._h\n", "ZAP4001");
}

#[test]
fn handle_kinds_do_not_mix() {
    rejects("    io.Reader r = open(\"/x\")._h\n", "ZAP4001");
    rejects("    io.FileHandle h = io.reader(0)\n", "ZAP4001");
    rejects("    io.StringBuffer h = io.BytesIO()._h\n", "ZAP4001");
}

#[test]
fn handles_are_spellable_and_storable() {
    ok(
        "    io.Reader r = io.reader(0)\n    list[io.Reader] rs = [r, io.reader(3)]\n    \
        print(io.readline(rs[1]))\n    bool same = r is rs[0]\n",
    );
    ok(
        "    auto rd = http.body_reader(http.stream(\"GET\", \"http://x\", \"\"))\n    \
        io.Reader r = rd\n    print(io.readline(r))\n    http.close_reader(r)\n",
    );
}

#[test]
fn internal_entry_points_are_not_user_callable() {
    for call in [
        "io._writer_write(io.writer(1)._h, \"x\")",
        "io._writer_flush(io.writer(1)._h)",
        "io._file_read(open(\"/x\")._h, 1)",
        "io._file_close(open(\"/x\")._h)",
        "io._reader_close(io.reader(0))",
        "io._sio_write(io.StringIO()._h, \"x\")",
        "io._bio_getvalue(io.BytesIO()._h)",
        "sys._write(sys.stdout()._h, \"x\")",
        "sys._fileno(sys.stdout()._h)",
    ] {
        rejects(&format!("    auto v = {call}\n"), "ZAP3003");
    }
}

#[test]
fn stdin_is_a_line_reader() {
    ok("    for line in sys.stdin():\n        print(line)\n");
    ok(
        "    str one = sys.stdin().readline()\n    str rest = sys.stdin().read()\n    \
        str first = io.readline(sys.stdin())\n    str n = io.readn(sys.stdin(), 4)\n",
    );
    ok("    for line in io.lines(sys.stdin()):\n        print(line)\n");
    rejects(
        "    for line in sys.stdin():\n        int64 n = line\n",
        "ZAP4001",
    );
}

// ---- #1811: interfaces and print(file=) --------------------------------------

#[test]
fn every_text_writer_conforms() {
    for w in [
        "open(\"/x\", \"w\")",
        "io.writer(1)",
        "sys.stdout()",
        "sys.stderr()",
        "io.StringIO()",
        "fs.temp_file()",
        "Sink(0)",
    ] {
        ok(&format!(
            "    TextWriter w = {w}\n    w.write(\"a\")\n    w.flush()\n    take_writer({w})\n"
        ));
    }
    rejects("    TextWriter w = WriteOnly(0)\n", "ZAP4001");
    rejects("    TextWriter w = io.BytesIO()\n", "ZAP4001");
    rejects("    TextWriter w = sys.stdin()\n", "ZAP4001");
}

#[test]
fn every_text_reader_conforms() {
    for r in [
        "open(\"/x\")",
        "sys.stdin()",
        "fs.open_reader(\"/x\")",
        "io.lines(io.reader(0))",
        "io.StringIO(\"a\\nb\")",
        "fs.temp_file()",
    ] {
        ok(&format!(
            "    TextReader r = {r}\n    str a = r.read(-1)\n    str b = take_reader({r})\n"
        ));
    }
    rejects("    TextReader r = io.writer(1)\n", "ZAP4001");
    rejects("    TextReader r = sys.stdout()\n", "ZAP4001");
}

#[test]
fn binary_streams_conform() {
    for w in [
        "open(\"/x\", \"wb\")",
        "io.BytesIO()",
        "sys.stdout()",
        "spooled_temp_file()",
        "fs.temp_file(binary=True)",
    ] {
        ok(&format!(
            "    BinaryWriter w = {w}\n    take_bin_writer({w})\n"
        ));
    }
    for r in [
        "open(\"/x\", \"rb\")",
        "io.BytesIO(b\"x\")",
        "spooled_temp_file()",
    ] {
        ok(&format!(
            "    BinaryReader r = {r}\n    bytes b = take_bin_reader({r})\n"
        ));
    }
    rejects("    BinaryWriter w = io.StringIO()\n", "ZAP4001");
    rejects("    BinaryReader r = io.writer(1)\n", "ZAP4001");
}

#[test]
fn print_file_accepts_any_writer() {
    for target in [
        "1",
        "sys.stdout_fd()",
        "sys.stdout()",
        "sys.stderr()",
        "io.writer(1)",
        "open(\"/x\", \"w\")",
        "io.StringIO()",
        "fs.temp_file()",
        "Sink(0)",
    ] {
        ok(&format!(
            "    print(\"x\", 1, file={target})\n    print(\"y\", file={target}, flush=True)\n"
        ));
    }
    ok("    TextWriter w = io.StringIO()\n    print(\"x\", file=w, end=\"\", sep=\",\")\n");
    rejects("    print(\"x\", file=\"out.txt\")\n", "ZAP4024");
    rejects("    print(\"x\", file=WriteOnly(0))\n", "ZAP4024");
    rejects("    print(\"x\", file=io.BytesIO())\n", "ZAP4024");
    rejects("    print(\"x\", file=sys.stdin())\n", "ZAP4024");
    rejects("    print(\"x\", file=[1])\n", "ZAP4024");
}

// ---- #1809: StringIO / BytesIO constructors ----------------------------------

#[test]
fn stringio_and_bytesio_constructors() {
    ok(
        "    auto a = io.StringIO()\n    auto b = io.StringIO(\"x\")\n    \
        auto c = io.StringIO(\"x\", \"\\r\\n\")\n    auto d = io.StringIO(newline=None)\n    \
        auto e = io.StringIO(initial_value=\"v\", newline=\"\")\n    StringIO g = io.StringIO()\n",
    );
    ok(
        "    auto a = io.BytesIO()\n    auto b = io.BytesIO(b\"x\")\n    \
        auto c = io.BytesIO(initial_bytes=b\"y\")\n    BytesIO d = io.BytesIO()\n",
    );
    rejects("    auto a = io.StringIO(5)\n", "ZAP4021");
    rejects("    auto a = io.StringIO(b\"x\")\n", "ZAP4021");
    rejects("    auto a = io.StringIO(\"x\", 1)\n", "ZAP4021");
    rejects("    auto a = io.StringIO(\"x\", \"\\n\", 3)\n", "ZAP4025");
    rejects("    auto a = io.StringIO(value=\"x\")\n", "ZAP4023");
    rejects("    auto a = io.BytesIO(\"text\")\n", "ZAP4021");
    rejects("    auto a = io.BytesIO(b\"x\", b\"y\")\n", "ZAP4025");
    rejects("    auto a = io.BytesIO(data=b\"x\")\n", "ZAP4023");
}

#[test]
fn stringio_and_bytesio_methods_type_check() {
    ok("    auto s = io.StringIO()\n    int64 n = s.write(\"x\")\n    s.writelines([\"a\", \"b\"])\n    \
        int64 p = s.seek(0)\n    int64 q = s.seek(0, io.SEEK_END)\n    int64 t = s.tell()\n    \
        str a = s.read()\n    str b = s.read(2)\n    str c = s.readline()\n    \
        list[str] ls = s.readlines()\n    int64 u = s.truncate()\n    int64 v = s.truncate(3)\n    \
        str g = s.getvalue()\n    s.flush()\n    bool k = s.closed()\n    \
        bool r = s.readable()\n    bool w = s.writable()\n    bool z = s.seekable()\n    \
        bool i = s.isatty()\n    s.close_()\n    with io.StringIO() as t2:\n        t2.write(\"x\")\n    \
        for line in io.StringIO(\"a\"):\n        str l2 = line\n");
    ok("    auto b = io.BytesIO()\n    int64 n = b.write(b\"x\")\n    int64 m = b.write_bytes(b\"y\")\n    \
        b.writelines([b\"a\", b\"b\"])\n    int64 p = b.seek(-1, io.SEEK_CUR)\n    bytes a = b.read()\n    \
        bytes c = b.read1(2)\n    bytes d = b.read_bytes(1)\n    bytes e = b.readline()\n    \
        list[bytes] ls = b.readlines()\n    int64 u = b.truncate()\n    bytes g = b.getvalue()\n    \
        b.close_()\n    with io.BytesIO() as b2:\n        b2.write(b\"x\")\n    \
        for line in io.BytesIO(b\"a\"):\n        bytes l2 = line\n");
    rejects(
        "    auto s = io.StringIO()\n    s.write(b\"x\")\n",
        "ZAP4021",
    );
    rejects("    auto b = io.BytesIO()\n    b.write(\"x\")\n", "ZAP4021");
    rejects(
        "    auto s = io.StringIO()\n    bytes v = s.getvalue()\n",
        "ZAP4001",
    );
    rejects(
        "    auto b = io.BytesIO()\n    str v = b.getvalue()\n",
        "ZAP4001",
    );
}
