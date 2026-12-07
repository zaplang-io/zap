//! `uuid` module — sema shape/arity/type checks (#975, D-0232/D-0233;
//! Python-parity epic #1958: #1953/#1954/#1955/#1956/#1957).
//!
//! Exhaustive host-only type-checking for the UUID surface: the generators, the
//! constructors and `parse` return the prelude `Uuid` value struct; the
//! accessors have both attribute spelling (`u.hex`) and method spelling
//! (`u.hex()`); `version` is `Optional[int64]`, `variant` is `str`, `int` is
//! `bigint`, `fields` is a 6-tuple; the module constants (`uuid.NAMESPACE_DNS`,
//! `uuid.NIL`, `uuid.MAX`, `uuid.RFC_4122`, …) are bare attribute values;
//! `Uuid` is ordered and hashable; `u.raw` is read-only; and the internal
//! `uuid._*` helpers are not user-callable. No LLVM.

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
        "expected a {code} error, got: {errs:?}",
    );
}

fn prog(body: &str) -> String {
    format!("def f():\n{body}\n")
}

// ---------------------------------------------------------------------------
// Return types — generators / constructors / parse / constants -> Uuid.
// ---------------------------------------------------------------------------

#[test]
fn generators_return_uuid() {
    assert_ok(&prog("    Uuid u = uuid.uuid4()\n"));
    assert_ok(&prog("    Uuid u = uuid.uuid7()\n"));
    assert_ok(&prog("    Uuid u = uuid.uuid1()\n"));
    assert_ok(&prog("    Uuid u = uuid.uuid6()\n"));
    assert_ok(&prog("    Uuid u = uuid.uuid8()\n"));
    assert_ok(&prog("    Uuid u = uuid.nil()\n"));
    assert_ok(&prog("    Uuid u = uuid.max()\n"));
}

#[test]
fn uuid1_and_uuid6_take_optional_node_and_clock_seq() {
    assert_ok(&prog("    Uuid u = uuid.uuid1(1, 2)\n"));
    assert_ok(&prog("    Uuid u = uuid.uuid1(node=1)\n"));
    assert_ok(&prog("    Uuid u = uuid.uuid1(clock_seq=2)\n"));
    assert_ok(&prog("    Uuid u = uuid.uuid1(node=1, clock_seq=2)\n"));
    assert_ok(&prog("    Uuid u = uuid.uuid6(1, 2)\n"));
    assert_ok(&prog("    Uuid u = uuid.uuid6(clock_seq=2)\n"));
    // Too many / wrong type.
    assert_code(&prog("    auto u = uuid.uuid1(1, 2, 3)\n"), "ZAP4025");
    assert_code(&prog("    auto u = uuid.uuid1(\"x\")\n"), "ZAP4024");
}

#[test]
fn uuid8_takes_three_optional_fields() {
    assert_ok(&prog("    Uuid u = uuid.uuid8()\n"));
    assert_ok(&prog("    Uuid u = uuid.uuid8(1)\n"));
    assert_ok(&prog("    Uuid u = uuid.uuid8(1, 2)\n"));
    assert_ok(&prog("    Uuid u = uuid.uuid8(1, 2, 3)\n"));
    assert_ok(&prog("    Uuid u = uuid.uuid8(c=3)\n"));
    assert_code(&prog("    auto u = uuid.uuid8(1, 2, 3, 4)\n"), "ZAP4025");
    assert_code(&prog("    auto u = uuid.uuid8(\"x\")\n"), "ZAP4024");
}

#[test]
fn getnode_returns_int64() {
    assert_ok(&prog("    int64 n = uuid.getnode()\n"));
    assert_code(&prog("    auto n = uuid.getnode(1)\n"), "ZAP4025");
}

#[test]
fn namespace_generators_return_uuid() {
    assert_ok(&prog("    Uuid u = uuid.namespace_dns()\n"));
    assert_ok(&prog("    Uuid u = uuid.namespace_url()\n"));
    assert_ok(&prog("    Uuid u = uuid.namespace_oid()\n"));
    assert_ok(&prog("    Uuid u = uuid.namespace_x500()\n"));
}

#[test]
fn namespaced_and_parse_return_uuid() {
    assert_ok(&prog(
        "    Uuid u = uuid.uuid3(uuid.namespace_dns(), \"example.com\")\n",
    ));
    assert_ok(&prog(
        "    Uuid u = uuid.uuid5(uuid.NAMESPACE_DNS, \"example.com\")\n",
    ));
    assert_ok(&prog(
        "    Uuid u = uuid.parse(\"6ba7b810-9dad-11d1-80b4-00c04fd430c8\")\n",
    ));
    // CPython keyword names for uuid3/uuid5.
    assert_ok(&prog(
        "    Uuid u = uuid.uuid5(namespace=uuid.NAMESPACE_DNS, name=\"x\")\n",
    ));
    // A bytes name is accepted too (str/bytes share the ZapStr layout).
    assert_ok(&prog(
        "    Uuid u = uuid.uuid5(uuid.namespace_dns(), b\"example.com\")\n",
    ));
}

