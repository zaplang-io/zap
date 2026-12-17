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

/// Validate an `errcheck=` predicate reference: a bare reference to a TOP-LEVEL
/// `def` taking a single parameter that accepts `accepts` and returning `bool`. A
/// bare top-level name captures nothing, so the predicate is non-capturing by
/// construction. Emits ZAP5153 on any violation; otherwise a no-op.
///
/// `ctx` is the intrinsic name for the message (`ffi.checked` / `ffi.checked_out`)
/// and `accepts_desc` names what the predicate's parameter receives — the wrapped
/// call's **return value** for `ffi.checked` (FFI-5 follow-up / #2241), or the
/// **out-param status code** for `ffi.checked_out` (FFI-5 follow-up / #2252). The
/// two are a deliberately different parameter source (recorded in the ADR); the
/// predicate shape — bare, non-capturing, `(T) -> bool` — is identical.
fn check_errcheck_pred(
    checker: &mut Checker,
    e: &Expr,
    ctx: &str,
    accepts: &Ty,
    accepts_desc: &str,
) {
    let name = match e {
        Expr::Name(n, _) => n.clone(),
        _ => {
            checker.error(
                ErrorCode::ZAP5153,
                format!(
                    "{ctx}(): `errcheck=` must be a bare top-level `def` name, not a lambda \
                     or an expression"
                ),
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
                "{ctx}(): `errcheck={name}` names an `extern \"c\"` function; the \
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
                    "{ctx}(): `errcheck={name}` is not a top-level `def`; `errcheck=` takes \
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
                "{ctx}(): the `errcheck=` predicate `{name}` must take exactly one \
                 parameter ({accepts_desc}), found {}",
                params.len()
            ),
            expr_span(e),
        );
        return;
    }
    if !matches!(accepts, Ty::Unknown) && !assignable(accepts, &params[0].ty) {
        checker.error(
            ErrorCode::ZAP5153,
            format!(
                "{ctx}(): the `errcheck=` predicate `{name}` takes {}, which does not \
                 accept {accepts_desc} (type {})",
                params[0].ty.display(),
                accepts.display()
            ),
            expr_span(e),
        );
    }
    if !matches!(pret, Ty::Bool) {
        checker.error(
            ErrorCode::ZAP5153,
            format!(
                "{ctx}(): the `errcheck=` predicate `{name}` must return `bool`, found {}",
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

/// If `e` is an `ffi.out(var)` out-param marker call (#2244), return the inner
/// argument expression and the marker call's span. Recognized structurally as a
/// call of the `ffi` module's `out` method; validity (bare integer local,
/// exactly one, only inside `ffi.checked_out`) is enforced by the caller.
fn ffi_out_marker(e: &Expr) -> Option<(&Expr, Span)> {
    if let Expr::Call { callee, args, span } = e {
        if let Expr::Attr { base, name, .. } = &**callee {
            if name == "out" && args.len() == 1 && args[0].name.is_none() {
                if let Expr::Name(m, _) = &**base {
                    if m == "ffi" {
                        return Some((&args[0].value, *span));
                    }
                }
            }
        }
    }
    None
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
    // The underscore-prefixed entry points are the `_alloc_*` / `_arena_alloc_*` accessors behind the prelude `Allocator` / `CArena`, which take a raw allocator context pointer (#2483). Outside a
    // compiler-internal (prelude-origin) body fall through to `None`, so the
    // registry reports "module 'ffi' has no function '…'".
    if method.starts_with('_') && !checker.in_internal_fn {
        return None;
    }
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
            Some(Ty::Named("Handle".to_string(), vec![]))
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
        // ffi.from_handle(token) -> T (C FFI, FFI-6 / #546): recover the rooted
        // Zap object a C callback received through its userdata — the
        // generation-tagged handle id `ffi.root(obj)` produced (a `Handle`'s `_id`).
        // The token is an `int64` throughout: it crosses the C boundary as the
        // userdata (ABI-compatible with a C `void*` on LP64, so a C API's `void*`
        // userdata parameter is declared `int64` in the `extern`/`cfn` signature
        // and `h._id` is handed to it). The result type `T` is fixed by the
        // binding/annotation (`Box b = ffi.from_handle(tok)`), so sema returns
        // `Unknown` (a wildcard the annotation then pins — the same loose-typing
        // stance as `pin.ptr` / numeric arrays). Lowering routes it through the
        // read-only `zap_ffi_deref`, which validates the generation tag and raises
        // a catchable error on a stale / released / reused-slot id — so a stale
        // token can never read a different object (the slot-reuse "type-confused
        // read"). The FFI layer is unsafe (§11): the static `T` is the programmer's
        // assertion of the rooted object's type.
        "from_handle" => {
            if args.len() != 1 || args.iter().any(|a| a.name.is_some()) {
                checker.error(
                    ErrorCode::ZAP5162,
                    format!(
                        "ffi.from_handle(token) takes exactly one positional argument, found {}",
                        args.len()
                    ),
                    span,
                );
            }
            for a in args {
                let t = checker.infer(&a.value);
                // The token is the int64 handle id a C callback received as its
                // userdata (or a `Handle`'s `_id`). Anything else is not a token.
                if !matches!(&t, Ty::Int64 | Ty::Unknown) {
                    checker.error(
                        ErrorCode::ZAP5162,
                        format!(
                            "ffi.from_handle(token) expects the int64 handle id a callback \
                             received as its userdata (e.g. `h._id`), found {}",
                            t.display()
                        ),
                        expr_span(&a.value),
                    );
                }
            }
            Some(Ty::Unknown)
        }
        // ffi.callback(f, on_uncaught=<lit>) (C FFI, FFI-6b / #2260): a `cfn`
        // callback with an error-return sentinel — on an uncaught Zap exception
        // the trampoline returns `<lit>` to C instead of aborting (the FFI-6
        // default). It is meaningful ONLY as the argument where a `cfn` is
        // expected: `check_cfn_arg` (called from the call-argument checker, which
        // knows the target `cfn` return type) validates the inner callback and
        // the sentinel's type there (ZAP5169). Here it only needs to type-check
        // its own sub-expressions and not be an unknown-method error. The value is
        // consumed by the `cfn` coercion, never used as a Zap value, so it is
        // `Unknown` — a misuse outside a `cfn` site surfaces when that `Unknown`
        // local is rejected at the coercion site.
        "callback" => {
            for a in args {
                // Skip the bare callback name (a top-level `def`/`extern` used as
                // the callback — inferring it as a value is a no-op / handled at
                // the coercion site); type-check everything else (the sentinel
                // literal, or any stray expression).
                let is_cb_name = matches!(
                    &a.value,
                    Expr::Name(n, _)
                        if checker.sigs.contains_key(n) || checker.extern_c_fns.contains(n)
                );
                if !is_cb_name {
                    checker.infer(&a.value);
                }
            }
            Some(Ty::Unknown)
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
            if !matches!(obj_ty, Ty::Named(_, _) | Ty::Unknown) {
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
                        check_errcheck_pred(
                            checker,
                            &a.value,
                            "ffi.checked",
                            &ret,
                            "the wrapped call's return value",
                        );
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
        // ffi.out(var) (#2244): an out-param marker, valid ONLY as an argument of
        // the wrapped `extern "c"` call inside `ffi.checked_out(...)`. It names
        // the integer status slot whose ADDRESS the C function writes into. It is
        // recognized there by its span being blessed (inserted into
        // `ffi_out_spans` by the `checked_out` handler before the wrapped call is
        // inferred); reached with an UNBLESSED span it is a stray use (ZAP5157).
        // It types as `cptr[T]` so the extern call's `cptr` out-param type-checks;
        // the "bare integer local" / "exactly one" / "code= names it" rules are
        // enforced by `checked_out`.
        "out" => {
            let blessed = checker.ffi_out_spans.contains(&span);
            let inner_ty = if args.len() == 1 && args[0].name.is_none() {
                checker.infer(&args[0].value)
            } else {
                for a in args {
                    checker.infer(&a.value);
                }
                Ty::Unknown
            };
            if !blessed {
                checker.error(
                    ErrorCode::ZAP5157,
                    "ffi.out(var) is only valid as the out-param argument of an \
                     `ffi.checked_out(...)` call"
                        .to_string(),
                    span,
                );
            }
            Some(Ty::CPtr(Box::new(inner_ty)))
        }
        // ffi.checked_out(<extern-call with an ffi.out(var) marker>, code=var,
        // ok=N [, errno=true] [, strerror=fn]) -> the raw return value (#2244,
        // §8). The out-param convention: a C API that reports failure through an
        // `int*` argument rather than the return value. The status lives in
        // caller-owned memory (a stack slot) that `exitsyscall` never clobbers, so
        // it is read back AFTER the boundary and compared to `ok`; no errno gap
        // capture is involved. `errno=true` maps the out-param code through the
        // errno hierarchy; `strerror=fn` renders a domain message; the two are
        // mutually exclusive (ZAP5159).
        "checked_out" => {
            if args.is_empty() {
                checker.error(
                    ErrorCode::ZAP5158,
                    "ffi.checked_out(call, code=var, ...) takes a wrapped `extern \"c\"` call \
                     (carrying an `ffi.out(var)` marker) as its first argument"
                        .to_string(),
                    span,
                );
                return Some(Ty::Unknown);
            }
            // The first argument must be a direct `extern "c"` call.
            let inner = &args[0].value;
            let cname = extern_call_name(checker, inner);
            let cargs: &[Arg] = match inner {
                Expr::Call { args: ca, .. } => ca,
                _ => &[],
            };
            // Bless every `ffi.out(...)` marker span up front so the wrapped-call
            // inference below accepts them (and a stray `ffi.out` elsewhere stays
            // unblessed -> ZAP5157). Collect them for the arity / naming checks.
            let mut markers: Vec<(&Expr, Span)> = Vec::new();
            for a in cargs {
                if let Some(m) = ffi_out_marker(&a.value) {
                    checker.ffi_out_spans.insert(m.1);
                    markers.push(m);
                }
            }
            // Type-check the wrapped call's own arguments (the `ffi.out` markers
            // now type as `cptr[T]`); yields the extern's declared return type,
            // which is also `checked_out`'s result type (success returns raw).
            checker.infer(inner);
            let ret = match cname {
                Some(n) => checker
                    .sigs
                    .get(n)
                    .map(|s| s.ret.clone())
                    .unwrap_or(Ty::Unknown),
                None => {
                    checker.error(
                        ErrorCode::ZAP5158,
                        "ffi.checked_out(): the first argument must be a direct call to a \
                         function declared in an `extern \"c\":` block, e.g. \
                         `ffi.checked_out(api(x, ffi.out(status)), code=status, ok=0)`"
                            .to_string(),
                        expr_span(inner),
                    );
                    Ty::Unknown
                }
            };
            // Exactly one out-param marker.
            if markers.len() != 1 {
                checker.error(
                    ErrorCode::ZAP5158,
                    format!(
                        "ffi.checked_out(): the wrapped call must carry exactly one \
                         `ffi.out(var)` out-param marker, found {}",
                        markers.len()
                    ),
                    span,
                );
            }
            // The out-param marker's argument must be a bare local name of a
            // fixed-width integer type (the status slot read back).
            let out_name: Option<String> = match markers.first() {
                Some((Expr::Name(n, _), msp)) => {
                    match checker.lookup(n) {
                        Some(t) if !matches!(t, Ty::Unknown) && !is_ffi_integer(&t) => {
                            checker.error(
                                ErrorCode::ZAP5157,
                                format!(
                                    "ffi.out(): the out-param variable `{n}` must be a \
                                     fixed-width integer status slot, found {}",
                                    t.display()
                                ),
                                *msp,
                            );
                        }
                        _ => {}
                    }
                    Some(n.clone())
                }
                Some((other, msp)) => {
                    checker.infer(other);
                    checker.error(
                        ErrorCode::ZAP5157,
                        "ffi.out(): the argument must be a bare local variable name (its \
                         address is the C out-param the status is written into)"
                            .to_string(),
                        *msp,
                    );
                    None
                }
                None => None,
            };
            // The out-param status code's type — what an `errcheck=` predicate
            // must accept (the parameter source that differs from `ffi.checked`,
            // whose predicate takes the return value; recorded in the ADR).
            let code_ty = out_name
                .as_deref()
                .and_then(|n| checker.lookup(n))
                .unwrap_or(Ty::Unknown);
            // Keyword arguments: code= (required; names the out var), ok= (int
            // literal), errno= (bool literal), strerror= (extern "c" mapper),
            // errcheck= (predicate over the out-param code — #2252, mutually
            // exclusive with ok=).
            let mut saw_code = false;
            let mut saw_ok = false;
            let mut saw_errcheck = false;
            let mut saw_errno_true = false;
            let mut saw_strerror = false;
            for a in &args[1..] {
                match a.name.as_deref() {
                    Some("code") => {
                        saw_code = true;
                        match &a.value {
                            Expr::Name(n, _) => {
                                if let Some(outn) = &out_name {
                                    if n != outn {
                                        checker.error(
                                            ErrorCode::ZAP5158,
                                            format!(
                                                "ffi.checked_out(): `code={n}` must name the \
                                                 same variable as the `ffi.out(...)` out-param \
                                                 marker (`{outn}`)"
                                            ),
                                            expr_span(&a.value),
                                        );
                                    }
                                }
                                checker.infer(&a.value);
                            }
                            _ => {
                                checker.infer(&a.value);
                                checker.error(
                                    ErrorCode::ZAP5158,
                                    "ffi.checked_out(): `code=` must name the out-param variable \
                                     (the same one marked `ffi.out(...)`)"
                                        .to_string(),
                                    expr_span(&a.value),
                                );
                            }
                        }
                    }
                    Some("ok") => {
                        saw_ok = true;
                        if !is_int_literal(&a.value) {
                            checker.error(
                                ErrorCode::ZAP5158,
                                "ffi.checked_out(): `ok=` must be an integer literal (the success \
                                 code, default 0)"
                                    .to_string(),
                                expr_span(&a.value),
                            );
                        }
                    }
                    // `errcheck=<top-level def>` (#2252): a user predicate over the
                    // OUT-PARAM STATUS CODE (not the return value — the return value
                    // is data here), replacing the `ok=` comparison. The predicate
                    // is the complete failure test, so it is mutually exclusive with
                    // `ok=`; `errno=`/`strerror=` still shape the message.
                    Some("errcheck") => {
                        saw_errcheck = true;
                        check_errcheck_pred(
                            checker,
                            &a.value,
                            "ffi.checked_out",
                            &code_ty,
                            "the out-param status code",
                        );
                    }
                    Some("errno") => match &a.value {
                        Expr::Bool(b, _) => {
                            if *b {
                                saw_errno_true = true;
                            }
                        }
                        _ => {
                            checker.infer(&a.value);
                            checker.error(
                                ErrorCode::ZAP5158,
                                "ffi.checked_out(): `errno=` must be a bool literal \
                                 (`errno=true`)"
                                    .to_string(),
                                expr_span(&a.value),
                            );
                        }
                    },
                    Some("strerror") => {
                        saw_strerror = true;
                        check_strerror_hook(checker, &a.value);
                    }
                    _ => {
                        checker.infer(&a.value);
                        checker.error(
                            ErrorCode::ZAP5158,
                            "ffi.checked_out() accepts only `code=var`, `ok=N`, `errcheck=<def>`, \
                             `errno=true`, and `strerror=<extern fn>` besides the wrapped call"
                                .to_string(),
                            expr_span(&a.value),
                        );
                    }
                }
            }
            // `errcheck=` is the complete failure test and supplies its own verdict
            // over the out-param code, so it may not also carry an `ok=` comparison
            // (the analogue of `ffi.checked`'s errcheck-vs-`fails=` rule, ZAP5154).
            if saw_errcheck && saw_ok {
                checker.error(
                    ErrorCode::ZAP5154,
                    "ffi.checked_out(): `errcheck=` is a complete failure predicate over the \
                     out-param code and may not be combined with `ok=`"
                        .to_string(),
                    span,
                );
            }
            if !saw_code {
                checker.error(
                    ErrorCode::ZAP5158,
                    "ffi.checked_out(): `code=<out-param var>` is required — it names the status \
                     variable read back after the call"
                        .to_string(),
                    span,
                );
            }
            // `errno=true` and `strerror=` are two incompatible message conventions.
            if saw_errno_true && saw_strerror {
                checker.error(
                    ErrorCode::ZAP5159,
                    "ffi.checked_out(): `errno=true` and `strerror=` are mutually exclusive \
                     failure-message conventions"
                        .to_string(),
                    span,
                );
            }
            Some(ret)
        }
        // ffi.allocator() -> Allocator (C FFI, FFI-8 / #548): a fresh accounted
        // allocator context. Hand `.opaque()` to a C library's own allocator hook
        // API; its allocations route to an accounted system-`malloc` passthrough.
        "allocator" => {
            if !args.is_empty() {
                checker.error(
                    ErrorCode::ZAP5167,
                    format!("ffi.allocator() takes no arguments, found {}", args.len()),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            }
            Some(Ty::Named("Allocator".to_string(), vec![]))
        }
        // Internal accounting accessors behind the `Allocator` methods (FFI-8)
        // and the FFI-11 `CArena` methods (#551, `_arena_alloc_live`/`_count`).
        // Each takes the opaque context pointer (`_ctx`, a `cptr[cvoid]`) and
        // returns the int64 counter; `_alloc_set_limit` also takes the cap. These
        // are not a user surface — the prelude `Allocator`/`CArena` methods call
        // them — so a misuse is an internal error, reported with the FFI code.
        "_alloc_live"
        | "_alloc_bytes"
        | "_alloc_count"
        | "_arena_alloc_reserved"
        | "_arena_alloc_count" => {
            if args.len() != 1 || args.iter().any(|a| a.name.is_some()) {
                checker.error(
                    ErrorCode::ZAP5167,
                    format!("ffi.{method}() takes exactly one positional argument"),
                    span,
                );
            }
            for a in args {
                let t = checker.infer(&a.value);
                if !is_c_pointer(&t) {
                    checker.error(
                        ErrorCode::ZAP5167,
                        format!(
                            "ffi.{method}() expects an allocator context pointer, found {}",
                            t.display()
                        ),
                        expr_span(&a.value),
                    );
                }
            }
            Some(Ty::Int64)
        }
        "_alloc_set_limit" => {
            if args.len() != 2 || args.iter().any(|a| a.name.is_some()) {
                checker.error(
                    ErrorCode::ZAP5168,
                    "ffi._alloc_set_limit(ctx, n) takes exactly two positional arguments"
                        .to_string(),
                    span,
                );
            }
            if let Some(a) = args.first() {
                let t = checker.infer(&a.value);
                if !is_c_pointer(&t) {
                    checker.error(
                        ErrorCode::ZAP5168,
                        format!(
                            "ffi._alloc_set_limit(): the context must be a pointer, found {}",
                            t.display()
                        ),
                        expr_span(&a.value),
                    );
                }
            }
            if let Some(a) = args.get(1) {
                let t = checker.infer(&a.value);
                if !assignable(&t, &Ty::Int64) {
                    checker.error(
                        ErrorCode::ZAP5168,
                        format!(
                            "ffi._alloc_set_limit(): the limit must be an int64, found {}",
                            t.display()
                        ),
                        expr_span(&a.value),
                    );
                }
            }
            Some(Ty::Unit)
        }
        _ => None,
    }
}
