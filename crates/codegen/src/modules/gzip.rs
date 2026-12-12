//! `gzip` module — runtime-symbol declarations (ticket #106, D-0056/D-0060).
//!
//! DEFLATE with the gzip wrapper (RFC 1952, CRC32). The C implementations share
//! the zlib/gzip section of `zaprt.c` (system zlib, `-lz`). `str`/`bytes` values
//! are `ZapStr*` pointers:
//!   - `zap_gzip_compress(data, level, mtime, now) -> bytes`
//!   - `zap_gzip_decompress(data) -> bytes`

use inkwell::AddressSpace;

use super::Cg;

pub(crate) fn declare_rt(cg: &mut Cg) {
    let i = cg.ctx.i64_type();
    let p = cg.ctx.ptr_type(AddressSpace::default());
    cg.declare_rt(
        "zap_gzip_compress",
        &[p.into(), i.into(), i.into(), i.into()],
        Some(p.into()),
    );
    cg.declare_rt("zap_gzip_decompress", &[p.into()], Some(p.into()));
    cg.declare_rt(
        "zap_gzip_codec_new",
        &[i.into(), i.into(), p.into(), i.into(), i.into()],
        Some(p.into()),
    );
    cg.declare_rt("zap_gzip_codec_read", &[p.into(), i.into()], Some(p.into()));
    cg.declare_rt(
        "zap_gzip_codec_write",
        &[p.into(), p.into(), i.into()],
        Some(p.into()),
    );
    cg.declare_rt("zap_gzip_codec_member_name", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_gzip_codec_feed", &[p.into(), p.into()], None);
    for symbol in [
        "zap_gzip_codec_done",
        "zap_gzip_codec_needs_input",
        "zap_gzip_codec_mtime",
    ] {
        cg.declare_rt(symbol, &[p.into()], Some(i.into()));
    }
    for symbol in ["zap_gzip_codec_close", "zap_gzip_codec_rewind"] {
        cg.declare_rt(symbol, &[p.into()], None);
    }
}
