//! `ffi` module — sema facet (C FFI, FFI-4 / #544, D-0012; docs/design/c-ffi.md §5).
//!
//! The user-facing memory/lifetime surface over the FFI-3 pin/root/finalizer
//! runtime:
//!
//!   `ffi.root(obj) -> Handle`      keep a Zap pointer live + pinned while C holds
//!                                  it across a safepoint (Rules 1+2); release via
//!                                  `h.release()` or when the `Handle` is collected
//!   `ffi.unroot(id)`               low-level release of a raw handle id
//!   `ffi.to_cstr(s) -> bytes`      marshal a `str`/`bytes` to a NUL-terminated C
//!                                  string (COPY; embedded NUL -> `ValueError`)
//!   `ffi.from_cstr(p) -> str`      copy a C `const char*` back into a GC `str`
//!   `ffi.on_finalize(obj, free, raw)` run the `extern "c"` function `free` on the
//!                                  wrapped `cptr` `raw` when `obj` is collected
//!                                  (RAII-via-GC; reuses the I#92 finalizer)
//!
//! A fresh pointer-free buffer to hand to C is the `with leaf(n) as b:` with-head
//! intrinsic (not an `ffi.*` call); see `zapc_sema`'s `pin`/`leaf` handling.
//!
//! `root`/`on_finalize` are lowering intrinsics (they build the `Handle` struct and
//! take a C function address, respectively); the rest lower to a backing `zap_ffi_*`
//! runtime call. `str`/`bytes`->`(ptr,len)` for an existing buffer is `with pin(...)`
//! (FFI-3); `bytearray`/numeric-`array` slice marshalling is a tracked follow-up.

use zapc_diag::ErrorCode;
use zapc_syntax::ast::{Arg, Expr, UnOp};
use zapc_syntax::span::Span;

use super::ModuleCheck;
use crate::{assignable, expr_span, Checker, Ty};

pub(super) const MODULE: ModuleCheck = ModuleCheck { name: "ffi", check };

/// Whether `t` is a raw C pointer type (`cptr[T]`, `cstr`, `cvoid`) — the only
/// values that may cross as a `raw` resource pointer or be read by `from_cstr`.
fn is_c_pointer(t: &Ty) -> bool {
    matches!(t, Ty::CPtr(_) | Ty::CStr | Ty::CVoid | Ty::Unknown)
}

/// Whether `t` is a fixed-width integer (signed or unsigned, incl. `usize` and
/// the `c_*` aliases that resolve to these) — the return shape of an integer
/// failure sentinel (`-1`, `fails=N`, a returned error code).
fn is_ffi_integer(t: &Ty) -> bool {
    matches!(
        t,
        Ty::Int8
            | Ty::Int16
            | Ty::Int32
            | Ty::Int64
            | Ty::Uint8
            | Ty::Uint16
            | Ty::Uint32
            | Ty::Uint64
            | Ty::Usize
    )
}

/// Whether `t` is a return type whose failure sentinel is NULL (a pointer).
fn is_ffi_pointer(t: &Ty) -> bool {
    matches!(t, Ty::CPtr(_) | Ty::CStr | Ty::Str)
}

/// A signed integer literal (`5`, `-1`, `0`) usable as a `fails=`/`ok=` value.
fn is_int_literal(e: &Expr) -> bool {
    match e {
        Expr::Int(..) => true,
        Expr::Unary {
            op: UnOp::Neg,
            expr,
            ..
        } => matches!(&**expr, Expr::Int(..)),
        _ => false,
    }
}

/// Whether `t` is a C string return (`cstr` / a raw `cptr`), the shape of a
/// domain `strerror`-style mapper's result (#2241).
fn is_cstr_ret(t: &Ty) -> bool {
    matches!(t, Ty::CStr | Ty::CPtr(_) | Ty::Unknown)
}

