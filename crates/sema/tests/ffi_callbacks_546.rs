//! C FFI callbacks front-end checks (FFI-6 / #546, `docs/design/c-ffi.md` §6):
//! the `cfn[(A,B)->R]` C function-pointer type, its coercion from a bare
//! top-level `def`, an `extern` name, and — since FFI-6a (#2259) — a matching
//! `lambda` / local `fn(...)->...` value, the `ffi.from_handle(userdata)` userdata
//! recovery, and the diagnostics ZAP5160/ZAP5161/ZAP5162.
//!
//! These are host-only front-end checks (types + diagnostics + the `cfn`/`Func`
//! disjointness, exercised through source here and directly in `zapc_sema_types`'
//! `cfn_is_strictly_disjoint_from_a_fn_value`). The reverse-boundary GC behaviour
//! (register a C-spawned thread, run the callback, unregister at thread exit) is
//! runtime + codegen, pinned by the `tests/golden/ffi_cb*` goldens under both
//! collectors + ASan on CI.

use zapc_sema::check_str;

#[track_caller]
fn sema_errors(src: &str) -> Vec<(String, String)> {
    let (terrs, perrs, lerrs) = check_str(src);
    assert!(lerrs.is_empty(), "unexpected lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "unexpected parse errors: {perrs:?}");
    terrs
        .into_iter()
        .map(|e| (e.code.to_string(), e.message))
        .collect()
}

#[track_caller]
fn assert_ok(src: &str) {
    let errs = sema_errors(src);
    assert!(errs.is_empty(), "expected no sema errors, got: {errs:?}");
}

#[track_caller]
fn assert_code(src: &str, code: &str) {
    let errs = sema_errors(src);
    assert!(
        errs.iter().any(|(c, _)| c == code),
        "expected a {code} error, got: {errs:?}"
    );
}

#[track_caller]
fn assert_no_code(src: &str, code: &str) {
    let errs = sema_errors(src);
    assert!(
        !errs.iter().any(|(c, _)| c == code),
        "expected NO {code} error, got: {errs:?}"
    );
}

// A C library that stores a single-arg callback, plus one with a `void*`
// userdata, and an `extern "c"` function usable as a `cfn` itself (its address is
// already C-ABI). `on_tick` / `on_event` are matching Zap callbacks.
const EXTERN: &str = "\
extern \"c\":\n\
\x20   def set_cb(cfn[(c_int) -> c_int] cb) -> cvoid\n\
\x20   def install(cfn[(c_int, cptr[cvoid]) -> c_int] cb, cptr[cvoid] ud) -> cvoid\n\
\x20   def c_cb(c_int n) -> c_int\n";

// ---- the `cfn` type + bare-def coercion ------------------------------------

#[test]
fn bare_top_level_def_coerces_to_a_cfn() {
    assert_ok(&format!(
        "{EXTERN}def on_tick(c_int n) -> c_int:\n    return n + 1\n\
         def main():\n    set_cb(on_tick)\n"
    ));
}

#[test]
fn an_extern_c_function_coerces_to_a_cfn() {
    // A C function's own address is already a C-ABI code pointer (no trampoline).
    assert_ok(&format!("{EXTERN}def main():\n    set_cb(c_cb)\n"));
}

#[test]
fn a_matching_lambda_coerces_to_a_cfn() {
    // FFI-6a (#2259): a `lambda` whose arity matches the `cfn` callback coerces —
    // its captured environment is carried across the boundary through a rooted
    // handle (lowering's per-site thunk), so no ZAP5160/5161.
    assert_ok(&format!(
        "{EXTERN}def main():\n    set_cb(lambda n: n + 1)\n"
    ));
}

#[test]
fn a_capturing_lambda_coerces_to_a_cfn() {
    // The crux of FFI-6a: a lambda that CAPTURES a free variable still coerces —
    // the capture rides the rooted closure record across the boundary.
    assert_ok(&format!(
        "{EXTERN}def main():\n    c_int base = 100\n    set_cb(lambda n: n + base)\n"
    ));
}

#[test]
fn a_lambda_with_wrong_arity_is_rejected() {
    // A `cfn` coercion is exact (the synthesized thunk has a fixed C ABI): a lambda
    // of the wrong arity is ZAP5161, like a mismatched bare `def`.
    assert_code(
        &format!("{EXTERN}def main():\n    set_cb(lambda a, b: a + b)\n"),
        "ZAP5161",
    );
}

#[test]
fn a_matching_local_fn_value_coerces_to_a_cfn() {
    // FFI-6a (#2259): a LOCAL binding that holds a first-class function value
    // (`Ty::Func`) of a matching signature coerces — rooted and carried like a
    // lambda. The `cfn`/`Func` type disjointness is preserved (C receives the
    // thunk's bare address, never the closure record), but a matching fn VALUE is
    // now an admissible SOURCE for that coercion.
    assert_ok(&format!(
        "{EXTERN}def on_tick(c_int n) -> c_int:\n    return n\n\
         def main():\n    auto f = on_tick\n    set_cb(f)\n"
    ));
}

#[test]
fn a_local_fn_value_with_a_mismatched_signature_is_rejected() {
    // A local fn value whose signature does not match the `cfn` target is ZAP5161
    // (exact-match, fixed C ABI) — the fn-value source does not relax exactness.
    assert_code(
        &format!(
            "{EXTERN}def two(c_int a, c_int b) -> c_int:\n    return a\n\
             def main():\n    auto f = two\n    set_cb(f)\n"
        ),
        "ZAP5161",
    );
}

#[test]
fn a_local_non_function_value_is_rejected_as_a_cfn() {
    // A local that is not a function value at all cannot become a `cfn` — ZAP5160.
    assert_code(
        &format!("{EXTERN}def main():\n    c_int x = 7\n    set_cb(x)\n"),
        "ZAP5160",
    );
}

#[test]
fn a_non_name_expression_is_rejected_as_a_cfn() {
    assert_code(&format!("{EXTERN}def main():\n    set_cb(0)\n"), "ZAP5160");
}

#[test]
fn a_def_whose_signature_mismatches_the_cfn_is_rejected() {
    // Arity / parameter type / return type must match exactly (fixed C ABI).
    assert_code(
        &format!(
            "{EXTERN}def two(c_int a, c_int b) -> c_int:\n    return a\n\
             def main():\n    set_cb(two)\n"
        ),
        "ZAP5161",
    );
    assert_code(
        &format!(
            "{EXTERN}def wrongp(cptr[cvoid] p) -> c_int:\n    return 0\n\
             def main():\n    set_cb(wrongp)\n"
        ),
        "ZAP5161",
    );
}

#[test]
fn a_malformed_cfn_type_is_rejected() {
    // `cfn` needs exactly one function-signature argument.
    assert_code(
        "extern \"c\":\n    def bad(cfn[c_int] cb) -> cvoid\n",
        "ZAP5161",
    );
    assert_code("extern \"c\":\n    def bad(cfn cb) -> cvoid\n", "ZAP5161");
}

#[test]
fn a_cfn_callback_with_a_non_c_abi_signature_is_rejected() {
    // A callback invoked with the C ABI may not carry a GC value in its signature.
    assert_code(
        "extern \"c\":\n    def reg(cfn[(str) -> c_int] cb) -> cvoid\n",
        "ZAP5161",
    );
    assert_code(
        "extern \"c\":\n    def reg(cfn[(c_int) -> str] cb) -> cvoid\n",
        "ZAP5161",
    );
}

#[test]
fn a_cfn_may_be_an_extern_return_type() {
    // A C API handing a function pointer back is a `cfn` return.
    assert_ok("extern \"c\":\n    def get_cb() -> cfn[(c_int) -> c_int]\n");
}

#[test]
fn a_void_returning_cfn_is_accepted() {
    assert_ok(
        "extern \"c\":\n    def reg(cfn[(c_int) -> void] cb) -> cvoid\n\
         def on_v(c_int n):\n    return\n\
         def main():\n    reg(on_v)\n",
    );
}

// ---- ffi.from_handle (userdata recovery) -----------------------------------

#[test]
fn from_handle_recovers_a_rooted_object() {
    // The callback receives the userdata as an int64 token and recovers the rooted
    // object, typed by its binding annotation.
    assert_ok(&format!(
        "{EXTERN}struct Box:\n    int64 v\n\
         def on_event(int64 tok) -> int64:\n\
         \x20   Box b = ffi.from_handle(tok)\n    return b.v\n"
    ));
}

#[test]
fn from_handle_recovers_from_a_live_handle_id() {
    // End to end in ordinary code: root, hand the id as the token, recover.
    assert_ok(
        "struct Box:\n    int64 v\n\
         def main():\n    Box bx = Box(7)\n    auto h = ffi.root(bx)\n\
         \x20   Box b = ffi.from_handle(h._id)\n    h.release()\n",
    );
}

#[test]
fn from_handle_wrong_arity_is_rejected() {
    assert_code("def main():\n    auto x = ffi.from_handle()\n", "ZAP5162");
    assert_code(
        "def main():\n    auto x = ffi.from_handle(1, 2)\n",
        "ZAP5162",
    );
}

#[test]
fn from_handle_rejects_a_non_integer_token() {
    assert_code(
        "def main():\n    auto x = ffi.from_handle(\"not a token\")\n",
        "ZAP5162",
    );
    assert_code(
        "def main():\n    auto p = ffi.to_cstr(\"a\")\n    auto x = ffi.from_handle(p)\n",
        "ZAP5162",
    );
}

// ---- the coercion does not leak into non-cfn parameters --------------------

#[test]
fn a_bare_def_to_a_plain_cptr_param_does_not_become_a_cfn_error() {
    // A non-`cfn` `cptr` parameter is unaffected by the `cfn` coercion rule — the
    // only new diagnostics (ZAP5160/5161) are scoped to `cfn` parameters.
    assert_no_code(
        &format!(
            "{EXTERN}def on_tick(c_int n) -> c_int:\n    return n\n\
             def main():\n    set_cb(on_tick)\n"
        ),
        "ZAP4021",
    );
}

// ---- a `cfn` is a legal `@repr(c)` field (FFI-10a / #2273) -----------------

#[test]
fn cfn_is_a_legal_repr_c_field() {
    // A C struct that stores a callback slot — e.g. an allocator hook table —
    // binds to a `@repr(c)` struct with a `cfn` field (pointer-width, GC-free).
    assert_ok(
        "@repr(c)\nstruct Hooks:\n    cfn[(cptr[cvoid], c_size) -> cptr[cvoid]] alloc\n    \
         cfn[(cptr[cvoid]) -> void] free\n    c_int flags\n\
         def main():\n    print(1)\n",
    );
}

#[test]
fn a_cfn_repr_c_field_still_enforces_c_abi_inner_signature() {
    // The callback's own signature is invoked with the C ABI, so a GC value in
    // it is rejected in a field position exactly as in an extern signature.
    assert_code(
        "@repr(c)\nstruct Bad:\n    cfn[(str) -> void] cb\n\
         def main():\n    print(1)\n",
        "ZAP5161",
    );
}
