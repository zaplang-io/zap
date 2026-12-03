//! Operator-dunder overloading by operand type + `abs`/`divmod`/`sum` struct
//! dispatch — AST→ZIR lowering slice (#2270).
//!
//! Host-only (no LLVM): `lower_module` runs mono + lowering, so this catches a
//! dispatch gap, a missing overload symbol, or a duplicate-symbol collision (two
//! same-named operator dunders must lower to DISTINCT function symbols, else
//! codegen emits two functions with one name). The runtime *values* — that the
//! right overload is actually called and returns the right result — are pinned
//! by the CPython-differential golden `tests/diff/operator_overload.zap` (run in
//! the LLVM `full`/`arm64` CI jobs).

use zapc_ir::ir::Inst;
use zapc_ir::lower_module;
use zapc_syntax::parser::parse_str;

/// A `Q` with the full overload set (mirrors the sema test's fixture).
const Q: &str = "\
struct Q:\n\
\x20   int64 n\n\
\x20   def __mul__(self, int64 k) -> Q:\n        return Q(n=self.n * k)\n\
\x20   def __mul__(self, float64 k) -> Q:\n        return Q(n=self.n)\n\
\x20   def __rmul__(self, int64 k) -> Q:\n        return Q(n=self.n * k)\n\
\x20   def __truediv__(self, int64 k) -> Q:\n        return Q(n=self.n // k)\n\
\x20   def __truediv__(self, Q other) -> float64:\n        return 1.0\n\
\x20   def __floordiv__(self, int64 k) -> Q:\n        return Q(n=self.n // k)\n\
\x20   def __floordiv__(self, Q other) -> int64:\n        return 0\n\
\x20   def __mod__(self, Q other) -> Q:\n        return Q(n=0)\n\
\x20   def __abs__(self) -> Q:\n        return Q(n=self.n)\n\
\x20   def __divmod__(self, Q other) -> (int64, int64):\n        return (0, 0)\n\
\x20   def __add__(self, Q other) -> Q:\n        return Q(n=self.n + other.n)\n";

#[track_caller]
fn lower_ok(src: &str) -> zapc_ir::Module {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
    let (module, errs) = lower_module(&ast);
    assert!(errs.is_empty(), "lower errors: {errs:?}");
    module
}

#[track_caller]
fn lower_err_contains(src: &str, needle: &str) {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
    let (_m, errs) = lower_module(&ast);
    assert!(!errs.is_empty(), "expected a lowering error, got none");
    let joined = errs
        .iter()
        .map(|e| format!("{e:?}"))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        joined.contains(needle),
        "expected a lowering error containing {needle:?}, got:\n{joined}"
    );
}

fn prog(body: &str) -> String {
    format!("{Q}\ndef main():\n{body}\n")
}

/// Whether any function in the module calls (or invokes) the symbol `sym` —
/// proves the builtin actually dispatched to the struct dunder rather than
/// silently reinterpreting the struct pointer as an integer.
fn calls_symbol(m: &zapc_ir::Module, sym: &str) -> bool {
    m.funcs.iter().any(|f| {
        f.blocks.iter().any(|b| {
            b.insts.iter().any(
                |i| matches!(i, Inst::Call { func, .. } | Inst::Invoke { func, .. } if func == sym),
            )
        })
    })
}

/// Every emitted function symbol must be unique — an overloaded operator dunder
/// that collided on one mangled name would surface as a duplicate here (and as
/// an LLVM "redefinition" in CI).
#[track_caller]
fn assert_unique_symbols(m: &zapc_ir::Module) {
    let mut names: Vec<&str> = m.funcs.iter().map(|f| f.name.as_str()).collect();
    names.sort_unstable();
    let before = names.len();
    names.dedup();
    assert_eq!(
        before,
        names.len(),
        "duplicate function symbols emitted (an operator overload collided on one name)"
    );
}

#[test]
fn overloaded_dunders_lower_to_distinct_symbols() {
    // The two `__mul__`, two `__truediv__`, two `__floordiv__` each lower to
    // distinct function symbols — no collision.
    let m = lower_ok(&prog(
        "    auto q = Q(n=10)\n\
         \x20   Q a = q * 2\n\
         \x20   Q b = q * 2.0\n\
         \x20   Q c = q / 2\n\
         \x20   float64 r = q / q\n\
         \x20   Q g = q // 2\n\
         \x20   int64 h = q // q\n\
         \x20   print(a.n + b.n + c.n + g.n + h)\n\
         \x20   print(r)\n",
    ));
    assert_unique_symbols(&m);
    let syms: Vec<&str> = m.funcs.iter().map(|f| f.name.as_str()).collect();
    // The base (first-declared) overload keeps the clean mangled name; each
    // additional overload gets a distinct `$ov{k}` symbol.
    assert!(
        syms.contains(&"Q____mul__"),
        "base __mul__ symbol missing: {syms:?}"
    );
    assert!(
        syms.iter().any(|s| s.starts_with("Q____mul__$ov")),
        "overload __mul__ symbol missing: {syms:?}"
    );
    assert!(
        syms.iter().any(|s| s.starts_with("Q____truediv__$ov")),
        "overload __truediv__ symbol missing: {syms:?}"
    );
    assert!(
        syms.iter().any(|s| s.starts_with("Q____floordiv__$ov")),
        "overload __floordiv__ symbol missing: {syms:?}"
    );
}

