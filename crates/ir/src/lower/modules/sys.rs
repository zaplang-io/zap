//! `sys` module — lowering facet (ticket #97, D-0056).

use zapc_syntax::ast;

use super::support::{
    call_bool, call_ret, call_void, line_reader_wrap, lower_args, stream_handle, wrap_handle,
};
use super::ModuleLower;
use crate::ir::*;
use crate::lower::{FnLower, LowerError};

pub(super) const MODULE: ModuleLower = ModuleLower { name: "sys", lower };

pub(super) const MODULE_CONST: super::ModuleConst = super::ModuleConst {
    name: "sys",
    lower: attribute,
};

fn attribute(lowerer: &mut FnLower, name: &str) -> Option<(Value, Ty)> {
    Some(match name {
        "maxsize" => (lowerer.iconst(Ty::I64, i64::MAX), Ty::I64),
        "maxunicode" => (lowerer.iconst(Ty::I64, 0x10ffff), Ty::I64),
        "byteorder" => {
            let order = if cfg!(target_endian = "little") {
                "little"
            } else {
                "big"
            };
            (lowerer.strconst(order), Ty::Ptr)
        }
        "version" => (lowerer.strconst(zapc_syntax::VERSION), Ty::Ptr),
        "version_info" => version_info(lowerer),
        "argv" => call_ret(lowerer, "zap_sys_argv", vec![], Ty::List(Elem::Ptr), false),
        "platform" => call_ret(lowerer, "zap_sys_platform", vec![], Ty::Ptr, false),
        "executable" => call_ret(lowerer, "zap_sys_executable", vec![], Ty::Ptr, true),
        // #1805 / #1811: stream objects. stdin wraps the shared stdin reader
        // in a LineReader; stdout / stderr wrap their token in a StdStream.
        "stdin" => {
            let (h, _) = call_ret(lowerer, "zap_sys_stdin", vec![], Ty::Bytes, false);
            return line_reader_wrap(lowerer, h).ok();
        }
        "stdout" | "stderr" => {
            let func = if name == "stdout" {
                "zap_sys_stdout"
            } else {
                "zap_sys_stderr"
            };
            let (h, _) = call_ret(lowerer, func, vec![], Ty::Bytes, false);
            return wrap_handle(lowerer, "StdStream", h).ok();
        }
        _ => return None,
    })
}

fn version_info(lowerer: &mut FnLower) -> (Value, Ty) {
    let version = zapc_syntax::VERSION.split('+').next().unwrap();
    let (core, pre) = version.split_once('-').unwrap_or((version, "final"));
    let (level, serial) = pre.split_once('.').unwrap_or((pre, "0"));
    let level = if level == "rc" { "candidate" } else { level };
    let mut fields = core
        .split('.')
        .map(|digits| lowerer.iconst(Ty::I64, digits.parse().expect("Cargo version component")))
        .collect::<Vec<_>>();
    fields.push(lowerer.strconst(level));
    fields.push(lowerer.iconst(Ty::I64, serial.parse().unwrap_or(0)));
    let sid =
        lowerer
            .ctx
            .tuples
            .borrow_mut()
            .intern(vec![Ty::I64, Ty::I64, Ty::I64, Ty::Ptr, Ty::I64]);
    let ty = Ty::Struct(sid);
    let dest = lowerer.new_value(ty);
    lowerer.emit(Inst::StructNew { dest, sid });
    for (idx, val) in fields.into_iter().enumerate() {
        lowerer.emit(Inst::FieldSet {
            base: dest,
            sid,
            idx: idx as u32,
            val,
        });
    }
    (dest, ty)
}

fn lower(
    lowerer: &mut FnLower,
    method: &str,
    args: &[ast::Arg],
) -> Result<Option<(Value, Ty)>, LowerError> {
    // The stdio handles are the fixed fds 0/1/2 — pure constants, no call.
    let fd = match method {
        "stdin_fd" => Some(0),
        "stdout_fd" => Some(1),
        "stderr_fd" => Some(2),
        _ => None,
    };
    if let Some(n) = fd {
        return Ok(Some((lowerer.iconst(Ty::I64, n), Ty::I64)));
    }
    // sys.getpass([prompt]) -> str (#1684). Hidden line input: suppress terminal
    // echo, read one line, restore. The optional prompt defaults to "Password: "
    // (filled here, so the runtime always receives the string to write). It can
    // raise (OSError when stdin is not a terminal, EOFError at end-of-input), so
    // it is a throwing call that `try` can catch.
    if method == "getpass" {
        let prompt = if let Some(a) = args.first() {
            let (v, _) = lowerer.expr(&a.value)?;
            v
        } else {
            let d = lowerer.new_value(Ty::Ptr);
            lowerer.emit(Inst::StrConst {
                dest: d,
                bytes: b"Password: ".to_vec(),
            });
            d
        };
        let dest = lowerer.new_value(Ty::Ptr);
        lowerer.throwing_call(Some(dest), "zap_sys_getpass", vec![prompt]);
        return Ok(Some((dest, Ty::Ptr)));
    }
    if method == "exit" {
        let (code, ty) = match args.first() {
            Some(arg) if !matches!(arg.value, ast::Expr::None(_)) => lowerer.expr(&arg.value)?,
            _ => (lowerer.iconst(Ty::I64, 0), Ty::I64),
        };
        return Ok(Some(if ty == Ty::Ptr {
            call_void(lowerer, "zap_sys_exit_message", vec![code], false)
        } else {
            let code = lowerer.coerce(code, ty, Ty::I64);
            call_void(lowerer, "zap_sys_exit", vec![code], false)
        }));
    }
    if matches!(method, "argv" | "platform" | "stdin" | "stdout" | "stderr") {
        return Ok(attribute(lowerer, method));
    }
    // sys.write(stream, data) / sys.flush(stream) take a StdStream (#1805):
    // read its token out of field 0 for the runtime.
    if matches!(method, "write" | "flush") {
        let mut vals = Vec::with_capacity(args.len());
        for (i, a) in args.iter().enumerate() {
            let (v, t) = lowerer.expr(&a.value)?;
            vals.push(if i == 0 {
                stream_handle(lowerer, v, t)
            } else {
                v
            });
        }
        return Ok(Some(if method == "write" {
            call_ret(lowerer, "zap_sys_write", vals, Ty::I64, true)
        } else {
            call_void(lowerer, "zap_sys_flush", vals, true)
        }));
    }
    let a = lower_args(lowerer, args)?;
    Ok(Some(match method {
        // StdStream delegates (#1811), prelude-only.
        "_write" => call_ret(lowerer, "zap_sys_write", a, Ty::I64, true),
        "_flush" => call_void(lowerer, "zap_sys_flush", a, true),
        "_fileno" => call_ret(lowerer, "zap_sys_stream_fileno", a, Ty::I64, true),
        // CPU-feature introspection (#943, epic #139). `cpu_has(name)` returns a
        // C int64 0/1 normalized to i1 via call_bool; the others are infallible.
        "cpu_has" => call_bool(lowerer, "zap_sys_cpu_has", a),
        "cpu_source" => call_ret(lowerer, "zap_sys_cpu_source", a, Ty::Ptr, false),
        "cpu_sve_vl" => call_ret(lowerer, "zap_sys_cpu_sve_vl", a, Ty::I64, false),
        _ => return Ok(None),
    }))
}
