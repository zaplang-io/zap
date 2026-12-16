//! `uuid` module — sema (type-check) facet (ticket #975, D-0232/D-0233;
//! Python-parity epic #1958: #1953/#1954/#1955/#1956/#1957).
//!
//! RFC 4122 / RFC 9562 UUIDs plus NanoID. The generators, the constructors and
//! `parse` return the prelude `Uuid` value struct (`Ty::Named("Uuid")`);
//! `nanoid` returns `str`; `getnode` returns `int64`. The
//! `_format`/`_hex`/`_urn`/`_bytes_le`/`_int`/`_field`/`_version`/`_variant`
//! helpers are the compiler-internal seam calls the `Uuid` struct's accessor
//! methods delegate to (they take the raw 16 bytes). They are **not** user
//! surface: an underscore-prefixed method is rejected outside a prelude-origin
//! body (the json pattern, #1971), so `uuid._format(42)` is a plain
//! "no function" error rather than an unchecked runtime call (#1953).
//!
//! Module-level **constants** (`uuid.NAMESPACE_DNS`, `uuid.NIL`, `uuid.MAX`,
//! `uuid.RFC_4122`, `uuid.RESERVED_*`) are a bare `uuid.CONST` attribute access
//! (no call); see [`MODULE_CONST`]. The variant constants are the CPython
//! strings so `u.variant == uuid.RFC_4122` is a plain string comparison (#1954).
//!
//! `nanoid` is positional (no `seam_sigs` row): its three forms are `nanoid()`,
//! `nanoid(size)` and `nanoid(alphabet, size)`, so the single-argument form
//! binds to a *different* parameter (`size`) than the first of the two-argument
//! form (`alphabet`) — which the positional seam keyword binder cannot express.
//! Dispatched here by arity + type.

use zapc_diag::ErrorCode;
use zapc_syntax::ast::Arg;
use zapc_syntax::seam_sigs::is_omitted_seam_expr;
use zapc_syntax::span::Span;

use super::{expect_argc, ModuleCheck, ModuleConst};
use crate::{assignable, expr_span, Checker, Ty};

pub(super) const MODULE: ModuleCheck = ModuleCheck {
    name: "uuid",
    check,
};

/// Module constants (bare `uuid.CONST`, no call): the namespace / nil / max
/// values are `Uuid`; the variant classification constants are the CPython
/// strings (#1954).
pub(super) const MODULE_CONST: ModuleConst = ModuleConst {
    name: "uuid",
    const_ty,
};

fn const_ty(name: &str) -> Option<Ty> {
    match name {
        "NAMESPACE_DNS" | "NAMESPACE_URL" | "NAMESPACE_OID" | "NAMESPACE_X500" | "NIL" | "MAX" => {
            Some(uuid_ty())
        }
        "RFC_4122" | "RESERVED_NCS" | "RESERVED_MICROSOFT" | "RESERVED_FUTURE" => Some(Ty::Str),
        _ => None,
    }
}

/// The prelude `Uuid` value struct type.
fn uuid_ty() -> Ty {
    Ty::Named("Uuid".to_string(), vec![])
}

/// A `str`/`bytes` value (they share the `ZapStr` runtime layout). Used by
/// `uuid3`/`uuid5` names, `parse`/`UUID`/`from_bytes*` sources and the internal
/// accessors' raw-bytes argument.
fn expect_data(checker: &mut Checker, func: &str, arg: &Arg) {
    let t = checker.infer(&arg.value);
    if !assignable(&t, &Ty::Str) && !assignable(&t, &Ty::Bytes) {
        checker.error(
            ErrorCode::ZAP4024,
            format!(
                "{func}() expects a str or bytes argument, found {}",
                t.display()
            ),
            expr_span(&arg.value),
        );
    }
}

/// A `str` value (the `nanoid` alphabet). Unlike [`expect_data`] a `bytes`
/// alphabet is rejected: `nanoid` selects whole characters and returns a `str`,
/// and a `str` is always valid UTF-8, so the runtime can never be handed bytes
/// that would split a multibyte character or produce an invalid `str` (#2156).
fn expect_str(checker: &mut Checker, func: &str, arg: &Arg) {
    let t = checker.infer(&arg.value);
    if !assignable(&t, &Ty::Str) {
        checker.error(
            ErrorCode::ZAP4024,
            format!("{func}() alphabet must be a str, found {}", t.display()),
            expr_span(&arg.value),
        );
    }
}