#[test]
fn struct_div_and_shift_by_literal_dispatch_to_the_dunder() {
    // Regression: a struct `/`/`<<`/`>>` by a *literal* right operand must reach
    // `struct_binop` and call the dunder — not the scalar `Div`/`Shl`/`Shr`
    // fast path, which would `as_f64`/`coerce` the struct POINTER as a number
    // (`q / 2` reinterpreting the Q as a float). `q / 2` has a nonzero-literal
    // divisor and `q << 1` a safe-shift literal, exactly the forms those fast
    // paths capture.
    let m = lower_ok(&prog(
        "    auto q = Q(n=10)\n    Q c = q / 2\n    print(c.n)\n",
    ));
    assert!(
        calls_symbol(&m, "Q____truediv__"),
        "q / <literal> must call Q.__truediv__, not the scalar float-division fast path"
    );
    let src = "\
struct S:\n\
\x20   int64 n\n\
\x20   def __lshift__(self, int64 k) -> S:\n        return S(n=self.n * k)\n\
\ndef main():\n    auto s = S(n=3)\n    S t = s << 1\n    print(t.n)\n";
    let m = lower_ok(src);
    assert!(
        calls_symbol(&m, "S____lshift__"),
        "s << <literal> must call S.__lshift__, not the scalar shift fast path"
    );
}

#[test]
fn reflected_rmul_lowers() {
    lower_ok(&prog(
        "    auto q = Q(n=10)\n    Q a = 2 * q\n    print(a.n)\n",
    ));
}

#[test]
fn no_overload_accepts_operand_is_a_clean_error() {
    // `q * q`: neither `__mul__` overload accepts a Q, and there is no
    // `__rmul__(Q)` — a clean lowering error, never a panic or a silent
    // reinterpret.
    lower_err_contains(
        &prog("    auto q = Q(n=10)\n    auto bad = q * q\n    print(bad.n)\n"),
        "does not support operator",
    );
}

#[test]
fn abs_dispatches_to_abs_dunder() {
    let m = lower_ok(&prog(
        "    auto q = Q(n=-5)\n    Q a = abs(q)\n    print(a.n)\n",
    ));
    assert!(
        calls_symbol(&m, "Q____abs__"),
        "abs(q) must call Q.__abs__, not reinterpret the struct as an int"
    );
}

#[test]
fn divmod_dispatches_to_divmod_dunder() {
    let m = lower_ok(&prog(
        "    auto q = Q(n=10)\n    (int64, int64) dm = divmod(q, q)\n    print(dm[0] + dm[1])\n",
    ));
    assert!(
        calls_symbol(&m, "Q____divmod__"),
        "divmod(q, q) must call Q.__divmod__"
    );
}

#[test]
fn divmod_via_floordiv_and_mod_fallback_dispatches() {
    // A struct with no `__divmod__` but with `__floordiv__` + `__mod__` lowers
    // `divmod` to a call of each.
    let src = "\
struct R:\n\
\x20   int64 n\n\
\x20   def __floordiv__(self, int64 k) -> int64:\n        return self.n // k\n\
\x20   def __mod__(self, int64 k) -> int64:\n        return self.n % k\n\
\ndef main():\n    auto r = R(n=17)\n    (int64, int64) dm = divmod(r, 5)\n    print(dm[0] + dm[1])\n";
    let m = lower_ok(src);
    assert!(
        calls_symbol(&m, "R____floordiv__"),
        "divmod -> __floordiv__"
    );
    assert!(calls_symbol(&m, "R____mod__"), "divmod -> __mod__");
}

#[test]
fn sum_dispatches_to_add_dunder() {
    // sum with a start, without a start, and over an empty list with a start —
    // each accumulates via `__add__`.
    let m = lower_ok(&prog(
        "    list[Q] xs = [Q(n=1), Q(n=2), Q(n=3)]\n    Q s = sum(xs, Q(n=0))\n    print(s.n)\n",
    ));
    assert!(calls_symbol(&m, "Q____add__"), "sum(xs, start) -> __add__");
    let m = lower_ok(&prog(
        "    list[Q] xs = [Q(n=1), Q(n=2), Q(n=3)]\n    Q s = sum(xs)\n    print(s.n)\n",
    ));
    assert!(calls_symbol(&m, "Q____add__"), "sum(xs) -> __add__");
    let m = lower_ok(&prog(
        "    list[Q] xs = []\n    Q s = sum(xs, Q(n=7))\n    print(s.n)\n",
    ));
    assert!(
        calls_symbol(&m, "Q____add__"),
        "sum(empty, start) still lowers the __add__ accumulation loop"
    );
}
