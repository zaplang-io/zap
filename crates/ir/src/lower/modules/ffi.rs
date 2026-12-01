//! `ffi` module — lowering facet (C FFI, FFI-4 / #544; docs/design/c-ffi.md §5).
//!
//! The user-facing memory/lifetime surface over the FFI-3 pin/root/finalizer
//! runtime. Most methods are a thin `zap_ffi_*` runtime call; two are intrinsics:
//!
//!   - `ffi.root(obj)` builds the prelude `Handle` struct around the id returned
//!     by `zap_ffi_root` and arms its auto-unroot finalizer (`zap_ffi_handle_arm`)
//!     so a dropped handle leaks nothing.
//!   - `ffi.on_finalize(obj, free_fn, raw)` takes the ADDRESS of the bare
//!     `extern "c"` function `free_fn` (`Inst::FuncAddr`) and registers the I#92
//!     finalizer `zap_ffi_on_finalize`, so `free_fn(raw)` runs once when `obj` is
//!     collected.
//!
//! `ffi.to_cstr`/`ffi.from_cstr` can raise `ValueError` (embedded NUL / NULL
//! pointer), so they route through `throwing_call` to unwind a `try`/`with pin`.
//! Sema has type-checked these calls (see `zapc_sema::modules::ffi`).

use zapc_syntax::ast::{self, Expr, UnOp};

use super::ModuleLower;
use crate::ir::*;
use crate::lower::{err, FfiCheck, FfiErrnoFail, FfiFail, FnLower, LowerError};

pub(super) const MODULE: ModuleLower = ModuleLower { name: "ffi", lower };

/// Destructure `ffi.checked`'s first argument when it is a direct `extern "c"`
/// call `fn(a, b, …)`, returning the bare C function name and its argument list.
/// (Sema ZAP5149 has already rejected a non-direct-call argument; this keeps
/// lowering total.)
fn extern_call_target(e: &Expr) -> Option<(String, Vec<ast::Arg>)> {
    match e {
        Expr::Call { callee, args, .. } => match &**callee {
            Expr::Name(n, _) => Some((n.clone(), args.clone())),
            _ => None,
        },
        _ => None,
    }
}

/// Parse a signed integer literal (`5`, `-1`, `0`) from a `fails=`/`ok=` keyword
/// argument. Sema ZAP5150/ZAP5151 reject a non-literal, so this is total.
fn int_literal(e: &Expr) -> Option<i64> {
    match e {
        Expr::Int(s, _) => s.parse::<i64>().ok(),
        Expr::Unary {
            op: UnOp::Neg,
            expr,
            ..
        } => match &**expr {
            Expr::Int(s, _) => s.parse::<i64>().ok().map(|v| -v),
            _ => None,
        },
        _ => None,
    }
}

