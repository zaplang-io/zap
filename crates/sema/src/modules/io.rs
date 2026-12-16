//! `io` module — sema facet (ticket #97, D-0056). Raw int64 fds plus the flat
//! entry points behind the prelude `File` / `Writer` / `LineReader` objects.

use zapc_syntax::ast::Arg;
use zapc_syntax::span::Span;

use super::{expect_typed_args, expect_typed_choices, ModuleCheck, ModuleConst};
use crate::{Checker, Ty};
use zapc_sema_types::IoHandleKind;

pub(super) const MODULE: ModuleCheck = ModuleCheck { name: "io", check };

pub(super) const MODULE_CONST: ModuleConst = ModuleConst {
    name: "io",
    const_ty,
};

/// Type of an `io.<name>` constant (#1792 / #1811): the `seek` whence values
/// `SEEK_SET` / `SEEK_CUR` / `SEEK_END` (0 / 1 / 2, as in CPython and `os`) and
/// `DEFAULT_BUFFER_SIZE` (8192, the read-buffer size of `File` and `io.reader`).
fn const_ty(name: &str) -> Option<Ty> {
    match name {
        "SEEK_SET" | "SEEK_CUR" | "SEEK_END" | "DEFAULT_BUFFER_SIZE" => Some(Ty::Int64),
        _ => None,
    }
}

const READER: Ty = Ty::IoHandle(IoHandleKind::Reader);
const WRITER: Ty = Ty::IoHandle(IoHandleKind::Writer);
const FILE: Ty = Ty::IoHandle(IoHandleKind::File);
const SBUF: Ty = Ty::IoHandle(IoHandleKind::StringBuffer);
const BBUF: Ty = Ty::IoHandle(IoHandleKind::BytesBuffer);

fn named(name: &str) -> Ty {
    Ty::Named(name.to_string(), vec![])
}

/// A reader argument (#1805): the opaque `io.Reader` handle, or a `LineReader`
/// (which `sys.stdin()` / `io.lines` / `fs.open_reader` return); the lowering
/// reads the handle out of the struct.
fn reader_choice() -> Vec<Ty> {
    vec![READER, named("LineReader")]
}