/// Validate an `errcheck=` predicate reference (FFI-5 follow-up / #2241): a bare
/// reference to a TOP-LEVEL `def` taking a single parameter that accepts the
/// wrapped call's return type `ret` and returning `bool`. A bare top-level name
/// captures nothing, so the predicate is non-capturing by construction. Emits
/// ZAP5153 on any violation; otherwise a no-op.
fn check_errcheck_pred(checker: &mut Checker, e: &Expr, ret: &Ty) {
    let name = match e {
        Expr::Name(n, _) => n.clone(),
        _ => {
            checker.error(
                ErrorCode::ZAP5153,
                "ffi.checked(): `errcheck=` must be a bare top-level `def` name, not a lambda \
                 or an expression"
                    .to_string(),
                expr_span(e),
            );
            return;
        }
    };
    // An `extern "c"` function is a C function, not a Zap `(…) -> bool` predicate.
    if checker.extern_c_fns.contains(&name) {
        checker.error(
            ErrorCode::ZAP5153,
            format!(
                "ffi.checked(): `errcheck={name}` names an `extern \"c\"` function; the \
                 predicate must be a Zap `def` returning `bool`"
            ),
            expr_span(e),
        );
        return;
    }
    let (params, pret) = match checker.sigs.get(&name) {
        Some(s) => (s.params.clone(), s.ret.clone()),
        None => {
            checker.error(
                ErrorCode::ZAP5153,
                format!(
                    "ffi.checked(): `errcheck={name}` is not a top-level `def`; `errcheck=` takes \
                     a bare predicate function name"
                ),
                expr_span(e),
            );
            return;
        }
    };
    if params.len() != 1 {
        checker.error(
            ErrorCode::ZAP5153,
            format!(
                "ffi.checked(): the `errcheck=` predicate `{name}` must take exactly one \
                 parameter (the wrapped call's return value), found {}",
                params.len()
            ),
            expr_span(e),
        );
        return;
    }
    if !matches!(ret, Ty::Unknown) && !assignable(ret, &params[0].ty) {
        checker.error(
            ErrorCode::ZAP5153,
            format!(
                "ffi.checked(): the `errcheck=` predicate `{name}` takes {}, which does not \
                 accept the wrapped call's return type {}",
                params[0].ty.display(),
                ret.display()
            ),
            expr_span(e),
        );
    }
    if !matches!(pret, Ty::Bool) {
        checker.error(
            ErrorCode::ZAP5153,
            format!(
                "ffi.checked(): the `errcheck=` predicate `{name}` must return `bool`, found {}",
                pret.display()
            ),
            expr_span(e),
        );
    }
}

/// Validate a `strerror=` message hook reference (FFI-5 follow-up / #2241): a
/// bare reference to a declared `extern "c"` function taking a single integer
/// (the error code) and returning a C string (`cstr`). Emits ZAP5155.
fn check_strerror_hook(checker: &mut Checker, e: &Expr) {
    let name = match e {
        Expr::Name(n, _) => n.clone(),
        _ => {
            checker.error(
                ErrorCode::ZAP5155,
                "ffi.checked_code(): `strerror=` must be a bare `extern \"c\"` function name"
                    .to_string(),
                expr_span(e),
            );
            return;
        }
    };
    if !checker.extern_c_fns.contains(&name) {
        checker.error(
            ErrorCode::ZAP5155,
            format!(
                "ffi.checked_code(): `strerror={name}` is not a declared `extern \"c\"` function; \
                 the hook must be a C `(int) -> cstr` mapper (e.g. `gai_strerror`)"
            ),
            expr_span(e),
        );
        return;
    }
    let (params, pret) = match checker.sigs.get(&name) {
        Some(s) => (s.params.clone(), s.ret.clone()),
        None => return,
    };
    if params.len() != 1 || !is_ffi_integer(&params[0].ty) {
        checker.error(
            ErrorCode::ZAP5155,
            format!(
                "ffi.checked_code(): the `strerror=` hook `{name}` must take exactly one \
                 integer argument (the error code)"
            ),
            expr_span(e),
        );
    }
    if !is_cstr_ret(&pret) {
        checker.error(
            ErrorCode::ZAP5155,
            format!(
                "ffi.checked_code(): the `strerror=` hook `{name}` must return a C string \
                 (`cstr`), found {}",
                pret.display()
            ),
            expr_span(e),
        );
    }
}