// ---------------------------------------------------------------------------
// Constructors (#1955).
// ---------------------------------------------------------------------------

#[test]
fn constructors_return_uuid() {
    assert_ok(&prog(
        "    Uuid u = uuid.UUID(\"6ba7b810-9dad-11d1-80b4-00c04fd430c8\")\n",
    ));
    assert_ok(&prog(
        "    Uuid u = uuid.UUID(hex=\"00000000000000000000000000000000\", version=4)\n",
    ));
    assert_ok(&prog(
        "    Uuid u = uuid.from_bytes(uuid.nil().to_bytes())\n",
    ));
    assert_ok(&prog(
        "    Uuid u = uuid.from_bytes(uuid.nil().to_bytes(), version=4)\n",
    ));
    assert_ok(&prog(
        "    Uuid u = uuid.from_bytes_le(uuid.nil().to_bytes())\n",
    ));
    assert_ok(&prog("    Uuid u = uuid.from_int(1)\n"));
    assert_ok(&prog("    bigint n = 1\n    Uuid u = uuid.from_int(n)\n"));
    assert_ok(&prog("    Uuid u = uuid.from_int(value=1, version=4)\n"));
    assert_ok(&prog("    Uuid u = uuid.from_fields(1, 2, 3, 4, 5, 6)\n"));
    assert_ok(&prog(
        "    Uuid u = uuid.from_fields(1, 2, 3, 4, 5, 6, version=1)\n",
    ));
}

#[test]
fn constructor_arity_and_type_errors() {
    assert_code(&prog("    auto u = uuid.UUID()\n"), "ZAP4025");
    assert_code(&prog("    auto u = uuid.UUID(\"x\", 4, 5)\n"), "ZAP4025");
    assert_code(&prog("    auto u = uuid.UUID(42)\n"), "ZAP4024");
    assert_code(&prog("    auto u = uuid.from_fields(1, 2, 3)\n"), "ZAP4025");
    assert_code(&prog("    auto u = uuid.from_int(\"x\")\n"), "ZAP4024");
    // An unknown keyword argument is rejected (ZAP4023). CPython's `bytes=`
    // keyword is intentionally absent — its name collides with the `bytes` type
    // keyword and cannot even be written as an argument name (see the dedicated
    // parse-error check below); `from_bytes` is the Zap spelling.
    assert_code(&prog("    auto u = uuid.UUID(data=\"x\")\n"), "ZAP4023");
}

#[test]
fn bytes_keyword_argument_does_not_parse() {
    // `bytes` is a reserved type keyword, so `uuid.UUID(bytes=...)` is a parse
    // error, not a sema error — this is why the CPython `bytes=` spelling is
    // replaced by the `from_bytes` constructor.
    let (_terrs, perrs, _lerrs) = check_str(&prog(
        "    auto u = uuid.UUID(bytes=uuid.nil().to_bytes())\n",
    ));
    assert!(
        !perrs.is_empty(),
        "expected a parse error for the reserved `bytes` keyword used as an argument name",
    );
}

// ---------------------------------------------------------------------------
// Accessors — attribute AND method spelling; the CPython result types (#1956).
// ---------------------------------------------------------------------------

#[test]
fn accessor_method_spelling() {
    assert_ok(&prog("    auto u = uuid.uuid4()\n    str s = str(u)\n"));
    assert_ok(&prog("    auto u = uuid.uuid4()\n    str h = u.hex()\n"));
    assert_ok(&prog("    auto u = uuid.uuid4()\n    str n = u.urn()\n"));
    assert_ok(&prog(
        "    auto u = uuid.uuid4()\n    bytes b = u.to_bytes()\n",
    ));
    assert_ok(&prog(
        "    auto u = uuid.uuid4()\n    bytes b = u.bytes_le()\n",
    ));
    assert_ok(&prog("    auto u = uuid.uuid4()\n    bigint i = u.int()\n"));
    assert_ok(&prog(
        "    auto u = uuid.uuid4()\n    Optional[int64] v = u.version()\n",
    ));
    assert_ok(&prog(
        "    auto u = uuid.uuid4()\n    str r = u.variant()\n",
    ));
    assert_ok(&prog("    auto u = uuid.uuid4()\n    int64 n = u.node()\n"));
    assert_ok(&prog("    auto u = uuid.uuid4()\n    int64 t = u.time()\n"));
    assert_ok(&prog(
        "    auto u = uuid.uuid4()\n    int64 c = u.clock_seq()\n",
    ));
}

