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

/// The variable named by an `ffi.out(var)` out-param marker (#2244), if `e` is
/// one. Sema (ZAP5157/ZAP5158) has validated the marker shape and that `var` is a
/// bare local, so a non-match here just means "not the marker".
fn ffi_out_var(e: &Expr) -> Option<String> {
    if let Expr::Call { callee, args, .. } = e {
        if let Expr::Attr { base, name, .. } = &**callee {
            if name == "out" && args.len() == 1 {
                if let Expr::Name(m, _) = &**base {
                    if m == "ffi" {
                        if let Expr::Name(v, _) = &args[0].value {
                            return Some(v.clone());
                        }
                    }
                }
            }
        }
    }
    None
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
        // ffi.from_handle(token) -> T (C FFI, FFI-6 / #546): recover the rooted
        // Zap object a C callback received through its userdata — the
        // generation-tagged handle id `ffi.root(obj)` produced (an `int64` token,
        // `Ty::I64`). `zap_ffi_deref` validates the generation tag and either
        // returns the (pinned-in-place, so stable) object pointer or raises a
        // catchable error on a stale / released / reused-slot id — so a stale
        // token never reads a different object. Raising, so a `throwing_call`
        // (unwinds an enclosing `try`). The recovered object is a GC reference
        // (`Ty::Ptr`), typed by the binding in sema.
        "from_handle" => {
            if args.len() != 1 {
                return Err(err("ffi.from_handle takes exactly one argument"));
            }
            let (tok, _) = lowerer.expr(&args[0].value)?;
            let d = lowerer.new_value(Ty::Ptr);
            lowerer.throwing_call(Some(d), "zap_ffi_deref", vec![tok]);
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
        // ffi.out(var) (#2244): the out-param marker, lowered (only ever inside a
        // `ffi.checked_out` wrapped call — sema ZAP5157 rejects it elsewhere) to
        // the ADDRESS of the variable's stack slot, handed to C as the `int*`
        // out-parameter. No load: `eval_extern_args` passes this pointer as the
        // argument, and `lower_extern_call_checked_out` reloads the slot after the
        // boundary to read the status C wrote.
        "out" => {
            if args.len() != 1 {
                return Err(err("ffi.out takes exactly one argument"));
            }
            match &args[0].value {
                Expr::Name(n, _) => {
                    let (slot, _ty) = lowerer
                        .lookup(n)
                        .ok_or_else(|| err("ffi.out: out-param variable is not in scope"))?;
                    // The slot is a stack `alloca` (a `Ty::Ptr`); a raw C pointer
                    // at the boundary. `eval_extern_args` coerces it to the
                    // extern's `cptr[T]` out-param (pointers interconvert).
                    Ok(Some((slot, Ty::Ptr)))
                }
                _ => Err(err(
                    "ffi.out: the argument must be a bare local variable name",
                )),
            }
        }
        // ffi.checked_out(<extern-call with ffi.out(var)>, code=var, ok=N
        // [, errno=true] [, strerror=fn]) -> the raw return value (#2244, §8). The
        // out-param convention: the status lives in caller memory the boundary
        // never clobbers, so it is read back AFTER `exitsyscall` and compared to
        // `ok`. Sema has validated the surface (exactly one `ffi.out` marker,
        // `code=` names it, mutually-exclusive `errno=`/`strerror=`).
        "checked_out" => {
            let (fname, call_args) = extern_call_target(&args[0].value).ok_or_else(|| {
                err("ffi.checked_out: the argument must be a direct `extern \"c\"` call")
            })?;
            // The out-param variable (from the single `ffi.out(var)` marker).
            let out_var = call_args
                .iter()
                .find_map(|a| ffi_out_var(&a.value))
                .ok_or_else(|| {
                    err("ffi.checked_out: the wrapped call is missing its `ffi.out(var)` marker")
                })?;
            let mut ok = 0i64;
            let mut errno = false;
            let mut strerror: Option<String> = None;
            // `errcheck=<top-level def>` (#2252): a user predicate over the
            // out-param code, replacing the `ok=` comparison. Sema (ZAP5153/5154)
            // has validated it is a bare top-level `def` and not combined with
            // `ok=`, so a bare name here is total.
            let mut errcheck: Option<String> = None;
            for a in &args[1..] {
                match a.name.as_deref() {
                    // `code=` names the out-param variable; sema has checked it
                    // matches the `ffi.out(...)` marker, which is where lowering
                    // reads the variable from, so nothing to do here.
                    Some("code") => {}
                    Some("ok") => {
                        ok = int_literal(&a.value).ok_or_else(|| {
                            err("ffi.checked_out: `ok` must be an integer literal")
                        })?;
                    }
                    Some("errcheck") => {
                        match &a.value {
                            Expr::Name(n, _) => errcheck = Some(n.clone()),
                            _ => return Err(err(
                                "ffi.checked_out: `errcheck` must be a bare top-level `def` name",
                            )),
                        }
                    }
                    Some("errno") => match &a.value {
                        Expr::Bool(b, _) => errno = *b,
                        _ => return Err(err("ffi.checked_out: `errno` must be a bool literal")),
                    },
                    Some("strerror") => {
                        match &a.value {
                            Expr::Name(n, _) => strerror = Some(n.clone()),
                            _ => return Err(err(
                                "ffi.checked_out: `strerror` must be a bare `extern \"c\"` name",
                            )),
                        }
                    }
                    _ => return Err(err("ffi.checked_out: unexpected argument")),
                }
            }
            let (v, t) = lowerer.lower_extern_call_checked_out(
                &fname, &call_args, &out_var, ok, errcheck, errno, strerror,
            )?;
            Ok(Some((v, t)))
        }
        // ffi.allocator() -> Allocator (C FFI, FFI-8 / #548): create an accounted
        // allocator context and wrap its opaque pointer in the prelude `Allocator`
        // struct. The context is process-lifetime (the runtime chains it in a
        // static registry), so no finalizer is armed — a C library may invoke the
        // registered hooks, which dereference the context, until shutdown.
        "allocator" => {
            if !args.is_empty() {
                return Err(err("ffi.allocator takes no arguments"));
            }
            let ctx = lowerer.new_value(Ty::CPtr);
            lowerer.emit(Inst::Call {
                dest: Some(ctx),
                func: "zap_ffi_allocator_new".to_string(),
                args: vec![],
            });
            let sid =
                lowerer.ctx.ids.get("Allocator").copied().ok_or_else(|| {
                    err("Allocator struct unavailable (built-in prelude missing)")
                })?;
            let alloc = lowerer.new_value(Ty::Struct(sid));
            lowerer.emit(Inst::StructNew { dest: alloc, sid });
            lowerer.emit(Inst::FieldSet {
                base: alloc,
                sid,
                idx: 0,
                val: ctx,
            });
            Ok(Some((alloc, Ty::Struct(sid))))
        }
        // Internal accounting accessors behind the `Allocator` methods (FFI-8):
        // each a thin non-raising runtime read over the context pointer.
        "_alloc_live"
        | "_alloc_bytes"
        | "_alloc_count"
        | "_arena_alloc_reserved"
        | "_arena_alloc_count" => {
            if args.len() != 1 {
                return Err(err("ffi allocator accessor takes exactly one argument"));
            }
            let (ctx, _) = lowerer.expr(&args[0].value)?;
            let func = match method {
                "_alloc_live" => "zap_ffi_alloc_live",
                "_alloc_bytes" => "zap_ffi_alloc_bytes",
                "_alloc_count" => "zap_ffi_alloc_count",
                // FFI-11 (#551) arena-backed C allocator accounting readers.
                "_arena_alloc_reserved" => "zap_ffi_arena_alloc_reserved",
                _ => "zap_ffi_arena_alloc_count",
            };
            let d = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Call {
                dest: Some(d),
                func: func.to_string(),
                args: vec![ctx],
            });
            Ok(Some((d, Ty::I64)))
        }
        // ffi._alloc_set_limit(ctx, n) -> void (FFI-8): set the soft byte cap.
        "_alloc_set_limit" => {
            if args.len() != 2 {
                return Err(err("ffi._alloc_set_limit takes exactly two arguments"));
            }
            let (ctx, _) = lowerer.expr(&args[0].value)?;
            let (n, _) = lowerer.expr(&args[1].value)?;
            lowerer.emit(Inst::Call {
                dest: None,
                func: "zap_ffi_alloc_set_limit".to_string(),
                args: vec![ctx, n],
            });
            Ok(Some((lowerer.iconst(Ty::I32, 0), Ty::I32)))
        }
        _ => Ok(None),
    }
}
