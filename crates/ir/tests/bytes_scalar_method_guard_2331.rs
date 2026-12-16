//! #2331: a method call on a `bytes` value (and on a scalar / float value) for a
//! method the type does not define must be rejected in sema with a located
//! `ZAP4080`, not fall through to the opaque `ZAP6001: method call on a
//! non-struct value` that IR lowering raises.
//!
//! The sema half of the fix (the accept -> located-reject guard, plus the
//! `str(b, "utf-8")` guidance) lives in `crates/sema` tests. This file is the
//! lowering half of the walled garden, mirroring the `#2059` tuple-method test:
//! lowering runs on the raw AST WITHOUT sema's `TypeMap`, so it still sees the
//! bad call — assert it is a CLEAN lowering error (never a panic / OOB), and
//! that the real `bytes` methods and the blessed `str(b, enc)` decode path keep
//! lowering clean. Runs wherever `cargo test` runs (host-only, no LLVM).

use zapc_ir::lower_module;
use zapc_syntax::parser::parse_str;

/// Parse + lower `src`, asserting no lex/parse/lower errors.
#[track_caller]
fn lower_ok(src: &str) {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
    let (_m, errs) = lower_module(&ast);
    assert!(errs.is_empty(), "expected clean lowering, got: {errs:?}");
}

/// Parse + lower `src`, asserting it produces a clean lowering error whose
/// message contains `needle` (never a panic).
#[track_caller]
fn lower_err(src: &str, needle: &str) {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
    let (_m, errs) = lower_module(&ast);
    assert!(
        errs.iter().any(|e| e.message.contains(needle)),
        "expected a clean error containing {needle:?}, got {errs:?}"
    );
}

// --- bytes: an unknown method is a clean error, never a panic ----------------

#[test]
fn bytes_decode_method_is_a_clean_error() {
    // The exact repro from the issue: the Python `.decode()` habit.
    lower_err(
        "def main():\n    auto x = b\"hi\".decode()\n    print(x)\n",
        "non-struct",
    );
}

#[test]
fn bytes_every_unknown_method_is_a_clean_error() {
    // The decode / encode habits, a str-only method, and a plain typo all lower
    // to a clean error rather than detonating the struct-name lookup.
    for method in ["decode", "encode", "upper", "split", "nope"] {
        lower_err(
            &format!("def main():\n    auto z = b\"hi\".{method}()\n"),
            "non-struct",
        );
    }
}

// --- scalar / float: an unknown method is a clean error ----------------------

#[test]
fn scalar_and_float_unknown_method_is_a_clean_error() {
    for src in [
        "def main():\n    auto z = (5).bit_length()\n",
        "def main():\n    auto z = (3.5).is_integer()\n",
        "def main():\n    bool b = True\n    auto z = b.bit_count()\n",
        // `'a'` is a `str` literal in Zap; build a real `char` so this case
        // exercises the char receiver (the old `char c = 'a'` was ill-typed and
        // is now rejected at the binding by the #2467 representation check).
        "def main():\n    char c = char(97)\n    auto z = c.upper()\n",
    ] {
        lower_err(src, "non-struct");
    }
}

// --- the supported surface keeps lowering clean ------------------------------

#[test]
fn bytes_supported_methods_and_decode_path_lower() {
    // The real `bytes` methods and the blessed `str(b, "utf-8")` decode path
    // must still lower — the reject guard must not shadow them.
    lower_ok(
        "def main():\n\
        \x20   auto h = b\"hi\".hex()\n\
        \x20   auto v = b\"hi\".view()\n\
        \x20   auto s = str(b\"hi\", \"utf-8\")\n\
        \x20   print(h + s)\n",
    );
    lower_ok(
        "def main():\n\
        \x20   auto table = bytes.maketrans(b\"ab\", b\"AB\")\n\
        \x20   auto t = b\"abc\".translate(table)\n\
        \x20   print(str(t, \"utf-8\"))\n",
    );
}

#[test]
fn intrinsic_capability_dunders_lower() {
    // The capability dunders (`__hash__` / `__eq__` / `__cmp__`) are the one
    // exception the guard leaves alone — IR lowers them on an intrinsic receiver
    // (I#820), so they must keep lowering clean on both scalar and `bytes`.
    lower_ok("def main():\n    auto h = (5).__hash__()\n    print(h)\n");
    lower_ok("def main():\n    auto h = b\"hi\".__hash__()\n    print(h)\n");
}
