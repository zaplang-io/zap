//! `hmac` module — sema facet (ticket #1947).
//!
//! Python-parity `hmac`, built on OpenSSL (so every `digestmod` `hashlib` /
//! `cryptography` expose is available — md5, sha1, sha224, sha256, sha384,
//! sha512, sha3_256, sha512_256, blake2b):
//!   `hmac.new(key, msg=None, digestmod) -> HMAC handle`
//!   `hmac.digest(key, msg, digest) -> bytes`           (one-shot raw digest)
//!   `hmac.compare_digest(a, b) -> bool`                (strict constant-time)
//! The handle (a distinct opaque reference type, not `bytes`) exposes:
//!   `h.update(data)`, `h.digest() -> bytes`, `h.hexdigest() -> str`,
//!   `h.copy() -> HMAC handle`, and the read-only attributes `h.name` (the
//!   Python `"hmac-<algo>"`), `h.digest_size`, `h.block_size`.
//!
//! `key`/`msg`/`data` are any bytes-like value; `digestmod`/`digest` are a hash
//! name `str`. `compare_digest` requires both operands to be the same category
//! (both `str` or both bytes-like) — a mixed call is a `TypeError` in Python, so
//! it is rejected here (`ZAP4024`); a non-ASCII `str` operand is a runtime
//! `TypeError`. The handle is distinct from the self-contained `crypto.hmac_new`
//! context (#1942), so the two cannot be mixed.

use zapc_diag::ErrorCode;
use zapc_syntax::ast::{Arg, Expr};
use zapc_syntax::span::Span;

use super::{expect_argc, ModuleCheck};
use crate::{expr_span, Checker, CryptoCtxKind, Ty};

/// The `hmac` module's opaque, OpenSSL-backed streaming context handle (#1947).
pub(crate) const HMAC_EVP_CTX: Ty = Ty::CryptoCtx(CryptoCtxKind::HmacEvp);

pub(crate) fn is_hmac_evp(ty: &Ty) -> bool {
    *ty == HMAC_EVP_CTX
}

pub(super) const MODULE: ModuleCheck = ModuleCheck {
    name: "hmac",
    check,
};

fn is_none_literal(arg: &Arg) -> bool {
    matches!(arg.value, Expr::None(_))
}

/// A bytes-like argument (`str`/`bytes`/`bytearray`/`bytesview`), as the digest
/// surface accepts. Shared spelling with `crypto::expect_digest_data`.
fn expect_data(checker: &mut Checker, func: &str, arg: &Arg) {
    super::crypto::expect_digest_data(checker, func, arg);
}

/// A hash-name `str` argument (`digestmod` / `digest`).
fn expect_name(checker: &mut Checker, func: &str, arg: &Arg) {
    let t = checker.infer(&arg.value);
    if t != Ty::Str {
        checker.error(
            ErrorCode::ZAP4024,
            format!(
                "hmac.{func}() digestmod must be a str, found {}",
                t.display()
            ),
            expr_span(&arg.value),
        );
    }
}

/// The read-only attributes of an `hmac` handle: `name`/`digest_size`/
/// `block_size`, mirroring Python's `HMAC`.
pub(crate) fn hmac_attr(name: &str) -> Option<Ty> {
    match name {
        "name" => Some(Ty::Str),
        "digest_size" | "block_size" => Some(Ty::Int64),
        _ => None,
    }
}

/// Type-check a method call on an `hmac` handle.
pub(crate) fn check_hmac_method(checker: &mut Checker, name: &str, args: &[Arg], span: Span) -> Ty {
    match name {
        "update" => {
            let params = zapc_syntax::seam_sigs::seam_method_params("Hmac", name)
                .expect("Hmac.update signature");
            let args = super::bind_seam_args(checker, "Hmac", name, params, args, span, false);
            if let [data] = args.as_slice() {
                expect_data(checker, "update", data);
            } else {
                expect_argc(checker, "hmac", name, &args, 1, span);
            }
            Ty::Unit
        }
        "digest" | "hexdigest" | "copy" => {
            expect_argc(checker, "hmac", name, args, 0, span);
            match name {
                "digest" => Ty::Bytes,
                "hexdigest" => Ty::Str,
                _ => HMAC_EVP_CTX,
            }
        }
        _ => {
            for arg in args {
                checker.infer(&arg.value);
            }
            checker.error(
                ErrorCode::ZAP4080,
                format!("hmac object has no method '{name}'"),
                span,
            );
            Ty::Unknown
        }
    }
}

fn check(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Option<Ty> {
    match method {
        // hmac.new(key, msg=None, digestmod) -> handle. The binder fills an
        // omitted interior `msg` with the empty string (SeamDefault), so after
        // binding a well-formed call always has all three slots. digestmod has
        // no default: an omitted digestmod leaves fewer than three arguments and
        // is rejected (Python requires digestmod).
        "new" => {
            if args.len() != 3 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "hmac.new(key, msg=None, digestmod) requires key and digestmod, found {} argument(s)",
                        args.len()
                    ),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                expect_data(checker, "new", &args[0]);
                // msg accepts None (Python's default: no initial message).
                if !is_none_literal(&args[1]) {
                    expect_data(checker, "new", &args[1]);
                }
                expect_name(checker, "new", &args[2]);
            }
            Some(HMAC_EVP_CTX)
        }
        // hmac.digest(key, msg, digest) -> bytes (one-shot).
        "digest" => {
            if args.len() != 3 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "hmac.digest(key, msg, digest) takes 3 arguments, found {}",
                        args.len()
                    ),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                expect_data(checker, "digest", &args[0]);
                if !is_none_literal(&args[1]) {
                    expect_data(checker, "digest", &args[1]);
                }
                expect_name(checker, "digest", &args[2]);
            }
            Some(Ty::Bytes)
        }
        // hmac.compare_digest(a, b) -> bool. Strict Python semantics: the two
        // operands must be the same category (both str or both bytes-like); a
        // mixed call is a TypeError in Python, rejected here with ZAP4024. (A
        // non-ASCII str operand is a runtime TypeError — the bytes are not known
        // at compile time.)
        "compare_digest" => {
            if args.len() != 2 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "hmac.compare_digest(a, b) takes 2 arguments, found {}",
                        args.len()
                    ),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                let ta = checker.infer(&args[0].value);
                let tb = checker.infer(&args[1].value);
                let is_bytes_like = |t: &Ty| matches!(t, Ty::Bytes | Ty::ByteArray | Ty::BytesView);
                let a_str = ta == Ty::Str;
                let b_str = tb == Ty::Str;
                let ok = ta == Ty::Unknown
                    || tb == Ty::Unknown
                    || (a_str && b_str)
                    || (is_bytes_like(&ta) && is_bytes_like(&tb));
                if !ok {
                    checker.error(
                        ErrorCode::ZAP4024,
                        format!(
                            "hmac.compare_digest() requires both arguments to be the same type \
                             (both str or both bytes-like), found {} and {}",
                            ta.display(),
                            tb.display()
                        ),
                        span,
                    );
                }
            }
            Some(Ty::Bool)
        }
        _ => None,
    }
}