#[test]
fn accessor_attribute_spelling() {
    // CPython attribute spelling (no parens) via the prelude property getter.
    assert_ok(&prog("    auto u = uuid.uuid4()\n    str h = u.hex\n"));
    assert_ok(&prog("    auto u = uuid.uuid4()\n    str n = u.urn\n"));
    assert_ok(&prog("    auto u = uuid.uuid4()\n    bigint i = u.int\n"));
    assert_ok(&prog(
        "    auto u = uuid.uuid4()\n    bytes b = u.bytes_le\n",
    ));
    assert_ok(&prog(
        "    auto u = uuid.uuid4()\n    Optional[int64] v = u.version\n",
    ));
    assert_ok(&prog("    auto u = uuid.uuid4()\n    str r = u.variant\n"));
    assert_ok(&prog(
        "    auto u = uuid.uuid4()\n    int64 x = u.time_low\n",
    ));
    assert_ok(&prog(
        "    auto u = uuid.uuid4()\n    int64 x = u.time_mid\n",
    ));
    assert_ok(&prog(
        "    auto u = uuid.uuid4()\n    int64 x = u.time_hi_version\n",
    ));
    assert_ok(&prog(
        "    auto u = uuid.uuid4()\n    int64 x = u.clock_seq_hi_variant\n",
    ));
    assert_ok(&prog(
        "    auto u = uuid.uuid4()\n    int64 x = u.clock_seq_low\n",
    ));
    assert_ok(&prog(
        "    auto u = uuid.uuid4()\n    int64 x = u.clock_seq\n",
    ));
    assert_ok(&prog("    auto u = uuid.uuid4()\n    int64 x = u.node\n"));
    assert_ok(&prog("    auto u = uuid.uuid4()\n    int64 x = u.time\n"));
    // fields -> a 6-tuple of int64.
    assert_ok(&prog("    auto u = uuid.uuid4()\n    auto fs = u.fields\n"));
    // Display protocol: a Uuid interpolates / prints.
    assert_ok(&prog("    auto u = uuid.uuid4()\n    print(f\"id={u}\")\n"));
}

// ---------------------------------------------------------------------------
// Module constants (bare attribute values, #1954/#1955).
// ---------------------------------------------------------------------------

#[test]
fn module_constants_are_values() {
    assert_ok(&prog("    Uuid u = uuid.NAMESPACE_DNS\n"));
    assert_ok(&prog("    Uuid u = uuid.NAMESPACE_URL\n"));
    assert_ok(&prog("    Uuid u = uuid.NAMESPACE_OID\n"));
    assert_ok(&prog("    Uuid u = uuid.NAMESPACE_X500\n"));
    assert_ok(&prog("    Uuid u = uuid.NIL\n"));
    assert_ok(&prog("    Uuid u = uuid.MAX\n"));
    assert_ok(&prog("    str v = uuid.RFC_4122\n"));
    assert_ok(&prog("    str v = uuid.RESERVED_NCS\n"));
    assert_ok(&prog("    str v = uuid.RESERVED_MICROSOFT\n"));
    assert_ok(&prog("    str v = uuid.RESERVED_FUTURE\n"));
    // The portable CPython check `u.variant == uuid.RFC_4122`.
    assert_ok(&prog(
        "    auto u = uuid.uuid4()\n    bool b = u.variant == uuid.RFC_4122\n",
    ));
    // An unknown constant is a clear "no attribute" (ZAP3003).
    assert_code(&prog("    auto x = uuid.NOT_A_CONST\n"), "ZAP3003");
}

// ---------------------------------------------------------------------------
// Ordering + equality + hashing (#1954 / D-0139).
// ---------------------------------------------------------------------------

#[test]
fn uuid_is_orderable_equatable_hashable() {
    assert_ok(&prog(
        "    auto a = uuid.uuid7()\n    auto b = uuid.uuid7()\n    bool lt = a < b\n",
    ));
    assert_ok(&prog(
        "    auto a = uuid.uuid7()\n    auto b = uuid.uuid7()\n    bool le = a <= b\n",
    ));
    assert_ok(&prog(
        "    auto a = uuid.uuid7()\n    auto b = uuid.uuid7()\n    bool gt = a > b\n",
    ));
    assert_ok(&prog(
        "    auto a = uuid.uuid7()\n    auto b = uuid.uuid7()\n    bool ge = a >= b\n",
    ));
    assert_ok(&prog(
        "    auto a = uuid.nil()\n    auto b = uuid.nil()\n    bool e = a == b\n",
    ));
    assert_ok(&prog(
        "    dict[Uuid, int64] m = {}\n    m[uuid.uuid4()] = 1\n",
    ));
    assert_ok(&prog("    set[Uuid] s = {uuid.uuid4()}\n"));
}

