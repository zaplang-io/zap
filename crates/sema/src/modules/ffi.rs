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
use zapc_syntax::ast::{Arg, Expr};
use zapc_syntax::span::Span;

use super::ModuleCheck;
use crate::{assignable, expr_span, Checker, Ty};

pub(super) const MODULE: ModuleCheck = ModuleCheck { name: "ffi", check };

/// Whether `t` is a raw C pointer type (`cptr[T]`, `cstr`, `cvoid`) — the only
/// values that may cross as a `raw` resource pointer or be read by `from_cstr`.
fn is_c_pointer(t: &Ty) -> bool {
    matches!(t, Ty::CPtr(_) | Ty::CStr | Ty::CVoid | Ty::Unknown)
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
        _ => None,
    }
}
