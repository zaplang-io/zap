//! `gzip` module — lowering facet (ticket #106, D-0056/D-0060).
//!
//! Emits the `zap_gzip_*` runtime calls (gzip framing over the system zlib).
//! Reuses [`zlib`](super::zlib)'s `compress`/`decompress` argument lowering; the
//! only difference is the backing runtime symbol (which selects the gzip wrapper
//! and its CRC32 trailer).

use zapc_syntax::ast;
use zapc_syntax::ast::Expr;
use zapc_syntax::seam_sigs::gzip_text_mode;

use super::support::{call_bool, call_ret, call_void, lower_zapstr_data};
use super::zlib::{checked_int, lower_decompress};
use super::ModuleLower;
use crate::ir::*;
use crate::lower::{err, FnLower, LowerError};

pub(super) const MODULE: ModuleLower = ModuleLower {
    name: "gzip",
    lower,
};

fn string(lowerer: &mut FnLower, value: &str) -> Value {
    let dest = lowerer.new_value(Ty::Ptr);
    lowerer.emit(Inst::StrConst {
        dest,
        bytes: value.as_bytes().to_vec(),
    });
    dest
}

fn string_or(
    lowerer: &mut FnLower,
    arg: Option<&ast::Arg>,
    default: &str,
) -> Result<Value, LowerError> {
    match arg {
        Some(arg) if !matches!(arg.value, Expr::None(_)) => Ok(lowerer.expr(&arg.value)?.0),
        _ => Ok(string(lowerer, default)),
    }
}

fn level_or(lowerer: &mut FnLower, arg: Option<&ast::Arg>) -> Result<Value, LowerError> {
    match arg {
        Some(arg) => checked_int(lowerer, arg),
        None => Ok(lowerer.iconst(Ty::I64, 6)),
    }
}

fn factory(
    lowerer: &mut FnLower,
    name: &str,
    kind: &str,
    args: Vec<Value>,
) -> Result<(Value, Ty), LowerError> {
    let sid = lowerer
        .ctx
        .ids
        .get(kind)
        .copied()
        .ok_or_else(|| err(format!("{kind} missing from prelude")))?;
    Ok(call_ret(lowerer, name, args, Ty::Struct(sid), true))
}

fn stream_value(lowerer: &mut FnLower, value: Value, ty: Ty) -> Result<Value, LowerError> {
    let sid = lowerer
        .ctx
        .ifaces
        .get("GzipStream")
        .copied()
        .ok_or_else(|| err("GzipStream missing from prelude"))?;
    Ok(lowerer.coerce(value, ty, Ty::Struct(sid)))
}

fn open(lowerer: &mut FnLower, args: &[ast::Arg]) -> Result<(Value, Ty), LowerError> {
    let (source, ty) = lowerer.expr(
        &args
            .first()
            .ok_or_else(|| err("gzip.open requires filename"))?
            .value,
    )?;
    let text = args.get(1).and_then(|arg| gzip_text_mode(&arg.value));
    let mode = match text {
        Some(mode) => string(lowerer, mode),
        None => string_or(lowerer, args.get(1), "rb")?,
    };
    let level = level_or(lowerer, args.get(2))?;
    let borrowed = ty != Ty::Ptr;
    let source = if borrowed {
        stream_value(lowerer, source, ty)?
    } else {
        source
    };
    if text.is_some() {
        let encoding = string_or(lowerer, args.get(3), "utf-8")?;
        let errors = string_or(lowerer, args.get(4), "strict")?;
        let newline = string_or(lowerer, args.get(5), "universal")?;
        let name = if borrowed {
            "__gzip_text_stream"
        } else {
            "__gzip_text_path"
        };
        factory(
            lowerer,
            name,
            "GzipTextFile",
            vec![source, mode, level, encoding, errors, newline],
        )
    } else {
        let mtime = lowerer.iconst(Ty::I64, 0);
        let now = lowerer.iconst(Ty::I1, 1);
        if borrowed {
            let filename = string(lowerer, "");
            factory(
                lowerer,
                "__gzip_stream",
                "GzipFile",
                vec![source, filename, mode, level, mtime, now],
            )
        } else {
            factory(
                lowerer,
                "__gzip_path",
                "GzipFile",
                vec![source, mode, level, mtime, now],
            )
        }
    }
}

