//! #2507 — a bare `None` passed to an `Optional[K]` parameter of an operator
//! dunder through the index / membership rewrite (`m[None]`, `m[None] = v`,
//! `m[k] = None`, `m[None] += 1`, `del m[None]`, `None in m`, Counter
//! `c[None] += 1`) passed sema, then failed in lowering with an unlocated
//! "this expression is not supported by codegen yet". The operand is lowered
//! before the dunder call, so it now takes the dunder's parameter type as its
//! context, as `d[None]` does for a built-in dict.
//!
//! Host-only (no LLVM). The golden `concurrent_pr7_2068` (case
//! `dunder_none_index_2507`) runs them.

use zapc_ir::{lower_module, Module};
use zapc_syntax::parser::parse_str;

fn lower_ok(src: &str) -> Module {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
    let (module, errs) = lower_module(&ast);
    assert!(errs.is_empty(), "lower errors: {errs:?}");
    module
}

const M: &str = "struct M:\n    dict[Optional[int64], int64] d\n\n    \
def __getitem__(self, Optional[int64] k) -> int64:\n        return self.d.get(k, -1)\n\n    \
def __setitem__(self, Optional[int64] k, Optional[int64] v):\n        self.d[k] = 1\n\n    \
def __delitem__(self, Optional[int64] k):\n        del self.d[k]\n\n    \
def __contains__(self, Optional[int64] k) -> bool:\n        return k in self.d\n\n";

fn with_main(body: &str) -> String {
    format!("{M}def main():\n    M m = M(d={{}})\n{body}\n")
}

#[test]
fn issue_repro_lowers() {
    lower_ok(
        "import collections\n\nstruct M:\n    def __getitem__(self, Optional[int64] k) -> int64:\n        \
         return 1\n\ndef main():\n    M m = M()\n    print(m[None])\n    \
         collections.Counter[Optional[int64]] c = collections.Counter[Optional[int64]]()\n    \
         c[None] += 1\n",
    );
}

#[test]
fn getitem_none() {
    lower_ok(&with_main("    print(m[None])"));
}

#[test]
fn setitem_none_key_and_none_value() {
    lower_ok(&with_main(
        "    m[None] = 1\n    m[2] = None\n    m[None] = None",
    ));
}

#[test]
fn aug_index_none() {
    lower_ok(&with_main("    m[None] += 10"));
}

#[test]
fn delitem_none() {
    lower_ok(&with_main("    del m[None]"));
}

#[test]
fn contains_none() {
    lower_ok(&with_main("    print(None in m, None not in m)"));
}

#[test]
fn bare_key_still_lifts() {
    // #2496 behaviour is unchanged: a bare `K` is wrapped in `Some`.
    lower_ok(&with_main(
        "    m[2] = 3\n    print(m[2], 2 in m)\n    m[2] += 1\n    del m[2]",
    ));
}

#[test]
fn counter_of_optional_keys() {
    lower_ok(
        "import collections\n\ndef main():\n    \
         collections.Counter[Optional[str]] c = collections.Counter[Optional[str]]()\n    \
         c[None] += 1\n    c[\"a\"] += 2\n    print(c[None], c[\"a\"], None in c)\n",
    );
}

#[test]
fn defaultdict_of_optional_keys() {
    lower_ok(
        "import collections\n\ndef zero() -> int64:\n    return 0\n\ndef main():\n    \
         collections.defaultdict[Optional[int64], int64] d = collections.defaultdict(zero)\n    \
         d[None] += 1\n    print(d[None])\n",
    );
}