/// The bare `extern "c"` function a `ffi.checked`/`checked_code` argument calls,
/// if it is a direct call `fn(...)` to a declared extern. `None` otherwise.
fn extern_call_name<'a>(checker: &Checker, e: &'a Expr) -> Option<&'a str> {
    match e {
        Expr::Call { callee, .. } => match &**callee {
            Expr::Name(n, _) if checker.extern_c_fns.contains(n) => Some(n.as_str()),
            _ => None,
        },
        _ => None,
    }
}

/// Shared validation for `ffi.checked` / `ffi.checked_code`: the first argument
/// must be a direct `extern "c"` call (ZAP5149); its arguments are type-checked;
/// returns the extern's declared return type (or `Unknown` on error), which is
/// also the checked call's result type (success returns the raw value).
fn check_wrapped_extern_call(checker: &mut Checker, call: &str, args: &[Arg], span: Span) -> Ty {
    if args.is_empty() {
        checker.error(
            ErrorCode::ZAP5149,
            format!(
                "ffi.{call}(call, ...) takes a wrapped `extern \"c\"` call as its first argument"
            ),
            span,
        );
        return Ty::Unknown;
    }
    let name = extern_call_name(checker, &args[0].value);
    // Type-check the inner call's own arguments regardless.
    checker.infer(&args[0].value);
    match name {
        Some(n) => checker
            .sigs
            .get(n)
            .map(|s| s.ret.clone())
            .unwrap_or(Ty::Unknown),
        None => {
            checker.error(
                ErrorCode::ZAP5149,
                format!(
                    "ffi.{call}(): the first argument must be a direct call to a function \
                     declared in an `extern \"c\":` block, e.g. `ffi.{call}(open(path, flags))`"
                ),
                expr_span(&args[0].value),
            );
            Ty::Unknown
        }
    }
}

