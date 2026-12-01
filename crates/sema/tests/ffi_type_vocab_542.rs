//! C FFI type vocabulary resolution (FFI-2 / #542, `docs/design/c-ffi.md` §4).
//!
//! FFI-1 (#541) parsed `extern "c":` / `link:` blocks but attached no type
//! meaning: `cptr[T]` / `cstr` / `cvoid` / `c_*` in a signature were ordinary,
//! meaningless type expressions. FFI-2 gives that vocabulary real meaning in the
//! type system:
//!   * `c_int`/`c_long`/`c_size`/`c_char` → the platform-width scalars
//!     (`int32`/`int64`/`usize`/`int8` on the supported LP64 targets);
//!   * `cptr[T]` → a raw, non-GC `T*` (a distinct `Ty::CPtr`, GC-transparent);
//!   * `cstr` → `const char*`; `cvoid` → C `void` (opaque);
//!   * the fixed-width int / float / bool mappings resolve as before.
//!
//! These host-only checks pin the FRONT-END resolution in every position — a
//! plain declaration (ordinary `def` params / returns) and inside an
//! `extern "c":` signature — plus the malformed-`cptr` diagnostic (`ZAP4098`).
//! The `@repr(c)` struct LAYOUT (field order / padding / alignment / `sizeof`) is
//! codegen and is pinned by the `repr_c_layout` golden on CI. The extern block
//! stays non-callable here (the call boundary is FFI-3 / #543); only the TYPES
//! resolve.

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

// ---- c_* platform-width aliases resolve to their fixed-width scalar ---------

#[test]
fn c_int_is_int32() {
    // `c_int` resolves to `int32`, so an `int32` value flows into a `c_int`
    // parameter and a `c_int` return widens into an `int64` binding exactly as a
    // plain `int32` does (signed-tower widening).
    assert_ok(
        "def ffi_int(c_int n) -> c_int:\n    return n\n\
         def main():\n    int64 r = ffi_int(int32(7))\n    print(r)\n",
    );
}

#[test]
fn c_long_is_int64() {
    assert_ok(
        "def ffi_long(c_long n) -> c_long:\n    return n\n\
         def main():\n    int64 r = ffi_long(42)\n    print(r)\n",
    );
}

#[test]
fn c_size_is_usize() {
    // `c_size` is `usize`: pointer-width unsigned, taking part in NO implicit
    // conversion, so a plain `int64` is rejected but a `usize` value flows in and
    // the result binds to a `usize`.
    assert_ok(
        "def ffi_size(c_size n) -> c_size:\n    return n\n\
         def main():\n    usize r = ffi_size(usize(3))\n    print(r)\n",
    );
}

#[test]
fn c_char_is_int8() {
    assert_ok(
        "def ffi_char(c_char c) -> c_char:\n    return c\n\
         def main():\n    int8 r = ffi_char(int8(65))\n    print(r)\n",
    );
}

// ---- cptr / cstr / cvoid resolve as a plain declaration type ---------------

#[test]
fn cptr_cstr_cvoid_resolve_in_ordinary_signatures() {
    // The raw-pointer family resolves in ordinary `def` param / return positions.
    // No value is constructed (a `cptr` value needs the FFI-3 call boundary), so
    // the bodies never operate on the pointers — resolution alone is under test.
    assert_ok(
        "def takes_ptr(cptr[int64] p):\n    print(1)\n\
         def takes_str(cstr s):\n    print(2)\n\
         def returns_voidptr(c_int n) -> cptr[cvoid]:\n    return returns_voidptr(n)\n\
         def main():\n    print(0)\n",
    );
}

#[test]
fn nested_cptr_resolves() {
    // `cptr[cptr[T]]` — a `T**` — resolves (the pointee is itself a C pointer).
    assert_ok(
        "def takes_ppi(cptr[cptr[int64]] pp):\n    print(1)\n\
         def main():\n    print(0)\n",
    );
}

#[test]
fn cptr_of_opaque_handle_is_permissive() {
    // A `cptr[T]` whose pointee `T` is an undeclared, opaque C type (the common
    // forward-declared-handle case, `cptr[PGconn]`) resolves permissively to
    // `cptr[Unknown]` — NOT an unknown-type error — so an FFI binding need not
    // first model every opaque C struct in Zap.
    assert_ok(
        "def pq_status(cptr[PGconn] conn) -> c_int:\n    return pq_status(conn)\n\
         def main():\n    print(0)\n",
    );
}

// ---- the same vocabulary inside an `extern \"c\":` signature ----------------

