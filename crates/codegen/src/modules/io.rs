//! `io` module — runtime-symbol declarations (ticket #97, D-0056).
//!
//! Fd-based file I/O: `open(path, mode) -> fd`, `read(fd, n) -> str`,
//! `write(fd, data) -> int64`, `close(fd)`. See `zaprt.c`.
//!
//! Line-oriented input (#969, D-0212): the `input([prompt])` builtin and the
//! buffered reader (`reader(fd) -> handle`, `readline`/`readall`/`readn`). The
//! `input` symbol is declared here (its lowering lives with the other builtins)
//! because this module's `declare_rt` always runs. The reader handle is an
//! opaque `bytes` value, so it is declared as a pointer result.

use inkwell::AddressSpace;

use super::Cg;

pub(crate) fn declare_rt(cg: &mut Cg) {
    let i = cg.ctx.i64_type();
    let p = cg.ctx.ptr_type(AddressSpace::default());
    cg.declare_rt("zap_io_open", &[p.into(), p.into()], Some(i.into()));
    cg.declare_rt("zap_io_read", &[i.into(), i.into()], Some(p.into()));
    cg.declare_rt("zap_io_write", &[i.into(), p.into()], Some(i.into()));
    cg.declare_rt("zap_io_close", &[i.into()], None);
    // Terminal detection (#1685). isatty(fd) -> i64 0/1, infallible.
    cg.declare_rt("zap_io_isatty", &[i.into()], Some(i.into()));
    // Line-oriented input (#969, D-0212).
    cg.declare_rt("zap_input", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_io_reader_new", &[i.into()], Some(p.into()));
    cg.declare_rt("zap_io_readline", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_io_readall", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_io_readn", &[p.into(), i.into()], Some(p.into()));
    // Close an abandoned callback-backed reader (#2366); a no-op for an fd
    // reader. Reached from `http.close_reader` in lowering.
    cg.declare_rt("zap_io_reader_close", &[p.into()], None);
    // Buffered writer / file-object (#1071). `writer(fd)` allocates the opaque
    // handle (bytes); the flat `_writer_*` ops operate on it. The prelude
    // `Writer` struct wraps the handle for the method + context-manager surface.
    cg.declare_rt("zap_io_writer_new", &[i.into()], Some(p.into()));
    cg.declare_rt("zap_io_writer_write", &[p.into(), p.into()], Some(i.into()));
    cg.declare_rt("zap_io_writer_flush", &[p.into()], None);
    cg.declare_rt("zap_io_writer_close", &[p.into()], None);
    // #1800: Writer.closed() / closed-writer `with` check -> i64 0/1.
    cg.declare_rt("zap_io_writer_closed", &[p.into()], Some(i.into()));
    // #1807: fs.open_reader's owning reader + LineReader close_ / closed().
    cg.declare_rt("zap_io_reader_open", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_io_reader_close_", &[p.into()], None);
    cg.declare_rt("zap_io_reader_closed", &[p.into()], Some(i.into()));
    // #1811: LineReader.read / readline(size).
    cg.declare_rt("zap_io_reader_read", &[p.into(), i.into()], Some(p.into()));
    cg.declare_rt(
        "zap_io_reader_readline_n",
        &[p.into(), i.into()],
        Some(p.into()),
    );
    // #1809: io.StringIO / io.BytesIO buffers.
    cg.declare_rt("zap_io_sio_new", &[p.into(), p.into()], Some(p.into()));
    cg.declare_rt("zap_io_bio_new", &[p.into()], Some(p.into()));
    for kind in ["sio", "bio"] {
        cg.declare_rt(
            &format!("zap_io_{kind}_read"),
            &[p.into(), i.into()],
            Some(p.into()),
        );
        cg.declare_rt(
            &format!("zap_io_{kind}_readline"),
            &[p.into(), i.into()],
            Some(p.into()),
        );
        cg.declare_rt(
            &format!("zap_io_{kind}_write"),
            &[p.into(), p.into()],
            Some(i.into()),
        );
        cg.declare_rt(
            &format!("zap_io_{kind}_seek"),
            &[p.into(), i.into(), i.into()],
            Some(i.into()),
        );
        cg.declare_rt(&format!("zap_io_{kind}_tell"), &[p.into()], Some(i.into()));
        cg.declare_rt(
            &format!("zap_io_{kind}_truncate"),
            &[p.into(), i.into(), i.into()],
            Some(i.into()),
        );
        cg.declare_rt(
            &format!("zap_io_{kind}_getvalue"),
            &[p.into()],
            Some(p.into()),
        );
        cg.declare_rt(&format!("zap_io_{kind}_close"), &[p.into()], None);
        cg.declare_rt(&format!("zap_io_{kind}_check"), &[p.into()], None);
        cg.declare_rt(
            &format!("zap_io_{kind}_closed"),
            &[p.into()],
            Some(i.into()),
        );
    }
    // Unified file object (#1791 #1796 #1798 #1794). `open()` builds a prelude
    // `File` over the handle `zap_io_file_open` returns; the flat `_file_*` ops
    // back the File methods. The handle is an opaque `bytes` pointer.
    // #1793: (path, fd, mode, buffering, encoding, errors, newline, closefd).
    cg.declare_rt(
        "zap_io_file_open",
        &[
            p.into(),
            i.into(),
            p.into(),
            i.into(),
            p.into(),
            p.into(),
            p.into(),
            i.into(),
        ],
        Some(p.into()),
    );
    // #2434: wrap an mkstemp fd in a file handle for the temp-file constructors.
    cg.declare_rt("zap_io_file_wrap_fd", &[i.into(), i.into()], Some(p.into()));
    cg.declare_rt("zap_io_file_read", &[p.into(), i.into()], Some(p.into()));
    cg.declare_rt(
        "zap_io_file_readline",
        &[p.into(), i.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_io_file_read_bytes",
        &[p.into(), i.into()],
        Some(p.into()),
    );
    cg.declare_rt("zap_io_file_write", &[p.into(), p.into()], Some(i.into()));
    cg.declare_rt(
        "zap_io_file_write_bytes",
        &[p.into(), p.into()],
        Some(i.into()),
    );
    cg.declare_rt(
        "zap_io_file_seek",
        &[p.into(), i.into(), i.into()],
        Some(i.into()),
    );
    cg.declare_rt("zap_io_file_tell", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_io_file_flush", &[p.into()], None);
    cg.declare_rt("zap_io_file_close", &[p.into()], None);
    cg.declare_rt("zap_io_file_closed", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_io_file_fileno", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_io_file_isatty", &[p.into()], Some(i.into()));
    // #1792: truncate + capability queries; #1800: the `with` entry check.
    cg.declare_rt(
        "zap_io_file_truncate",
        &[p.into(), i.into(), i.into()],
        Some(i.into()),
    );
    cg.declare_rt("zap_io_file_seekable", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_io_file_readable", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_io_file_writable", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_io_file_check_enter", &[p.into()], None);
}
