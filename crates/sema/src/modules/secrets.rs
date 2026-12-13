//! `secrets` module — sema facet (ticket #1948).
//!
//! Python-parity `secrets`, backed by the OS CSPRNG (the same source
//! `crypto.random_bytes` uses):
//!   `secrets.token_bytes(nbytes=None) -> bytes`
//!   `secrets.token_hex(nbytes=None) -> str`
//!   `secrets.token_urlsafe(nbytes=None) -> str`   (each default 32 bytes)
//!   `secrets.randbits(k) -> int`                  (a k-bit non-negative int)
//!   `secrets.randbelow(exclusive_upper_bound) -> int`  (unbiased `[0, n)`)
//!   `secrets.choice(seq) -> element`              (uniform pick; empty →
//!                                                  `IndexError`)
//!   `secrets.DEFAULT_ENTROPY`                     (the default 32-byte size)
//!
//! `randbits` and `randbelow` return an arbitrary-precision `bigint`, so a bound
//! or bit count far larger than 64 is exact (`secrets.randbelow(10**30)`).
//! `choice` accepts any indexed sequence with one element type — a `list`,
//! `str`, `tuple`, `range`, or `bytes` — exactly like `random.choice`.
//! `SystemRandom` is out of scope for this ticket.

use zapc_diag::ErrorCode;
use zapc_syntax::ast::{Arg, Expr};
use zapc_syntax::span::Span;

use super::{ModuleCheck, ModuleConst};
use crate::{expr_span, Checker, Ty};

pub(super) const MODULE: ModuleCheck = ModuleCheck {
    name: "secrets",
    check,
};

pub(super) const MODULE_CONST: ModuleConst = ModuleConst {
    name: "secrets",
    const_ty: |name| match name {
        // secrets.DEFAULT_ENTROPY: the default number of bytes for the token_*
        // functions (CPython value is 32).
        "DEFAULT_ENTROPY" => Some(Ty::Int64),
        _ => None,
    },
};

fn is_none_literal(arg: &Arg) -> bool {
    matches!(arg.value, Expr::None(_))
}

/// An optional integer count (`nbytes`): the signed and unsigned int towers, or
/// `None` (meaning "use the default"). Mirrors `crypto`'s `expect_int`.
fn expect_opt_int(checker: &mut Checker, func: &str, arg: &Arg) {
    if is_none_literal(arg) {
        return;
    }
    expect_int(checker, func, arg);
}

fn expect_int(checker: &mut Checker, func: &str, arg: &Arg) {
    let t = checker.infer(&arg.value);
    let ok = matches!(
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
            | Ty::UntypedInt
            | Ty::Unknown
    );
    if !ok {
        checker.error(
            ErrorCode::ZAP4024,
            format!(
                "secrets.{func}() expects an int argument, found {}",
                t.display()
            ),
            expr_span(&arg.value),
        );
    }
}

/// An integer count that may be an arbitrary-precision `bigint` bound
/// (`randbelow`). Accepts the whole int tower plus `bigint`.
fn expect_int_or_bigint(checker: &mut Checker, func: &str, arg: &Arg) {
    let t = checker.infer(&arg.value);
    let ok = matches!(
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
            | Ty::UntypedInt
            | Ty::Bigint
            | Ty::Unknown
    );
    if !ok {
        checker.error(
            ErrorCode::ZAP4024,
            format!(
                "secrets.{func}() expects an int argument, found {}",
                t.display()
            ),
            expr_span(&arg.value),
        );
    }
}

/// The element type of an indexed sequence argument (`choice`): a `list`, `str`,
/// `tuple`, `range`, or `bytes`. Mirrors `random`'s `sequence_element` but names
/// `secrets` in its diagnostic.
fn sequence_element(checker: &mut Checker, arg: &Arg) -> Ty {
    let ty = checker.infer(&arg.value);
    let element = match &ty {
        Ty::List(elem) | Ty::VarTuple(elem) | Ty::Deque(elem) => Some((**elem).clone()),
        Ty::Str => Some(Ty::Str),
        Ty::Bytes | Ty::ByteArray | Ty::Range => Some(Ty::Int64),
        Ty::Array(Some(dtype), Some(1)) => Some(crate::dtype_scalar_ty(*dtype)),
        Ty::Unknown if !is_none_literal(arg) => Some(Ty::Unknown),
        Ty::Tuple(fields) if fields.is_empty() => Some(Ty::Int64),
        Ty::Tuple(fields) => fields
            .first()
            .filter(|first| fields.iter().all(|field| field == *first))
            .cloned(),
        _ => super::indexed_struct_element(checker, &ty),
    };
    if let Some(element) = element {
        return element;
    }
    checker.error(
        ErrorCode::ZAP4024,
        format!(
            "secrets.choice expects an indexed sequence with one element type, found {}",
            ty.display()
        ),
        expr_span(&arg.value),
    );
    Ty::Unknown
}

fn check(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Option<Ty> {
    match method {
        // token_bytes/token_hex/token_urlsafe(nbytes=None): nbytes optional.
        "token_bytes" | "token_hex" | "token_urlsafe" => {
            if args.len() > 1 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "secrets.{method}(nbytes=None) takes 0 or 1 arguments, found {}",
                        args.len()
                    ),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else if let Some(nbytes) = args.first() {
                expect_opt_int(checker, method, nbytes);
            }
            Some(if method == "token_bytes" {
                Ty::Bytes
            } else {
                Ty::Str
            })
        }
        // randbits(k) -> bigint.
        "randbits" => {
            if args.len() != 1 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!("secrets.randbits(k) takes 1 argument, found {}", args.len()),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                expect_int(checker, method, &args[0]);
            }
            Some(Ty::Bigint)
        }
        // randbelow(exclusive_upper_bound) -> bigint (accepts a bigint bound).
        "randbelow" => {
            if args.len() != 1 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "secrets.randbelow(exclusive_upper_bound) takes 1 argument, found {}",
                        args.len()
                    ),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                expect_int_or_bigint(checker, method, &args[0]);
            }
            Some(Ty::Bigint)
        }
        // choice(seq) -> a uniformly random element (CSPRNG). An empty sequence
        // raises IndexError at runtime (Python secrets.choice).
        "choice" => {
            if args.len() != 1 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!("secrets.choice(seq) takes 1 argument, found {}", args.len()),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
                return Some(Ty::Unknown);
            }
            Some(sequence_element(checker, &args[0]))
        }
        _ => None,
    }
}