#[test]
fn ffi_types_resolve_inside_extern_c_signatures() {
    // Every FFI type, used inside an `extern \"c\":` signature, resolves with no
    // diagnostic. The block is non-callable (FFI-3), so the functions are not
    // bound — `main` cannot and does not call them; only the TYPES are checked.
    assert_ok(
        "extern \"c\":\n\
         \x20   def sum_of_squares(int64 n) -> int64\n\
         \x20   def c_add(c_int a, c_long b, c_size n, c_char c) -> c_int\n\
         \x20   def widths(int8 a, int16 b, uint32 c, uint64 d, float32 e, float64 f, bool g) -> int64\n\
         \x20   def pq_connect(cstr dsn) -> cptr[cvoid]\n\
         \x20   def pq_status(cptr[PGconn] conn) -> c_int\n\
         \x20   def pq_finish(cptr[PGconn] conn) -> cvoid\n\
         \x20   def deref_pp(cptr[cptr[int64]] pp) -> int64\n\
         def main():\n    print(0)\n",
    );
}

// ---- malformed cptr: ZAP4098, in both plain and extern positions -----------

#[test]
fn bare_cptr_without_pointee_is_rejected() {
    assert_code(
        "def takes(cptr p):\n    print(1)\n\
         def main():\n    print(0)\n",
        "ZAP4098",
    );
}

#[test]
fn bare_cptr_inside_extern_is_rejected() {
    assert_code(
        "extern \"c\":\n\
         \x20   def f(cptr p) -> int64\n\
         def main():\n    print(0)\n",
        "ZAP4098",
    );
}

#[test]
fn cptr_with_two_pointees_is_rejected() {
    assert_code(
        "def takes(cptr[int64, str] p):\n    print(1)\n\
         def main():\n    print(0)\n",
        "ZAP4098",
    );
}

// ---- C pointers are not GC-collection elements -----------------------------
//
// A raw C pointer in a Zap collection would sit in a traced slot and make the
// precise collector scan foreign memory, so the IR layer rejects it. (This is an
// IR-lowering rejection, not a sema one, so it is pinned by the IR tests /
// goldens rather than here; the sema vocabulary tests above stay front-end.)

// ---- @repr(c) decorator: acceptance + arg-shape (ZAP5143) ------------------

#[test]
fn repr_c_on_a_struct_is_accepted() {
    // The §3 Timespec example: a plain `struct` with `@repr(c)` is a C-ABI value
    // aggregate (no `value struct` keyword needed). It is NOT an unknown-decorator
    // error (ZAP5032), and its all-scalar fields pass the field-type policy.
    assert_ok(
        "@repr(c)\nstruct Timespec:\n    int64 tv_sec\n    int64 tv_nsec\n\
         def main():\n    auto t = Timespec(tv_sec=1, tv_nsec=2)\n    print(t.tv_sec)\n",
    );
}

#[test]
fn repr_c_flat_fields_all_c_abi_types_ok() {
    // Every flat C-ABI field kind in one struct: fixed-width ints, c_* aliases,
    // floats, bool, char, and the raw pointers cptr[T] / cstr.
    assert_ok(
        "@repr(c)\nstruct Wide:\n\
         \x20   int8 a\n    int16 b\n    int32 c\n    int64 d\n\
         \x20   uint8 e\n    uint32 f\n    uint64 g\n\
         \x20   c_int h\n    c_long i\n    c_size j\n    c_char k\n\
         \x20   float32 l\n    float64 m\n    bool n\n    char o\n\
         \x20   cptr[int64] p\n    cstr q\n    cptr[cvoid] r\n\
         def main():\n    print(0)\n",
    );
}

#[test]
fn repr_c_with_no_or_wrong_argument_is_rejected() {
    // Exactly one `c` keyword; a missing / non-`c` / keyword / extra argument is
    // ZAP5143 (`@repr(packed)` and other reprs are reserved).
    for bad in [
        "@repr()\nstruct S:\n    int64 x\n",
        "@repr(packed)\nstruct S:\n    int64 x\n",
        "@repr(c, packed)\nstruct S:\n    int64 x\n",
    ] {
        assert_code(&format!("{bad}def main():\n    print(0)\n"), "ZAP5143");
    }
}

#[test]
fn repr_c_on_a_non_struct_is_rejected() {
    // `@repr(c)` applies to a struct, not a function (ZAP5047, require_target).
    assert_code(
        "@repr(c)\ndef f():\n    print(1)\n\
         def main():\n    print(0)\n",
        "ZAP5047",
    );
}

// ---- @repr(c) field-type policy (ZAP5144) ----------------------------------

#[test]
fn repr_c_rejects_gc_reference_fields() {
    // A GC reference cannot be a C-ABI field (the aggregate must be a collector
    // leaf): str, bytes, list, dict, set, Optional each reject with ZAP5144.
    for bad_field in [
        "str s",
        "bytes b",
        "list[int64] xs",
        "dict[str, int64] d",
        "set[int64] st",
        "Optional[int64] o",
    ] {
        assert_code(
            &format!("@repr(c)\nstruct S:\n    {bad_field}\ndef main():\n    print(0)\n"),
            "ZAP5144",
        );
    }
}

