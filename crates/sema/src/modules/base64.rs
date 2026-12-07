//! `base64` module — sema facet (ticket #337, D-0056).
//!
//! Base64 transfer encoding over `bytes`/`str`. Both the standard (`+`/`/`) and
//! URL-safe (`-`/`_`) alphabets, each with and without `=` padding:
//!   `base64.encode(data) -> str`              (standard, padded)
//!   `base64.encode_nopad(data) -> str`        (standard, no padding)
//!   `base64.urlsafe_encode(data) -> str`      (URL-safe, padded)
//!   `base64.urlsafe_encode_nopad(data) -> str`(URL-safe, no padding)
//!   `base64.decode(s) -> bytes`               (standard; padding optional)
//!   `base64.urlsafe_decode(s) -> bytes`       (URL-safe; padding optional)
//!
//! `data`/`s` accept `str` or `bytes` (both are the `ZapStr` runtime layout).

use zapc_diag::ErrorCode;
use zapc_syntax::ast::{Arg, Expr};
use zapc_syntax::span::Span;

use super::ModuleCheck;
use crate::{expr_span, Checker, Ty};

pub(super) const MODULE: ModuleCheck = ModuleCheck {
    name: "base64",
    check,
};

#[derive(Clone, Copy)]
enum Param {
    Bytes,
    Data,
    OptionalBytes,
    OptionalData,
    Bool,
    Int,
}

impl Param {
    fn accepts(self, arg: &Arg, ty: &Ty) -> bool {
        if matches!(arg.value, Expr::None(_)) {
            return matches!(self, Self::OptionalBytes | Self::OptionalData);
        }
        *ty == Ty::Unknown
            || match self {
                Self::Bytes | Self::OptionalBytes => *ty == Ty::Bytes,
                Self::Data | Self::OptionalData => matches!(ty, Ty::Str | Ty::Bytes),
                Self::Bool => *ty == Ty::Bool,
                Self::Int => {
                    ty.is_signed_int()
                        || matches!(ty, Ty::UntypedInt | Ty::Uint8 | Ty::Uint16 | Ty::Uint32)
                }
            }
    }

    fn description(self) -> &'static str {
        match self {
            Self::Bytes => "bytes",
            Self::Data => "str or bytes",
            Self::OptionalBytes => "bytes or None",
            Self::OptionalData => "str, bytes, or None",
            Self::Bool => "bool",
            Self::Int => "int",
        }
    }
}

fn check(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Option<Ty> {
    use Param::*;
    let (params, result): (&[Param], Ty) = match method {
        "encode" | "encode_nopad" | "urlsafe_encode" | "urlsafe_encode_nopad" => (&[Data], Ty::Str),
        "decode" | "urlsafe_decode" => (&[Data], Ty::Bytes),
        "b64encode" => (&[Bytes, OptionalBytes], Ty::Bytes),
        "b64decode" => (&[Data, OptionalBytes, Bool], Ty::Bytes),
        "standard_b64encode" | "urlsafe_b64encode" | "encodebytes" | "decodebytes" => {
            (&[Bytes], Ty::Bytes)
        }
        "standard_b64decode" | "urlsafe_b64decode" => (&[Data], Ty::Bytes),
        "b16encode" | "b32encode" | "b32hexencode" => (&[Bytes], Ty::Bytes),
        "b16decode" | "b32hexdecode" => (&[Data, Bool], Ty::Bytes),
        "b32decode" => (&[Data, Bool, OptionalData], Ty::Bytes),
        "a85encode" => (&[Bytes, Bool, Int, Bool, Bool], Ty::Bytes),
        "a85decode" => (&[Data, Bool, Bool, Bytes], Ty::Bytes),
        "b85encode" => (&[Bytes, Bool], Ty::Bytes),
        "z85encode" => (&[Bytes], Ty::Bytes),
        "b85decode" | "z85decode" => (&[Data], Ty::Bytes),
        _ => return None,
    };
    if !(1..=params.len()).contains(&args.len()) {
        let expected = if params.len() == 1 {
            "1 argument".to_string()
        } else {
            format!("1 to {} arguments", params.len())
        };
        checker.error(
            ErrorCode::ZAP4025,
            format!("base64.{method}() takes {expected}, found {}", args.len()),
            span,
        );
    }
    for (i, arg) in args.iter().enumerate() {
        let ty = checker.infer(&arg.value);
        if let Some(param) = params.get(i) {
            if !param.accepts(arg, &ty) {
                let expected = param.description();
                let actual = if matches!(arg.value, Expr::None(_)) {
                    "None".to_string()
                } else {
                    ty.display()
                };
                checker.error(
                    ErrorCode::ZAP4024,
                    format!(
                        "base64.{method}() argument {} expects {expected}, found {actual}",
                        i + 1
                    ),
                    expr_span(&arg.value),
                );
            }
        }
    }
    Some(result)
}