// ---------------------------------------------------------------------------
// Memory safety (#1953): `u.raw` is read-only and the internal helpers are not
// user-callable. (A wrong-length `Uuid(b"...")` raises ValueError at runtime —
// a golden fixture, not a sema diagnostic.)
// ---------------------------------------------------------------------------

#[test]
fn raw_field_is_read_only() {
    assert_code(
        &prog("    auto u = uuid.nil()\n    u.raw = b\"x\"\n"),
        "ZAP4001",
    );
}

#[test]
fn internal_helpers_not_user_callable() {
    // The `uuid._*` seam helpers are compiler-internal (the json pattern, #1971):
    // from user code they are a plain "no function" error, never an unchecked
    // runtime call (#1953).
    assert_code(
        &prog("    auto s = uuid._format(uuid.nil().to_bytes())\n"),
        "ZAP3003",
    );
    assert_code(&prog("    auto n = uuid._version(b\"x\")\n"), "ZAP3003");
    assert_code(&prog("    auto n = uuid._int(b\"x\")\n"), "ZAP3003");
    assert_code(&prog("    auto n = uuid._field(b\"x\", 0)\n"), "ZAP3003");
}

// ---------------------------------------------------------------------------
// NanoID — str result; 0 / 1 (size) / 2 (alphabet, size) forms.
// ---------------------------------------------------------------------------

#[test]
fn nanoid_arities_return_str() {
    assert_ok(&prog("    str s = uuid.nanoid()\n"));
    assert_ok(&prog("    str s = uuid.nanoid(10)\n"));
    assert_ok(&prog("    str s = uuid.nanoid(\"abcdef\", 12)\n"));
    // A non-ASCII str alphabet is accepted (the runtime selects whole
    // characters and returns a valid str, #2156).
    assert_ok(&prog("    str s = uuid.nanoid(\"\u{e9}\", 5)\n"));
    assert_ok(&prog(
        "    str s = uuid.nanoid(\"\u{3b1}\u{3b2}\u{3b3}\", 8)\n",
    ));
}

#[test]
fn nanoid_bytes_alphabet_rejected() {
    // A `bytes` alphabet could type-check while yielding an invalid `str`
    // (the result is typed `str`); it is now rejected at compile time so the
    // runtime is never handed bytes that would split a character (#2156).
    assert_code(
        &prog("    auto s = uuid.nanoid(b\"\\xff\", 3)\n"),
        "ZAP4024",
    );
    assert_code(&prog("    auto s = uuid.nanoid(b\"abc\", 4)\n"), "ZAP4024");
    assert_code(
        &prog("    bytes a = b\"xyz\"\n    auto s = uuid.nanoid(a, 4)\n"),
        "ZAP4024",
    );
    // `bytes` is still accepted by the other uuid entry points (regression
    // guard that the tightening is scoped to nanoid's alphabet).
    assert_ok(&prog(
        "    Uuid u = uuid.from_bytes(b\"0123456789abcdef\")\n",
    ));
}

// ---------------------------------------------------------------------------
// Arity / type diagnostics on the original surface.
// ---------------------------------------------------------------------------

#[test]
fn arity_errors() {
    assert_code(&prog("    auto u = uuid.uuid4(1)\n"), "ZAP4025");
    assert_code(&prog("    auto u = uuid.nil(1)\n"), "ZAP4025");
    assert_code(
        &prog("    auto u = uuid.uuid5(uuid.namespace_dns())\n"),
        "ZAP4025",
    );
    assert_code(&prog("    auto u = uuid.parse()\n"), "ZAP4025");
    assert_code(
        &prog("    auto s = uuid.nanoid(\"abc\", 1, 2)\n"),
        "ZAP4025",
    );
}

#[test]
fn type_errors() {
    assert_code(&prog("    auto u = uuid.parse(42)\n"), "ZAP4024");
    assert_code(
        &prog("    auto u = uuid.uuid5(\"not-a-uuid\", \"name\")\n"),
        "ZAP4024",
    );
    assert_code(&prog("    auto s = uuid.nanoid(\"nope\")\n"), "ZAP4024");
    assert_code(&prog("    auto s = uuid.nanoid(42, 10)\n"), "ZAP4024");
    assert_code(
        &prog("    auto s = uuid.nanoid(\"abc\", \"ten\")\n"),
        "ZAP4024",
    );
}

#[test]
fn unknown_function_errors() {
    // uuid6/uuid8/getnode are now known; a genuinely absent name still errors.
    assert_code(&prog("    auto u = uuid.uuid9()\n"), "ZAP3003");
    assert_code(&prog("    auto u = uuid.frobnicate()\n"), "ZAP3003");
}