#[test]
fn repr_c_rejects_cvoid_field() {
    // `cvoid` is valueless — only `cptr[cvoid]` (void*) is a field.
    assert_code(
        "@repr(c)\nstruct S:\n    cvoid v\ndef main():\n    print(0)\n",
        "ZAP5144",
    );
}

#[test]
fn repr_c_rejects_non_repr_c_struct_field() {
    // Embedding a non-@repr(c) struct (unspecified Zap layout, D-0051) in a C
    // aggregate is rejected.
    assert_code(
        "struct Plain:\n    int64 x\n\
         @repr(c)\nstruct S:\n    Plain p\ndef main():\n    print(0)\n",
        "ZAP5144",
    );
}

#[test]
fn repr_c_accepts_nested_repr_c_struct_field() {
    // A nested @repr(c) struct field is now embedded INLINE (#2224): a @repr(c)
    // member of a @repr(c) struct is a C-ABI field and is accepted.
    assert_ok(
        "@repr(c)\nstruct Inner:\n    int64 x\n    int32 y\n\
         @repr(c)\nstruct Outer:\n    Inner i\n    int64 z\n\
         def main():\n    print(0)\n",
    );
}

#[test]
fn repr_c_accepts_multi_level_nested_repr_c_fields() {
    // Multiple levels of @repr(c) nesting are all inline-embeddable (#2224).
    assert_ok(
        "@repr(c)\nstruct A:\n    int32 x\n\
         @repr(c)\nstruct B:\n    A a\n    int32 y\n\
         @repr(c)\nstruct C:\n    B b\n    int64 z\n\
         def main():\n    print(0)\n",
    );
}

#[test]
fn repr_c_nested_field_order_independent_of_declaration() {
    // The nested type may be declared AFTER its user in source: sema's field
    // policy does not require a particular declaration order (codegen builds the
    // LLVM struct types topologically). The layout contract — the nested type is
    // complete before use — is a codegen concern, not a sema rejection.
    assert_ok(
        "@repr(c)\nstruct Outer:\n    Inner i\n    int64 z\n\
         @repr(c)\nstruct Inner:\n    int64 x\n\
         def main():\n    print(0)\n",
    );
}

#[test]
fn repr_c_direct_self_containment_is_rejected() {
    // A @repr(c) struct embedding itself by value is an infinitely large
    // aggregate — rejected with ZAP5001 (mirrors the value-struct cycle check),
    // even though a plain `@repr(c) struct` is not written `value struct`.
    assert_code(
        "@repr(c)\nstruct Node:\n    int64 v\n    Node next\ndef main():\n    print(0)\n",
        "ZAP5001",
    );
}

#[test]
fn repr_c_indirect_self_containment_is_rejected() {
    // A by-value cycle THROUGH another @repr(c) struct is also an infinite
    // aggregate: A embeds B embeds A. Rejected with ZAP5001.
    assert_code(
        "@repr(c)\nstruct A:\n    B b\n\
         @repr(c)\nstruct B:\n    A a\ndef main():\n    print(0)\n",
        "ZAP5001",
    );
}

#[test]
fn repr_c_recursive_via_cptr_is_fine() {
    // A recursive @repr(c) type is valid when the back-edge is a POINTER
    // (`cptr[Node]`) rather than an inline value field — the usual C linked-list
    // shape. No cycle, no rejection.
    assert_ok(
        "@repr(c)\nstruct Node:\n    int64 v\n    cptr[Node] next\n\
         def main():\n    print(0)\n",
    );
}

#[test]
fn repr_c_bad_cptr_field_still_reports_arity() {
    // A malformed `cptr` field reports ZAP4098 (arity), orthogonal to the
    // field-type policy — the pointee is unknown but the field kind is a pointer.
    assert_code(
        "@repr(c)\nstruct S:\n    cptr p\ndef main():\n    print(0)\n",
        "ZAP4098",
    );
}

#[test]
fn repr_c_value_struct_with_bitfields_ok() {
    // Bitfields on a `@repr(c) value struct` reuse the I#173 C-bitfield machinery
    // unchanged (a single packed backing integer); `@repr(c)` adds the C-ABI
    // marker. The fields' int base types satisfy the field-type policy.
    assert_ok(
        "@repr(c)\nvalue struct Flags:\n    uint8 lo : 3\n    uint8 hi : 5\n\
         def main():\n    auto f = Flags(lo=uint8(1), hi=uint8(2))\n    print(f.lo)\n",
    );
}