fn check(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Option<Ty> {
    // #1805: the flat `io._*` entry points behind the prelude objects take raw
    // handles and are not part of the user surface. Outside a prelude body they
    // do not exist (the registry then reports "module 'io' has no function"),
    // the json / xml / uuid convention.
    if method.starts_with('_') && !checker.in_internal_fn {
        return None;
    }
    let reader = reader_choice();
    let str_or_bytes: &[Ty] = &[Ty::Str, Ty::Bytes];
    Some(match method {
        // io.open(path, mode="r") -> fd (#1793: the mode defaults to "r", as the
        // `open` built-in's does; r / w / a / x with optional + and b / t).
        "open" => {
            expect_typed_args(checker, "io", method, args, 1, &[Ty::Str, Ty::Str], span);
            Ty::Int64
        }
        // Raw-descriptor positioning (#1792), the io spelling of os.lseek /
        // os.ftruncate. io.seek(fd, offset, whence=io.SEEK_SET) -> new offset;
        // io.tell(fd) -> offset; io.truncate(fd, size) -> size.
        "seek" => {
            expect_typed_args(
                checker,
                "io",
                method,
                args,
                2,
                &[Ty::Int64, Ty::Int64, Ty::Int64],
                span,
            );
            Ty::Int64
        }
        "tell" => {
            expect_typed_args(checker, "io", method, args, 1, &[Ty::Int64], span);
            Ty::Int64
        }
        "truncate" => {
            expect_typed_args(
                checker,
                "io",
                method,
                args,
                2,
                &[Ty::Int64, Ty::Int64],
                span,
            );
            Ty::Int64
        }
        // io.read(fd, n) -> str
        "read" => {
            expect_typed_args(
                checker,
                "io",
                method,
                args,
                2,
                &[Ty::Int64, Ty::Int64],
                span,
            );
            Ty::Str
        }
        // io.write(fd, data) -> int64 (bytes written); data is str or bytes.
        "write" => {
            expect_typed_choices(
                checker,
                "io",
                method,
                args,
                2,
                &[&[Ty::Int64], str_or_bytes],
                span,
            );
            Ty::Int64
        }
        // `close` is a reserved keyword (channel close), so the fd close is
        // spelled `io.close_fd`.
        "close_fd" => {
            expect_typed_args(checker, "io", method, args, 1, &[Ty::Int64], span);
            Ty::Unit
        }
        // io.isatty(fd) -> bool (#1685): is `fd` a terminal? A pure query that
        // never raises — an invalid or redirected fd simply reads as false.
        "isatty" => {
            expect_typed_args(checker, "io", method, args, 1, &[Ty::Int64], span);
            Ty::Bool
        }
        // Buffered line-oriented input (#969, D-0212). io.reader(fd) returns the
        // opaque `io.Reader` handle (#1805: no longer `bytes`); the read
        // functions take it, or a `LineReader`.
        "reader" => {
            expect_typed_args(checker, "io", method, args, 1, &[Ty::Int64], span);
            READER
        }
        // io.readline(reader) -> str (line incl. trailing '\n'; "" at EOF)
        "readline" | "readall" => {
            expect_typed_choices(checker, "io", method, args, 1, &[&reader], span);
            Ty::Str
        }
        // io.readn(reader, n) -> str (up to n bytes; "" once drained).
        "readn" => {
            expect_typed_choices(
                checker,
                "io",
                method,
                args,
                2,
                &[&reader, &[Ty::Int64]],
                span,
            );
            Ty::Str
        }
        // io.lines(reader) -> LineReader (#1031, D-0223): `for line in
        // io.lines(r)` streams lines through the D-0048 iterator protocol.
        "lines" => {
            expect_typed_choices(checker, "io", method, args, 1, &[&reader], span);
            named("LineReader")
        }
        // io.writer(fd) -> Writer (#1071, D-0240).
        "writer" => {
            expect_typed_args(checker, "io", method, args, 1, &[Ty::Int64], span);
            named("Writer")
        }
        // In-memory streams (#1809): io.StringIO(initial_value="", newline="\n")
        // and io.BytesIO(initial_bytes=b""). `newline` may be None (universal).
        "StringIO" => {
            if let [_, nl] = args {
                if matches!(nl.value, zapc_syntax::ast::Expr::None(_)) {
                    expect_typed_args(checker, "io", method, &args[..1], 0, &[Ty::Str], span);
                    return Some(named("StringIO"));
                }
            }
            expect_typed_args(checker, "io", method, args, 0, &[Ty::Str, Ty::Str], span);
            named("StringIO")
        }
        "BytesIO" => {
            expect_typed_args(checker, "io", method, args, 0, &[Ty::Bytes], span);
            named("BytesIO")
        }
        // --- Flat runtime entry points (prelude-only, #1805) -----------------
        "_writer_write" => {
            expect_typed_args(checker, "io", method, args, 2, &[WRITER, Ty::Str], span);
            Ty::Int64
        }
        "_writer_flush" | "_writer_close" => {
            expect_typed_args(checker, "io", method, args, 1, &[WRITER], span);
            Ty::Unit
        }
        "_writer_closed" => {
            expect_typed_args(checker, "io", method, args, 1, &[WRITER], span);
            Ty::Bool
        }
        "_reader_close" => {
            expect_typed_args(checker, "io", method, args, 1, &[READER], span);
            Ty::Unit
        }
        "_reader_closed" => {
            expect_typed_args(checker, "io", method, args, 1, &[READER], span);
            Ty::Bool
        }
        "_reader_read" | "_reader_readline" => {
            expect_typed_args(checker, "io", method, args, 2, &[READER, Ty::Int64], span);
            Ty::Str
        }
        "_file_open" => {
            expect_typed_args(
                checker,
                "io",
                method,
                args,
                8,
                &[
                    Ty::Str,
                    Ty::Int64,
                    Ty::Str,
                    Ty::Int64,
                    Ty::Str,
                    Ty::Str,
                    Ty::Str,
                    Ty::Bool,
                ],
                span,
            );
            FILE
        }
        "_file_read" | "_file_readline" => {
            expect_typed_args(checker, "io", method, args, 2, &[FILE, Ty::Int64], span);
            Ty::Str
        }
        "_file_read_bytes" => {
            expect_typed_args(checker, "io", method, args, 2, &[FILE, Ty::Int64], span);
            Ty::Bytes
        }
        "_file_write" => {
            expect_typed_args(checker, "io", method, args, 2, &[FILE, Ty::Str], span);
            Ty::Int64
        }
        "_file_write_bytes" => {
            expect_typed_args(checker, "io", method, args, 2, &[FILE, Ty::Bytes], span);
            Ty::Int64
        }
        "_file_seek" => {
            expect_typed_args(
                checker,
                "io",
                method,
                args,
                3,
                &[FILE, Ty::Int64, Ty::Int64],
                span,
            );
            Ty::Int64
        }
        "_file_truncate" => {
            expect_typed_args(
                checker,
                "io",
                method,
                args,
                3,
                &[FILE, Ty::Int64, Ty::Bool],
                span,
            );
            Ty::Int64
        }
        "_file_tell" | "_file_fileno" => {
            expect_typed_args(checker, "io", method, args, 1, &[FILE], span);
            Ty::Int64
        }
        "_file_flush" | "_file_close" | "_file_check_enter" => {
            expect_typed_args(checker, "io", method, args, 1, &[FILE], span);
            Ty::Unit
        }
        "_file_closed" | "_file_isatty" | "_file_seekable" | "_file_readable"
        | "_file_writable" => {
            expect_typed_args(checker, "io", method, args, 1, &[FILE], span);
            Ty::Bool
        }
        // StringIO (#1809): positions are code points.
        "_sio_new" => {
            expect_typed_args(checker, "io", method, args, 2, &[Ty::Str, Ty::Str], span);
            SBUF
        }
        "_sio_read" | "_sio_readline" => {
            expect_typed_args(checker, "io", method, args, 2, &[SBUF, Ty::Int64], span);
            Ty::Str
        }
        "_sio_write" => {
            expect_typed_args(checker, "io", method, args, 2, &[SBUF, Ty::Str], span);
            Ty::Int64
        }
        "_sio_seek" => {
            expect_typed_args(
                checker,
                "io",
                method,
                args,
                3,
                &[SBUF, Ty::Int64, Ty::Int64],
                span,
            );
            Ty::Int64
        }
        "_sio_truncate" => {
            expect_typed_args(
                checker,
                "io",
                method,
                args,
                3,
                &[SBUF, Ty::Int64, Ty::Bool],
                span,
            );
            Ty::Int64
        }
        "_sio_tell" => {
            expect_typed_args(checker, "io", method, args, 1, &[SBUF], span);
            Ty::Int64
        }
        "_sio_getvalue" => {
            expect_typed_args(checker, "io", method, args, 1, &[SBUF], span);
            Ty::Str
        }
        "_sio_close" | "_sio_check" => {
            expect_typed_args(checker, "io", method, args, 1, &[SBUF], span);
            Ty::Unit
        }
        "_sio_closed" => {
            expect_typed_args(checker, "io", method, args, 1, &[SBUF], span);
            Ty::Bool
        }
        // BytesIO (#1809): positions are bytes.
        "_bio_new" => {
            expect_typed_args(checker, "io", method, args, 1, &[Ty::Bytes], span);
            BBUF
        }
        "_bio_read" | "_bio_readline" => {
            expect_typed_args(checker, "io", method, args, 2, &[BBUF, Ty::Int64], span);
            Ty::Bytes
        }
        "_bio_write" => {
            expect_typed_args(checker, "io", method, args, 2, &[BBUF, Ty::Bytes], span);
            Ty::Int64
        }
        "_bio_seek" => {
            expect_typed_args(
                checker,
                "io",
                method,
                args,
                3,
                &[BBUF, Ty::Int64, Ty::Int64],
                span,
            );
            Ty::Int64
        }
        "_bio_truncate" => {
            expect_typed_args(
                checker,
                "io",
                method,
                args,
                3,
                &[BBUF, Ty::Int64, Ty::Bool],
                span,
            );
            Ty::Int64
        }
        "_bio_tell" => {
            expect_typed_args(checker, "io", method, args, 1, &[BBUF], span);
            Ty::Int64
        }
        "_bio_getvalue" => {
            expect_typed_args(checker, "io", method, args, 1, &[BBUF], span);
            Ty::Bytes
        }
        "_bio_close" | "_bio_check" => {
            expect_typed_args(checker, "io", method, args, 1, &[BBUF], span);
            Ty::Unit
        }
        "_bio_closed" => {
            expect_typed_args(checker, "io", method, args, 1, &[BBUF], span);
            Ty::Bool
        }
        _ => return None,
    })
}