fn gzip_file(lowerer: &mut FnLower, args: &[ast::Arg]) -> Result<(Value, Ty), LowerError> {
    let filename = string_or(lowerer, args.first(), "")?;
    let mode = string_or(lowerer, args.get(1), "rb")?;
    let level = level_or(lowerer, args.get(2))?;
    let stream = match args
        .get(3)
        .filter(|arg| !matches!(arg.value, Expr::None(_)))
    {
        Some(arg) => {
            let (value, ty) = lowerer.expr(&arg.value)?;
            Some(stream_value(lowerer, value, ty)?)
        }
        None => None,
    };
    let (mtime, now) = match args
        .get(4)
        .filter(|arg| !matches!(arg.value, Expr::None(_)))
    {
        Some(arg) => (checked_int(lowerer, arg)?, 0),
        None => (lowerer.iconst(Ty::I64, 0), 1),
    };
    let now = lowerer.iconst(Ty::I1, now);
    if let Some(stream) = stream {
        factory(
            lowerer,
            "__gzip_stream",
            "GzipFile",
            vec![stream, filename, mode, level, mtime, now],
        )
    } else {
        factory(
            lowerer,
            "__gzip_path",
            "GzipFile",
            vec![filename, mode, level, mtime, now],
        )
    }
}

fn codec(
    lowerer: &mut FnLower,
    method: &str,
    args: &[ast::Arg],
) -> Result<Option<(Value, Ty)>, LowerError> {
    let ret = match method {
        "_codec_new" | "_codec_read" | "_codec_write" | "_codec_member_name" => Ty::Bytes,
        "_codec_done" | "_codec_needs_input" => Ty::I1,
        "_codec_mtime" => Ty::I64,
        "_codec_feed" | "_codec_rewind" | "_codec_close" => Ty::I32,
        _ => return Ok(None),
    };
    let mut operands = Vec::with_capacity(args.len());
    for arg in args {
        let (value, ty) = lowerer.expr(&arg.value)?;
        operands.push(if ty.int_width().is_some() {
            lowerer.coerce(value, ty, Ty::I64)
        } else {
            value
        });
    }
    let symbol = format!("zap_gzip{method}");
    Ok(Some(match ret {
        Ty::I1 => call_bool(lowerer, &symbol, operands),
        Ty::I32 => call_void(lowerer, &symbol, operands, method != "_codec_close"),
        _ => call_ret(lowerer, &symbol, operands, ret, method != "_codec_mtime"),
    }))
}

fn lower(
    lowerer: &mut FnLower,
    method: &str,
    args: &[ast::Arg],
) -> Result<Option<(Value, Ty)>, LowerError> {
    match method {
        "compress" => {
            let data = lower_zapstr_data(
                lowerer,
                args.first()
                    .ok_or_else(|| err("gzip.compress requires data"))?,
            )?;
            let level = level_or(lowerer, args.get(1))?;
            let (mtime, now) = match args.get(2) {
                Some(arg) if matches!(arg.value, Expr::None(_)) => (lowerer.iconst(Ty::I64, 0), 1),
                Some(arg) => (checked_int(lowerer, arg)?, 0),
                None => (lowerer.iconst(Ty::I64, 0), 0),
            };
            let now = lowerer.iconst(Ty::I64, now);
            let dest = lowerer.new_value(Ty::Bytes);
            lowerer.throwing_call(
                Some(dest),
                "zap_gzip_compress",
                vec![data, level, mtime, now],
            );
            Ok(Some((dest, Ty::Bytes)))
        }
        "decompress" => Ok(Some(lower_decompress(
            lowerer,
            "zap_gzip_decompress",
            args,
        )?)),
        "open" => Ok(Some(open(lowerer, args)?)),
        "GzipFile" => Ok(Some(gzip_file(lowerer, args)?)),
        _ => codec(lowerer, method, args),
    }
}
