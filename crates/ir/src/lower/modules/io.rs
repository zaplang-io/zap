//! `io` module — lowering facet (ticket #97, D-0056). Raw int64 fds plus the
//! flat entry points behind the prelude `File` / `Writer` / `LineReader` objects.

use zapc_syntax::ast;

use super::support::{
    call_bool, call_bool_throwing, call_ret, call_void, line_reader_wrap, lower_args,
    stream_handle, wrap_handle, writer_new_wrap,
};
use super::{ModuleConst, ModuleLower};
use crate::ir::*;
use crate::lower::{err, FnLower, LowerError};

pub(super) const MODULE: ModuleLower = ModuleLower { name: "io", lower };

pub(super) const MODULE_CONST: ModuleConst = ModuleConst {
    name: "io",
    lower: const_lower,
};

/// `io.SEEK_SET` / `SEEK_CUR` / `SEEK_END` (#1792) are the C-standard 0 / 1 / 2
/// (the same values as `os.SEEK_*`); `io.DEFAULT_BUFFER_SIZE` (#1811) is the
/// 8 KiB read buffer of `File` and `io.reader` (`ZAP_IO_RBUF` in the runtime).
fn const_lower(lowerer: &mut FnLower, name: &str) -> Option<(Value, Ty)> {
    let v = match name {
        "SEEK_SET" => 0,
        "SEEK_CUR" => 1,
        "SEEK_END" => 2,
        "DEFAULT_BUFFER_SIZE" => 8192,
        _ => return None,
    };
    Some((lowerer.iconst(Ty::I64, v), Ty::I64))
}

fn str_const(lowerer: &mut FnLower, bytes: &[u8]) -> Value {
    let d = lowerer.new_value(Ty::Ptr);
    lowerer.emit(Inst::StrConst {
        dest: d,
        bytes: bytes.to_vec(),
    });
    d
}

