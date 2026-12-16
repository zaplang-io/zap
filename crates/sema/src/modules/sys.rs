//! `sys` module — sema facet (ticket #97, D-0056).

use zapc_syntax::ast::Arg;
use zapc_syntax::span::Span;

use super::{expect_argc, expect_typed_args, expect_typed_choices, ModuleCheck};
use crate::{Checker, Ty};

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
        // #1805 / #1811: stream OBJECTS, not raw `bytes` handles. stdin is a
        // `LineReader` (iterable, `read` / `readline`); stdout / stderr are
        // `StdStream`s (`write` / `flush` / `fileno`, a TextWriter).
        "stdin" => Ty::Named("LineReader".to_string(), vec![]),
        "stdout" | "stderr" => Ty::Named("StdStream".to_string(), vec![]),
        _ => return None,
    })
}

fn check(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Option<Ty> {
    // #1805: the `sys._*` entry points behind the prelude `StdStream` take the
    // raw `io.StdHandle` and are prelude-only.
    if method.starts_with('_') && !checker.in_internal_fn {
        return None;
    }
    let std = Ty::IoHandle(zapc_sema_types::IoHandleKind::Std);
    let stream = Ty::Named("StdStream".to_string(), vec![]);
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
                &[std::slice::from_ref(&stream), &[Ty::Str, Ty::Bytes]],
                span,
            );
            Ty::Int64
        }
        "flush" => {
            expect_typed_args(
                checker,
                "sys",
                method,
                args,
                1,
                std::slice::from_ref(&stream),
                span,
            );
            Ty::Unit
        }
        // Prelude-only StdStream delegates (#1811).
        "_write" => {
            expect_typed_choices(
                checker,
                "sys",
                method,
                args,
                2,
                &[std::slice::from_ref(&std), &[Ty::Str, Ty::Bytes]],
                span,
            );
            Ty::Int64
        }
        "_flush" => {
            expect_typed_args(
                checker,
                "sys",
                method,
                args,
                1,
                std::slice::from_ref(&std),
                span,
            );
            Ty::Unit
        }
        "_fileno" => {
            expect_typed_args(
                checker,
                "sys",
                method,
                args,
                1,
                std::slice::from_ref(&std),
                span,
            );
            Ty::Int64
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
            expect_typed_args(checker, "sys", method, args, 0, &[Ty::Str], span);
            Ty::Str
        }
        _ => return None,
    })
}