fn check(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Option<Ty> {
    match method {
        // ffi.root(obj) -> Handle. `obj` is any GC-managed value C will retain.
        "root" => {
            if args.len() != 1 || args.iter().any(|a| a.name.is_some()) {
                checker.error(
                    ErrorCode::ZAP5147,
                    format!(
                        "ffi.root(obj) takes exactly one positional argument, found {}",
                        args.len()
                    ),
                    span,
                );
            }
            for a in args {
                checker.infer(&a.value);
            }
            Some(Ty::Named("Handle".to_string()))
        }
        // ffi.unroot(id) — id is the int64 from a Handle (low-level release).
        "unroot" => {
            if args.len() != 1 || args.iter().any(|a| a.name.is_some()) {
                checker.error(
                    ErrorCode::ZAP5147,
                    format!(
                        "ffi.unroot(id) takes exactly one positional argument, found {}",
                        args.len()
                    ),
                    span,
                );
            }
            for a in args {
                let t = checker.infer(&a.value);
                if !assignable(&t, &Ty::Int64) {
                    checker.error(
                        ErrorCode::ZAP5147,
                        format!(
                            "ffi.unroot(id) expects an int64 handle id, found {}",
                            t.display()
                        ),
                        expr_span(&a.value),
                    );
                }
            }
            Some(Ty::Unit)
        }
        // ffi.to_cstr(s) -> bytes — NUL-terminated copy of a str/bytes. (A fresh
        // pointer-free buffer for C is `with leaf(n) as b:`, a with-head intrinsic,
        // not an `ffi.*` call.)
        "to_cstr" => {
            if args.len() != 1 || args.iter().any(|a| a.name.is_some()) {
                checker.error(
                    ErrorCode::ZAP5147,
                    format!(
                        "ffi.to_cstr(s) takes exactly one positional argument, found {}",
                        args.len()
                    ),
                    span,
                );
            }
            for a in args {
                let t = checker.infer(&a.value);
                if !matches!(t, Ty::Str | Ty::Bytes | Ty::Unknown) {
                    checker.error(
                        ErrorCode::ZAP5147,
                        format!(
                            "ffi.to_cstr(s) expects a str or bytes, found {}",
                            t.display()
                        ),
                        expr_span(&a.value),
                    );
                }
            }
            Some(Ty::Bytes)
        }
        // ffi.from_cstr(p) -> str — copy a C const char* into a GC str.
        "from_cstr" => {
            if args.len() != 1 || args.iter().any(|a| a.name.is_some()) {
                checker.error(
                    ErrorCode::ZAP5147,
                    format!(
                        "ffi.from_cstr(p) takes exactly one positional argument, found {}",
                        args.len()
                    ),
                    span,
                );
            }
            for a in args {
                let t = checker.infer(&a.value);
                if !is_c_pointer(&t) {
                    checker.error(
                        ErrorCode::ZAP5147,
                        format!(
                            "ffi.from_cstr(p) expects a cptr/cstr, found {}",
                            t.display()
                        ),
                        expr_span(&a.value),
                    );
                }
            }
            Some(Ty::Str)
        }
        // ffi.on_finalize(obj, free_fn, raw) -> void. `free_fn` must be a bare
        // name of a declared `extern "c"` function (its address is taken in
        // lowering); `obj` is the GC wrapper; `raw` the C pointer it frees.
        "on_finalize" => {
            if args.len() != 3 || args.iter().any(|a| a.name.is_some()) {
                checker.error(
                    ErrorCode::ZAP5147,
                    format!(
                        "ffi.on_finalize(obj, free_fn, raw) takes exactly three \
                         positional arguments, found {}",
                        args.len()
                    ),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
                return Some(Ty::Unit);
            }
            // obj: a GC-managed wrapper (reference struct / named type).
            let obj_ty = checker.infer(&args[0].value);
            if !matches!(obj_ty, Ty::Named(_) | Ty::Unknown) {
                checker.error(
                    ErrorCode::ZAP5147,
                    format!(
                        "ffi.on_finalize(): the first argument must be a GC object to \
                         finalize (a struct wrapper), found {}",
                        obj_ty.display()
                    ),
                    expr_span(&args[0].value),
                );
            }
            // free_fn: a bare name of a declared `extern "c"` function.
            match &args[1].value {
                Expr::Name(n, _) if checker.extern_c_fns.contains(n) => {}
                Expr::Name(n, _) => {
                    checker.error(
                        ErrorCode::ZAP5147,
                        format!(
                            "ffi.on_finalize(): the finalizer `{n}` must be a function \
                             declared in an `extern \"c\":` block (its address is \
                             passed to the collector)"
                        ),
                        expr_span(&args[1].value),
                    );
                }
                other => {
                    checker.infer(other);
                    checker.error(
                        ErrorCode::ZAP5147,
                        "ffi.on_finalize(): the second argument must be a bare \
                         `extern \"c\"` function name, not an expression"
                            .to_string(),
                        expr_span(&args[1].value),
                    );
                }
            }
            // raw: the C resource pointer the finalizer frees.
            let raw_ty = checker.infer(&args[2].value);
            if !is_c_pointer(&raw_ty) {
                checker.error(
                    ErrorCode::ZAP5147,
                    format!(
                        "ffi.on_finalize(): the third argument must be the C resource \
                         pointer (`cptr`/`cstr`) the finalizer frees, found {}",
                        raw_ty.display()
                    ),
                    expr_span(&args[2].value),
                );
            }
            Some(Ty::Unit)
        }
        // ffi.checked(<extern-call> [, fails=N | fails_negative=true]) -> the raw
        // return value. FFI-5 (#545, §8): the errno-convention safe wrapper. On
        // success returns the wrapped call's value; on the failure sentinel it
        // reads errno at the boundary and raises the OSError family.
        "checked" => {
            let ret = check_wrapped_extern_call(checker, "checked", args, span);
            let ret_known = !matches!(ret, Ty::Unknown);
            // The return must carry a failure sentinel: an integer (default -1) or
            // a pointer (default NULL). `void`/float/bool/etc. have none.
            if ret_known && !is_ffi_integer(&ret) && !is_ffi_pointer(&ret) {
                checker.error(
                    ErrorCode::ZAP5150,
                    format!(
                        "ffi.checked(): the wrapped call returns {}, which has no failure \
                         sentinel; ffi.checked applies to an integer (fails on -1) or a \
                         pointer (fails on NULL) return",
                        ret.display()
                    ),
                    span,
                );
            }
            let mut saw_fails = false;
            let mut saw_negative = false;
            let mut saw_errcheck = false;
            for a in &args[1..] {
                match a.name.as_deref() {
                    Some("fails") => {
                        saw_fails = true;
                        if !is_int_literal(&a.value) {
                            checker.error(
                                ErrorCode::ZAP5150,
                                "ffi.checked(): `fails=` must be an integer literal sentinel \
                                 (e.g. `fails=0`)"
                                    .to_string(),
                                expr_span(&a.value),
                            );
                        }
                    }
                    Some("fails_negative") => saw_negative = true,
                    // `errcheck=<top-level def>` (#2241): a user failure predicate
                    // that replaces the built-in sentinel. Runs AFTER the boundary
                    // on the raw return value; the errno is still gap-captured.
                    Some("errcheck") => {
                        saw_errcheck = true;
                        check_errcheck_pred(checker, &a.value, &ret);
                    }
                    _ => {
                        checker.infer(&a.value);
                        checker.error(
                            ErrorCode::ZAP5150,
                            "ffi.checked() accepts only `fails=N`, `fails_negative=true`, or \
                             `errcheck=<def>` besides the wrapped call"
                                .to_string(),
                            expr_span(&a.value),
                        );
                    }
                }
            }
            if saw_fails && saw_negative {
                checker.error(
                    ErrorCode::ZAP5152,
                    "ffi.checked() accepts at most one of `fails=` and `fails_negative=`"
                        .to_string(),
                    span,
                );
            }
            // `errcheck=` supplies a complete failure test, so it cannot be
            // combined with a built-in sentinel (#2241).
            if saw_errcheck && (saw_fails || saw_negative) {
                checker.error(
                    ErrorCode::ZAP5154,
                    "ffi.checked(): `errcheck=` is a complete failure predicate and may not be \
                     combined with `fails=`/`fails_negative=`"
                        .to_string(),
                    span,
                );
            }
            // A pointer return fails on NULL; an explicit integer sentinel does not
            // apply to it.
            if ret_known && is_ffi_pointer(&ret) && (saw_fails || saw_negative) {
                checker.error(
                    ErrorCode::ZAP5150,
                    "ffi.checked(): a pointer return fails on NULL; `fails=`/`fails_negative=` \
                     apply only to an integer return"
                        .to_string(),
                    span,
                );
            }
            Some(ret)
        }
        // ffi.checked_code(<extern-call>, ok=N) -> the raw return value. FFI-5
        // (#545, §8): the returned-error-code safe wrapper. Raises an OSError when
        // the integer return is not `ok` (default 0); reads no errno.
        "checked_code" => {
            let ret = check_wrapped_extern_call(checker, "checked_code", args, span);
            if !matches!(ret, Ty::Unknown) && !is_ffi_integer(&ret) {
                checker.error(
                    ErrorCode::ZAP5151,
                    format!(
                        "ffi.checked_code(): the wrapped call must return a fixed-width \
                         integer error code, found {}",
                        ret.display()
                    ),
                    span,
                );
            }
            for a in &args[1..] {
                match a.name.as_deref() {
                    Some("ok") => {
                        if !is_int_literal(&a.value) {
                            checker.error(
                                ErrorCode::ZAP5151,
                                "ffi.checked_code(): `ok=` must be an integer literal \
                                 (the success code, default 0)"
                                    .to_string(),
                                expr_span(&a.value),
                            );
                        }
                    }
                    // `strerror=<extern "c" (int)->cstr>` (#2241): render the
                    // raised OSError message with the library's own domain text.
                    Some("strerror") => check_strerror_hook(checker, &a.value),
                    _ => {
                        checker.infer(&a.value);
                        checker.error(
                            ErrorCode::ZAP5151,
                            "ffi.checked_code() accepts only `ok=N` and `strerror=<extern fn>` \
                             besides the wrapped call"
                                .to_string(),
                            expr_span(&a.value),
                        );
                    }
                }
            }
            Some(ret)
        }
        _ => None,
    }
}