fn lower(
    lowerer: &mut FnLower,
    method: &str,
    args: &[ast::Arg],
) -> Result<Option<(Value, Ty)>, LowerError> {
    // `io.lines(reader)` wraps an existing reader handle in the prelude
    // `LineReader` so `for line in io.lines(r)` iterates (#1031, D-0223). Its
    // argument is the handle itself; lower it and wrap — no flat runtime call.
    if method == "lines" {
        let arg = args
            .first()
            .ok_or_else(|| err("io.lines expects 1 argument"))?;
        let (h, t) = lowerer.expr(&arg.value)?;
        // #1805: a LineReader argument passes through unchanged.
        if matches!(t, Ty::Struct(_)) {
            return Ok(Some((h, t)));
        }
        return Ok(Some(line_reader_wrap(lowerer, h)?));
    }
    // io.readline / readall / readn take an io.Reader or a LineReader (#1805):
    // read the handle out of the struct.
    if matches!(method, "readline" | "readall" | "readn") {
        let mut vals = Vec::with_capacity(args.len());
        for (i, a) in args.iter().enumerate() {
            let (v, t) = lowerer.expr(&a.value)?;
            vals.push(if i == 0 {
                stream_handle(lowerer, v, t)
            } else {
                lowerer.coerce(v, t, Ty::I64)
            });
        }
        let func = match method {
            "readline" => "zap_io_readline",
            "readall" => "zap_io_readall",
            _ => "zap_io_readn",
        };
        return Ok(Some(call_ret(lowerer, func, vals, Ty::Ptr, true)));
    }
    // io.StringIO(initial_value="", newline="\n") / io.BytesIO(initial_bytes=b"")
    // (#1809): build the runtime buffer and wrap it in the prelude struct. The
    // seam binder leaves omitted trailing optionals absent, so pad them here;
    // newline=None selects universal translation.
    if method == "StringIO" {
        let initial = match args.first() {
            Some(a) => lowerer.expr(&a.value)?.0,
            None => str_const(lowerer, b""),
        };
        let newline = match args.get(1) {
            Some(a) if matches!(a.value, ast::Expr::None(_)) => {
                str_const(lowerer, b"__zap_newline_default__")
            }
            Some(a) => lowerer.expr(&a.value)?.0,
            None => str_const(lowerer, b"\n"),
        };
        let h = lowerer.new_value(Ty::Bytes);
        lowerer.throwing_call(Some(h), "zap_io_sio_new", vec![initial, newline]);
        return Ok(Some(wrap_handle(lowerer, "StringIO", h)?));
    }
    if method == "BytesIO" {
        let initial = match args.first() {
            Some(a) => lowerer.expr(&a.value)?.0,
            None => {
                let d = lowerer.new_value(Ty::Bytes);
                lowerer.emit(Inst::StrConst {
                    dest: d,
                    bytes: Vec::new(),
                });
                d
            }
        };
        let h = lowerer.new_value(Ty::Bytes);
        lowerer.throwing_call(Some(h), "zap_io_bio_new", vec![initial]);
        return Ok(Some(wrap_handle(lowerer, "BytesIO", h)?));
    }
    // `io.writer(fd)` builds a prelude `Writer` wrapper over a fresh buffered
    // writer handle (#1071, D-0240). Its argument is the fd; the allocation
    // itself never raises, so no throwing call here — the object methods do.
    if method == "writer" {
        let arg = args
            .first()
            .ok_or_else(|| err("io.writer expects 1 argument"))?;
        let (fd, ft) = lowerer.expr(&arg.value)?;
        let fd = lowerer.coerce(fd, ft, Ty::I64);
        return Ok(Some(writer_new_wrap(lowerer, fd)?));
    }
    let mut a = lower_args(lowerer, args)?;
    Ok(Some(match method {
        // io.open(path, mode="r") (#1793). The seam binder leaves an omitted
        // trailing mode absent, so pad it here for the fixed 2-word runtime call.
        "open" => {
            if a.len() == 1 {
                a.push(str_const(lowerer, b"r"));
            }
            call_ret(lowerer, "zap_io_open", a, Ty::I64, true)
        }
        // Raw-descriptor positioning (#1792): the os.lseek / os.ftruncate
        // runtime, under the io spelling. A pipe or terminal raises OSError.
        "seek" => {
            if a.len() == 2 {
                let set = lowerer.iconst(Ty::I64, 0);
                a.push(set);
            }
            call_ret(lowerer, "zap_os_lseek", a, Ty::I64, true)
        }
        "tell" => {
            let zero = lowerer.iconst(Ty::I64, 0);
            let cur = lowerer.iconst(Ty::I64, 1);
            a.push(zero);
            a.push(cur);
            call_ret(lowerer, "zap_os_lseek", a, Ty::I64, true)
        }
        "truncate" => {
            let size = a[1];
            call_void(lowerer, "zap_os_ftruncate", a, true);
            (size, Ty::I64)
        }
        "read" => call_ret(lowerer, "zap_io_read", a, Ty::Ptr, true),
        "write" => call_ret(lowerer, "zap_io_write", a, Ty::I64, true),
        "close_fd" => call_void(lowerer, "zap_io_close", a, true),
        // io.isatty(fd) -> bool (#1685). Infallible terminal query (0/1 word
        // normalized to i1); never raises, so a plain call.
        "isatty" => call_bool(lowerer, "zap_io_isatty", a),
        // Buffered line-oriented input (#969, D-0212). The handle is an opaque
        // pointer (a `bytes` value whose buffer is a pointer-free reader state,
        // the crypto-streaming pattern). `reader` only allocates; the reads do
        // I/O and raise on error, so they are throwing calls.
        // The buffered-reader handle is an opaque GC pointer sema types as
        // `bytes` (D-0212); the IR agrees (`Ty::Bytes`) so it is storable in a
        // `bytes`-typed collection now that `bytes`/`str` are distinct `Elem`
        // kinds (#1074, D-0241). `readline`/`readall`/`readn`/`read` return the
        // data read (`str`), so they stay `Ty::Ptr`.
        "reader" => call_ret(lowerer, "zap_io_reader_new", a, Ty::Bytes, false),

        // Flat writer entry points (#1071, D-0240), called by the prelude
        // `Writer`. They do I/O and raise (closed writer / I/O error), so they
        // are throwing calls — a plain Call would make try/except unable to
        // catch the failure.
        "_writer_write" => call_ret(lowerer, "zap_io_writer_write", a, Ty::I64, true),
        "_writer_flush" => call_void(lowerer, "zap_io_writer_flush", a, true),
        "_writer_close" => call_void(lowerer, "zap_io_writer_close", a, true),
        // #1800: Writer.closed() / the closed-writer `with` check. The handle
        // check can raise TypeError, so it is a throwing query.
        "_writer_closed" => call_bool_throwing(lowerer, "zap_io_writer_closed", a),
        // #1807: LineReader.close_() / closed().
        "_reader_close" => call_void(lowerer, "zap_io_reader_close_", a, true),
        "_reader_closed" => call_bool_throwing(lowerer, "zap_io_reader_closed", a),
        // #1811: LineReader.read / readline(size).
        "_reader_read" => call_ret(lowerer, "zap_io_reader_read", a, Ty::Ptr, true),
        "_reader_readline" => call_ret(lowerer, "zap_io_reader_readline_n", a, Ty::Ptr, true),
        // #1809: StringIO / BytesIO delegates. All can raise (closed stream,
        // bad seek), except the closed() queries.
        "_sio_read" => call_ret(lowerer, "zap_io_sio_read", a, Ty::Ptr, true),
        "_sio_readline" => call_ret(lowerer, "zap_io_sio_readline", a, Ty::Ptr, true),
        "_sio_write" => call_ret(lowerer, "zap_io_sio_write", a, Ty::I64, true),
        "_sio_seek" => call_ret(lowerer, "zap_io_sio_seek", a, Ty::I64, true),
        "_sio_tell" => call_ret(lowerer, "zap_io_sio_tell", a, Ty::I64, true),
        "_sio_truncate" => call_ret(lowerer, "zap_io_sio_truncate", a, Ty::I64, true),
        "_sio_getvalue" => call_ret(lowerer, "zap_io_sio_getvalue", a, Ty::Ptr, true),
        "_sio_close" => call_void(lowerer, "zap_io_sio_close", a, true),
        "_sio_check" => call_void(lowerer, "zap_io_sio_check", a, true),
        "_sio_closed" => call_bool(lowerer, "zap_io_sio_closed", a),
        "_bio_read" => call_ret(lowerer, "zap_io_bio_read", a, Ty::Bytes, true),
        "_bio_readline" => call_ret(lowerer, "zap_io_bio_readline", a, Ty::Bytes, true),
        "_bio_write" => call_ret(lowerer, "zap_io_bio_write", a, Ty::I64, true),
        "_bio_seek" => call_ret(lowerer, "zap_io_bio_seek", a, Ty::I64, true),
        "_bio_tell" => call_ret(lowerer, "zap_io_bio_tell", a, Ty::I64, true),
        "_bio_truncate" => call_ret(lowerer, "zap_io_bio_truncate", a, Ty::I64, true),
        "_bio_getvalue" => call_ret(lowerer, "zap_io_bio_getvalue", a, Ty::Bytes, true),
        "_bio_close" => call_void(lowerer, "zap_io_bio_close", a, true),
        "_bio_check" => call_void(lowerer, "zap_io_bio_check", a, true),
        "_bio_closed" => call_bool(lowerer, "zap_io_bio_closed", a),
        // Unified file object (#1791 #1796 #1798 #1794). All do I/O and can raise
        // (open failure, decode fault, closed-file / wrong-direction op, I/O
        // error), so they are throwing calls — except `_file_closed`, a pure
        // query. `_file_read`/`_file_readline` return `str` (Ty::Ptr);
        // `_file_read_bytes` returns `bytes` (Ty::Bytes, #1074).
        "_file_open" => call_ret(lowerer, "zap_io_file_open", a, Ty::Bytes, true),
        "_file_read" => call_ret(lowerer, "zap_io_file_read", a, Ty::Ptr, true),
        "_file_readline" => call_ret(lowerer, "zap_io_file_readline", a, Ty::Ptr, true),
        "_file_read_bytes" => call_ret(lowerer, "zap_io_file_read_bytes", a, Ty::Bytes, true),
        "_file_write" => call_ret(lowerer, "zap_io_file_write", a, Ty::I64, true),
        "_file_write_bytes" => call_ret(lowerer, "zap_io_file_write_bytes", a, Ty::I64, true),
        "_file_seek" => call_ret(lowerer, "zap_io_file_seek", a, Ty::I64, true),
        "_file_tell" => call_ret(lowerer, "zap_io_file_tell", a, Ty::I64, true),
        "_file_flush" => call_void(lowerer, "zap_io_file_flush", a, true),
        "_file_close" => call_void(lowerer, "zap_io_file_close", a, true),
        // #1792: truncate + the capability queries (a closed file raises
        // ValueError, so all are throwing). #1800: the `with` entry check.
        "_file_truncate" => call_ret(lowerer, "zap_io_file_truncate", a, Ty::I64, true),
        "_file_seekable" => call_bool_throwing(lowerer, "zap_io_file_seekable", a),
        "_file_readable" => call_bool_throwing(lowerer, "zap_io_file_readable", a),
        "_file_writable" => call_bool_throwing(lowerer, "zap_io_file_writable", a),
        "_file_check_enter" => call_void(lowerer, "zap_io_file_check_enter", a, true),
        "_file_closed" => call_bool(lowerer, "zap_io_file_closed", a),
        "_file_fileno" => call_ret(lowerer, "zap_io_file_fileno", a, Ty::I64, true),
        "_file_isatty" => call_bool(lowerer, "zap_io_file_isatty", a),
        _ => return Ok(None),
    }))
}
