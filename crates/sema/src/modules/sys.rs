//! `sys` module — sema facet (ticket #97, D-0056).

use zapc_diag::ErrorCode;
use zapc_syntax::ast::Arg;
use zapc_syntax::span::Span;

use super::{expect_argc, expect_argc_range, expect_typed_args, expect_typed_choices, ModuleCheck};
use crate::{assignable, expr_span, Checker, Ty};

pub(super) const MODULE: ModuleCheck = ModuleCheck { name: "sys", check };

pub(super) const MODULE_CONST: super::ModuleConst = super::ModuleConst {
    name: "sys",
    const_ty: attribute,
};

pub(crate) fn attribute(name: &str) -> Option<Ty> {
    Some(match name {
        "argv" => Ty::List(Box::new(Ty::Str)),
        "platform" | "byteorder" | "version" | "executable" => Ty::Str,
        "maxsize" | "maxunicode" => Ty::Int64,
        "version_info" => Ty::Tuple(vec![Ty::Int64, Ty::Int64, Ty::Int64, Ty::Str, Ty::Int64]),
        "stdin" | "stdout" | "stderr" => Ty::Bytes,
        _ => return None,
    })
}

fn check(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Option<Ty> {
    Some(match method {
        "argv" | "platform" | "stdin" | "stdout" | "stderr" => {
            expect_argc(checker, "sys", method, args, 0, span);
            return attribute(method);
        }
        "exit" => {
            if matches!(args, [arg] if matches!(arg.value, zapc_syntax::ast::Expr::None(_))) {
                return Some(Ty::Unit);
            }
            expect_typed_choices(
                checker,
                "sys",
                method,
                args,
                0,
                &[&[
                    Ty::Str,
                    Ty::Int64,
                    Ty::Int32,
                    Ty::Int16,
                    Ty::Int8,
                    Ty::Uint32,
                    Ty::Uint16,
                    Ty::Uint8,
                    Ty::Bool,
                ]],
                span,
            );
            Ty::Unit
        }
        // Standard stream fds (0/1/2); lowered as constants.
        "stdin_fd" | "stdout_fd" | "stderr_fd" => {
            expect_argc(checker, "sys", method, args, 0, span);
            Ty::Int64
        }
        // sys.write(stream, data) -> int64: bytes written to a writer stream.
        "write" => {
            expect_typed_choices(
                checker,
                "sys",
                method,
                args,
                2,
                &[&[Ty::Bytes], &[Ty::Str, Ty::Bytes]],
                span,
            );
            Ty::Int64
        }
        "flush" => {
            expect_typed_args(checker, "sys", method, args, 1, &[Ty::Bytes], span);
            Ty::Unit
        }
        // CPU-feature introspection (#943, epic #139). Read-only, keyed by stable
        // documented NAMES — the internal bit taxonomy and dispatch stay hidden
        // (#920 c4). `cpu_has(name)` is false for an unknown or arch-foreign name.
        "cpu_has" => {
            expect_typed_args(checker, "sys", method, args, 1, &[Ty::Str], span);
            Ty::Bool
        }
        "cpu_source" => {
            expect_argc(checker, "sys", method, args, 0, span);
            Ty::Str
        }
        "cpu_sve_vl" => {
            expect_argc(checker, "sys", method, args, 0, span);
            Ty::Int64
        }
        // sys.getpass([prompt]) -> str (#1684): read one line from stdin with
        // terminal echo suppressed. The optional prompt (default "Password: ",
        // filled by the lowerer) is a str written to stderr. Raises OSError when
        // stdin is not a terminal and EOFError at end-of-input.
        "getpass" => {
            expect_argc_range(checker, "sys", method, args, 0, 1, span);
            if let Some(arg) = args.first() {
                let t = checker.infer(&arg.value);
                if !assignable(&t, &Ty::Str) {
                    checker.error(
                        ErrorCode::ZAP4024,
                        format!("sys.getpass() prompt must be a str, found {}", t.display()),
                        expr_span(&arg.value),
                    );
                }
            }
            Ty::Str
        }
        _ => return None,
    })
}
