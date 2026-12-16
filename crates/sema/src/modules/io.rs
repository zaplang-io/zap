//! `io` module — sema facet (ticket #97, D-0056). Files are raw int64 fds.

use zapc_syntax::ast::Arg;
use zapc_syntax::span::Span;

use super::{expect_argc, ModuleCheck};
use crate::{Checker, Ty};

pub(super) const MODULE: ModuleCheck = ModuleCheck { name: "io", check };

fn check(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Option<Ty> {
    Some(match method {
        // io.open(path, mode) -> fd
        "open" => {
            expect_argc(checker, "io", method, args, 2, span);
            Ty::Int64
        }
        // io.read(fd, n) -> str
        "read" => {
            expect_argc(checker, "io", method, args, 2, span);
            Ty::Str
        }
        // io.write(fd, data) -> int64 (bytes written)
        "write" => {
            expect_argc(checker, "io", method, args, 2, span);
            Ty::Int64
        }
        // `close` is a reserved keyword (channel close), so the fd close is
        // spelled `io.close_fd`.
        "close_fd" => {
            expect_argc(checker, "io", method, args, 1, span);
            Ty::Unit
        }
        // io.isatty(fd) -> bool (#1685): is `fd` a terminal? A pure query that
        // never raises — an invalid or redirected fd simply reads as false.
        "isatty" => {
            expect_argc(checker, "io", method, args, 1, span);
            Ty::Bool
        }
        // Buffered line-oriented input (#969, D-0212). `reader(fd)` returns an
        // opaque handle (a `bytes` value wrapping a pointer-free reader state,
        // the crypto-streaming pattern); the read methods take that handle.
        // io.reader(fd) -> reader
        "reader" => {
            expect_argc(checker, "io", method, args, 1, span);
            Ty::Bytes
        }
        // io.readline(reader) -> str (line incl. trailing '\n'; "" at EOF)
        "readline" => {
            expect_argc(checker, "io", method, args, 1, span);
            Ty::Str
        }
        // io.readall(reader) -> str (rest of the stream)
        "readall" => {
            expect_argc(checker, "io", method, args, 1, span);
            Ty::Str
        }
        // io.readn(reader, n) -> str (up to n bytes; "" once drained). As with
        // `io.read(fd, n)`, the count flows positionally and coerces to i64.
        "readn" => {
            expect_argc(checker, "io", method, args, 2, span);
            Ty::Str
        }
        // io.lines(reader) -> LineReader (#1031, D-0223). Wrap a buffered reader
        // handle in the prelude `LineReader` so `for line in io.lines(r)` streams
        // lines through the D-0048 iterator protocol. The raw `io.reader` /
        // `io.readline` surface is unchanged.
        "lines" => {
            expect_argc(checker, "io", method, args, 1, span);
            Ty::Named("LineReader".to_string(), vec![])
        }
        // Buffered writer / file-object (#1071, D-0240) — the write twin of the
        // #969 reader. `writer(fd)` wraps an open, writable fd in the prelude
        // `Writer` struct (field 0 = the opaque `bytes` handle). The object's
        // methods (`write`/`flush`/`close`/`__enter__`/`__exit__`) delegate to
        // the flat `_writer_*` entry points below.
        // io.writer(fd) -> Writer
        "writer" => {
            expect_argc(checker, "io", method, args, 1, span);
            Ty::Named("Writer".to_string(), vec![])
        }
        // --- Flat runtime entry points (used by the prelude `Writer`) --------
        // io._writer_write(handle, data) -> int64 (bytes written)
        "_writer_write" => {
            expect_argc(checker, "io", method, args, 2, span);
            Ty::Int64
        }
        // io._writer_flush(handle) / io._writer_close(handle)
        "_writer_flush" | "_writer_close" => {
            expect_argc(checker, "io", method, args, 1, span);
            Ty::Unit
        }
        // --- Unified file object (#1791 #1796 #1798 #1794) ------------------
        // Flat entry points backing the prelude `File` struct. `_file_open`
        // builds the native handle from (path, mode, encoding, errors, newline);
        // the read/write/seek/tell/close ops take that handle. Text reads return
        // `str` (validated, newline-translated); `_file_read_bytes` returns
        // `bytes` (raw); the writers return the count written.
        "_file_open" => {
            expect_argc(checker, "io", method, args, 5, span);
            Ty::Bytes
        }
        "_file_read" | "_file_readline" => {
            expect_argc(checker, "io", method, args, 2, span);
            Ty::Str
        }
        "_file_read_bytes" => {
            expect_argc(checker, "io", method, args, 2, span);
            Ty::Bytes
        }
        "_file_write" | "_file_write_bytes" => {
            expect_argc(checker, "io", method, args, 2, span);
            Ty::Int64
        }
        "_file_seek" => {
            expect_argc(checker, "io", method, args, 3, span);
            Ty::Int64
        }
        "_file_tell" | "_file_fileno" => {
            expect_argc(checker, "io", method, args, 1, span);
            Ty::Int64
        }
        "_file_flush" | "_file_close" => {
            expect_argc(checker, "io", method, args, 1, span);
            Ty::Unit
        }
        "_file_closed" | "_file_isatty" => {
            expect_argc(checker, "io", method, args, 1, span);
            Ty::Bool
        }
        _ => return None,
    })
}
