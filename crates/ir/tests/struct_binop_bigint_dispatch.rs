//! A struct that overloads an arithmetic operator with a `bigint` operand must
//! dispatch to its dunder, NOT be swallowed by the `bigint` numeric branch of
//! `binop` lowering.
//!
//! Regression for the miscompile exposed by the prelude `Fraction.__pow__(self,
//! bigint)` (#1838): `frac ** bigint(3)` lowered to `zap_bigint_pow(<fraction
//! struct>, <bigint>)`, reinterpreting the struct pointer as a `ZapBigInt`,
//! because the `(lt == Bigint || rt == Bigint)` branch fired before the
//! operator-overload dispatch (D-0047/#1200). The literal form `frac ** 3`
//! escaped only because an untyped int literal is not `bigint`-typed. This is a
//! host (no-LLVM) guard; the end-to-end behaviour rides the `tail_misc` golden
//! on the LLVM matrix.

use zapc_ir::{lower_module, Inst, Module};
use zapc_syntax::parser::parse_str;

fn lower_ok(src: &str) -> Module {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
    let (module, errs) = lower_module(&ast);
    assert!(errs.is_empty(), "lower errors: {errs:?}");
    module
}

/// Whether any function in the module invokes `sym` from within `caller`.
fn caller_invokes(m: &Module, caller: &str, sym: &str) -> bool {
    m.funcs.iter().filter(|f| f.name == caller).any(|f| {
        f.blocks.iter().any(|b| {
            b.insts.iter().any(
                |i| matches!(i, Inst::Call { func, .. } | Inst::Invoke { func, .. } if func == sym),
            )
        })
    })
}

/// A user struct whose `__pow__` takes a `bigint` exponent, mirroring the
/// prelude `Fraction` operator shape without needing the prelude injected.
const POW: &str = "struct P:\n    bigint v\n\n    def __pow__(self, bigint e) -> P:\n        return P(v=self.v ** e)\n\n";

#[test]
fn struct_pow_with_bigint_exponent_dispatches_to_dunder() {
    let m = lower_ok(&format!(
        "{POW}def main():\n    auto p = P(v=bigint(2))\n    auto r = p ** bigint(3)\n    print(str(r.v))\n"
    ));
    assert!(
        caller_invokes(&m, "main", "P____pow__"),
        "`P ** bigint(3)` must dispatch to P.__pow__, not the bigint numeric path"
    );
    assert!(
        !caller_invokes(&m, "main", "zap_bigint_pow"),
        "`P ** bigint(3)` must not lower to zap_bigint_pow with the struct as an operand"
    );
}

#[test]
fn struct_pow_with_int_literal_exponent_still_dispatches_to_dunder() {
    // The literal form always worked; keep it green so the fix never regresses it.
    let m = lower_ok(&format!(
        "{POW}def main():\n    auto p = P(v=bigint(2))\n    auto r = p ** 3\n    print(str(r.v))\n"
    ));
    assert!(
        caller_invokes(&m, "main", "P____pow__"),
        "`P ** 3` must dispatch to P.__pow__"
    );
}