/// A `Uuid` value (the namespace argument of `uuid3`/`uuid5`).
fn expect_uuid(checker: &mut Checker, func: &str, arg: &Arg) {
    let t = checker.infer(&arg.value);
    if !assignable(&t, &uuid_ty()) {
        checker.error(
            ErrorCode::ZAP4024,
            format!("{func}() expects a Uuid namespace, found {}", t.display()),
            expr_span(&arg.value),
        );
    }
}

/// An integer-valued argument (NanoID size, generator node/clock_seq, field
/// values, version override). Lowering coerces to i64. An omitted-seam sentinel
/// (an interior optional the binder filled) is accepted silently.
fn expect_int(checker: &mut Checker, func: &str, arg: &Arg) {
    if is_omitted_seam_expr(&arg.value) {
        return;
    }
    let t = checker.infer(&arg.value);
    if !matches!(
        t,
        Ty::Int8 | Ty::Int16 | Ty::Int32 | Ty::Int64 | Ty::UntypedInt | Ty::Unknown
    ) {
        checker.error(
            ErrorCode::ZAP4024,
            format!("{func}() expects an int, found {}", t.display()),
            expr_span(&arg.value),
        );
    }
}

/// A `bigint` (or int, coerced) argument — the `uuid.from_int` source.
fn expect_bigint(checker: &mut Checker, func: &str, arg: &Arg) {
    let t = checker.infer(&arg.value);
    if !matches!(
        t,
        Ty::Bigint
            | Ty::Int8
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
    ) {
        checker.error(
            ErrorCode::ZAP4024,
            format!("{func}() expects an int / bigint, found {}", t.display()),
            expr_span(&arg.value),
        );
    }
}