fn lower(
    lowerer: &mut FnLower,
    method: &str,
    args: &[ast::Arg],
) -> Result<Option<(Value, Ty)>, LowerError> {
    match method {
        // ffi.root(obj) -> Handle : root+pin obj, wrap the id, arm auto-unroot.
        "root" => {
            if args.len() != 1 {
                return Err(err("ffi.root takes exactly one argument"));
            }
            let (obj, _) = lowerer.expr(&args[0].value)?;
            let id = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Call {
                dest: Some(id),
                func: "zap_ffi_root".to_string(),
                args: vec![obj],
            });
            let sid = lowerer
                .ctx
                .ids
                .get("Handle")
                .copied()
                .ok_or_else(|| err("Handle struct unavailable (built-in prelude missing)"))?;
            let handle = lowerer.new_value(Ty::Struct(sid));
            lowerer.emit(Inst::StructNew { dest: handle, sid });
            lowerer.emit(Inst::FieldSet {
                base: handle,
                sid,
                idx: 0,
                val: id,
            });
            // Auto-unroot safety net: if the Handle is collected without an
            // explicit `.release()`, its finalizer unroots the id (a no-op after
            // release, since release bumps the slot generation).
            lowerer.emit(Inst::Call {
                dest: None,
                func: "zap_ffi_handle_arm".to_string(),
                args: vec![handle, id],
            });
            Ok(Some((handle, Ty::Struct(sid))))
        }
        // ffi.unroot(id) -> void : low-level release of a raw handle id.
        "unroot" => {
            if args.len() != 1 {
                return Err(err("ffi.unroot takes exactly one argument"));
            }
            let (id, _) = lowerer.expr(&args[0].value)?;
            lowerer.emit(Inst::Call {
                dest: None,
                func: "zap_ffi_unroot".to_string(),
                args: vec![id],
            });
            Ok(Some((lowerer.iconst(Ty::I32, 0), Ty::I32)))
        }
        // ffi.to_cstr(s) -> bytes : NUL-terminated copy; raises on an embedded NUL.
        // (A fresh pointer-free buffer is `with leaf(n)`, a with-head intrinsic.)
        "to_cstr" => {
            if args.len() != 1 {
                return Err(err("ffi.to_cstr takes exactly one argument"));
            }
            let (s, _) = lowerer.expr(&args[0].value)?;
            let d = lowerer.new_value(Ty::Bytes);
            lowerer.throwing_call(Some(d), "zap_ffi_to_cstr", vec![s]);
            Ok(Some((d, Ty::Bytes)))
        }
        // ffi.from_cstr(p) -> str : copy a C const char* into a GC str (raises on NULL).
        "from_cstr" => {
            if args.len() != 1 {
                return Err(err("ffi.from_cstr takes exactly one argument"));
            }
            let (p, _) = lowerer.expr(&args[0].value)?;
            // A Zap `str` is represented as `Ty::Ptr` in ZIR (as `hex.encode`).
            let d = lowerer.new_value(Ty::Ptr);
            lowerer.throwing_call(Some(d), "zap_ffi_from_cstr", vec![p]);
            Ok(Some((d, Ty::Ptr)))
        }
        // ffi.on_finalize(obj, free_fn, raw) -> void : register the C free fn as
        // obj's finalizer. `free_fn` is a bare extern "c" name (sema-validated);
        // its address is taken here and handed to the runtime registrar.
        "on_finalize" => {
            if args.len() != 3 {
                return Err(err("ffi.on_finalize takes exactly three arguments"));
            }
            let (obj, _) = lowerer.expr(&args[0].value)?;
            let fname =
                match &args[1].value {
                    Expr::Name(n, _) => n.clone(),
                    _ => return Err(err(
                        "ffi.on_finalize: the finalizer must be a bare extern \"c\" function name",
                    )),
                };
            let fnaddr = lowerer.new_value(Ty::CPtr);
            lowerer.emit(Inst::FuncAddr {
                dest: fnaddr,
                func: fname,
            });
            let (raw, _) = lowerer.expr(&args[2].value)?;
            lowerer.emit(Inst::Call {
                dest: None,
                func: "zap_ffi_on_finalize".to_string(),
                args: vec![obj, fnaddr, raw],
            });
            Ok(Some((lowerer.iconst(Ty::I32, 0), Ty::I32)))
        }
        // ffi.checked(<extern-call> [, fails=N | fails_negative=true]) -> the raw
        // return value. FFI-5 (#545, §8): the errno-convention safe wrapper. The
        // wrapped `extern "c"` call is lowered with its boundary bracket PLUS an
        // errno capture in the gap before `exitsyscall` and a typed-exception raise
        // on the failure sentinel (default: `-1` for an int, NULL for a pointer).
        "checked" => {
            let (fname, call_args) = extern_call_target(&args[0].value).ok_or_else(|| {
                err("ffi.checked: the argument must be a direct `extern \"c\"` call")
            })?;
            let mut fail: Option<FfiFail> = None;
            // `errcheck=<top-level def>` (#2241): a user predicate that replaces
            // the built-in sentinel. Sema (ZAP5153/5154) has validated that it is
            // a bare top-level `def` reference and that it is not combined with
            // `fails=`/`fails_negative=`, so a bare name here is total.
            let mut errcheck: Option<String> = None;
            for a in &args[1..] {
                match a.name.as_deref() {
                    Some("fails") => {
                        let n = int_literal(&a.value).ok_or_else(|| {
                            err("ffi.checked: `fails` must be an integer literal")
                        })?;
                        fail = Some(FfiFail::Eq(n));
                    }
                    Some("fails_negative") => fail = Some(FfiFail::Negative),
                    Some("errcheck") => match &a.value {
                        Expr::Name(n, _) => errcheck = Some(n.clone()),
                        _ => {
                            return Err(err(
                                "ffi.checked: `errcheck` must be a bare top-level `def` name",
                            ))
                        }
                    },
                    _ => return Err(err("ffi.checked: unexpected argument")),
                }
            }
            let errno = match errcheck {
                Some(pred) => FfiErrnoFail::Pred(pred),
                None => FfiErrnoFail::Sentinel(fail),
            };
            let (v, t) =
                lowerer.lower_extern_call_checked(&fname, &call_args, FfiCheck::Errno(errno))?;
            Ok(Some((v, t)))
        }
        // ffi.checked_code(<extern-call>, ok=N) -> the raw return value. FFI-5
        // (#545, §8): the returned-error-code safe wrapper — raises when the
        // return value is not `ok` (no errno read). v1 maps to OSError.
        "checked_code" => {
            let (fname, call_args) = extern_call_target(&args[0].value).ok_or_else(|| {
                err("ffi.checked_code: the argument must be a direct `extern \"c\"` call")
            })?;
            let mut ok = 0i64;
            // `strerror=<extern "c" (int)->cstr>` (#2241): a domain message hook.
            // Sema (ZAP5155) has validated it is a bare `extern "c"` reference
            // with the right shape, so a bare name here is total.
            let mut strerror: Option<String> = None;
            for a in &args[1..] {
                match a.name.as_deref() {
                    Some("ok") => {
                        ok = int_literal(&a.value).ok_or_else(|| {
                            err("ffi.checked_code: `ok` must be an integer literal")
                        })?;
                    }
                    Some("strerror") => {
                        match &a.value {
                            Expr::Name(n, _) => strerror = Some(n.clone()),
                            _ => return Err(err(
                                "ffi.checked_code: `strerror` must be a bare `extern \"c\"` name",
                            )),
                        }
                    }
                    _ => return Err(err("ffi.checked_code: unexpected argument")),
                }
            }
            let (v, t) = lowerer.lower_extern_call_checked(
                &fname,
                &call_args,
                FfiCheck::Code { ok, strerror },
            )?;
            Ok(Some((v, t)))
        }
        _ => Ok(None),
    }
}
