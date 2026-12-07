//! `zlib` module — runtime-symbol declarations (tickets #106, #2100, D-0056/D-0060).
//!
//! DEFLATE with the zlib wrapper (RFC 1950, Adler-32). The C implementations
//! wrap the system zlib (linked with `-lz`) and live in the zlib/gzip section of
//! `zaprt.c` (`crates/codegen/src/runtime/zlib.inc.c`). All `str`/`bytes` values
//! and the streaming-object handle are `void*` (a `ZapStr*` or a GC-finalized
//! `ZapZlibStream*`); `i64` carries levels, window bits, buffer sizes, checksum
//! start values and flush modes.

use inkwell::AddressSpace;

use super::Cg;

pub(crate) fn declare_rt(cg: &mut Cg) {
    let i = cg.ctx.i64_type();
    let p = cg.ctx.ptr_type(AddressSpace::default());
    // compress(data, level, wbits) -> bytes; decompress(data, wbits, bufsize) -> bytes.
    cg.declare_rt(
        "zap_zlib_compress",
        &[p.into(), i.into(), i.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_zlib_decompress",
        &[p.into(), i.into(), i.into()],
        Some(p.into()),
    );
    // crc32 / adler32(data, value) -> i64 checksum; *_combine(a, b, len2) -> i64.
    cg.declare_rt("zap_zlib_crc32", &[p.into(), i.into()], Some(i.into()));
    cg.declare_rt("zap_zlib_adler32", &[p.into(), i.into()], Some(i.into()));
    cg.declare_rt(
        "zap_zlib_crc32_combine",
        &[i.into(), i.into(), i.into()],
        Some(i.into()),
    );
    cg.declare_rt(
        "zap_zlib_adler32_combine",
        &[i.into(), i.into(), i.into()],
        Some(i.into()),
    );
    // version strings (str results).
    cg.declare_rt("zap_zlib_version", &[], Some(p.into()));
    cg.declare_rt("zap_zlib_runtime_version", &[], Some(p.into()));
    // streaming compressor: new(level, method, wbits, memLevel, strategy, zdict),
    // compress(h, data), flush(h, mode), copy(h) -> handle/bytes.
    cg.declare_rt(
        "zap_zlib_compressobj_new",
        &[i.into(), i.into(), i.into(), i.into(), i.into(), p.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_zlib_compressobj_compress",
        &[p.into(), p.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_zlib_compressobj_flush",
        &[p.into(), i.into()],
        Some(p.into()),
    );
    cg.declare_rt("zap_zlib_compressobj_copy", &[p.into()], Some(p.into()));
    // streaming decompressor: new(wbits, zdict), decompress(h, data, max_length),
    // flush(h, length), copy(h), and the attribute getters.
    cg.declare_rt(
        "zap_zlib_decompressobj_new",
        &[i.into(), p.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_zlib_decompressobj_decompress",
        &[p.into(), p.into(), i.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_zlib_decompressobj_flush",
        &[p.into(), i.into()],
        Some(p.into()),
    );
    cg.declare_rt("zap_zlib_decompressobj_copy", &[p.into()], Some(p.into()));
    cg.declare_rt(
        "zap_zlib_decompressobj_unused_data",
        &[p.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_zlib_decompressobj_unconsumed_tail",
        &[p.into()],
        Some(p.into()),
    );
    cg.declare_rt("zap_zlib_decompressobj_eof", &[p.into()], Some(i.into()));
}