fn check(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Option<Ty> {
    // Internal accessors (`_format`, …) are not user surface: outside a
    // prelude-origin body fall through to the uniform "no function" error, so
    // `uuid._format(42)` cannot reach an unchecked runtime call (#1953/#1971).
    if method.starts_with('_') && !checker.in_internal_fn {
        return None;
    }
    match method {
        // Zero-argument generators + the Appendix C namespace generators (the
        // function forms kept beside the `uuid.NAMESPACE_*` constants, D-0232).
        "uuid4" | "uuid7" | "nil" | "max" | "namespace_dns" | "namespace_url" | "namespace_oid"
        | "namespace_x500" => {
            expect_argc(checker, "uuid", method, args, 0, span);
            Some(uuid_ty())
        }
        // getnode() -> int64: a stable 48-bit software node (no MAC, D-0232).
        "getnode" => {
            expect_argc(checker, "uuid", method, args, 0, span);
            Some(Ty::Int64)
        }
        // uuid1(node=None, clock_seq=None) / uuid6(...): 0..2 int arguments.
        "uuid1" | "uuid6" => {
            if args.len() > 2 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "uuid.{method}(node=None, clock_seq=None) takes 0..2 arguments, found {}",
                        args.len()
                    ),
                    span,
                );
            }
            for a in args {
                expect_int(checker, method, a);
            }
            Some(uuid_ty())
        }
        // uuid8(a=None, b=None, c=None): 0..3 int arguments.
        "uuid8" => {
            if args.len() > 3 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "uuid.uuid8(a=None, b=None, c=None) takes 0..3 arguments, found {}",
                        args.len()
                    ),
                    span,
                );
            }
            for a in args {
                expect_int(checker, "uuid8", a);
            }
            Some(uuid_ty())
        }
        // uuid3(namespace, name) / uuid5(namespace, name) -> Uuid.
        "uuid3" | "uuid5" => {
            if args.len() != 2 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "uuid.{method}(namespace, name) takes 2 arguments, found {}",
                        args.len()
                    ),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                expect_uuid(checker, method, &args[0]);
                expect_data(checker, method, &args[1]);
            }
            Some(uuid_ty())
        }
        // parse(s) -> Uuid (raises ValueError at runtime on a malformed string).
        "parse" => {
            if args.len() != 1 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!("uuid.parse(s) takes 1 argument, found {}", args.len()),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                expect_data(checker, "parse", &args[0]);
            }
            Some(uuid_ty())
        }
        // UUID(hex, version=None) -> Uuid: parse a hex string, optionally
        // overriding the version. (CPython's `bytes=` keyword collides with the
        // `bytes` type keyword, so the byte sources are `from_bytes` /
        // `from_bytes_le` / `from_int` / `from_fields` — see the module docs.)
        "UUID" => {
            if args.is_empty() || args.len() > 2 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "uuid.UUID(hex, version=None) takes 1 or 2 arguments, found {}",
                        args.len()
                    ),
                    span,
                );
            } else {
                expect_data(checker, "UUID", &args[0]);
                if let Some(v) = args.get(1) {
                    expect_int(checker, "UUID", v);
                }
            }
            Some(uuid_ty())
        }
        // from_bytes(data, version=None) / from_bytes_le(bytes_le, version=None).
        "from_bytes" | "from_bytes_le" => {
            if args.is_empty() || args.len() > 2 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "uuid.{method}(data, version=None) takes 1 or 2 arguments, found {}",
                        args.len()
                    ),
                    span,
                );
            } else {
                expect_data(checker, method, &args[0]);
                if let Some(v) = args.get(1) {
                    expect_int(checker, method, v);
                }
            }
            Some(uuid_ty())
        }
        // from_int(value, version=None): a 0 <= value < 2**128 bigint/int.
        "from_int" => {
            if args.is_empty() || args.len() > 2 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "uuid.from_int(value, version=None) takes 1 or 2 arguments, found {}",
                        args.len()
                    ),
                    span,
                );
            } else {
                expect_bigint(checker, "from_int", &args[0]);
                if let Some(v) = args.get(1) {
                    expect_int(checker, "from_int", v);
                }
            }
            Some(uuid_ty())
        }
        // from_fields(time_low, time_mid, time_hi_version, clock_seq_hi_variant,
        //             clock_seq_low, node, version=None).
        "from_fields" => {
            if args.len() < 6 || args.len() > 7 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "uuid.from_fields(time_low, time_mid, time_hi_version, \
                         clock_seq_hi_variant, clock_seq_low, node, version=None) takes 6 or 7 \
                         arguments, found {}",
                        args.len()
                    ),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                for a in args {
                    expect_int(checker, "from_fields", a);
                }
            }
            Some(uuid_ty())
        }
        // nanoid() / nanoid(size) / nanoid(alphabet, size) -> str (positional).
        "nanoid" => {
            match args.len() {
                0 => {}
                1 => expect_int(checker, "nanoid", &args[0]),
                2 => {
                    expect_str(checker, "nanoid", &args[0]);
                    expect_int(checker, "nanoid", &args[1]);
                }
                n => {
                    checker.error(
                        ErrorCode::ZAP4025,
                        format!(
                            "uuid.nanoid() takes 0, 1 (size), or 2 (alphabet, size) \
                             arguments, found {n}"
                        ),
                        span,
                    );
                    for a in args {
                        checker.infer(&a.value);
                    }
                }
            }
            Some(Ty::Str)
        }
        // Internal accessors the `Uuid` prelude methods delegate to (reachable
        // only from a prelude-origin body, gated above). Each takes the raw 16
        // bytes; `_field` also takes a selector int.
        "_format" | "_hex" | "_urn" => {
            expect_argc(checker, "uuid", method, args, 1, span);
            Some(Ty::Str)
        }
        "_bytes_le" => {
            expect_argc(checker, "uuid", method, args, 1, span);
            Some(Ty::Bytes)
        }
        "_int" => {
            expect_argc(checker, "uuid", method, args, 1, span);
            Some(Ty::Bigint)
        }
        "_field" => {
            expect_argc(checker, "uuid", method, args, 2, span);
            Some(Ty::Int64)
        }
        "_version" | "_variant" => {
            expect_argc(checker, "uuid", method, args, 1, span);
            Some(Ty::Int64)
        }
        _ => None,
    }
}
