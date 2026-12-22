//! YAML module type checking.

use zapc_diag::ErrorCode;
use zapc_sema_types::IoHandleKind;
use zapc_syntax::ast::{Arg, Expr};
use zapc_syntax::span::Span;

use super::ModuleCheck;
use crate::{assignable, expr_span, Checker, Ty};

pub(super) const MODULE: ModuleCheck = ModuleCheck {
    name: "yaml",
    check,
};

fn json_value() -> Ty {
    Ty::Named("JsonValue".to_string(), vec![])
}

fn invalid(checker: &mut Checker, method: &str, arg: &Arg, expected: &str, actual: &Ty) {
    checker.error(
        ErrorCode::ZAP4024,
        format!(
            "yaml.{method}() expects {expected}, found {}",
            actual.display()
        ),
        expr_span(&arg.value),
    );
}

/// A native `Decimal`, or a container of them. YAML's core schema has no exact
/// decimal, and encoding one as a float would silently drop digits.
fn exact_decimal(ty: &Ty) -> Option<String> {
    match ty {
        Ty::Named(name, _) if name == "Decimal" => Some(ty.display()),
        Ty::Optional(t) | Ty::List(t) | Ty::VarTuple(t) => exact_decimal(t),
        Ty::Tuple(elems) => elems.iter().find_map(exact_decimal),
        Ty::Dict(_, v) => exact_decimal(v),
        _ => None,
    }
}

fn check(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Option<Ty> {
    if method.starts_with('_') && !checker.in_internal_fn {
        return None;
    }
    match method {
        "load" | "safe_load" | "load_all" | "safe_load_all" => {
            if let [source] = args {
                let ty = checker.infer(&source.value);
                if !matches!(
                    &ty,
                    Ty::Str | Ty::Bytes | Ty::Unknown | Ty::IoHandle(IoHandleKind::Reader)
                ) && !matches!(&ty, Ty::Named(name, _) if matches!(
                    name.as_str(), "File" | "TempFile" | "LineReader" | "StringIO" | "BytesIO"
                )) {
                    invalid(
                        checker,
                        method,
                        source,
                        "YAML text, bytes or a readable stream",
                        &ty,
                    );
                }
            } else {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!("yaml.{method}() requires a stream"),
                    span,
                );
            }
            if method.ends_with("_all") {
                Some(Ty::List(Box::new(json_value())))
            } else {
                Some(json_value())
            }
        }
        "dump" | "safe_dump" | "dump_all" | "safe_dump_all" => {
            let [data, ..] = args else {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!("yaml.{method}() requires data"),
                    span,
                );
                return Some(Ty::Str);
            };
            let all = method.ends_with("_all");
            if all || !matches!(data.value, Expr::None(_)) {
                let expected = Ty::List(Box::new(json_value()));
                let ty = checker.infer(&data.value);
                if all {
                    if !assignable(&ty, &expected) {
                        invalid(checker, method, data, "list[JsonValue]", &ty);
                    }
                } else if let Some(kind) =
                    super::json::unsupported_value(checker, &ty).or_else(|| exact_decimal(&ty))
                {
                    checker.error(
                        ErrorCode::ZAP4024,
                        format!("yaml.{method}() cannot encode {kind}"),
                        expr_span(&data.value),
                    );
                }
            }
            let has_stream = args
                .get(1)
                .is_some_and(|a| !matches!(a.value, Expr::None(_)));
            if has_stream {
                let stream = &args[1];
                let ty = checker.infer(&stream.value);
                if !matches!(&ty, Ty::Unknown)
                    && !matches!(&ty, Ty::Named(name, _) if matches!(
                        name.as_str(), "File" | "TempFile" | "Writer" | "StringIO" | "BytesIO"
                    ))
                {
                    invalid(checker, method, stream, "a writable stream", &ty);
                }
            }
            for (i, arg) in args.iter().enumerate().skip(2) {
                let expected = if i == 4 || i == 5 {
                    Ty::Int64
                } else {
                    Ty::Bool
                };
                let ty = checker.infer(&arg.value);
                if !assignable(&ty, &expected) {
                    invalid(checker, method, arg, &expected.display(), &ty);
                }
            }
            Some(if has_stream { Ty::Unit } else { Ty::Str })
        }
        "_lex" => Some(Ty::Bytes),
        "_quote" => Some(Ty::Str),
        _ => None,
    }
}
