//! Seam calling convention: keyword / default argument binding for built-in
//! module functions (#998, epic #967).
//!
//! Built-in (seam) module functions used to be positional-only — they tolerated
//! keyword syntax but ignored the names, so a misspelled keyword on a stdlib
//! call was *silently accepted* (a correctness footgun) and keyword reordering
//! did not work. `zapc_sema::modules::bind_seam_args` gives an opt-in method a
//! Python-shaped calling convention; `zlib`/`gzip` `compress`/`decompress`
//! (and `zlib.crc32`/`adler32`) are the first migrated methods. These tests run
//! on the host (parse + sema), no LLVM.

use zapc_sema::check_str;

/// Sema errors (parse/lex asserted empty) for a program.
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
// Acceptance item 1 — a known keyword binds by name and permits reordering.
// ---------------------------------------------------------------------------

#[test]
fn keyword_binds_by_name() {
    assert_ok(&prog("    auto b = zlib.compress(data=\"hi\", level=9)\n"));
}

#[test]
fn keyword_reordering_works() {
    // Swapped order: the int `level` and the str `data` must still land in the
    // right slots (positionally this would put the int in the data slot).
    assert_ok(&prog("    auto b = zlib.compress(level=9, data=\"hi\")\n"));
}

#[test]
fn positional_and_keyword_mix() {
    assert_ok(&prog("    auto b = zlib.compress(\"hi\", level=9)\n"));
}

// ---------------------------------------------------------------------------
// Acceptance item 2 — an unknown keyword is rejected (the silent-accept footgun).
// ---------------------------------------------------------------------------

#[test]
fn unknown_keyword_is_rejected() {
    assert_code(
        &prog("    auto b = zlib.compress(\"hi\", bogus=9)\n"),
        "ZAP4023",
    );
}

#[test]
fn unknown_keyword_on_decompress_is_rejected() {
    assert_code(
        &prog("    auto b = zlib.decompress(payload=\"hi\")\n"),
        "ZAP4023",
    );
}

#[test]
fn unknown_keyword_on_crc32_is_rejected() {
    assert_code(&prog("    auto n = zlib.crc32(buf=\"hi\")\n"), "ZAP4023");
}

// ---------------------------------------------------------------------------
// Acceptance item 3 — a defaulted parameter can be omitted and filled by name.
// ---------------------------------------------------------------------------

#[test]
fn defaulted_level_omitted_by_name() {
    // `data` supplied by name, optional `level` omitted entirely.
    assert_ok(&prog("    auto b = zlib.compress(data=\"hi\")\n"));
}

// ---------------------------------------------------------------------------
// Binding-error diagnostics.
// ---------------------------------------------------------------------------

#[test]
fn duplicate_value_for_parameter_is_rejected() {
    // `data` supplied positionally and again by keyword.
    assert_code(
        &prog("    auto b = zlib.compress(\"hi\", data=\"bye\")\n"),
        "ZAP4023",
    );
}

#[test]
fn missing_earlier_parameter_is_rejected() {
    // `level` by name with `data` omitted → a hole, not a silent shift of
    // `level` into the `data` slot.
    assert_code(&prog("    auto b = zlib.compress(level=9)\n"), "ZAP4025");
}

// ---------------------------------------------------------------------------
// gzip shares the migrated check path.
// ---------------------------------------------------------------------------

#[test]
fn gzip_keyword_binding_shared() {
    assert_ok(&prog(
        "    auto b = gzip.compress(data=\"hi\", compresslevel=6)\n",
    ));
}

#[test]
fn gzip_unknown_keyword_rejected() {
    assert_code(
        &prog("    auto b = gzip.compress(\"hi\", bogus=1)\n"),
        "ZAP4023",
    );
}

// ---------------------------------------------------------------------------
// Regression — plain positional calls are unchanged.
// ---------------------------------------------------------------------------

#[test]
fn positional_calls_unchanged() {
    assert_ok(&prog("    auto a = zlib.compress(\"hi\")\n"));
    assert_ok(&prog("    auto b = zlib.compress(\"hi\", 9)\n"));
    assert_ok(&prog("    auto c = zlib.decompress(\"hi\")\n"));
    assert_ok(&prog("    auto d = zlib.crc32(\"hi\")\n"));
}

#[test]
fn wrong_type_keyword_still_type_checks() {
    // `level` bound by name but a str → the existing level type check (ZAP4024)
    // still fires on the normalized argument.
    assert_code(
        &prog("    auto b = zlib.compress(\"hi\", level=\"nine\")\n"),
        "ZAP4024",
    );
}

// ---------------------------------------------------------------------------
// #2100 / #2103: the widened zlib surface — `wbits` on compress/decompress,
// `bufsize`, checksum `value`, the combine helpers, and the streaming-object
// constructors — is keyword-capable, with interior-optional defaults so a
// keyword skipping an earlier optional still binds.
// ---------------------------------------------------------------------------

#[test]
fn zlib_compress_wbits_keyword() {
    assert_ok(&prog("    auto a = zlib.compress(\"hi\", wbits=-15)\n"));
    assert_ok(&prog("    auto b = zlib.compress(\"hi\", 9, 31)\n"));
    // `level` is an interior optional before `wbits`: skipping it by keyword
    // binds (it fills from the SeamDefault).
    assert_ok(&prog("    auto c = zlib.compress(data=\"hi\", wbits=31)\n"));
}

#[test]
fn zlib_compress_too_many_args_rejected() {
    assert_code(
        &prog("    auto a = zlib.compress(\"hi\", 9, 15, 1)\n"),
        "ZAP4025",
    );
}

#[test]
fn zlib_compress_wbits_wrong_type_checks() {
    assert_code(
        &prog("    auto a = zlib.compress(\"hi\", wbits=\"x\")\n"),
        "ZAP4024",
    );
}

#[test]
fn zlib_decompress_wbits_and_bufsize() {
    assert_ok(&prog("    auto a = zlib.decompress(\"hi\", wbits=31)\n"));
    // `wbits` interior optional skipped by a later `bufsize` keyword.
    assert_ok(&prog(
        "    auto b = zlib.decompress(\"hi\", bufsize=1024)\n",
    ));
    assert_ok(&prog(
        "    auto c = zlib.decompress(\"hi\", wbits=47, bufsize=1024)\n",
    ));
}

#[test]
fn zlib_checksum_value_argument() {
    assert_ok(&prog("    auto a = zlib.crc32(\"hi\", 0)\n"));
    assert_ok(&prog("    auto b = zlib.crc32(\"hi\", value=7)\n"));
    assert_ok(&prog("    auto c = zlib.adler32(\"hi\", value=1)\n"));
}

#[test]
fn zlib_checksum_unknown_keyword_rejected() {
    assert_code(
        &prog("    auto a = zlib.crc32(\"hi\", start=1)\n"),
        "ZAP4023",
    );
}

#[test]
fn zlib_combine_helpers() {
    assert_ok(&prog("    auto a = zlib.crc32_combine(1, 2, 3)\n"));
    assert_ok(&prog("    auto b = zlib.adler32_combine(1, 2, 3)\n"));
    assert_ok(&prog(
        "    auto c = zlib.crc32_combine(crc1=1, crc2=2, len2=3)\n",
    ));
}

#[test]
fn zlib_compressobj_keyword_and_defaults() {
    assert_ok(&prog("    auto a = zlib.compressobj()\n"));
    // Every option before `zdict` is an interior optional with a SeamDefault, so
    // a lone `wbits=` / `strategy=` keyword binds.
    assert_ok(&prog("    auto b = zlib.compressobj(wbits=-15)\n"));
    assert_ok(&prog(
        "    auto c = zlib.compressobj(level=9, zdict=b\"d\")\n",
    ));
}

#[test]
fn zlib_decompressobj_keyword_and_defaults() {
    assert_ok(&prog("    auto a = zlib.decompressobj()\n"));
    assert_ok(&prog("    auto b = zlib.decompressobj(wbits=31)\n"));
    // `wbits` interior optional skipped by `zdict`.
    assert_ok(&prog("    auto c = zlib.decompressobj(zdict=b\"d\")\n"));
}

#[test]
fn zlib_compressobj_unknown_keyword_rejected() {
    assert_code(&prog("    auto a = zlib.compressobj(levl=9)\n"), "ZAP4023");
}

// ---------------------------------------------------------------------------
// The framework generalizes: `http` is driven by the same central registry
// (#998, D-0204). The client verbs' optional trailing `headers` dict is the
// former "n or n+1 args" overload, now a named optional parameter.
// ---------------------------------------------------------------------------

#[test]
fn http_get_keyword_headers() {
    assert_ok(&prog(
        "    auto h = {\"a\": \"b\"}\n    auto r = http.get(\"http://x\", headers=h)\n",
    ));
}

#[test]
fn http_get_url_by_name_headers_omitted() {
    assert_ok(&prog("    auto r = http.get(url=\"http://x\")\n"));
}

#[test]
fn http_get_unknown_keyword_rejected() {
    // `bogus` is not a parameter of `http.get` (`timeout` now is — #986).
    assert_code(
        &prog("    auto r = http.get(\"http://x\", bogus=5)\n"),
        "ZAP4023",
    );
}

// ---------------------------------------------------------------------------
// Per-request `timeout` (#986): a trailing optional ms total-deadline on the
// client verbs. `headers` sits before it and is an INTERIOR optional — the
// binder fills it with `{}` when a caller supplies only `timeout`, so
// `http.get(url, timeout=5000)` binds without the empty-dict wart.
// ---------------------------------------------------------------------------

#[test]
fn http_get_timeout_only() {
    // Interior `headers` omitted, trailing `timeout` supplied by keyword.
    assert_ok(&prog("    auto r = http.get(\"http://x\", timeout=5000)\n"));
}

#[test]
fn http_get_headers_and_timeout() {
    assert_ok(&prog(
        "    auto h = {\"a\": \"b\"}\n    auto r = http.get(\"http://x\", headers=h, timeout=5000)\n",
    ));
}

#[test]
fn http_get_headers_positional_timeout_keyword() {
    assert_ok(&prog(
        "    auto h = {\"a\": \"b\"}\n    auto r = http.get(\"http://x\", h, timeout=5000)\n",
    ));
}

#[test]
fn http_post_timeout_only() {
    assert_ok(&prog(
        "    auto r = http.post(\"http://x\", \"n=zap\", timeout=2500)\n",
    ));
}

#[test]
fn http_post_headers_and_timeout_reordered() {
    assert_ok(&prog(
        "    auto h = {\"a\": \"b\"}\n    auto r = http.post(timeout=2500, url=\"http://x\", body=\"n=zap\", headers=h)\n",
    ));
}

#[test]
fn http_request_timeout_only() {
    assert_ok(&prog(
        "    auto r = http.request(\"GET\", \"http://x\", \"\", timeout=1000)\n",
    ));
}

#[test]
fn http_request_headers_and_timeout() {
    assert_ok(&prog(
        "    auto h = {\"a\": \"b\"}\n    auto r = http.request(\"GET\", \"http://x\", \"\", h, timeout=1000)\n",
    ));
}

// Streaming verbs (#2366) mirror `request`'s keyword surface: `headers` is the
// interior optional, `timeout` the trailing optional.
#[test]
fn http_stream_timeout_only() {
    assert_ok(&prog(
        "    auto r = http.stream(\"GET\", \"http://x\", \"\", timeout=1000)\n",
    ));
}

#[test]
fn http_stream_headers_and_timeout() {
    assert_ok(&prog(
        "    auto h = {\"a\": \"b\"}\n    auto r = http.stream(\"GET\", \"http://x\", \"\", h, timeout=1000)\n",
    ));
}

#[test]
fn http_stream_headers_by_keyword() {
    assert_ok(&prog(
        "    auto h = {\"a\": \"b\"}\n    auto r = http.stream(\"GET\", \"http://x\", \"\", headers=h)\n",
    ));
}

#[test]
fn http_request_from_timeout_only() {
    // `body_reader` (a reader handle, bytes) is positional; `timeout` by keyword
    // with the interior `headers` omitted.
    assert_ok(&prog(
        "    auto rd = io.reader(0)\n    auto r = http.request_from(\"POST\", \"http://x\", rd, timeout=1000)\n",
    ));
}

#[test]
fn http_request_from_headers_and_timeout() {
    assert_ok(&prog(
        "    auto rd = io.reader(0)\n    auto h = {\"a\": \"b\"}\n    auto r = http.request_from(\"POST\", \"http://x\", rd, h, timeout=1000)\n",
    ));
}

// --- #1998 / #1999 / #2003 new surface -------------------------------------

#[test]
fn http_header_opt_by_keyword() {
    assert_ok(&prog(
        "    auto r = http.get(\"http://x\")\n    auto v = http.header_opt(resp=r, name=\"Vary\")\n",
    ));
}

#[test]
fn http_header_all_positional() {
    assert_ok(&prog(
        "    auto r = http.get(\"http://x\")\n    auto v = http.header_all(r, \"Set-Cookie\")\n",
    ));
}

#[test]
fn http_req_header_opt_by_keyword() {
    assert_ok(&prog(
        "    auto c = net.connect(\"127.0.0.1\", 80)\n    auto q = http.read_request(c)\n    auto v = http.req_header_opt(req=q, name=\"X-Multi\")\n",
    ));
}

#[test]
fn http_req_header_all_positional() {
    assert_ok(&prog(
        "    auto c = net.connect(\"127.0.0.1\", 80)\n    auto q = http.read_request(c)\n    auto v = http.req_header_all(q, \"X-Multi\")\n",
    ));
}

#[test]
fn http_header_opt_name_wrong_type_rejected() {
    // The field name must be a str (#1990 argument-type checking).
    assert_code(
        &prog("    auto r = http.get(\"http://x\")\n    auto v = http.header_opt(r, 5)\n"),
        "ZAP4021",
    );
}

#[test]
fn http_parse_cookie_by_keyword() {
    assert_ok(&prog(
        "    auto cs = http.parse_cookie(value=\"k=1; k2=2\")\n",
    ));
}

#[test]
fn http_peer_address_by_keyword() {
    assert_ok(&prog(
        "    auto c = net.connect(\"127.0.0.1\", 80)\n    auto a = http.peer_address(conn=c)\n",
    ));
}

#[test]
fn http_respond_dict_headers_ok() {
    assert_ok(&prog(
        "    auto c = net.connect(\"127.0.0.1\", 80)\n    auto h = {\"X-A\": \"1\"}\n    http.respond(c, 200, \"ok\", h)\n",
    ));
}

#[test]
fn http_respond_list_of_pairs_headers_ok() {
    // #1998: a list[(str, str)] of pairs repeats a header (multiple Set-Cookie).
    assert_ok(&prog(
        "    auto c = net.connect(\"127.0.0.1\", 80)\n    http.respond(c, 200, \"\", [(\"Set-Cookie\", \"a=1\"), (\"Set-Cookie\", \"b=2\")])\n",
    ));
}

#[test]
fn http_respond_headers_by_keyword_list() {
    assert_ok(&prog(
        "    auto c = net.connect(\"127.0.0.1\", 80)\n    http.respond(conn=c, status=200, body=\"ok\", headers=[(\"A\", \"1\")])\n",
    ));
}

#[test]
fn http_respond_headers_wrong_type_rejected() {
    // A bare str is neither a dict nor a list of pairs.
    assert_code(
        &prog("    auto r = http.get(\"http://x\")\n    http.respond(r, 200, \"ok\", \"nope\")\n"),
        "ZAP4021",
    );
}

#[test]
fn http_stream_unknown_keyword_rejected() {
    assert_code(
        &prog("    auto r = http.stream(\"GET\", \"http://x\", \"\", bogus=5)\n"),
        "ZAP4023",
    );
}

#[test]
fn http_get_too_many_args_rejected() {
    // url + headers + timeout is the max (3); a 4th positional is an arity error.
    assert_code(
        &prog("    auto r = http.get(\"http://x\", {}, 5000, 1)\n"),
        "ZAP4025",
    );
}

#[test]
fn http_post_reordered_keywords() {
    assert_ok(&prog(
        "    auto r = http.post(body=\"n=zap\", url=\"http://x\")\n",
    ));
}

#[test]
fn http_request_keywords_and_optional_headers() {
    assert_ok(&prog(
        "    auto h = {\"a\": \"b\"}\n    auto r = http.request(method=\"GET\", url=\"http://x\", body=\"\", headers=h)\n",
    ));
}

#[test]
fn http_positional_calls_unchanged() {
    assert_ok(&prog("    auto r = http.get(\"http://x\")\n"));
    assert_ok(&prog("    auto r = http.post(\"http://x\", \"n=zap\")\n"));
}

// redirect-following result accessors (#987): single-arg, keyword-capable.
#[test]
fn http_redirect_accessors_keyword_and_positional() {
    assert_ok(&prog(
        "    auto r = http.get(\"http://x\")\n    auto u = http.final_url(resp=r)\n    auto c = http.redirects(resp=r)\n",
    ));
    assert_ok(&prog(
        "    auto r = http.get(\"http://x\")\n    auto u = http.final_url(r)\n    auto c = http.redirects(r)\n",
    ));
}

#[test]
fn http_redirect_accessor_unknown_keyword_rejected() {
    assert_code(
        &prog("    auto r = http.get(\"http://x\")\n    auto u = http.final_url(response=r)\n"),
        "ZAP4023",
    );
}

// ---------------------------------------------------------------------------
// http.Client factory keywords (#990 + #1448). `http.Client(...)` is D-0202
// constructor sugar onto the prelude `def __http_client(max_redirects, follow,
// timeout, max_response_bytes)`, so its keywords bind through the ordinary
// user-function binder — the same path these seam tests pin. #1448 adds the
// `max_response_bytes` cap keyword alongside `follow` / `timeout` /
// `max_redirects`; before it, the repro `http.Client(max_response_bytes=…)`
// failed with ZAP4023 ("'__http_client' has no parameter named …").
// ---------------------------------------------------------------------------

#[test]
fn http_client_max_response_bytes_keyword() {
    assert_ok(&prog(
        "    auto client = http.Client(max_response_bytes=65536)\n    client.shutdown()\n",
    ));
}

#[test]
fn http_client_all_keywords_reordered() {
    // All four client controls, supplied out of declared order — each must land
    // in its own slot (max_response_bytes is #1448's addition).
    assert_ok(&prog(
        "    auto client = http.Client(max_response_bytes=4096, follow=False, timeout=5000, max_redirects=3)\n    client.shutdown()\n",
    ));
}

#[test]
fn http_client_default_unchanged() {
    // Omitting every keyword (max_response_bytes defaults to 0 = unlimited).
    assert_ok(&prog(
        "    auto client = http.Client()\n    client.shutdown()\n",
    ));
}

#[test]
fn http_client_max_response_bytes_unknown_keyword_rejected() {
    // A misspelled cap keyword is the ZAP4023 the issue repro reported for the
    // (then-absent) correct spelling; now it is only the typo that is rejected.
    assert_code(
        &prog("    auto client = http.Client(max_responce_bytes=5)\n"),
        "ZAP4023",
    );
}

// Client response header enumeration + Set-Cookie parsing (#989).
#[test]
fn http_headers_and_parse_set_cookie_keywords() {
    assert_ok(&prog(
        "    auto r = http.get(\"http://x\")\n    auto hs = http.headers(resp=r)\n",
    ));
    assert_ok(&prog(
        "    auto c = http.parse_set_cookie(value=\"a=b; Path=/; Secure\")\n",
    ));
    assert_ok(&prog(
        "    auto c = http.parse_set_cookie(\"a=b\")\n    auto nm = c.name\n    auto sec = c.secure\n",
    ));
}

#[test]
fn http_parse_set_cookie_unknown_keyword_rejected() {
    assert_code(
        &prog("    auto c = http.parse_set_cookie(cookie=\"a=b\")\n"),
        "ZAP4023",
    );
}

// ---------------------------------------------------------------------------
// Method verbs, body-optional request, bytes accessors, context manager and
// per-request options (#2001 / #2002). Each verb carries the same keyword-
// capable `headers` / `timeout` surface as the base verbs, and `put`/`patch`
// carry a body while `delete`/`head`/`options` are bodiless.
// ---------------------------------------------------------------------------

#[test]
fn http_put_patch_body_and_keywords() {
    assert_ok(&prog("    auto r = http.put(\"http://x\", \"b\")\n"));
    assert_ok(&prog(
        "    auto h = {\"a\": \"b\"}\n    auto r = http.put(\"http://x\", \"b\", headers=h, timeout=5000)\n",
    ));
    assert_ok(&prog(
        "    auto r = http.patch(url=\"http://x\", body=\"b\", timeout=1000)\n",
    ));
}

#[test]
fn http_delete_head_options_bodiless_and_keywords() {
    assert_ok(&prog("    auto r = http.delete(\"http://x\")\n"));
    assert_ok(&prog(
        "    auto r = http.head(\"http://x\", timeout=5000)\n",
    ));
    assert_ok(&prog(
        "    auto h = {\"a\": \"b\"}\n    auto r = http.options(\"http://x\", h, timeout=2500)\n",
    ));
    assert_ok(&prog("    auto r = http.delete(url=\"http://x\")\n"));
}

#[test]
fn http_verb_body_type_rejected() {
    // `put`/`patch` bodies accept str or bytes; a dict is a type error (#2002).
    assert_code(
        &prog("    auto r = http.put(\"http://x\", {\"k\": \"v\"})\n"),
        "ZAP4021",
    );
}

#[test]
fn http_verb_unknown_keyword_rejected() {
    assert_code(
        &prog("    auto r = http.delete(\"http://x\", bogus=5)\n"),
        "ZAP4023",
    );
}

#[test]
fn http_verb_too_many_args_rejected() {
    // delete: url + headers + timeout is the max (3); a 4th positional errors.
    assert_code(
        &prog("    auto r = http.delete(\"http://x\", {}, 5000, 1)\n"),
        "ZAP4025",
    );
    // put: url + body + headers + timeout is the max (4); a 5th positional errors.
    assert_code(
        &prog("    auto r = http.put(\"http://x\", \"b\", {}, 5000, 1)\n"),
        "ZAP4025",
    );
}

#[test]
fn http_request_body_optional() {
    // Body-optional request (#2002): `http.request(method, url)` is now legal.
    assert_ok(&prog(
        "    auto r = http.request(\"DELETE\", \"http://x\")\n",
    ));
    assert_ok(&prog(
        "    auto r = http.request(\"DELETE\", \"http://x\", timeout=1000)\n",
    ));
    assert_ok(&prog(
        "    auto r = http.request(method=\"DELETE\", url=\"http://x\")\n",
    ));
}

#[test]
fn http_request_too_few_args_rejected() {
    // Below the new minimum (method + url): a single argument is an arity error.
    assert_code(&prog("    auto r = http.request(\"DELETE\")\n"), "ZAP4025");
}

#[test]
fn http_body_bytes_accessor() {
    // body_bytes(resp) -> bytes (#2001): assignable to a `bytes` binding, which
    // the str `body` accessor is not.
    assert_ok(&prog(
        "    auto r = http.get(\"http://x\")\n    bytes b = http.body_bytes(r)\n    auto n = len(b)\n",
    ));
    assert_ok(&prog(
        "    auto r = http.get(\"http://x\")\n    bytes b = http.body_bytes(resp=r)\n",
    ));
}

#[test]
fn http_body_bytes_unknown_keyword_rejected() {
    assert_code(
        &prog("    auto r = http.get(\"http://x\")\n    bytes b = http.body_bytes(response=r)\n"),
        "ZAP4023",
    );
}

#[test]
fn http_client_tls_context_and_verify_keywords() {
    // TLS config shared with the `tls` module (#2002): a client context handle
    // and the verify opt-out, both keyword-bound on the Client factory.
    assert_ok(&prog(
        "    auto ctx = tls.create_default_context()\n    auto c = http.Client(tls_context=ctx)\n    c.shutdown()\n",
    ));
    assert_ok(&prog(
        "    auto c = http.Client(verify=False)\n    c.shutdown()\n",
    ));
    assert_ok(&prog(
        "    auto ctx = tls.SSLContext()\n    auto c = http.Client(timeout=5000, tls_context=ctx, verify=True)\n    c.shutdown()\n",
    ));
}

#[test]
fn http_client_context_manager_and_per_request_options() {
    // `with http.Client() as c:` plus per-request timeout / redirect policy and
    // the new verbs on the Client (#2002).
    assert_ok(&prog(
        "    with http.Client() as c:\n        auto r = c.get(\"http://x\", timeout=1000)\n        auto d = c.delete(\"http://x\", max_redirects=0)\n        auto p = c.put(\"http://x\", \"b\")\n        auto q = c.request(\"DELETE\", \"http://x\")\n",
    ));
}

// ---------------------------------------------------------------------------
// set_cookie (#2376): the attribute keywords (path / max_age / secure /
// http_only / same_site / domain / expires), interior-hole defaults, and
// rejection of an unknown keyword or a mistyped attribute.
// ---------------------------------------------------------------------------

#[test]
fn http_set_cookie_attribute_keywords() {
    assert_ok(&prog(
        "    auto s = http.set_cookie(\"sid\", \"abc\", path=\"/\", http_only=True, secure=True, max_age=3600, same_site=\"Lax\")\n",
    ));
}

#[test]
fn http_set_cookie_minimal_and_interior_holes() {
    // Only name/value; and a later keyword with earlier attributes defaulted.
    assert_ok(&prog("    auto s = http.set_cookie(\"x\", \"y\")\n"));
    assert_ok(&prog(
        "    auto s = http.set_cookie(\"x\", \"y\", secure=True)\n",
    ));
    assert_ok(&prog(
        "    auto s = http.set_cookie(\"x\", \"y\", max_age=0)\n",
    ));
}

#[test]
fn http_set_cookie_reordered_keywords() {
    assert_ok(&prog(
        "    auto s = http.set_cookie(same_site=\"Strict\", value=\"v\", name=\"n\", path=\"/p\")\n",
    ));
}

#[test]
fn http_set_cookie_unknown_keyword_rejected() {
    assert_code(
        &prog("    auto s = http.set_cookie(\"n\", \"v\", bogus=1)\n"),
        "ZAP4023",
    );
}

// ---------------------------------------------------------------------------
// send_error (#2373): the optional trailing `message`, and repeatable request
// headers (#2375): a list[(str, str)] accepted for the client `headers` arg.
// ---------------------------------------------------------------------------

#[test]
fn http_send_error_message_optional_and_keyword() {
    // 2-arg (no message), 3-arg positional, and the message by keyword.
    assert_ok(&prog(
        "    auto l = net.listen(\"127.0.0.1\", 0)\n    auto c = net.accept(l)\n    http.send_error(c, 404)\n    http.send_error(c, 500, \"db down\")\n    http.send_error(c, 503, message=\"busy\")\n",
    ));
}

#[test]
fn http_request_headers_list_of_pairs() {
    // The repeatable request-header form: a list[(str, str)] where a dict was.
    assert_ok(&prog(
        "    auto r = http.get(\"http://x\", [(\"Accept\", \"a\"), (\"Accept\", \"b\")])\n",
    ));
    assert_ok(&prog(
        "    auto r = http.post(\"http://x\", \"b\", [(\"X-T\", \"1\"), (\"X-T\", \"2\")])\n",
    ));
    assert_ok(&prog(
        "    auto r = http.request(\"PUT\", \"http://x\", \"b\", [(\"H\", \"1\")])\n",
    ));
    // The Client's repeatable path is the `header_pairs=` keyword.
    assert_ok(&prog(
        "    with http.Client() as c:\n        auto r = c.get(\"http://x\", header_pairs=[(\"X-T\", \"1\"), (\"X-T\", \"2\")])\n",
    ));
}

#[test]
fn http_client_source_address_and_proxy_keywords() {
    // #2378 source_address (a (str, int) tuple) and #2379 proxy override.
    assert_ok(&prog(
        "    auto c = http.Client(source_address=(\"127.0.0.1\", 0))\n    c.shutdown()\n",
    ));
    assert_ok(&prog(
        "    auto c = http.Client(proxy=\"http://127.0.0.1:8080\")\n    c.shutdown()\n",
    ));
    assert_ok(&prog(
        "    auto c = http.Client(proxy=\"\", source_address=(\"127.0.0.1\", 0), verify=False)\n    c.shutdown()\n",
    ));
}

// ---------------------------------------------------------------------------
// datetime — timestamp conversions + format/parse (#99/#338).
// ---------------------------------------------------------------------------

#[test]
fn datetime_strftime_keyword_and_reordered() {
    assert_ok(&prog(
        "    auto d = datetime.now()\n    auto s = datetime.strftime(dt=d, fmt=\"%Y\")\n",
    ));
    assert_ok(&prog(
        "    auto d = datetime.now()\n    auto s = datetime.strftime(fmt=\"%Y\", dt=d)\n",
    ));
}

#[test]
fn datetime_format_optional_fmt_by_name() {
    // `format(dt)` is ISO-8601; the strftime `fmt` is the trailing optional.
    assert_ok(&prog(
        "    auto d = datetime.now()\n    auto s = datetime.format(dt=d)\n",
    ));
}

#[test]
fn datetime_from_timestamp_keyword() {
    assert_ok(&prog("    auto d = datetime.from_timestamp(timestamp=0)\n"));
}

#[test]
fn datetime_unknown_keyword_rejected() {
    assert_code(
        &prog("    auto d = datetime.now()\n    auto s = datetime.strftime(dt=d, bogus=\"x\")\n"),
        "ZAP4023",
    );
}

#[test]
fn datetime_positional_unchanged() {
    assert_ok(&prog(
        "    auto d = datetime.now()\n    auto s = datetime.strftime(d, \"%Y\")\n",
    ));
}

// ---------------------------------------------------------------------------
// random — the non-numpy-overloaded verbs (seed, randint).
// ---------------------------------------------------------------------------

#[test]
fn random_randint_keyword_and_reordered() {
    assert_ok(&prog("    auto n = random.randint(a=1, b=10)\n"));
    assert_ok(&prog("    auto n = random.randint(b=10, a=1)\n"));
}

#[test]
fn random_seed_keyword() {
    assert_ok(&prog("    random.seed(n=42)\n"));
}

#[test]
fn random_unknown_keyword_rejected() {
    assert_code(
        &prog("    auto n = random.randint(1, bogus=10)\n"),
        "ZAP4023",
    );
}

#[test]
fn random_positional_unchanged() {
    assert_ok(&prog("    auto n = random.randint(1, 10)\n"));
}

// ---------------------------------------------------------------------------
// base64 / hex / hash / json / yaml — single-argument encoders/serializers:
// keyword binding is validation (an unknown keyword is now caught).
// ---------------------------------------------------------------------------

#[test]
fn encoders_keyword_data() {
    assert_ok(&prog("    auto a = base64.encode(data=\"hi\")\n"));
    assert_ok(&prog("    auto b = hex.encode(data=\"hi\")\n"));
    assert_ok(&prog("    auto c = hash.crc32c(data=\"hi\")\n"));
}

#[test]
fn encoders_unknown_keyword_rejected() {
    assert_code(
        &prog("    auto a = base64.encode(bogus=\"hi\")\n"),
        "ZAP4023",
    );
    assert_code(&prog("    auto b = hex.encode(bogus=\"hi\")\n"), "ZAP4023");
}

#[test]
fn json_yaml_keyword_and_unknown() {
    // Both writers accept the JsonValue returned by their parser.
    assert_ok(&prog(
        "    auto jv = json.loads(s=\"42\")\n    auto s = json.dumps(obj=jv)\n",
    ));
    assert_ok(&prog(
        "    auto jv = yaml.load(s=\"42\")\n    auto y = yaml.dump(v=jv)\n",
    ));
    assert_code(
        &prog("    auto jv = json.loads(\"42\")\n    auto s = json.dumps(value=jv)\n"),
        "ZAP4023",
    );
}

#[test]
fn json_loads_parse_float_keyword() {
    // json.loads gained an optional trailing `parse_float` (#1806): the exact
    // fraction carrier ("float" default, or "decimal"). Both the keyword and
    // positional forms bind, omitting it stays a one-argument call, and an
    // unknown keyword is the uniform ZAP4023.
    assert_ok(&prog(
        "    auto a = json.loads(\"1.5\", parse_float=\"decimal\")\n",
    ));
    assert_ok(&prog(
        "    auto b = json.loads(s=\"1.5\", parse_float=\"float\")\n",
    ));
    assert_ok(&prog("    auto c = json.loads(\"1.5\", \"decimal\")\n"));
    assert_ok(&prog("    auto d = json.loads(\"1.5\")\n"));
    assert_code(
        &prog("    auto e = json.loads(\"1.5\", parse_int=\"big\")\n"),
        "ZAP4023",
    );
}

#[test]
fn encoders_positional_unchanged() {
    assert_ok(&prog("    auto a = base64.encode(\"hi\")\n"));
    assert_ok(&prog(
        "    auto jv = json.loads(\"42\")\n    auto s = json.dumps(jv)\n",
    ));
}

// ---------------------------------------------------------------------------
// logging — level emitters + the two-arg `log(level, msg)` (reorder).
// ---------------------------------------------------------------------------

#[test]
fn logging_keyword_and_reorder() {
    assert_ok(&prog("    logging.info(msg=\"hello\")\n"));
    assert_ok(&prog("    logging.log(level=2, msg=\"hello\")\n"));
    assert_ok(&prog("    logging.log(msg=\"hello\", level=2)\n"));
}

#[test]
fn logging_unknown_keyword_rejected() {
    assert_code(&prog("    logging.info(message=\"hello\")\n"), "ZAP4023");
}

#[test]
fn logging_positional_unchanged() {
    assert_ok(&prog("    logging.info(\"hello\")\n"));
    assert_ok(&prog("    logging.log(2, \"hello\")\n"));
}

#[test]
fn logging_rejects_arguments_that_do_not_match_the_native_abi() {
    for method in ["debug", "info", "warning", "error", "critical"] {
        for value in ["42", "3.0", "[1, 2]", "None", "optional"] {
            for (keyword, diagnostic) in [("", "ZAP4021"), ("msg=", "ZAP4022")] {
                assert_code(
                    &prog(&format!(
                        "    Optional[str] optional = None\n    logging.{method}({keyword}{value})\n"
                    )),
                    diagnostic,
                );
            }
        }
    }
    for (method, parameter, value, other) in [
        ("log", "level", "3.5", ", \"message\""),
        ("log", "level", "\"WARNING\"", ", \"message\""),
        ("log", "level", "large", ", \"message\""),
        ("set_level", "level", "3.5", ""),
        ("set_level", "level", "large", ""),
        ("set_stream", "stream", "sys.stdout()", ""),
        ("set_stream", "stream", "None", ""),
        ("set_stream", "stream", "large", ""),
        ("set_format", "fmt", "1", ""),
        ("set_format", "fmt", "optional", ""),
    ] {
        let declarations = "    bigint large = 5\n    Optional[str] optional = None\n";
        assert_code(
            &prog(&format!(
                "{declarations}    logging.{method}({value}{other})\n"
            )),
            "ZAP4021",
        );
        let other = if other.is_empty() {
            ""
        } else {
            ", msg=\"message\""
        };
        assert_code(
            &prog(&format!(
                "{declarations}    logging.{method}({parameter}={value}{other})\n"
            )),
            "ZAP4022",
        );
    }
    assert_code(&prog("    logging.log(30, [])\n"), "ZAP4021");
    assert_code(&prog("    logging.log(msg=None, level=30)\n"), "ZAP4022");
}

#[test]
fn logging_level_operations_bind_and_check_arguments() {
    assert_ok(&prog(
        "    logging.setLevel(level=\"WARN\")\n    logging.set_level(30)\n    logging.disable()\n    logging.disable(level=logging.NOTSET)\n    logging.addLevelName(levelName=\"NOTICE\", level=25)\n    bool enabled = logging.isEnabledFor(level=25)\n    str name = logging.getLevelName(level=25)\n    dict[str, int64] names = logging.getLevelNamesMapping()\n",
    ));
    assert_code(&prog("    logging.setLevel(level=None)\n"), "ZAP4022");
    assert_code(&prog("    logging.disable(\"ERROR\")\n"), "ZAP4021");
    assert_code(
        &prog("    logging.addLevelName(levelName=1, level=25)\n"),
        "ZAP4022",
    );
    assert_code(&prog("    logging.getLevelName(level=2.5)\n"), "ZAP4022");
    assert_code(&prog("    logging.getLevelNamesMapping(1)\n"), "ZAP4025");
}

#[test]
fn logging_emitter_keyword_options_are_typed() {
    assert_ok(&prog(
        "    logging.exception(\"%s %d\", \"name\", 4, exc_info=False)\n    logging.log(msg=\"message\", extra={\"request\": 2}, level=30)\n    logging.info(\"%(name)s\", {\"name\": \"ann\"})\n",
    ));
    assert_code(&prog("    logging.log(exc_info=True)\n"), "ZAP4025");
    assert_code(&prog("    logging.log(30, \"x\", exc_info=1)\n"), "ZAP4022");
    assert_code(&prog("    logging.warning(\"x\", extra=[1])\n"), "ZAP4022");
    assert_code(
        &prog("    logging.exception(\"x\", stack_info=True)\n"),
        "ZAP4023",
    );
    assert_code(
        &prog("    logging.error(\"x\", msg=\"duplicate\")\n"),
        "ZAP4023",
    );
    assert_code(&prog("    logging.info(\"x\", *[1, 2])\n"), "ZAP5122");
}

#[test]
fn logging_object_keywords_and_operand_types() {
    assert_ok(&prog(
        "    auto log = logging.getLogger(name=\"app\")\n    auto h = logging.RotatingFileHandler(backupCount=2, filename=\"a.log\", maxBytes=5)\n    h.setFormatter(formatter=logging.Formatter(datefmt=\"%H:%M\", utc=True))\n    log.addHandler(handler=h)\n    h.addFilter(filter=logging.Filter(replacement=\"redacted\"))\n    auto r = logging.LogRecord(lineno=9, level=30, msg=\"m\", name=\"app\")\n    bool ok = logging.Filter().filter(record=r)\n",
    ));
    assert_code(
        &prog("    logging.StreamHandler(sys.stderr())\n"),
        "ZAP4021",
    );
    assert_code(&prog("    logging.FileHandler(filename=4)\n"), "ZAP4022");
    assert_code(
        &prog("    logging.getLogger().addHandler(handler=3)\n"),
        "ZAP4022",
    );
    assert_code(&prog("    logging.Formatter(utc=\"yes\")\n"), "ZAP4022");
    assert_code(&prog("    logging.Filter().filter(record=4)\n"), "ZAP4022");
    assert_code(
        &prog("    logging.NullHandler().setFormatter(formatter=4)\n"),
        "ZAP4022",
    );
}

#[test]
fn logging_extension_callbacks_have_nominal_record_signatures() {
    let definitions = "def accept(logging.LogRecord r) -> bool:\n    return r.getLevel() >= 30\n\ndef redact(logging.LogRecord r) -> logging.LogRecord:\n    return r.withMessage(message=\"hidden\")\n\ndef render(logging.LogRecord r) -> str:\n    return r.getField(name=\"message\")\n\ndef emit(logging.LogRecord r, str text):\n    print(text)\n\n";
    assert_ok(&format!("{definitions}{}", prog(
        "    auto h = logging.Handler(emit=emit)\n    h.setFormatter(logging.Formatter(render=render))\n    h.addFilter(logging.Filter(transform=redact, predicate=accept))\n",
    )));
    for (call, code) in [
        ("logging.Handler(emit=render)", "ZAP4022"),
        ("logging.Handler()", "ZAP4025"),
        ("logging.Handler(accept)", "ZAP4021"),
        ("logging.Formatter(render=emit)", "ZAP4022"),
        ("logging.Filter(predicate=render)", "ZAP4022"),
        ("logging.Filter(transform=accept)", "ZAP4022"),
    ] {
        assert_code(
            &format!("{definitions}{}", prog(&format!("    {call}\n"))),
            code,
        );
    }
}

#[test]
fn logging_basic_config_is_keyword_only_and_typed() {
    assert_ok(&prog(
        "    logging.basicConfig()\n    logging.basicConfig(force=True, style=\"%\", datefmt=\"%H:%M\", filename=\"app.log\", level=\"INFO\")\n    logging.basicConfig(handlers=[logging.NullHandler()], level=10)\n    logging.basicConfig(handlers=[])\n    logging.shutdown()\n",
    ));
    assert_code(&prog("    logging.basicConfig(30)\n"), "ZAP4025");
    assert_code(
        &prog("    logging.basicConfig(stream=sys.stdout())\n"),
        "ZAP4022",
    );
    assert_code(&prog("    logging.basicConfig(level=30.0)\n"), "ZAP4022");
    assert_code(&prog("    logging.basicConfig(handlers=[2])\n"), "ZAP4022");
    assert_code(&prog("    logging.basicConfig(force=1)\n"), "ZAP4022");
    assert_code(&prog("    logging.basicConfig(timeout=1)\n"), "ZAP4023");
}

// ---------------------------------------------------------------------------
// crypto — KDFs / AEAD with their documented trailing optionals (dklen, salt,
// info, aad). The highest-value footgun: a typo'd `dklen`/`iterations` was
// silently ignored before.
// ---------------------------------------------------------------------------

#[test]
fn crypto_pbkdf2_keyword_reorder_and_optional_dklen() {
    assert_ok(&prog(
        "    auto k = crypto.pbkdf2_hmac(hash_name=\"sha256\", password=\"pw\", salt=\"s\", iterations=1000)\n",
    ));
    // reordered, dklen omitted (optional)
    assert_ok(&prog(
        "    auto k = crypto.pbkdf2_hmac(iterations=1000, hash_name=\"sha256\", password=\"pw\", salt=\"s\")\n",
    ));
}

#[test]
fn crypto_scrypt_and_hkdf_optionals() {
    assert_ok(&prog(
        "    auto k = crypto.scrypt(password=\"pw\", salt=\"s\", n=16384, r=8, p=1)\n",
    ));
    assert_ok(&prog(
        "    auto k = crypto.hkdf(hash_name=\"sha256\", ikm=\"k\", length=32)\n",
    ));
}

#[test]
fn crypto_aead_keyword_optional_aad() {
    assert_ok(&prog(
        "    auto c = crypto.aes256gcm_encrypt(key=\"k\", nonce=\"n\", data=\"d\")\n",
    ));
    assert_ok(&prog(
        "    auto c = crypto.chacha20poly1305_encrypt(data=\"d\", key=\"k\", nonce=\"n\")\n",
    ));
}

#[test]
fn crypto_unknown_keyword_rejected() {
    // a typo'd `dklen` is now caught, not silently dropped
    assert_code(
        &prog("    auto k = crypto.pbkdf2_hmac(\"sha256\", \"pw\", \"s\", 1000, dklenght=64)\n"),
        "ZAP4023",
    );
}

#[test]
fn crypto_positional_unchanged() {
    assert_ok(&prog(
        "    auto k = crypto.pbkdf2_hmac(\"sha256\", \"pw\", \"s\", 1000, 64)\n",
    ));
    assert_ok(&prog(
        "    auto b = crypto.constant_time_eq(\"a\", \"b\")\n",
    ));
}

// Streaming HMAC (#1942): the four hmac_* functions gained seam rows so the
// opaque context handle binds by keyword and a misspelled keyword is rejected.
#[test]
fn crypto_hmac_streaming_keyword_binding() {
    assert_ok(&prog(
        "    auto h = crypto.hmac_new(hash_name=\"sha256\", key=\"k\")\n\
         \x20   crypto.hmac_update(h=h, data=\"m\")\n\
         \x20   auto d = crypto.hmac_hexdigest(h=h)\n\
         \x20   auto r = crypto.hmac_digest(h=h)\n",
    ));
    // Reordered keywords still land in the right slots.
    assert_ok(&prog(
        "    auto h = crypto.hmac_new(key=\"k\", hash_name=\"sha256\")\n\
         \x20   crypto.hmac_update(data=\"m\", h=h)\n",
    ));
}

#[test]
fn crypto_hmac_unknown_keyword_rejected() {
    assert_code(
        &prog("    auto h = crypto.hmac_new(hash_name=\"sha256\", keyy=\"k\")\n"),
        "ZAP4023",
    );
    assert_code(
        &prog(
            "    auto h = crypto.hmac_new(\"sha256\", \"k\")\n\
             \x20   auto d = crypto.hmac_hexdigest(handle=h)\n",
        ),
        "ZAP4023",
    );
}

// ---------------------------------------------------------------------------
// crypto (#1941): keyword binding for the remaining HMAC / secrets / signature
// / key functions. Each previously kept the positional-only path, so a keyword
// name was discarded and arguments bound by position — a swap of two same-typed
// arguments was silently accepted. These tests are the walled garden for the
// new rows: reordered keywords land in the right slots, and an unknown keyword
// is ZAP4023. (Runtime value equivalence of the reorder is covered by the
// golden fixtures; here we assert the binding type-checks / rejects.)
// ---------------------------------------------------------------------------

#[test]
fn crypto_hmac_oneshot_keyword_binding() {
    // key/msg bind by name and reorder (positionally a swap would be silent).
    for f in ["hmac_sha256", "hmac_sha512", "hmac_sha256_raw"] {
        assert_ok(&prog(&format!(
            "    auto d = crypto.{f}(key=\"k\", msg=\"m\")\n"
        )));
        assert_ok(&prog(&format!(
            "    auto d = crypto.{f}(msg=\"m\", key=\"k\")\n"
        )));
        assert_code(
            &prog(&format!(
                "    auto d = crypto.{f}(key=\"k\", message=\"m\")\n"
            )),
            "ZAP4023",
        );
    }
}

#[test]
fn crypto_secrets_keyword_binding() {
    assert_ok(&prog("    auto b = crypto.random_bytes(nbytes=16)\n"));
    assert_ok(&prog("    auto s = crypto.token_hex(nbytes=16)\n"));
    assert_ok(&prog("    auto u = crypto.token_urlsafe(nbytes=16)\n"));
    assert_ok(&prog(
        "    auto n = crypto.randbelow(exclusive_upper_bound=10)\n",
    ));
    assert_ok(&prog("    auto c = crypto.choice(seq=[1, 2, 3])\n"));
    // Unknown keyword on each is ZAP4023.
    assert_code(&prog("    auto b = crypto.random_bytes(n=16)\n"), "ZAP4023");
    assert_code(
        &prog("    auto s = crypto.token_hex(count=16)\n"),
        "ZAP4023",
    );
    assert_code(
        &prog("    auto n = crypto.randbelow(bound=10)\n"),
        "ZAP4023",
    );
    assert_code(
        &prog("    auto c = crypto.choice(sequence=[1, 2, 3])\n"),
        "ZAP4023",
    );
}

#[test]
fn crypto_hex_codec_aliases_keyword_binding() {
    assert_ok(&prog("    auto h = crypto.unhex(data=b\"61\")\n"));
    assert_ok(&prog("    auto e = crypto.b64url_encode(data=b\"abc\")\n"));
    assert_ok(&prog("    auto d = crypto.b64url_decode(data=\"YWJj\")\n"));
    assert_code(&prog("    auto h = crypto.unhex(s=b\"61\")\n"), "ZAP4023");
    assert_code(
        &prog("    auto e = crypto.b64url_encode(input=b\"abc\")\n"),
        "ZAP4023",
    );
}

#[test]
fn crypto_rsa_signature_keyword_binding_and_reorder() {
    // A positional swap of pem/data (or pem/data/sig) is exactly the silent
    // footgun #1941 fixes; reordered keywords must land in the declared slots.
    for f in [
        "rsa_sha1_sign",
        "rsa_sha256_sign",
        "rsa_sha384_sign",
        "rsa_sha512_sign",
        "rsa_pss_sha256_sign",
        "rsa_pss_sha384_sign",
        "rsa_pss_sha512_sign",
    ] {
        assert_ok(&prog(&format!(
            "    auto s = crypto.{f}(pem_key=b\"PEM\", data=b\"D\")\n"
        )));
        assert_ok(&prog(&format!(
            "    auto s = crypto.{f}(data=b\"D\", pem_key=b\"PEM\")\n"
        )));
        assert_code(
            &prog(&format!(
                "    auto s = crypto.{f}(pem=b\"PEM\", data=b\"D\")\n"
            )),
            "ZAP4023",
        );
    }
    for f in [
        "rsa_sha256_verify",
        "rsa_sha384_verify",
        "rsa_sha512_verify",
        "rsa_pss_sha256_verify",
        "rsa_pss_sha384_verify",
        "rsa_pss_sha512_verify",
    ] {
        assert_ok(&prog(&format!(
            "    auto v = crypto.{f}(pem_pubkey=b\"PEM\", data=b\"D\", sig=b\"S\")\n"
        )));
        assert_ok(&prog(&format!(
            "    auto v = crypto.{f}(sig=b\"S\", data=b\"D\", pem_pubkey=b\"PEM\")\n"
        )));
        assert_code(
            &prog(&format!(
                "    auto v = crypto.{f}(pem_pubkey=b\"PEM\", data=b\"D\", signature=b\"S\")\n"
            )),
            "ZAP4023",
        );
    }
}

#[test]
fn crypto_ecdsa_eddsa_keyword_binding() {
    for f in [
        "p256_sha256_sign",
        "p384_sha384_sign",
        "p521_sha512_sign",
        "ed25519_sign",
    ] {
        assert_ok(&prog(&format!(
            "    auto s = crypto.{f}(private_pem=b\"PEM\", msg=b\"M\")\n"
        )));
        assert_ok(&prog(&format!(
            "    auto s = crypto.{f}(msg=b\"M\", private_pem=b\"PEM\")\n"
        )));
    }
    for f in [
        "p256_sha256_verify",
        "p384_sha384_verify",
        "p521_sha512_verify",
        "ed25519_verify",
    ] {
        assert_ok(&prog(&format!(
            "    auto v = crypto.{f}(public_pem=b\"PEM\", msg=b\"M\", sig=b\"S\")\n"
        )));
        assert_ok(&prog(&format!(
            "    auto v = crypto.{f}(sig=b\"S\", msg=b\"M\", public_pem=b\"PEM\")\n"
        )));
        assert_code(
            &prog(&format!(
                "    auto v = crypto.{f}(public_pem=b\"PEM\", msg=b\"M\", sgi=b\"S\")\n"
            )),
            "ZAP4023",
        );
    }
}

#[test]
fn crypto_key_management_keyword_binding() {
    assert_ok(&prog("    auto i = crypto.key_info(pem=b\"PEM\")\n"));
    assert_code(
        &prog("    auto i = crypto.key_info(key=b\"PEM\")\n"),
        "ZAP4023",
    );

    assert_ok(&prog(
        "    auto p = crypto.rsa_public_key_pem(n=b\"N\", e=b\"E\")\n",
    ));
    assert_ok(&prog(
        "    auto p = crypto.rsa_public_key_pem(e=b\"E\", n=b\"N\")\n",
    ));
    for f in [
        "p256_public_key_pem",
        "p384_public_key_pem",
        "p521_public_key_pem",
    ] {
        assert_ok(&prog(&format!(
            "    auto p = crypto.{f}(x=b\"X\", y=b\"Y\")\n"
        )));
        assert_ok(&prog(&format!(
            "    auto p = crypto.{f}(y=b\"Y\", x=b\"X\")\n"
        )));
    }
    assert_ok(&prog(
        "    auto p = crypto.ed25519_public_key_pem(x=b\"X\")\n",
    ));

    // The eight RSA CRT components bind by name and reorder — a positional
    // mistake across eight same-typed byte arguments is the strongest case for
    // keyword binding.
    assert_ok(&prog(
        "    auto p = crypto.rsa_private_key_pem(n=b\"N\", e=b\"E\", d=b\"D\", p=b\"P\", q=b\"Q\", dp=b\"1\", dq=b\"2\", qi=b\"3\")\n",
    ));
    assert_ok(&prog(
        "    auto p = crypto.rsa_private_key_pem(qi=b\"3\", dq=b\"2\", dp=b\"1\", q=b\"Q\", p=b\"P\", d=b\"D\", e=b\"E\", n=b\"N\")\n",
    ));
    assert_code(
        &prog(
            "    auto p = crypto.rsa_private_key_pem(n=b\"N\", e=b\"E\", d=b\"D\", p=b\"P\", q=b\"Q\", dp=b\"1\", dq=b\"2\", iq=b\"3\")\n",
        ),
        "ZAP4023",
    );
    for f in ["p256_private_key_pem", "ed25519_private_key_pem"] {
        assert_ok(&prog(&format!("    auto p = crypto.{f}(d=b\"D\")\n")));
        assert_code(
            &prog(&format!("    auto p = crypto.{f}(scalar=b\"D\")\n")),
            "ZAP4023",
        );
    }
}

// ---------------------------------------------------------------------------
// os / fs — environment + filesystem helpers.
// ---------------------------------------------------------------------------

#[test]
fn os_setenv_keyword_and_reorder() {
    assert_ok(&prog("    os.setenv(name=\"X\", value=\"1\")\n"));
    assert_ok(&prog("    os.setenv(value=\"1\", name=\"X\")\n"));
}

#[test]
fn os_unknown_keyword_rejected() {
    assert_code(&prog("    auto v = os.getenv(name=\"PATH\")\n"), "ZAP4023");
}

#[test]
fn os_arguments_match_user_function_type_diagnostics() {
    let methods: &[(&str, &[&str])] = &[
        ("getenv", &["key"]),
        ("hasenv", &["name"]),
        ("setenv", &["name", "value"]),
        ("chdir", &["path"]),
        ("mkdir", &["path"]),
        ("remove", &["path"]),
        ("rmdir", &["path"]),
        ("listdir", &["path"]),
        // path_join is variadic now (#2028): positional-only, arg typing is
        // #1785 — covered by os_path_join_is_variadic instead of this table.
        ("path_exists", &["path"]),
        ("path_basename", &["path"]),
        ("path_dirname", &["path"]),
        ("path_split", &["path"]),
        ("path_splitext", &["path"]),
        ("path_isabs", &["path"]),
        ("path_expanduser", &["path"]),
        ("path_normpath", &["path"]),
        ("path_abspath", &["path"]),
        ("path_realpath", &["path"]),
        ("path_relpath", &["path", "start"]),
    ];
    let values = [
        ("1", "int"),
        ("3.5", "float"),
        ("True", "bool"),
        ("xs", "list[str]"),
        ("maybe", "Optional[str]"),
        ("record", "Item"),
        ("raw", "bytes"),
        ("None", "None"),
    ];
    let setup = r#"struct Item:
    int64 value

def f():
    list[str] xs = ["x"]
    Optional[str] maybe = None
    auto record = Item(1)
    bytes raw = b"x"
"#;
    let mut positive = setup.to_owned();
    let mut negative = setup.to_owned();
    let mut expected = Vec::new();
    for &(method, names) in methods {
        for keywords in [false, true] {
            let call = |args: &[&str]| {
                let mut parts: Vec<_> = args
                    .iter()
                    .zip(names)
                    .map(|(arg, name)| {
                        if keywords {
                            format!("{name}={arg}")
                        } else {
                            (*arg).to_owned()
                        }
                    })
                    .collect();
                if keywords {
                    parts.reverse();
                }
                format!("    os.{method}({})\n", parts.join(", "))
            };
            positive.push_str(&call(&vec![r#""x""#; names.len()]));
            for (slot, name) in names.iter().enumerate() {
                for (value, ty) in values {
                    let mut args = vec![r#""x""#; names.len()];
                    args[slot] = value;
                    negative.push_str(&call(&args));
                    let (code, argument) = if keywords {
                        ("ZAP4022", format!("keyword argument '{name}'"))
                    } else {
                        ("ZAP4021", format!("argument {}", slot + 1))
                    };
                    expected.push((
                        code.to_owned(),
                        format!("{argument} to 'os.{method}' has type {ty}, expected str"),
                    ));
                }
            }
        }
    }
    assert_ok(&positive);
    let mut actual = sema_errors(&negative);
    // Reordered keywords may be diagnosed in parameter order.
    actual.sort();
    expected.sort();
    assert_eq!(actual, expected);
}

#[test]
fn os_argument_count_and_names_still_checked() {
    for call in ["os.getcwd(1)", "os.chdir()", r#"os.setenv("x")"#] {
        assert_code(&prog(&format!("    {call}")), "ZAP4025");
    }
    for call in [r#"os.chdir(bad="x")"#, r#"os.chdir("x", path="y")"#] {
        assert_code(&prog(&format!("    {call}")), "ZAP4023");
    }
}

#[test]
fn os_error_metadata_types_and_strerror_keyword() {
    assert_ok(&prog(
        r#"    try:
        raise FileExistsError("exists")
    except OSError as e:
        Optional[int64] code = e.errno
        Optional[str] source = e.filename
        Optional[str] destination = e.filename2
        Optional[str] message = e.strerror
        str detail = os.strerror(code=code.unwrap())"#,
    ));
    assert_code(
        &prog(
            r#"    try:
        raise OSError("failure")
    except OSError as e:
        str bad = e.errno"#,
        ),
        "ZAP4001",
    );
    assert_code(&prog(r#"    os.strerror(code="1")"#), "ZAP4022");
}

#[test]
fn fs_makedirs_modes_and_existence_keywords() {
    assert_ok(&prog(
        r#"    fs.makedirs("x")
    fs.makedirs("x", 448, False)
    fs.makedirs(exist_ok=False, path="x")
    fs.makedirs(mode=448, path="x")"#,
    ));
    for (call, code) in [
        (r#"fs.makedirs()"#, "ZAP4025"),
        (r#"fs.makedirs(mode=448)"#, "ZAP4025"),
        (r#"fs.makedirs(1)"#, "ZAP4021"),
        (r#"fs.makedirs("x", True)"#, "ZAP4021"),
        (r#"fs.makedirs("x", mode="448")"#, "ZAP4022"),
        (r#"fs.makedirs("x", exist_ok=1)"#, "ZAP4022"),
        (
            r#"fs.makedirs("x", exist_ok=False, mode=448, path="y")"#,
            "ZAP4023",
        ),
    ] {
        assert_code(&prog(&format!("    {call}")), code);
    }
}

// #2021: copytree gains the shutil keyword surface (symlinks,
// ignore_dangling_symlinks, dirs_exist_ok) and returns the destination path.
#[test]
fn fs_copytree_keywords_and_arg_types() {
    assert_ok(&prog(
        r#"    fs.copytree("a", "b")
    fs.copytree("a", "b", True, False, True)
    fs.copytree("a", "b", dirs_exist_ok=True)
    fs.copytree("a", "b", symlinks=True, dirs_exist_ok=True)
    fs.copytree(dst="b", src="a", ignore_dangling_symlinks=True)"#,
    ));
    for (call, code) in [
        (r#"fs.copytree("a")"#, "ZAP4025"),
        (r#"fs.copytree()"#, "ZAP4025"),
        (r#"fs.copytree("a", "b", 1)"#, "ZAP4021"),
        (r#"fs.copytree("a", "b", dirs_exist_ok=1)"#, "ZAP4022"),
        (
            r#"fs.copytree("a", "b", True, True, True, True)"#,
            "ZAP4025",
        ),
        (r#"fs.copytree("a", "b", nope=True)"#, "ZAP4023"),
    ] {
        assert_code(&prog(&format!("    {call}")), code);
    }
}

// #2023: rmtree gains the `ignore_errors` keyword.
#[test]
fn fs_rmtree_ignore_errors_keyword() {
    assert_ok(&prog(
        r#"    fs.rmtree("x")
    fs.rmtree("x", True)
    fs.rmtree("x", ignore_errors=True)
    fs.rmtree(ignore_errors=False, path="x")"#,
    ));
    for (call, code) in [
        (r#"fs.rmtree()"#, "ZAP4025"),
        (r#"fs.rmtree("x", "y")"#, "ZAP4021"),
        (r#"fs.rmtree("x", ignore_errors=1)"#, "ZAP4022"),
        (r#"fs.rmtree("x", True, False)"#, "ZAP4025"),
        (r#"fs.rmtree("x", bogus=True)"#, "ZAP4023"),
    ] {
        assert_code(&prog(&format!("    {call}")), code);
    }
}

// #2021: copy / copyfile / copy2 / move / copytree return the destination path
// (str); copymode / copystat return unit; all take two positional path args.
#[test]
fn fs_copy_variants_arity_and_return_type() {
    assert_ok(&prog(
        r#"    str a = fs.copy("x", "y")
    str b = fs.copyfile("x", "y")
    str c = fs.copy2("x", "y")
    str d = fs.move("x", "y")
    str e = fs.copytree("x", "y")
    fs.copymode("x", "y")
    fs.copystat("x", "y")"#,
    ));
    for (call, code) in [
        (r#"int64 n = fs.copy("x", "y")"#, "ZAP4001"),
        (r#"int64 n = fs.move("x", "y")"#, "ZAP4001"),
        (r#"int64 n = fs.copytree("x", "y")"#, "ZAP4001"),
        (r#"fs.copyfile("x")"#, "ZAP4025"),
        (r#"fs.copy2("x", "y", "z")"#, "ZAP4025"),
        (r#"fs.copymode("x")"#, "ZAP4025"),
        (r#"fs.copystat("x", "y", "z")"#, "ZAP4025"),
    ] {
        assert_code(&prog(&format!("    {call}")), code);
    }
}

#[test]
fn fs_walk_options_and_root_types() {
    assert_ok(&prog(
        r#"    fs.walk(".")
    fs.walk(".", False, True)
    fs.walk(followlinks=True, root=".")
    fs.walk(topdown=False, root=".")"#,
    ));
    for (call, code) in [
        (r#"fs.walk()"#, "ZAP4025"),
        (r#"fs.walk(followlinks=True)"#, "ZAP4025"),
        (r#"fs.walk(42)"#, "ZAP4021"),
        (r#"fs.walk(".", topdown=0)"#, "ZAP4022"),
        (r#"fs.walk(".", followlinks="yes")"#, "ZAP4022"),
        (r#"fs.walk(".", onerror=None)"#, "ZAP4023"),
    ] {
        assert_code(&prog(&format!("    {call}")), code);
    }
}

#[test]
fn os_directory_api_binds_python_keywords() {
    assert_ok(&prog(
        r#"    os.mkdir(mode=448, path="x")
    list[str] a = os.listdir()
    list[str] b = os.listdir(path=".")
    list[DirEntry] entries = os.scandir(path=".")
    Stat st = os.stat(path="x")
    os.walk(followlinks=True, top=".")
    os.makedirs(exist_ok=True, name="x/y")
    os.rename(dst="b", src="a")
    os.replace(dst="b", src="a")
    os.unlink(path="b")
    os.removedirs(name="x/y")
    os.renames(new="b", old="a")"#,
    ));
    for (call, code) in [
        (r#"os.mkdir(mode=448)"#, "ZAP4025"),
        (r#"os.mkdir("x", mode="448")"#, "ZAP4022"),
        (r#"os.listdir(path=False)"#, "ZAP4022"),
        (r#"os.scandir(1)"#, "ZAP4021"),
        (r#"os.stat(path=1)"#, "ZAP4022"),
        (r#"os.walk(topdown=True)"#, "ZAP4025"),
        (r#"os.makedirs(name="x", exist_ok=7)"#, "ZAP4022"),
        (r#"os.rename(dst="b")"#, "ZAP4025"),
        (r#"os.replace(dst=5, src="a")"#, "ZAP4022"),
        (r#"os.unlink(name="x")"#, "ZAP4023"),
        (r#"os.removedirs(name=None)"#, "ZAP4022"),
        (r#"os.renames(src="x", dst="y")"#, "ZAP4023"),
    ] {
        assert_code(&prog(&format!("    {call}")), code);
    }
}

#[test]
fn os_environment_getenv_overloads_and_mutations() {
    assert_ok(&prog(
        r#"    Optional[str] a = os.getenv(key="KEY")
    Optional[str] b = os.getenv(key="KEY", default=None)
    Optional[str] c = os.getenv("KEY", a)
    str d = os.getenv(default="fallback", key="KEY")
    os.putenv(value="value", key="KEY")
    os.unsetenv(key="KEY")
    dict[str, str] snapshot = os.environ()"#,
    ));
    for (call, code) in [
        (r#"os.getenv(default="fallback")"#, "ZAP4025"),
        (r#"os.getenv("KEY", 4)"#, "ZAP4021"),
        (r#"os.getenv("KEY", default=4)"#, "ZAP4022"),
        (r#"os.getenv("KEY", fallback="str")"#, "ZAP4023"),
        (r#"os.putenv("KEY")"#, "ZAP4025"),
        (r#"os.putenv(key="KEY", value=False)"#, "ZAP4022"),
        (r#"os.unsetenv(4)"#, "ZAP4021"),
        (r#"os.unsetenv(name="KEY")"#, "ZAP4023"),
        (r#"os.environ(4)"#, "ZAP4025"),
    ] {
        assert_code(&prog(&format!("    {call}")), code);
    }
    assert_code(&prog(r#"    str missing = os.getenv("KEY")"#), "ZAP4001");
}

#[test]
fn fs_write_file_keyword_and_unknown() {
    assert_ok(&prog("    fs.write_file(path=\"/tmp/x\", data=\"hi\")\n"));
    assert_code(
        &prog("    fs.write_file(path=\"/tmp/x\", contents=\"hi\")\n"),
        "ZAP4023",
    );
}

#[test]
fn os_fs_positional_unchanged() {
    assert_ok(&prog("    auto v = os.getenv(\"PATH\")\n"));
    assert_ok(&prog("    fs.write_file(\"/tmp/x\", \"hi\")\n"));
}

// ---------------------------------------------------------------------------
// time / process / sys.
// ---------------------------------------------------------------------------

#[test]
fn time_keyword_and_duration_helpers() {
    assert_ok(&prog("    time.sleep(seconds=0.0)\n"));
    assert_ok(&prog(
        "    auto d = time.seconds(n=5)\n    auto s = time.to_seconds(d=d)\n",
    ));
}

#[test]
fn time_unknown_keyword_rejected() {
    assert_code(&prog("    time.sleep(secs=0.0)\n"), "ZAP4023");
}

#[test]
fn time_after_keyword_and_positional() {
    // time.after(d: Duration) -> channel[int64] (#1395): the one-shot timer
    // channel accepts its sole Duration argument positionally or by the `d`
    // keyword; an unknown keyword is rejected like every other seam method.
    assert_ok(&prog(
        "    auto d = time.millis(50)\n    auto t = time.after(d=d)\n",
    ));
    assert_ok(&prog("    auto t = time.after(time.millis(50))\n"));
    assert_code(
        &prog("    auto t = time.after(dur=time.millis(50))\n"),
        "ZAP4023",
    );
}

#[test]
fn time_ticker_keyword_and_positional() {
    // time.ticker(d: Duration) -> Ticker (#1409): the periodic timer accepts its
    // Duration argument positionally or by the `d` keyword; an unknown keyword is
    // rejected like every other seam method.
    assert_ok(&prog(
        "    auto d = time.millis(50)\n    auto tk = time.ticker(d=d)\n",
    ));
    assert_ok(&prog("    auto tk = time.ticker(time.millis(50))\n"));
    assert_code(
        &prog("    auto tk = time.ticker(every=time.millis(50))\n"),
        "ZAP4023",
    );
}

#[test]
fn process_run_keyword() {
    assert_ok(&prog("    auto r = process.run(args=[\"echo\"])\n"));
    assert_ok(&prog("    auto r = process.run_shell(args=\"echo\")\n"));
}

#[test]
fn sys_keyword_and_unknown() {
    assert_ok(&prog("    auto h = sys.cpu_has(name=\"avx2\")\n"));
    assert_code(
        &prog("    auto h = sys.cpu_has(feature=\"avx2\")\n"),
        "ZAP4023",
    );
}

#[test]
fn sys_getpass_keyword_and_unknown() {
    // #1684: sys.getpass([prompt]) binds `prompt` by name, omits it (the lowerer
    // fills the "Password: " default), and rejects an unknown keyword.
    assert_ok(&prog("    auto s = sys.getpass(prompt=\"PIN: \")\n"));
    assert_ok(&prog("    auto s = sys.getpass()\n"));
    assert_code(
        &prog("    auto s = sys.getpass(message=\"PIN: \")\n"),
        "ZAP4023",
    );
}

#[test]
fn sys_getpass_distinguishes_an_omitted_prompt_from_an_invalid_value() {
    assert_ok(&prog(
        "    sys.getpass()\n    sys.getpass(\"\")\n    sys.getpass(prompt=\"Password: \")\n",
    ));
    for value in ["None", "1", "True", "b\"x\"", "optional", "[\"x\"]"] {
        let locals = "    Optional[str] optional = None\n";
        assert_code(
            &prog(&format!("{locals}    sys.getpass({value})\n")),
            "ZAP4021",
        );
        assert_code(
            &prog(&format!("{locals}    sys.getpass(prompt={value})\n")),
            "ZAP4022",
        );
    }
    assert_code(
        "def f(pyobject prompt):\n    sys.getpass(prompt)\n",
        "ZAP4021",
    );
    assert_code(
        "def f(pyobject prompt):\n    sys.getpass(prompt=prompt)\n",
        "ZAP4022",
    );
    assert_code(&prog("    sys.getpass(\"a\", \"b\")"), "ZAP4025");
    assert_code(&prog("    sys.getpass(\"a\", prompt=\"b\")"), "ZAP4023");
}

#[test]
fn io_isatty_keyword_and_unknown() {
    // #1685: io.isatty(fd) binds `fd` by name and rejects an unknown keyword.
    assert_ok(&prog("    auto b = io.isatty(fd=1)\n"));
    assert_code(&prog("    auto b = io.isatty(descriptor=1)\n"), "ZAP4023");
}

#[test]
fn time_process_sys_positional_unchanged() {
    assert_ok(&prog("    time.sleep(0.0)\n"));
    assert_ok(&prog("    auto r = process.run([\"echo\"])\n"));
    assert_ok(&prog("    auto h = sys.cpu_has(\"avx2\")\n"));
}

// ---------------------------------------------------------------------------
// url / io / signal.
// ---------------------------------------------------------------------------

#[test]
fn url_keyword_and_unknown() {
    assert_ok(&prog("    auto q = url.quote(s=\"a b\")\n"));
    assert_ok(&prog(
        "    auto d = {\"k\": \"v\"}\n    auto q = url.encode_query(d=d)\n",
    ));
    assert_code(&prog("    auto q = url.quote(text=\"a b\")\n"), "ZAP4023");
}

#[test]
fn url_quote_safe_and_quote_plus_kwargs() {
    // #1964: optional `safe` set on quote / quote_plus (keyword-capable).
    assert_ok(&prog("    auto q = url.quote(\"a b/c\", safe=\":/\")\n"));
    assert_ok(&prog("    auto q = url.quote(s=\"a b\", safe=\"/\")\n"));
    assert_ok(&prog("    auto q = url.quote_plus(\"a b/c+\")\n"));
    assert_ok(&prog("    auto q = url.quote_plus(\"a b\", safe=\"/\")\n"));
    assert_ok(&prog("    auto q = url.quote_plus(s=\"a b\", safe=\"\")\n"));
    // unknown keyword rejected on both.
    assert_code(
        &prog("    auto q = url.quote(\"a\", keep=\"/\")\n"),
        "ZAP4023",
    );
    assert_code(
        &prog("    auto q = url.quote_plus(\"a\", keep=\"/\")\n"),
        "ZAP4023",
    );
    // a non-str `safe` is a type error.
    assert_code(&prog("    auto q = url.quote(\"a\", safe=1)\n"), "ZAP4024");
}

#[test]
fn url_unquote_to_bytes_and_ignore() {
    // #1964: unquote_to_bytes is single-argument (positional or keyword).
    assert_ok(&prog("    auto b = url.unquote_to_bytes(\"%FF%00a\")\n"));
    assert_ok(&prog("    auto b = url.unquote_to_bytes(s=\"%FF\")\n"));
    assert_code(
        &prog("    auto b = url.unquote_to_bytes(text=\"%FF\")\n"),
        "ZAP4023",
    );
    // errors="ignore" is now an accepted unquote mode (still just a str).
    assert_ok(&prog(
        "    auto s = url.unquote(\"a%FFb\", errors=\"ignore\")\n",
    ));
    assert_ok(&prog(
        "    auto s = url.unquote_plus(\"a%FFb\", errors=\"ignore\")\n",
    ));
}

#[test]
fn url_encode_query_pairs_and_options() {
    // #1965: dict or ordered list[(str,str)] input; plus / safe keyword options.
    assert_ok(&prog(
        "    auto d = {\"q\": \"a b\"}\n    auto s = url.encode_query(d)\n",
    ));
    assert_ok(&prog(
        "    auto s = url.encode_query([(\"b\", \"2\"), (\"a\", \"x y\")])\n",
    ));
    assert_ok(&prog(
        "    auto d = {\"q\": \"a b\"}\n    auto s = url.encode_query(d, plus=True)\n",
    ));
    // `safe=` alone (interior `plus` defaults to False via SeamDefault).
    assert_ok(&prog(
        "    auto s = url.encode_query([(\"p\", \"a/b c\")], safe=\"/\")\n",
    ));
    assert_ok(&prog(
        "    auto s = url.encode_query([(\"p\", \"a b\")], plus=True, safe=\"/\")\n",
    ));
    // unknown keyword rejected.
    assert_code(
        &prog("    auto d = {\"q\": \"v\"}\n    auto s = url.encode_query(d, mode=True)\n"),
        "ZAP4023",
    );
    // wrong option / input types.
    assert_code(
        &prog("    auto d = {\"q\": \"v\"}\n    auto s = url.encode_query(d, plus=\"x\")\n"),
        "ZAP4024",
    );
    assert_code(
        &prog("    auto s = url.encode_query([(\"a\", 1)])\n"),
        "ZAP4024",
    );
}

#[test]
fn url_parse_qsl_and_query_options() {
    // #1966: parse_qsl + option set, shared with parse_query / parse_query_first.
    assert_ok(&prog("    auto r = url.parse_qsl(\"a=1&b=2\")\n"));
    assert_ok(&prog(
        "    auto r = url.parse_qsl(\"a=1\", keep_blank_values=True)\n",
    ));
    assert_ok(&prog(
        "    auto r = url.parse_qsl(\"a=1\", strict_parsing=True)\n",
    ));
    assert_ok(&prog(
        "    auto r = url.parse_qsl(\"a=1\", max_num_fields=2)\n",
    ));
    // interior holes default when a later option is supplied by keyword.
    assert_ok(&prog(
        "    auto r = url.parse_qsl(\"a=1;b=2\", separator=\";\")\n",
    ));
    assert_ok(&prog(
        "    auto r = url.parse_qsl(\"a=1\", errors=\"ignore\")\n",
    ));
    assert_ok(&prog(
        "    auto d = url.parse_query(\"a=1;b=2\", separator=\";\")\n",
    ));
    assert_ok(&prog(
        "    auto d = url.parse_query_first(\"a=1&b=\", keep_blank_values=False)\n",
    ));
    // unknown keyword rejected.
    assert_code(
        &prog("    auto r = url.parse_qsl(\"a\", foo=True)\n"),
        "ZAP4023",
    );
    // wrong option types.
    assert_code(
        &prog("    auto r = url.parse_qsl(\"a\", max_num_fields=\"x\")\n"),
        "ZAP4024",
    );
    assert_code(
        &prog("    auto r = url.parse_qsl(\"a\", separator=1)\n"),
        "ZAP4024",
    );
    assert_code(
        &prog("    auto r = url.parse_qsl(\"a\", keep_blank_values=1)\n"),
        "ZAP4024",
    );
}

#[test]
fn url_defrag_parse_unparse_and_allow_fragments() {
    // #1968: defrag / parse / unparse + allow_fragments on split / parse / join.
    assert_ok(&prog("    auto d = url.defrag(\"http://h/p#f\")\n"));
    assert_ok(&prog("    auto p = url.parse(\"http://h/a;x=1?q#f\")\n"));
    assert_ok(&prog(
        "    auto p = url.parse(\"//h/p\", scheme=\"https\")\n",
    ));
    // allow_fragments keyword on split / parse / join.
    assert_ok(&prog(
        "    auto p = url.split(\"http://h/p#f\", allow_fragments=False)\n",
    ));
    assert_ok(&prog(
        "    auto p = url.parse(\"http://h/p#f\", allow_fragments=False)\n",
    ));
    assert_ok(&prog(
        "    auto u = url.join(\"http://h/a\", \"b#f\", allow_fragments=False)\n",
    ));
    // unparse round-trips a ParseResult.
    assert_ok(&prog(
        "    auto s = url.unparse(url.parse(\"http://h/a;x=1?q#f\"))\n",
    ));
    // unknown keyword rejected.
    assert_code(&prog("    auto d = url.defrag(\"x\", foo=1)\n"), "ZAP4023");
    // wrong option types.
    assert_code(
        &prog("    auto p = url.parse(\"x\", allow_fragments=\"y\")\n"),
        "ZAP4024",
    );
    assert_code(
        &prog("    auto u = url.join(\"a\", \"b\", allow_fragments=1)\n"),
        "ZAP4024",
    );
}

#[test]
fn io_keyword_reorder_and_unknown() {
    assert_ok(&prog(
        "    auto fd = io.open(path=\"/tmp/x\", mode=\"r\")\n",
    ));
    assert_ok(&prog(
        "    auto fd = io.open(mode=\"r\", path=\"/tmp/x\")\n",
    ));
    assert_code(
        &prog("    auto fd = io.open(path=\"/tmp/x\", flags=\"r\")\n"),
        "ZAP4023",
    );
}

#[test]
fn signal_notify_keyword_and_unknown() {
    assert_ok(&prog("    auto ch = signal.notify(sig=Signal.SIGINT)\n"));
    assert_code(
        &prog("    auto ch = signal.notify(signum=Signal.SIGINT)\n"),
        "ZAP4023",
    );
}

#[test]
fn url_io_signal_positional_unchanged() {
    assert_ok(&prog("    auto q = url.quote(\"a b\")\n"));
    assert_ok(&prog("    auto fd = io.open(\"/tmp/x\", \"r\")\n"));
    assert_ok(&prog("    auto ch = signal.notify(Signal.SIGINT)\n"));
    // #1685 / #1684 positional forms unchanged.
    assert_ok(&prog("    auto b = io.isatty(1)\n"));
    assert_ok(&prog("    auto s = sys.getpass(\"PIN: \")\n"));
}

// ---------------------------------------------------------------------------
// math / net.
// ---------------------------------------------------------------------------

#[test]
fn math_keyword_and_reorder() {
    assert_ok(&prog("    auto y = math.sqrt(x=2.0)\n"));
    assert_ok(&prog("    auto p = math.pow(x=2.0, y=10.0)\n"));
    assert_ok(&prog("    auto p = math.pow(y=10.0, x=2.0)\n"));
    assert_ok(&prog("    auto a = math.atan2(y=1.0, x=1.0)\n"));
}

#[test]
fn math_unknown_keyword_rejected() {
    assert_code(&prog("    auto y = math.sqrt(value=2.0)\n"), "ZAP4023");
}

// --- #973 scalar additions: keyword binding across the new surface ----------

#[test]
fn math_new_scalar_keywords() {
    // Unary f64 -> f64 additions bind their `x`.
    assert_ok(&prog("    auto a = math.degrees(x=3.14)\n"));
    assert_ok(&prog("    auto b = math.radians(x=180.0)\n"));
    assert_ok(&prog("    auto c = math.sinh(x=1.0)\n"));
    assert_ok(&prog("    auto d = math.cbrt(x=27.0)\n"));
    assert_ok(&prog("    auto e = math.gamma(x=5.0)\n"));
    // Binary compose forms, including reordering.
    assert_ok(&prog("    auto f = math.copysign(x=1.0, y=-2.0)\n"));
    assert_ok(&prog("    auto g = math.copysign(y=-2.0, x=1.0)\n"));
    assert_ok(&prog("    auto h = math.ldexp(x=1.5, i=3)\n"));
}

#[test]
fn math_integer_math_keywords() {
    // comb / perm / factorial / isqrt bind keywords (perm's `k` is optional).
    assert_ok(&prog("    auto c = math.comb(n=5, k=2)\n"));
    assert_ok(&prog("    auto d = math.perm(k=2, n=5)\n"));
    assert_ok(&prog("    auto e = math.factorial(n=6)\n"));
    assert_ok(&prog("    auto f = math.isqrt(n=17)\n"));
}

// gcd / lcm / hypot are variadic and positional-only (CPython, #1775): any
// number of positional arguments, no keywords.
#[test]
fn math_variadic_positional_forms() {
    assert_ok(&prog("    auto a = math.gcd()\n"));
    assert_ok(&prog("    auto b = math.gcd(12)\n"));
    assert_ok(&prog("    auto c = math.gcd(12, 8, 4)\n"));
    assert_ok(&prog("    auto d = math.lcm()\n"));
    assert_ok(&prog("    auto e = math.lcm(4, 6, 8)\n"));
    assert_ok(&prog("    auto f = math.hypot()\n"));
    assert_ok(&prog("    auto g = math.hypot(3.0)\n"));
    assert_ok(&prog("    auto h = math.hypot(1.0, 2.0, 2.0)\n"));
}

#[test]
fn math_variadic_rejects_keyword() {
    // Positional-only: a keyword argument is rejected (ZAP4023).
    assert_code(&prog("    auto a = math.gcd(a=12, b=8)\n"), "ZAP4023");
    assert_code(&prog("    auto b = math.lcm(a=4, b=6)\n"), "ZAP4023");
    assert_code(&prog("    auto c = math.hypot(x=1.0, y=2.0)\n"), "ZAP4023");
}

// #1775: optional trailing params (log base, perm k, nextafter steps,
// prod start) and the new unary / classify / sign functions.
#[test]
fn math_1775_optional_and_new_surface() {
    // log(x) and log(x, base); base binds as a keyword too.
    assert_ok(&prog("    auto a = math.log(8.0)\n"));
    assert_ok(&prog("    auto b = math.log(8.0, 2.0)\n"));
    assert_ok(&prog("    auto c = math.log(x=8.0, base=2.0)\n"));
    // perm(n) and perm(n, k).
    assert_ok(&prog("    auto d = math.perm(5)\n"));
    assert_ok(&prog("    auto e = math.perm(5, 2)\n"));
    // nextafter(x, y) and nextafter(x, y, steps).
    assert_ok(&prog("    auto f = math.nextafter(1.0, 2.0)\n"));
    assert_ok(&prog("    auto g = math.nextafter(1.0, 2.0, steps=3)\n"));
    // prod(iterable, start=).
    assert_ok(&prog(
        "    auto xs = [1, 2, 3]\n    auto p = math.prod(xs)\n",
    ));
    assert_ok(&prog(
        "    auto ys = [1, 2, 3]\n    auto q = math.prod(ys, start=10)\n",
    ));
    // New unary / classify / sign functions.
    assert_ok(&prog("    auto u = math.ulp(1.0)\n"));
    assert_ok(&prog("    auto mx = math.fmax(x=1.0, y=2.0)\n"));
    assert_ok(&prog("    auto mn = math.fmin(1.0, 2.0)\n"));
    assert_ok(&prog("    bool n = math.isnormal(1.0)\n"));
    assert_ok(&prog("    bool s = math.issubnormal(1.0)\n"));
    assert_ok(&prog("    bool sb = math.signbit(x=-1.0)\n"));
}

// isclose: the two tolerances are optional keyword args with defaults. All four
// supply patterns must bind, including the interior-hole case (abs_tol given,
// rel_tol defaulted via SeamDefault::Float).

#[test]
fn math_isclose_default_tolerances() {
    assert_ok(&prog("    auto a = math.isclose(1.0, 1.0)\n"));
}

#[test]
fn math_isclose_rel_tol_only() {
    assert_ok(&prog("    auto a = math.isclose(1.0, 1.1, rel_tol=0.2)\n"));
}

#[test]
fn math_isclose_abs_tol_only_fills_interior_rel_tol() {
    // `rel_tol` is an INTERIOR optional here — the binder fills it from its
    // SeamDefault::Float("1e-9") so the call binds (the #986 interior-hole path
    // generalized to a float default, D-0234).
    assert_ok(&prog("    auto a = math.isclose(1.0, 1.0, abs_tol=0.1)\n"));
}

#[test]
fn math_isclose_both_tolerances_reordered() {
    assert_ok(&prog(
        "    auto a = math.isclose(a=1.0, b=1.1, abs_tol=0.1, rel_tol=0.2)\n",
    ));
}

#[test]
fn math_isclose_unknown_keyword_rejected() {
    assert_code(
        &prog("    auto a = math.isclose(1.0, 1.0, tol=0.1)\n"),
        "ZAP4023",
    );
}

#[test]
fn math_reduction_keywords() {
    assert_ok(&prog(
        "    auto xs = [1.0, 2.0, 3.0]\n    auto s = math.fsum(xs=xs)\n",
    ));
    assert_ok(&prog(
        "    auto p = [1.0, 2.0]\n    auto q = [3.0, 4.0]\n    auto d = math.dist(p=p, q=q)\n",
    ));
    assert_ok(&prog(
        "    auto p = [1.0, 2.0]\n    auto q = [3.0, 4.0]\n    auto s = math.sumprod(q=q, p=p)\n",
    ));
}

#[test]
fn net_keyword_reorder_and_unknown() {
    assert_ok(&prog(
        "    auto l = net.listen(host=\"0.0.0.0\", port=8080)\n",
    ));
    assert_ok(&prog(
        "    auto l = net.listen(port=8080, host=\"0.0.0.0\")\n",
    ));
    assert_ok(&prog(
        "    auto c = net.connect(\"h\", 80)\n    auto s = net.recv(conn=c, n=10)\n",
    ));
    assert_code(
        &prog("    auto l = net.listen(host=\"0.0.0.0\", porta=8080)\n"),
        "ZAP4023",
    );
    // The two bounded dials take a `deadline_ns` keyword (#1158), reorderable.
    assert_ok(&prog(
        "    auto c = net.connect_deadline(host=\"localhost\", port=80, deadline_ns=0)\n",
    ));
    assert_ok(&prog(
        "    auto c = net.connect_deadline(deadline_ns=0, port=80, host=\"h\")\n",
    ));
    assert_ok(&prog(
        "    auto c = net.connect_ip_deadline(ip=\"127.0.0.1\", port=80, deadline_ns=0)\n",
    ));
    assert_code(
        &prog("    auto c = net.connect_deadline(host=\"h\", port=80, deadline=0)\n"),
        "ZAP4023",
    );
}

#[test]
fn math_net_positional_unchanged() {
    assert_ok(&prog("    auto p = math.pow(2.0, 10.0)\n"));
    assert_ok(&prog("    auto l = net.listen(\"0.0.0.0\", 8080)\n"));
    assert_ok(&prog("    auto c = net.connect_deadline(\"h\", 80, 0)\n"));
    assert_ok(&prog(
        "    auto c = net.connect_ip_deadline(\"127.0.0.1\", 80, 0)\n",
    ));
}

// --- #2395 recv_into: the `nbytes` byte cap is an optional-trailing keyword
// (SeamDefault::Int("0") = fill the whole buffer).
#[test]
fn net_recv_into_nbytes_keyword() {
    let setup = "    auto c = net.connect(\"h\", 80)\n    auto buf = bytearray(64)\n";
    // Omitted (positional 2-arg), positional 3-arg, and by keyword.
    assert_ok(&prog(&format!(
        "{setup}    auto n = net.recv_into(c, buf)\n"
    )));
    assert_ok(&prog(&format!(
        "{setup}    auto n = net.recv_into(c, buf, 32)\n"
    )));
    assert_ok(&prog(&format!(
        "{setup}    auto n = net.recv_into(c, buf, nbytes=32)\n"
    )));
    // The required args bind by keyword too, in either order.
    assert_ok(&prog(&format!(
        "{setup}    auto n = net.recv_into(conn=c, buf=buf, nbytes=16)\n"
    )));
    assert_ok(&prog(&format!(
        "{setup}    auto n = net.recv_into(nbytes=16, buf=buf, conn=c)\n"
    )));
    // An unknown keyword is rejected.
    assert_code(
        &prog(&format!(
            "{setup}    auto n = net.recv_into(c, buf, nbyte=16)\n"
        )),
        "ZAP4023",
    );
}

// --- #1261 IP presentation<->wire: keyword binding on `family`/`text`/`packed`.
#[test]
fn net_inet_pton_ntop_keyword_reorder_and_unknown() {
    // inet_pton(family, text) binds both keywords, in either order.
    assert_ok(&prog(
        "    auto b = net.inet_pton(family=\"ipv4\", text=\"1.2.3.4\")\n",
    ));
    assert_ok(&prog(
        "    auto b = net.inet_pton(text=\"::1\", family=\"ipv6\")\n",
    ));
    // inet_ntop(family, packed) binds both keywords, in either order.
    assert_ok(&prog(
        "    auto s = net.inet_ntop(family=\"ipv4\", packed=bytes([1, 2, 3, 4]))\n",
    ));
    assert_ok(&prog(
        "    auto s = net.inet_ntop(packed=bytes([0, 1]), family=\"ipv6\")\n",
    ));
    // Positional forms are unchanged.
    assert_ok(&prog("    auto b = net.inet_pton(\"ipv6\", \"::1\")\n"));
    assert_ok(&prog(
        "    auto s = net.inet_ntop(\"ipv4\", bytes([0, 0, 0, 0]))\n",
    ));
    // An unknown keyword is a bind-time error on both.
    assert_code(
        &prog("    auto b = net.inet_pton(family=\"ipv4\", txt=\"1.2.3.4\")\n"),
        "ZAP4023",
    );
    assert_code(
        &prog("    auto s = net.inet_ntop(fam=\"ipv4\", packed=bytes([1, 2, 3, 4]))\n"),
        "ZAP4023",
    );
}

#[test]
fn net_udp_keyword_reorder_and_unknown() {
    // udp_bind(sock, host, port): name-order reorder and swapped host/port.
    assert_ok(&prog(
        "    auto s = net.udp_socket()\n    net.udp_bind(sock=s, host=\"127.0.0.1\", port=0)\n",
    ));
    assert_ok(&prog(
        "    auto s = net.udp_socket()\n    net.udp_bind(port=0, host=\"127.0.0.1\", sock=s)\n",
    ));
    // udp_connect mirrors udp_bind's (sock, host, port) shape.
    assert_ok(&prog(
        "    auto s = net.udp_socket6()\n    net.udp_connect(sock=s, host=\"::1\", port=9)\n",
    ));
    // sendto(sock, data, host, port) -> int64; reordered + the 4th slot named.
    assert_ok(&prog(
        "    auto s = net.udp_socket()\n    auto n = net.sendto(data=\"ping\", sock=s, port=9, host=\"127.0.0.1\")\n",
    ));
    // recvfrom(sock, n) -> (data, host, port): keyword form + tuple destructure.
    assert_ok(&prog(
        "    auto s = net.udp_socket()\n    auto d, h, p = net.recvfrom(n=1024, sock=s)\n",
    ));
    // An unknown keyword is rejected by the central binder (ZAP4023).
    assert_code(
        &prog(
            "    auto s = net.udp_socket()\n    net.udp_bind(sock=s, host=\"127.0.0.1\", prt=0)\n",
        ),
        "ZAP4023",
    );
}

#[test]
fn net_udp_positional_unchanged() {
    assert_ok(&prog(
        "    auto s = net.udp_socket()\n    net.udp_bind(s, \"127.0.0.1\", 0)\n",
    ));
    assert_ok(&prog(
        "    auto s = net.udp_socket()\n    auto n = net.sendto(s, \"x\", \"127.0.0.1\", 9)\n",
    ));
    assert_ok(&prog(
        "    auto s = net.udp_socket()\n    auto d, h, p = net.recvfrom(s, 64)\n",
    ));
}

#[test]
fn net_dns_keyword_and_positional() {
    // lookup_host/ipv4/ipv6(name) and lookup_addr(ip): keyword + positional.
    assert_ok(&prog(
        "    auto a = net.lookup_host(name=\"example.com\")\n",
    ));
    assert_ok(&prog("    auto a = net.lookup_host(\"example.com\")\n"));
    assert_ok(&prog(
        "    auto a = net.lookup_ipv4(name=\"example.com\")\n",
    ));
    assert_ok(&prog(
        "    auto a = net.lookup_ipv6(name=\"example.com\")\n",
    ));
    assert_ok(&prog("    auto a = net.lookup_addr(ip=\"127.0.0.1\")\n"));
    assert_ok(&prog("    auto a = net.lookup_addr(\"127.0.0.1\")\n"));
    // The result is a list[str] — index + iterate type-check.
    assert_ok(&prog(
        "    auto a = net.lookup_host(\"h\")\n    auto first = a[0]\n    print(len(a))\n",
    ));
    // An unknown keyword is rejected by the central binder (ZAP4023).
    assert_code(
        &prog("    auto a = net.lookup_host(host=\"example.com\")\n"),
        "ZAP4023",
    );
}

#[test]
fn net_unix_keyword_and_positional() {
    // Stream: listen_unix / connect_unix take a single `path`.
    assert_ok(&prog(
        "    auto l = net.listen_unix(path=\"/tmp/x.sock\")\n",
    ));
    assert_ok(&prog("    auto c = net.connect_unix(\"/tmp/x.sock\")\n"));
    // Datagram: unixgram_bind / sendto_unix / recvfrom_unix, keyword-reordered.
    assert_ok(&prog(
        "    auto s = net.unixgram_socket()\n    net.unixgram_bind(path=\"/tmp/d.sock\", sock=s)\n",
    ));
    assert_ok(&prog(
        "    auto s = net.unixgram_socket()\n    auto n = net.sendto_unix(data=\"x\", sock=s, path=\"/tmp/d.sock\")\n",
    ));
    assert_ok(&prog(
        "    auto s = net.unixgram_socket()\n    auto d, p = net.recvfrom_unix(sock=s, n=64)\n",
    ));
    // recvfrom_unix yields a (str, str) tuple — positional destructure too.
    assert_ok(&prog(
        "    auto s = net.unixgram_socket()\n    auto d, p = net.recvfrom_unix(s, 64)\n",
    ));
    // An unknown keyword is rejected by the central binder (ZAP4023).
    assert_code(
        &prog("    auto l = net.listen_unix(file=\"/tmp/x.sock\")\n"),
        "ZAP4023",
    );
    // peer_cred(sock) -> (uid, gid, pid): keyword + positional destructure.
    assert_ok(&prog(
        "    auto s = net.udp_socket()\n    auto u, g, p = net.peer_cred(sock=s)\n",
    ));
    assert_ok(&prog(
        "    auto s = net.udp_socket()\n    auto u, g, p = net.peer_cred(s)\n",
    ));
}

#[test]
fn net_sockopt_keyword_and_positional() {
    // Setters take (sock, on|nbytes), reorderable by name.
    assert_ok(&prog(
        "    auto s = net.udp_socket()\n    net.set_reuseaddr(on=True, sock=s)\n",
    ));
    assert_ok(&prog(
        "    auto s = net.udp_socket()\n    net.set_nodelay(s, True)\n",
    ));
    assert_ok(&prog(
        "    auto s = net.udp_socket()\n    net.set_recv_buffer(nbytes=65536, sock=s)\n",
    ));
    assert_ok(&prog(
        "    auto s = net.udp_socket()\n    net.set_send_buffer(s, 65536)\n",
    ));
    // Getters: bool getters feed a condition; int getters feed arithmetic.
    assert_ok(&prog(
        "    auto s = net.udp_socket()\n    if net.get_nodelay(sock=s):\n        print(1)\n",
    ));
    assert_ok(&prog(
        "    auto s = net.udp_socket()\n    auto n = net.get_recv_buffer(s) + 1\n",
    ));
    // An unknown keyword is rejected by the central binder (ZAP4023).
    assert_code(
        &prog("    auto s = net.udp_socket()\n    net.set_nodelay(sock=s, enable=True)\n"),
        "ZAP4023",
    );
}

#[test]
fn net_keepalive_interval_keyword_and_positional() {
    // Setters take (sock, seconds|count), reorderable by name.
    assert_ok(&prog(
        "    auto s = net.udp_socket()\n    net.set_keepalive_idle(seconds=60, sock=s)\n",
    ));
    assert_ok(&prog(
        "    auto s = net.udp_socket()\n    net.set_keepalive_interval(s, 10)\n",
    ));
    assert_ok(&prog(
        "    auto s = net.udp_socket()\n    net.set_keepalive_count(count=5, sock=s)\n",
    ));
    // Getters -> int64 feed arithmetic.
    assert_ok(&prog(
        "    auto s = net.udp_socket()\n    auto n = net.get_keepalive_idle(s) + net.get_keepalive_count(sock=s)\n",
    ));
    // An unknown keyword is rejected by the central binder (ZAP4023).
    assert_code(
        &prog("    auto s = net.udp_socket()\n    net.set_keepalive_idle(sock=s, secs=60)\n"),
        "ZAP4023",
    );
}

#[test]
fn net_multicast_keyword_and_positional() {
    // join/leave take (sock, group); reorderable by name.
    assert_ok(&prog(
        "    auto s = net.udp_socket()\n    net.join_multicast(group=\"239.1.2.3\", sock=s)\n",
    ));
    assert_ok(&prog(
        "    auto s = net.udp_socket()\n    net.leave_multicast(s, \"239.1.2.3\")\n",
    ));
    // sender options: ttl (hops) and loopback (bool).
    assert_ok(&prog(
        "    auto s = net.udp_socket()\n    net.set_multicast_ttl(sock=s, hops=1)\n",
    ));
    assert_ok(&prog(
        "    auto s = net.udp_socket()\n    net.set_multicast_loopback(s, True)\n",
    ));
    // An unknown keyword is rejected by the central binder (ZAP4023).
    assert_code(
        &prog(
            "    auto s = net.udp_socket()\n    net.join_multicast(sock=s, addr=\"239.1.2.3\")\n",
        ),
        "ZAP4023",
    );
}

// ---------------------------------------------------------------------------
// linalg — LAPACK-backed linear algebra; NumPy names (a / b / n / x / ord).
// The check facet only infers + arity-checks (arrays type loosely), so these
// exercise the central binder, not linalg's own typing.
// ---------------------------------------------------------------------------

// A real 2-D array operand: #2133 now rejects a non-array (e.g. a nested list)
// at check time, so these binder tests use `array[f64]` rather than a raw list.
const MAT: &str = "    auto m = array[f64]([[1.0, 2.0], [3.0, 4.0]])\n";

#[test]
fn linalg_keyword_and_reorder() {
    assert_ok(&prog(&format!("{MAT}    auto r = linalg.inv(a=m)\n")));
    assert_ok(&prog(&format!(
        "{MAT}    auto r = linalg.solve(a=m, b=m)\n"
    )));
    // Reordered: solve(b=, a=) must still land a in slot 0.
    assert_ok(&prog(&format!(
        "{MAT}    auto r = linalg.solve(b=m, a=m)\n"
    )));
    assert_ok(&prog(&format!(
        "{MAT}    auto r = linalg.matrix_power(a=m, n=2)\n"
    )));
}

#[test]
fn linalg_optional_ord_by_name() {
    assert_ok(&prog(&format!("{MAT}    auto d = linalg.norm(x=m)\n")));
    assert_ok(&prog(&format!(
        "{MAT}    auto d = linalg.norm(x=m, ord=2)\n"
    )));
}

#[test]
fn linalg_unknown_keyword_rejected() {
    assert_code(
        &prog(&format!("{MAT}    auto r = linalg.inv(matrix=m)\n")),
        "ZAP4023",
    );
}

#[test]
fn linalg_positional_unchanged() {
    assert_ok(&prog(&format!("{MAT}    auto r = linalg.solve(m, m)\n")));
}

// ---------------------------------------------------------------------------
// tls — client/server TLS; ctx / capath / keyfile optional trailing.
// ---------------------------------------------------------------------------

#[test]
fn tls_keyword_and_reorder() {
    assert_ok(&prog("    auto c = tls.connect(host=\"h\", port=443)\n"));
    assert_ok(&prog("    auto c = tls.connect(port=443, host=\"h\")\n"));
    assert_ok(&prog(
        "    auto c = tls.connect(\"h\", 443)\n    auto s = tls.recv(conn=c, n=16)\n",
    ));
    assert_ok(&prog(
        "    auto c = tls.connect(\"h\", 443)\n    auto k = tls.send(conn=c, data=\"x\")\n",
    ));
}

#[test]
fn tls_optional_trailing_by_name() {
    assert_ok(&prog(
        "    auto ctx = tls.SSLContext()\n    tls.load_verify_locations(ctx=ctx, cafile=\"/tmp/ca.pem\")\n",
    ));
    assert_ok(&prog(
        "    auto ctx = tls.SSLContext()\n    tls.load_cert_chain(ctx=ctx, certfile=\"/tmp/c.pem\", keyfile=\"/tmp/k.pem\")\n",
    ));
}

#[test]
fn tls_unknown_keyword_rejected() {
    assert_code(
        &prog("    auto c = tls.connect(host=\"h\", porta=443)\n"),
        "ZAP4023",
    );
}

#[test]
fn tls_positional_unchanged() {
    assert_ok(&prog("    auto c = tls.connect(\"h\", 443)\n"));
}

#[test]
fn tls_connect_timeout_and_accept_handshake_timeout() {
    // #2010: connect(timeout=) — the optional interior `ctx` defaults to None so
    // a timeout-only call binds with no context.
    assert_ok(&prog(
        "    auto c = tls.connect(\"h\", 443, timeout=5000)\n",
    ));
    assert_ok(&prog(
        "    auto c = tls.connect(host=\"h\", port=443, timeout=5000)\n",
    ));
    // connect with both an explicit context and a timeout.
    assert_ok(&prog(
        "    auto ctx = tls.create_default_context()\n    auto c = tls.connect(\"h\", 443, ctx, timeout=5000)\n",
    ));
    assert_ok(&prog(
        "    auto ctx = tls.create_default_context()\n    auto c = tls.connect(\"h\", 443, ctx=ctx, timeout=5000)\n",
    ));
    // #2010: accept(handshake_timeout=) bounds the deferred server handshake.
    assert_ok(&prog(
        "    tls.Listener l = tls.listen(\"127.0.0.1\", 8443, \"c.pem\", \"k.pem\")\n    tls.Conn c = tls.accept(l, handshake_timeout=10000)\n",
    ));
    assert_ok(&prog(
        "    tls.Listener l = tls.listen(\"127.0.0.1\", 8443, \"c.pem\", \"k.pem\")\n    tls.Conn c = tls.accept(l)\n",
    ));
}

#[test]
fn tls_connect_timeout_type_checked() {
    // timeout must be an int.
    assert_code(
        &prog("    auto c = tls.connect(\"h\", 443, timeout=\"soon\")\n"),
        "ZAP4024",
    );
}

#[test]
fn tls_accept_unknown_keyword_rejected() {
    assert_code(
        &prog(
            "    tls.Listener l = tls.listen(\"127.0.0.1\", 8443, \"c.pem\", \"k.pem\")\n    auto c = tls.accept(l, handshake_timeoutt=1)\n",
        ),
        "ZAP4023",
    );
}

// --- PR2 context configuration (#2020/#2022/#2024) ---

#[test]
fn tls_ctx_constructors_purpose_and_sources() {
    // create_default_context: all optional, keyword-bindable, reorderable.
    assert_ok(&prog("    auto ctx = tls.create_default_context()\n"));
    assert_ok(&prog(
        "    auto ctx = tls.create_default_context(tls.PURPOSE_CLIENT_AUTH)\n",
    ));
    assert_ok(&prog(
        "    auto ctx = tls.create_default_context(cadata=\"-----BEGIN-----\")\n",
    ));
    assert_ok(&prog(
        "    auto ctx = tls.create_default_context(purpose=tls.PURPOSE_SERVER_AUTH, cafile=\"/tmp/ca.pem\")\n",
    ));
    // SSLContext with an optional purpose.
    assert_ok(&prog("    auto ctx = tls.SSLContext()\n"));
    assert_ok(&prog(
        "    auto ctx = tls.SSLContext(tls.PURPOSE_CLIENT_AUTH)\n",
    ));
    assert_ok(&prog(
        "    auto ctx = tls.SSLContext(purpose=tls.PURPOSE_CLIENT_AUTH)\n",
    ));
}

#[test]
fn tls_load_cadata_and_password_keywords() {
    // load_verify_locations gains cadata; load_cert_chain gains password.
    assert_ok(&prog(
        "    auto ctx = tls.SSLContext()\n    tls.load_verify_locations(ctx, cadata=\"-----BEGIN-----\")\n",
    ));
    assert_ok(&prog(
        "    auto ctx = tls.SSLContext()\n    tls.load_verify_locations(ctx=ctx, cafile=\"/tmp/ca.pem\", capath=\"/tmp/d\", cadata=\"pem\")\n",
    ));
    assert_ok(&prog(
        "    auto ctx = tls.SSLContext()\n    tls.load_cert_chain(ctx, \"/tmp/c.pem\", password=\"secret\")\n",
    ));
    assert_ok(&prog(
        "    auto ctx = tls.SSLContext()\n    tls.load_cert_chain(ctx=ctx, certfile=\"/tmp/c.pem\", keyfile=\"/tmp/k.pem\", password=\"secret\")\n",
    ));
}

#[test]
fn tls_config_setters_and_constants() {
    let p = "    auto ctx = tls.create_default_context()\n";
    assert_ok(&prog(&format!(
        "{p}    tls.set_minimum_version(ctx, tls.TLS1_3)\n"
    )));
    assert_ok(&prog(&format!(
        "{p}    tls.set_maximum_version(ctx, version=tls.TLS1_2)\n"
    )));
    assert_ok(&prog(&format!(
        "{p}    tls.set_ciphers(ctx, \"ECDHE+AESGCM\")\n"
    )));
    assert_ok(&prog(&format!(
        "{p}    tls.set_ciphersuites(ctx, \"TLS_AES_256_GCM_SHA384\")\n"
    )));
    assert_ok(&prog(&format!("{p}    auto cs = tls.get_ciphers(ctx)\n")));
    assert_ok(&prog(&format!(
        "{p}    tls.set_alpn_protocols(ctx, [\"h2\", \"http/1.1\"])\n"
    )));
    assert_ok(&prog(&format!(
        "{p}    tls.set_check_hostname(ctx, False)\n"
    )));
    assert_ok(&prog(&format!(
        "{p}    tls.set_verify_mode(ctx, tls.CERT_REQUIRED)\n"
    )));
    assert_ok(&prog(&format!(
        "{p}    auto m = tls.get_verify_mode(ctx)\n"
    )));
    assert_ok(&prog(&format!(
        "{p}    tls.set_verify_flags(ctx, tls.VERIFY_CRL_CHECK_LEAF)\n"
    )));
    assert_ok(&prog(&format!(
        "{p}    tls.set_options(ctx, tls.OP_NO_COMPRESSION)\n"
    )));
    assert_ok(&prog(&format!(
        "{p}    tls.set_default_verify_paths(ctx)\n    tls.load_default_certs(ctx)\n"
    )));
    assert_ok(&prog(&format!(
        "{p}    auto certs = tls.get_ca_certs(ctx)\n    auto st = tls.cert_store_stats(ctx)\n"
    )));
}

#[test]
fn tls_constants_are_int() {
    // The policy constants are flat module int64 values (not a tier-1 enum).
    assert_ok(&prog(
        "    int64 a = tls.CERT_NONE\n    int64 b = tls.CERT_OPTIONAL\n    int64 c = tls.CERT_REQUIRED\n",
    ));
    assert_ok(&prog(
        "    int64 a = tls.TLS1\n    int64 b = tls.TLS1_1\n    int64 c = tls.TLS1_2\n    int64 d = tls.TLS1_3\n",
    ));
    assert_ok(&prog(
        "    int64 a = tls.PURPOSE_SERVER_AUTH\n    int64 b = tls.PURPOSE_CLIENT_AUTH\n",
    ));
    assert_ok(&prog(
        "    int64 a = tls.VERIFY_CRL_CHECK_LEAF\n    int64 b = tls.VERIFY_CRL_CHECK_CHAIN\n    int64 c = tls.VERIFY_X509_STRICT\n",
    ));
    assert_ok(&prog(
        "    int64 a = tls.OP_NO_COMPRESSION\n    int64 b = tls.OP_CIPHER_SERVER_PREFERENCE\n    int64 c = tls.OP_NO_TICKET\n",
    ));
}

#[test]
fn tls_selected_alpn_protocol_takes_a_conn() {
    assert_ok(&prog(
        "    auto c = tls.connect(\"h\", 443)\n    auto p = tls.selected_alpn_protocol(c)\n",
    ));
    // A context is not a connection.
    assert_code(
        &prog(
            "    auto ctx = tls.create_default_context()\n    auto p = tls.selected_alpn_protocol(ctx)\n",
        ),
        "ZAP4024",
    );
}

#[test]
fn tls_listen_context_overload() {
    // #2024: the 3-arg context form and the 4-arg cert/key form both type-check.
    assert_ok(&prog(
        "    auto ctx = tls.create_default_context(tls.PURPOSE_CLIENT_AUTH)\n    tls.Listener l = tls.listen(\"0.0.0.0\", 8443, ctx)\n",
    ));
    assert_ok(&prog(
        "    tls.Listener l = tls.listen(\"0.0.0.0\", 8443, \"c.pem\", \"k.pem\")\n",
    ));
}

#[test]
fn tls_set_sni_cert_keywords() {
    assert_ok(&prog(
        "    auto ctx = tls.create_default_context(tls.PURPOSE_CLIENT_AUTH)\n    tls.set_sni_cert(ctx, \"a.example\", \"a.pem\", \"a.key\")\n",
    ));
    assert_ok(&prog(
        "    auto ctx = tls.create_default_context(tls.PURPOSE_CLIENT_AUTH)\n    tls.set_sni_cert(ctx, servername=\"b.example\", certfile=\"b.pem\")\n",
    ));
}

#[test]
fn tls_config_wrong_handle_kind_rejected() {
    // A connection is not a context (and vice versa).
    assert_code(
        &prog(
            "    auto c = tls.connect(\"h\", 443)\n    tls.set_verify_mode(c, tls.CERT_REQUIRED)\n",
        ),
        "ZAP4024",
    );
    // set_alpn_protocols wants a list[str], not a dict (ordered!) or a str.
    assert_code(
        &prog(
            "    auto ctx = tls.create_default_context()\n    tls.set_alpn_protocols(ctx, \"h2\")\n",
        ),
        "ZAP4024",
    );
}

#[test]
fn tls_config_unknown_keyword_rejected() {
    assert_code(
        &prog(
            "    auto ctx = tls.create_default_context()\n    tls.set_verify_mode(ctx, modee=tls.CERT_REQUIRED)\n",
        ),
        "ZAP4023",
    );
}

// ---------------------------------------------------------------------------
// tls — PR3 (#2019 inspection, #2026 upgrade / wrap_bio, #2406 resumption).
// ---------------------------------------------------------------------------

#[test]
fn tls_inspection_calls_take_a_conn() {
    // #2019: every peer/connection inspection call takes a tls.Conn.
    let c = "    auto c = tls.connect(\"h\", 443)\n";
    assert_ok(&prog(&format!(
        "{c}    auto subj, iss, sans, nb, na, ser, ver = tls.getpeercert(c)\n"
    )));
    assert_ok(&prog(&format!(
        "{c}    auto der = tls.getpeercert_der(c)\n"
    )));
    assert_ok(&prog(&format!("{c}    auto v = tls.version(c)\n")));
    assert_ok(&prog(&format!(
        "{c}    auto name, proto, bits = tls.cipher(c)\n"
    )));
    assert_ok(&prog(&format!(
        "{c}    if tls.session_reused(c):\n        pass\n"
    )));
    assert_ok(&prog(&format!("{c}    auto h = tls.server_hostname(c)\n")));
    assert_ok(&prog(&format!(
        "{c}    auto chain = tls.get_verified_chain(c)\n"
    )));
    // keyword form.
    assert_ok(&prog(&format!(
        "{c}    auto cert = tls.getpeercert(conn=c)\n"
    )));
    // A context is not a connection.
    assert_code(
        &prog("    auto ctx = tls.create_default_context()\n    auto v = tls.version(ctx)\n"),
        "ZAP4024",
    );
}

#[test]
fn tls_module_cert_helpers() {
    // #2019: module-level helpers. get_server_certificate's timeout is optional.
    assert_ok(&prog(
        "    auto pem = tls.get_server_certificate(\"h\", 443)\n",
    ));
    assert_ok(&prog(
        "    auto pem = tls.get_server_certificate(\"h\", 443, timeout=5000)\n",
    ));
    assert_ok(&prog(
        "    auto pem = tls.get_server_certificate(host=\"h\", port=443)\n",
    ));
    assert_ok(&prog(
        "    auto der = tls.PEM_cert_to_DER_cert(\"-----BEGIN-----\")\n    auto pem = tls.DER_cert_to_PEM_cert(der)\n",
    ));
    assert_ok(&prog(
        "    auto s = tls.cert_time_to_seconds(\"Jan  1 00:00:00 2025 GMT\")\n",
    ));
}

#[test]
fn tls_wrap_socket_and_unwrap_keywords() {
    // #2026: wrap_socket takes a net.Socket; the optionals are keyword-bindable.
    assert_ok(&prog(
        "    auto s = net.connect(\"h\", 25)\n    auto c = tls.wrap_socket(s, \"h\")\n",
    ));
    assert_ok(&prog(
        "    auto s = net.connect(\"h\", 25)\n    auto c = tls.wrap_socket(s, server_hostname=\"h\", timeout=3000)\n",
    ));
    assert_ok(&prog(
        "    auto ctx = tls.create_default_context()\n    auto s = net.connect(\"h\", 25)\n    auto c = tls.wrap_socket(s, ctx=ctx)\n",
    ));
    assert_ok(&prog(
        "    auto ctx = tls.create_default_context(tls.PURPOSE_CLIENT_AUTH)\n    auto s = net.connect(\"h\", 25)\n    auto c = tls.wrap_socket(s, ctx=ctx, server_side=True)\n",
    ));
    // unwrap reverses it, back to a net.Socket.
    assert_ok(&prog(
        "    auto s = net.connect(\"h\", 25)\n    auto c = tls.wrap_socket(s, \"h\")\n    auto back = tls.unwrap(c)\n    net.send(back, \"X\")\n",
    ));
    // wrap_socket wants a net.Socket, not a tls.Conn.
    assert_code(
        &prog("    auto c = tls.connect(\"h\", 443)\n    auto c2 = tls.wrap_socket(c, \"h\")\n"),
        "ZAP4024",
    );
}

#[test]
fn tls_wrap_bio_and_sslobject() {
    // #2026: the memory-BIO engine surface.
    let m = "    auto inc = tls.membio()\n    auto out = tls.membio()\n";
    assert_ok(&prog(&format!(
        "{m}    auto o = tls.wrap_bio(inc, out, server_hostname=\"h\")\n    tls.obj_do_handshake(o)\n"
    )));
    assert_ok(&prog(&format!(
        "{m}    auto o = tls.wrap_bio(inc, out)\n    auto d = tls.obj_read(o, 1024)\n    auto n = tls.obj_write(o, \"hi\")\n    tls.obj_unwrap(o)\n"
    )));
    assert_ok(&prog(&format!(
        "{m}    tls.membio_write(inc, b\"ct\")\n    auto p = tls.membio_pending(inc)\n    auto r = tls.membio_read(inc, 16)\n    tls.membio_write_eof(inc)\n"
    )));
    // wrap_bio with a server context.
    assert_ok(&prog(&format!(
        "    auto ctx = tls.create_default_context(tls.PURPOSE_CLIENT_AUTH)\n{m}    auto o = tls.wrap_bio(inc, out, ctx=ctx, server_side=True)\n"
    )));
    // obj_* want a tls.SSLObject; a MemBio is not one.
    assert_code(
        &prog(&format!("{m}    tls.obj_do_handshake(inc)\n")),
        "ZAP4024",
    );
    // wrap_bio wants MemBio arguments; a context is not a MemBio.
    assert_code(
        &prog("    auto ctx = tls.create_default_context()\n    auto o = tls.wrap_bio(ctx, ctx)\n"),
        "ZAP4024",
    );
}

#[test]
fn tls_set_session_reuse_and_reused() {
    // #2406: set_session_reuse(ctx, on); session_reused(conn) -> bool.
    assert_ok(&prog(
        "    auto ctx = tls.create_default_context()\n    tls.set_session_reuse(ctx, True)\n",
    ));
    assert_ok(&prog(
        "    auto ctx = tls.create_default_context()\n    tls.set_session_reuse(ctx=ctx, on=False)\n",
    ));
    // set_session_reuse wants a context, not a connection.
    assert_code(
        &prog("    auto c = tls.connect(\"h\", 443)\n    tls.set_session_reuse(c, True)\n"),
        "ZAP4024",
    );
}

// ---------------------------------------------------------------------------
// argparse — global singleton parser; add_option/add_int take (name, default).
// ---------------------------------------------------------------------------

#[test]
fn argparse_keyword_and_reorder() {
    assert_ok(&prog(
        "    argparse.add_option(name=\"--out\", default=\"x\")\n",
    ));
    assert_ok(&prog(
        "    argparse.add_option(default=\"x\", name=\"--out\")\n",
    ));
    assert_ok(&prog("    argparse.add_int(name=\"--n\", default=0)\n"));
    assert_ok(&prog("    argparse.set_description(description=\"d\")\n"));
    assert_ok(&prog("    auto v = argparse.get(name=\"--out\")\n"));
    assert_ok(&prog(
        "    auto xs = [\"a\"]\n    argparse.parse(argv=xs)\n",
    ));
}

#[test]
fn argparse_unknown_keyword_rejected() {
    assert_code(
        &prog("    argparse.add_option(flag=\"--out\", default=\"x\")\n"),
        "ZAP4023",
    );
}

#[test]
fn argparse_positional_unchanged() {
    assert_ok(&prog("    argparse.add_option(\"--out\", \"x\")\n"));
}

// The object-model constructor `argparse.ArgumentParser(prog="",
// description="")` (#997, D-0238): both arguments optional, keyword-bindable,
// reorderable, and defaultable through the seam.
#[test]
fn argparse_parser_ctor_keyword_and_reorder() {
    // Zero args: both default.
    assert_ok(&prog("    auto p = argparse.ArgumentParser()\n"));
    // One positional.
    assert_ok(&prog("    auto p = argparse.ArgumentParser(\"tool\")\n"));
    // Both positional.
    assert_ok(&prog(
        "    auto p = argparse.ArgumentParser(\"tool\", \"desc\")\n",
    ));
    // Both by keyword.
    assert_ok(&prog(
        "    auto p = argparse.ArgumentParser(prog=\"tool\", description=\"desc\")\n",
    ));
    // Reordered keywords.
    assert_ok(&prog(
        "    auto p = argparse.ArgumentParser(description=\"desc\", prog=\"tool\")\n",
    ));
    // A keyword with a leading hole: `prog` must default (interior fill).
    assert_ok(&prog(
        "    auto p = argparse.ArgumentParser(description=\"desc\")\n",
    ));
    // Only the leading keyword: `description` stays absent (trailing default).
    assert_ok(&prog(
        "    auto p = argparse.ArgumentParser(prog=\"tool\")\n",
    ));
}

#[test]
fn argparse_parser_ctor_unknown_keyword_rejected() {
    assert_code(
        &prog("    auto p = argparse.ArgumentParser(name=\"tool\")\n"),
        "ZAP4023",
    );
}

#[test]
fn argparse_parser_ctor_too_many_args_rejected() {
    assert_code(
        &prog("    auto p = argparse.ArgumentParser(\"a\", \"b\", \"c\", \"d\")\n"),
        "ZAP4025",
    );
}

#[test]
fn argparse_parser_ctor_bad_arg_type_rejected() {
    assert_code(
        &prog("    auto p = argparse.ArgumentParser(prog=5)\n"),
        "ZAP4024",
    );
}

// The object-model `add_argument` method (and the group variants) accept the
// `hidden=` visibility keyword (#1702). These are prelude struct methods, so
// their keyword binding resolves against the declared parameters directly (not
// a module seam); the test guards that `hidden=` is a known parameter and that
// a misspelling is still rejected.
#[test]
fn argparse_add_argument_hidden_keyword_accepted() {
    assert_ok(&prog(
        "    auto p = argparse.ArgumentParser(prog=\"demo\")\n    \
         auto a = p.add_argument(\"--internal\", action=\"store_true\", hidden=True, help=\"Compatibility flag\")\n",
    ));
}

#[test]
fn argparse_add_argument_group_hidden_keyword_accepted() {
    assert_ok(&prog(
        "    auto p = argparse.ArgumentParser(prog=\"demo\")\n    \
         auto g = p.add_argument_group(\"grp\")\n    \
         auto a = g.add_argument(\"--secret\", hidden=True)\n",
    ));
    assert_ok(&prog(
        "    auto p = argparse.ArgumentParser(prog=\"demo\")\n    \
         auto mx = p.add_mutually_exclusive_group()\n    \
         auto a = mx.add_argument(\"--json\", action=\"store_true\", hidden=True)\n",
    ));
}

#[test]
fn argparse_add_argument_unknown_keyword_rejected() {
    assert_code(
        &prog(
            "    auto p = argparse.ArgumentParser(prog=\"demo\")\n    \
             auto a = p.add_argument(\"--internal\", hiden=True)\n",
        ),
        "ZAP4023",
    );
}

#[test]
fn argparse_namespace_bool_getters_bind_name() {
    assert_ok(&prog(
        "    auto p = argparse.ArgumentParser()\n    p.add_argument(\"--flag\", type=\"bool\")\n    \
         auto ns = p.parse_args([\"--flag\", \"TRUE\"])\n    \
         ns.get_bool(name=\"flag\")\n    ns.get_bool_list(name=\"flag\")\n",
    ));
    assert_code(
        &prog(
            "    auto p = argparse.ArgumentParser()\n    auto ns = p.parse_args([])\n    \
             ns.get_bool(dest=\"flag\")\n",
        ),
        "ZAP4023",
    );
}

#[test]
fn argparse_nested_exclusive_group_accepts_required_keyword() {
    assert_ok(&prog(
        "    auto p = argparse.ArgumentParser()\n    auto g = p.add_argument_group(\"input\")\n    \
         auto mx = g.add_mutually_exclusive_group(required=True)\n    \
         mx.add_argument(\"file\", nargs=\"?\")\n",
    ));
    assert_code(
        &prog(
            "    auto p = argparse.ArgumentParser()\n    auto g = p.add_argument_group(\"input\")\n    \
             g.add_mutually_exclusive_group(mandatory=True)\n",
        ),
        "ZAP4023",
    );
}

#[test]
fn argparse_known_intermixed_args_binds_argv() {
    assert_ok(&prog(
        "    auto p = argparse.ArgumentParser()\n    p.add_argument(\"rest\", nargs=\"*\")\n    \
         auto result = p.parse_known_intermixed_args(argv=[\"item\"])\n",
    ));
    assert_code(
        &prog(
            "    auto p = argparse.ArgumentParser()\n    \
             p.parse_known_intermixed_args(args=[\"item\"])\n",
        ),
        "ZAP4023",
    );
}

#[test]
fn argparse_subparser_configuration_binds_keywords() {
    assert_ok(&prog(
        "    auto p = argparse.ArgumentParser()\n    auto s = p.add_subparsers(prog=\"tool\", help=\"commands\")\n    \
         s.add_parser(\"run\", parents=[p], prog=\"runner\", description=\"runs\", epilog=\"end\", usage=\"RUN\", add_help=False)\n",
    ));
    assert_code(
        &prog(
            "    auto p = argparse.ArgumentParser()\n    \
             p.add_subparsers().add_parser(\"run\", parent=p)\n",
        ),
        "ZAP4023",
    );
}

#[test]
fn argparse_error_constructs_and_catches_a_value_error() {
    assert_ok(&prog(
        "    auto p = argparse.ArgumentParser()\n    try:\n        p.error(message=\"invalid\")\n    \
         except argparse.ArgumentError as err:\n        ValueError base = err\n",
    ));
    assert_code(
        &prog("    auto p = argparse.ArgumentParser()\n    p.error(detail=\"invalid\")\n"),
        "ZAP4023",
    );
}

#[test]
fn argparse_extended_surface_binds_keyword_arguments() {
    assert_ok(&prog(
        "    auto p = argparse.ArgumentParser(usage=\"%(prog)s [options]\")\n    \
         p.add_argument(\"--old\", deprecated=True, help=argparse.SUPPRESS)\n    \
         p.add_argument(\"--flag\", action=argparse.BooleanOptionalAction)\n    \
         p.parse_args(argv=[])\n    p.parse_known_args()\n    \
         p.set_usage(text=\"CUSTOM\")\n    p.print_help(file=sys.stderr)\n    \
         p.print_usage(file=sys.stdout())\n",
    ));
    assert_code(
        &prog("    auto p = argparse.ArgumentParser(usage=7)\n"),
        "ZAP4024",
    );
    assert_code(
        &prog("    auto p = argparse.ArgumentParser()\n    p.print_help(stream=sys.stderr)\n"),
        "ZAP4023",
    );
}

#[test]
fn argparse_argument_group_methods_bind_deprecated() {
    assert_ok(&prog(
        "    auto p = argparse.ArgumentParser()\n    auto g = p.add_argument_group(\"input\")\n    \
         g.add_argument(\"file\", deprecated=True)\n    \
         auto mx = g.add_mutually_exclusive_group()\n    \
         mx.add_argument(\"--old\", deprecated=True, action=\"store_true\")\n",
    ));
    assert_code(
        &prog(
            "    auto p = argparse.ArgumentParser()\n    \
             p.add_mutually_exclusive_group().add_argument(\"--old\", deprecate=True)\n",
        ),
        "ZAP4023",
    );
}

// ---------------------------------------------------------------------------
// xml — DOM parse / serialize / construct.
// ---------------------------------------------------------------------------

#[test]
fn xml_keyword_binding() {
    assert_ok(&prog("    auto e = xml.parse(s=\"<a/>\")\n"));
    assert_ok(&prog(
        "    auto e = xml.element(name=\"a\")\n    auto out = xml.dumps(e=e)\n",
    ));
}

#[test]
fn xml_unknown_keyword_rejected() {
    assert_code(&prog("    auto e = xml.parse(text=\"<a/>\")\n"), "ZAP4023");
}

#[test]
fn xml_positional_unchanged() {
    assert_ok(&prog("    auto e = xml.parse(\"<a/>\")\n"));
}

// ---------------------------------------------------------------------------
// concurrent — lock-free Counter; `start` optional.
// ---------------------------------------------------------------------------

#[test]
fn concurrent_counter_keyword_and_default() {
    assert_ok(&prog("    auto c = concurrent.Counter(start=5)\n"));
    assert_ok(&prog("    auto c = concurrent.Counter()\n"));
}

#[test]
fn concurrent_unknown_keyword_rejected() {
    assert_code(
        &prog("    auto c = concurrent.Counter(initial=5)\n"),
        "ZAP4023",
    );
}

#[test]
fn concurrent_positional_unchanged() {
    assert_ok(&prog("    auto c = concurrent.Counter(5)\n"));
}

// #2069: `start` is an `int64` parameter, checked exactly like an ordinary
// user-function `int64` parameter, positional (ZAP4021) and keyword (ZAP4022).
#[test]
fn concurrent_counter_rejects_wrong_start_type_positional() {
    for arg in [
        "\"x\"", "2.9", "[1, 2]", "None", "True", "b\"x\"", "'c'", "{1: 2}",
    ] {
        assert_code(
            &prog(&format!("    auto c = concurrent.Counter({arg})\n")),
            "ZAP4021",
        );
    }
}

#[test]
fn concurrent_counter_rejects_wrong_start_type_keyword() {
    for arg in ["\"x\"", "2.9", "None", "True", "[1]"] {
        assert_code(
            &prog(&format!("    auto c = concurrent.Counter(start={arg})\n")),
            "ZAP4022",
        );
    }
}

#[test]
fn concurrent_counter_rejects_wrong_start_typed_variables() {
    for (decl, ty) in [
        ("bigint v = 123456789012345678901234567890", "bigint"),
        ("uint64 v = 7", "uint64"),
        ("float64 v = 1.5", "float"),
        ("str v = \"s\"", "str"),
        ("bool v = True", "bool"),
    ] {
        let errs = sema_errors(&prog(&format!(
            "    {decl}\n    auto c = concurrent.Counter(v)\n"
        )));
        assert!(
            errs.iter()
                .any(|(c, m)| c == "ZAP4021" && m.contains(ty) && m.contains("int64")),
            "{decl}: expected ZAP4021 naming {ty}, got {errs:?}"
        );
        let errs = sema_errors(&prog(&format!(
            "    {decl}\n    auto c = concurrent.Counter(start=v)\n"
        )));
        assert!(
            errs.iter()
                .any(|(c, m)| c == "ZAP4022" && m.contains("'start'")),
            "{decl}: expected keyword ZAP4022, got {errs:?}"
        );
    }
}

#[test]
fn concurrent_counter_accepts_int64_compatible_start() {
    for (decl, arg) in [
        ("", "0"),
        ("", "-5"),
        ("int64 v = 3", "v"),
        ("int32 v = 3", "v"),
        ("int16 v = 3", "v"),
        ("int8 v = 3", "v"),
    ] {
        let decl = if decl.is_empty() {
            String::new()
        } else {
            format!("    {decl}\n")
        };
        assert_ok(&prog(&format!(
            "{decl}    auto c = concurrent.Counter({arg})\n"
        )));
        assert_ok(&prog(&format!(
            "{decl}    auto c = concurrent.Counter(start={arg})\n"
        )));
    }
}

#[test]
fn concurrent_counter_extra_argument_still_arity_error() {
    assert_code(&prog("    auto c = concurrent.Counter(1, 2)\n"), "ZAP4025");
}

// #2069: a user type that shadows the prelude `Counter` / `Queue` makes the
// module-qualified constructor a located diagnostic naming the collision, not
// a silent miscompile (Counter) or an internal-name error (Queue).
#[test]
fn concurrent_counter_user_type_collision_is_located() {
    let src = "import concurrent\n\nstruct Counter:\n    int64 n\n\ndef main():\n    auto c = concurrent.Counter(5)\n    print(c.n)\n";
    let errs = sema_errors(src);
    assert!(
        errs.iter().any(|(c, m)| c == "ZAP3003"
            && m.contains("concurrent.Counter is unavailable")
            && m.contains("'Counter'")),
        "got {errs:?}"
    );
    assert!(
        !errs.iter().any(|(_, m)| m.contains("__concurrent_counter")),
        "internal name leaked: {errs:?}"
    );
}

#[test]
fn concurrent_queue_user_type_collision_is_located() {
    for ctor in ["concurrent.Queue()", "concurrent.Queue[int64]()"] {
        let src = format!(
            "import concurrent\n\nstruct Queue:\n    int64 n\n\ndef main():\n    auto q = {ctor}\n"
        );
        let errs = sema_errors(&src);
        assert!(
            errs.iter().any(|(c, m)| c == "ZAP3003"
                && m.contains("concurrent.Queue is unavailable")
                && m.contains("'Queue'")),
            "{ctor}: got {errs:?}"
        );
        assert!(
            !errs.iter().any(|(_, m)| m.contains("new_queue")),
            "{ctor}: internal name leaked: {errs:?}"
        );
    }
}

// #2072/#2076: the futures seam constructors / functions bind keywords by
// their prelude signatures (Python names), with defaults.
#[test]
fn concurrent_executor_keywords_and_defaults() {
    assert_ok(&prog("    auto ex = concurrent.ThreadPoolExecutor()\n"));
    assert_ok(&prog(
        "    auto ex = concurrent.ThreadPoolExecutor(max_workers=3)\n",
    ));
    assert_ok(&prog(
        "    auto ex = concurrent.ThreadPoolExecutor(thread_name_prefix=\"p\", max_workers=3)\n",
    ));
    assert_code(
        &prog("    auto ex = concurrent.ThreadPoolExecutor(max_worker=3)\n"),
        "ZAP4023",
    );
}

#[test]
fn concurrent_wait_and_as_completed_keywords() {
    let fs = "    auto ex = concurrent.ThreadPoolExecutor()\n    list[concurrent.Future[int64]] fs = [ex.submit(lambda: 1)]\n";
    assert_ok(&prog(&format!(
        "{fs}    auto r = concurrent.wait(fs=fs, timeout=1.0, return_when=concurrent.ALL_COMPLETED)\n"
    )));
    assert_ok(&prog(&format!(
        "{fs}    auto r = concurrent.wait(fs, return_when=concurrent.FIRST_EXCEPTION, timeout=None)\n"
    )));
    assert_ok(&prog(&format!(
        "{fs}    for f in concurrent.as_completed(fs=fs, timeout=2.0):\n        print(f.done())\n"
    )));
    assert_code(
        &prog(&format!(
            "{fs}    auto r = concurrent.wait(fs, when=concurrent.ALL_COMPLETED)\n"
        )),
        "ZAP4023",
    );
    assert_code(
        &prog(&format!(
            "{fs}    auto r = concurrent.as_completed(fs, deadline=1.0)\n"
        )),
        "ZAP4023",
    );
}

#[test]
fn concurrent_user_counter_alone_still_works() {
    // A user `Counter` without the module-qualified spelling is an ordinary
    // user type (#689 regression guard).
    assert_ok(
        "struct Counter:\n    int64 n\n\ndef main():\n    Counter c = Counter(5)\n    print(c.n)\n",
    );
}

#[test]
fn concurrent_queue_unshadowed_and_sync_atomic_unaffected() {
    assert_ok(&prog(
        "    concurrent.Queue[int64] q = concurrent.Queue()\n    q.push(1)\n",
    ));
    assert_ok(&prog("    auto q = concurrent.Queue[str]()\n"));
    assert_ok(&prog("    auto a = sync.Atomic[int64](0)\n"));
}

// ---------------------------------------------------------------------------
// bisect — binary search over a sorted list; Python names (a / x).
// ---------------------------------------------------------------------------

const SORTED: &str = "    auto xs = [1, 2, 3, 5]\n";

#[test]
fn bisect_keyword_and_reorder() {
    assert_ok(&prog(&format!(
        "{SORTED}    auto i = bisect.bisect_right(a=xs, x=4)\n"
    )));
    assert_ok(&prog(&format!(
        "{SORTED}    auto i = bisect.bisect_right(x=4, a=xs)\n"
    )));
    assert_ok(&prog(&format!(
        "{SORTED}    bisect.insort_left(a=xs, x=4)\n"
    )));
}

#[test]
fn bisect_unknown_keyword_rejected() {
    assert_code(
        &prog(&format!(
            "{SORTED}    auto i = bisect.bisect_right(lst=xs, x=4)\n"
        )),
        "ZAP4023",
    );
}

#[test]
fn bisect_positional_unchanged() {
    assert_ok(&prog(&format!(
        "{SORTED}    auto i = bisect.bisect_right(xs, 4)\n"
    )));
}

// ---------------------------------------------------------------------------
// heap — nlargest / nsmallest (#978, D-0236). Python names `n` / `iterable` /
// `key`; `key` is the trailing optional selector.
// ---------------------------------------------------------------------------

const HEAP_XS: &str = "    auto xs = [5, 1, 3, 2, 4]\n";

#[test]
fn heap_topk_keyword_and_reorder() {
    // Bind by name, in declared order and reversed.
    assert_ok(&prog(&format!(
        "{HEAP_XS}    auto top = heap.nlargest(n=2, iterable=xs)\n"
    )));
    assert_ok(&prog(&format!(
        "{HEAP_XS}    auto bot = heap.nsmallest(iterable=xs, n=2)\n"
    )));
}

#[test]
fn heap_topk_key_keyword() {
    // The `key=` selector binds by name alongside positional `n`/`iterable`.
    let src = format!(
        "def negate(int64 x) -> int64:\n    return -x\n\ndef f():\n{HEAP_XS}    auto top = heap.nlargest(2, xs, key=negate)\n"
    );
    assert_ok(&src);
}

#[test]
fn heap_topk_unknown_keyword_rejected() {
    // A misspelled keyword is the same ZAP4023 a user function emits.
    assert_code(
        &prog(&format!(
            "{HEAP_XS}    auto top = heap.nlargest(count=2, iterable=xs)\n"
        )),
        "ZAP4023",
    );
}

#[test]
fn heap_topk_positional_unchanged() {
    assert_ok(&prog(&format!(
        "{HEAP_XS}    auto top = heap.nlargest(2, xs)\n"
    )));
    assert_ok(&prog(&format!(
        "{HEAP_XS}    auto bot = heap.nsmallest(3, xs)\n"
    )));
}

// ---------------------------------------------------------------------------
// url parse / build (#970, D-0209). `join` is the two-argument method that most
// benefits from keywords (`base` / `ref`); the rest are single-argument and
// rowed for a uniform keyword-capable surface.
// ---------------------------------------------------------------------------

#[test]
fn url_join_keyword_and_reorder() {
    assert_ok(&prog(
        "    auto u = url.join(base=\"http://a/b/c\", ref=\"../g\")\n",
    ));
    // Reordered by name — the two same-typed str args are the reason to allow
    // keywords here (guards against an accidental base/ref swap).
    assert_ok(&prog(
        "    auto u = url.join(ref=\"../g\", base=\"http://a/b/c\")\n",
    ));
}

#[test]
fn url_join_unknown_keyword_rejected() {
    assert_code(
        &prog("    auto u = url.join(base=\"http://a/b/c\", url=\"../g\")\n"),
        "ZAP4023",
    );
}

#[test]
fn url_join_positional_unchanged() {
    assert_ok(&prog("    auto u = url.join(\"http://a/b/c\", \"../g\")\n"));
}

#[test]
fn url_split_keyword() {
    assert_ok(&prog("    auto p = url.split(s=\"http://h/path\")\n"));
}

#[test]
fn url_build_keyword() {
    assert_ok(&prog(
        "    auto p = url.split(\"http://h/path\")\n    auto s = url.build(parts=p)\n",
    ));
}

#[test]
fn url_parse_query_keyword() {
    assert_ok(&prog("    auto q = url.parse_query(q=\"a=1&b=2\")\n"));
    assert_ok(&prog("    auto q = url.parse_query_first(q=\"a=1&b=2\")\n"));
}

#[test]
fn url_encode_query_multi_keyword() {
    assert_ok(&prog(
        "    auto d = {\"a\": [\"1\", \"2\"]}\n    auto s = url.encode_query_multi(d=d)\n",
    ));
}

#[test]
fn url_parse_query_unknown_keyword_rejected() {
    assert_code(
        &prog("    auto q = url.parse_query(query=\"a=1\")\n"),
        "ZAP4023",
    );
}

// ---------------------------------------------------------------------------
// os/fs filesystem gaps (#968, D-0211): the new multi-arg methods take keywords.
// ---------------------------------------------------------------------------

#[test]
fn fs_rename_keyword_and_reorder() {
    assert_ok(&prog("    fs.rename(src=\"a\", dst=\"b\")\n"));
    assert_ok(&prog("    fs.rename(dst=\"b\", src=\"a\")\n"));
}

#[test]
fn fs_rename_unknown_keyword_rejected() {
    assert_code(&prog("    fs.rename(src=\"a\", to=\"b\")\n"), "ZAP4023");
}

#[test]
fn os_path_relpath_keyword() {
    assert_ok(&prog(
        "    auto r = os.path_relpath(path=\"/a/b\", start=\"/a\")\n",
    ));
    assert_ok(&prog(
        "    auto r = os.path_relpath(start=\"/a\", path=\"/a/b\")\n",
    ));
}

#[test]
fn os_path_split_splitext_keyword_and_positional() {
    // Tuple-returning decomposition (#1030, D-0219).
    assert_ok(&prog("    auto h, t = os.path_split(path=\"/a/b.txt\")\n"));
    assert_ok(&prog("    auto h, t = os.path_split(\"/a/b.txt\")\n"));
    assert_ok(&prog(
        "    auto r, e = os.path_splitext(path=\"/a/b.txt\")\n",
    ));
    assert_code(
        &prog("    auto h, t = os.path_split(p=\"/a\")\n"),
        "ZAP4023",
    );
}

#[test]
fn fs_stat_keyword_and_positional() {
    assert_ok(&prog("    auto s = fs.stat(path=\"/tmp\")\n"));
    assert_ok(&prog("    auto s = fs.stat(\"/tmp\")\n"));
}

#[test]
fn fs_copy_positional_unchanged() {
    assert_ok(&prog("    fs.copy(\"a\", \"b\")\n"));
}

// ---------------------------------------------------------------------------
// Line-oriented input (#969, D-0212): the buffered reader + fs.lines. `input`
// is a global builtin (not a seam function), so it has no seam_sigs row and no
// keyword surface — like `print`.
// ---------------------------------------------------------------------------

#[test]
fn io_reader_keyword_and_positional() {
    // Keyword binding for the reader verbs, plus readn keyword reordering.
    assert_ok(&prog(
        "    auto fd = io.open(\"/tmp/x\", \"r\")\n    \
         auto r = io.reader(fd=fd)\n    \
         auto l = io.readline(reader=r)\n    \
         auto a = io.readall(reader=r)\n    \
         auto c = io.readn(reader=r, n=8)\n",
    ));
    assert_ok(&prog(
        "    auto fd = io.open(\"/tmp/x\", \"r\")\n    \
         auto r = io.reader(fd=fd)\n    \
         auto c = io.readn(n=8, reader=r)\n",
    ));
    // Positional forms unchanged.
    assert_ok(&prog(
        "    auto fd = io.open(\"/tmp/x\", \"r\")\n    \
         auto r = io.reader(fd)\n    \
         auto l = io.readline(r)\n    \
         auto c = io.readn(r, 8)\n",
    ));
}

#[test]
fn io_reader_unknown_keyword_rejected() {
    assert_code(&prog("    auto r = io.reader(descriptor=0)\n"), "ZAP4023");
    assert_code(
        &prog(
            "    auto fd = io.open(\"/tmp/x\", \"r\")\n    \
             auto r = io.reader(fd)\n    \
             auto c = io.readn(reader=r, count=8)\n",
        ),
        "ZAP4023",
    );
}

#[test]
fn fs_lines_keyword_and_positional() {
    assert_ok(&prog("    auto ls = fs.lines(path=\"/tmp/x\")\n"));
    assert_ok(&prog("    auto ls = fs.lines(\"/tmp/x\")\n"));
    assert_code(
        &prog("    auto ls = fs.lines(file=\"/tmp/x\")\n"),
        "ZAP4023",
    );
}

// The `for line in file` iterator wrappers (#1031, D-0223).
#[test]
fn io_lines_and_fs_open_reader_keyword_and_positional() {
    assert_ok(&prog(
        "    auto fd = io.open(\"/tmp/x\", \"r\")\n    \
         auto r = io.reader(fd)\n    \
         auto it = io.lines(reader=r)\n",
    ));
    assert_ok(&prog(
        "    auto fd = io.open(\"/tmp/x\", \"r\")\n    \
         auto r = io.reader(fd)\n    \
         auto it = io.lines(r)\n",
    ));
    assert_ok(&prog("    auto it = fs.open_reader(path=\"/tmp/x\")\n"));
    assert_ok(&prog("    auto it = fs.open_reader(\"/tmp/x\")\n"));
}

#[test]
fn io_lines_and_fs_open_reader_unknown_keyword_rejected() {
    assert_code(
        &prog(
            "    auto fd = io.open(\"/tmp/x\", \"r\")\n    \
             auto r = io.reader(fd)\n    \
             auto it = io.lines(stream=r)\n",
        ),
        "ZAP4023",
    );
    assert_code(
        &prog("    auto it = fs.open_reader(file=\"/tmp/x\")\n"),
        "ZAP4023",
    );
}

// Buffered writer / file object (#1071, D-0240): io.writer(fd) + the prelude
// `Writer` methods. `io.writer` is the only public seam fn (one row); the
// `_writer_*` delegates are internal and positional (no rows).
#[test]
fn io_writer_keyword_and_positional() {
    assert_ok(&prog(
        "    auto fd = io.open(\"/tmp/x\", \"w\")\n    \
         auto w = io.writer(fd=fd)\n",
    ));
    assert_ok(&prog(
        "    auto fd = io.open(\"/tmp/x\", \"w\")\n    \
         auto w = io.writer(fd)\n",
    ));
}

#[test]
fn io_writer_unknown_keyword_rejected() {
    assert_code(&prog("    auto w = io.writer(descriptor=0)\n"), "ZAP4023");
}

// The `Writer` object surface and its context-manager form type-check: `write`
// returns int64, `flush`/`close_` return unit, and `with io.writer(fd) as w:`
// binds `w` to a Writer (D-0069 __enter__). Shape coverage for #1071.
#[test]
fn io_writer_object_methods_and_with_form() {
    assert_ok(&prog(
        "    auto fd = io.open(\"/tmp/x\", \"w\")\n    \
         auto w = io.writer(fd)\n    \
         auto n = w.write(\"hello\\n\")\n    \
         w.flush()\n    \
         w.close_()\n",
    ));
    assert_ok(&prog(
        "    auto fd = io.open(\"/tmp/x\", \"w\")\n    \
         with io.writer(fd) as w:\n        \
             auto n = w.write(\"line\\n\")\n",
    ));
}

// Directory traversal (#1032, D-0224): scandir / walk / copytree.
#[test]
fn fs_traversal_keyword_and_positional() {
    assert_ok(&prog("    auto es = fs.scandir(path=\"/tmp/x\")\n"));
    assert_ok(&prog("    auto es = fs.scandir(\"/tmp/x\")\n"));
    assert_ok(&prog("    auto w = fs.walk(root=\"/tmp/x\")\n"));
    assert_ok(&prog("    fs.copytree(src=\"/tmp/a\", dst=\"/tmp/b\")\n"));
    assert_ok(&prog("    fs.copytree(dst=\"/tmp/b\", src=\"/tmp/a\")\n"));
}

#[test]
fn fs_traversal_unknown_keyword_rejected() {
    assert_code(
        &prog("    auto es = fs.scandir(dir=\"/tmp/x\")\n"),
        "ZAP4023",
    );
    assert_code(
        &prog("    fs.copytree(from=\"/tmp/a\", to=\"/tmp/b\")\n"),
        "ZAP4023",
    );
}

#[test]
fn sys_write_keyword_and_positional() {
    // Standard-stream write (#1035, D-0217). stdin/stdout/stderr take no args.
    assert_ok(&prog(
        "    auto out = sys.stdout()\n    auto n = sys.write(stream=out, data=\"hi\")\n",
    ));
    assert_ok(&prog(
        "    auto out = sys.stdout()\n    auto n = sys.write(data=\"hi\", stream=out)\n",
    ));
    assert_ok(&prog(
        "    auto out = sys.stdout()\n    auto n = sys.write(out, \"hi\")\n",
    ));
    assert_code(
        &prog("    auto out = sys.stdout()\n    auto n = sys.write(stream=out, payload=\"hi\")\n"),
        "ZAP4023",
    );
}

#[test]
fn sys_rejects_values_that_do_not_match_the_native_abi() {
    let locals = "    Optional[int] status = None\n    Optional[str] text = None\n    Optional[bytes] stream = None\n    bigint big = 2\n";
    for (method, arg, value, tail) in [
        ("exit", "code", "2.5", ""),
        ("exit", "code", "[1]", ""),
        ("exit", "code", "big", ""),
        ("exit", "code", "uint64(1)", ""),
        ("exit", "code", "usize(1)", ""),
        ("exit", "code", "status", ""),
        ("exit", "code", "b\"no\"", ""),
        ("write", "stream", "1", ", data=\"x\""),
        ("write", "stream", "\"stdout\"", ", data=\"x\""),
        ("write", "stream", "stream", ", data=\"x\""),
        ("write", "stream", "None", ", data=\"x\""),
        ("write", "data", "5", ""),
        ("write", "data", "[\"x\"]", ""),
        ("write", "data", "text", ""),
        ("write", "data", "None", ""),
        ("cpu_has", "name", "5", ""),
        ("cpu_has", "name", "b\"sve\"", ""),
        ("cpu_has", "name", "text", ""),
        ("cpu_has", "name", "None", ""),
    ] {
        let stream = if arg == "data" { "sys.stdout(), " } else { "" };
        let positional_tail = if tail.is_empty() { "" } else { ", \"x\"" };
        for (keyword, code) in [("", "ZAP4021"), (&format!("{arg}="), "ZAP4022")] {
            let tail = if keyword.is_empty() {
                positional_tail
            } else {
                tail
            };
            let program = prog(&format!(
                "{locals}    sys.{method}({stream}{keyword}{value}{tail})"
            ));
            assert_code(&program, code);
        }
    }
    assert_ok(&prog(
        "    sys.exit(code=True)\n    sys.exit(int8(-3))\n    sys.exit(uint32(3))\n    sys.write(data=b\"raw\", stream=sys.stdout())\n    sys.cpu_has(name=\"sve\")\n",
    ));
    assert_code(&prog("    sys.cpu_has()"), "ZAP4025");
    assert_code(&prog("    sys.cpu_has(feature=\"sve\")"), "ZAP4023");
}

#[test]
fn sys_exit_accepts_the_three_status_forms() {
    assert_ok(&prog(
        "    sys.exit()\n    sys.exit(None)\n    sys.exit(code=None)\n    sys.exit(\"message\")\n    sys.exit(code=\"message\")\n    sys.exit(code=7)\n",
    ));
    assert_code(&prog("    sys.exit(None, 2)"), "ZAP4025");
    assert_code(&prog("    sys.exit(1, code=2)"), "ZAP4023");
    assert_code(&prog("    sys.exit(status=None)"), "ZAP4023");
}

#[test]
fn sys_attributes_keep_legacy_calls_and_reject_writes() {
    assert_ok(
        "import sys as system\ndef f():\n    list[str] a = system.argv\n    list[str] b = system.argv()\n    str p = system.platform\n    str q = system.platform()\n    io.readn(system.stdin, 0)\n    sys.write(system.stdout, b\"\")\n    sys.flush(system.stderr)\n",
    );
    for attr in ["missing", "cpu_has", "__stdout__"] {
        let src = format!("import sys as system\ndef f():\n    print(system.{attr})\n");
        let errs = sema_errors(&src);
        assert!(
            errs.iter().any(|(code, msg)| code == "ZAP3003"
                && msg.contains(&format!("module 'sys' has no attribute '{attr}'"))),
            "{errs:?}"
        );
    }
    for stmt in [
        "system.stdout = sys.stderr",
        "sys.argv += []",
        "sys.stderr = sys.stdout = sys.stderr",
    ] {
        let src = format!("import sys as system\ndef f():\n    {stmt}\n");
        assert_code(&src, "ZAP4001");
    }
}

#[test]
fn sys_flush_checks_arity_and_stream_types() {
    assert_ok(&prog(
        "    sys.flush(sys.stdout())\n    sys.flush(stream=sys.stderr())\n",
    ));
    assert_code(&prog("    sys.flush()"), "ZAP4025");
    assert_code(
        &prog("    sys.flush(sys.stdout(), sys.stderr())"),
        "ZAP4025",
    );
    assert_code(&prog("    sys.flush(file=sys.stderr())"), "ZAP4023");
    assert_code(&prog("    sys.flush(1)"), "ZAP4021");
    assert_code(&prog("    sys.flush(stream=None)"), "ZAP4022");
}

#[test]
fn datetime_arith_keyword_and_positional() {
    // Arithmetic / comparison / field helpers (#974, D-0221; add takes a
    // Duration since #1047, D-0227).
    assert_ok(&prog(
        "    auto t = datetime.from_timestamp(0)\n    auto one = time.seconds(1)\n    auto b = datetime.add(dt=t, delta=one)\n",
    ));
    assert_ok(&prog(
        "    auto t = datetime.from_timestamp(0)\n    auto d = datetime.diff(a=t, b=t)\n",
    ));
    assert_ok(&prog(
        "    auto t = datetime.from_timestamp(0)\n    auto w = datetime.weekday(dt=t)\n",
    ));
    assert_code(
        &prog("    auto t = datetime.from_timestamp(0)\n    auto one = time.seconds(1)\n    auto b = datetime.add(dt=t, secs=one)\n"),
        "ZAP4023",
    );
}

#[test]
fn datetime_parse_date_time_keyword() {
    // Strict fromisoformat equivalents for the standalone civil types (#1744).
    assert_ok(&prog(
        "    auto d = datetime.parse_date(s=\"2024-01-15\")\n",
    ));
    assert_ok(&prog("    auto d = datetime.parse_date(\"2024-01-15\")\n"));
    assert_ok(&prog("    auto t = datetime.parse_time(s=\"10:30:00\")\n"));
    assert_ok(&prog("    auto t = datetime.parse_time(\"10:30:00\")\n"));
}

#[test]
fn datetime_to_timestamp_float_keyword() {
    // Fractional timestamp accessor (#1745): single positional `dt`, also
    // bindable by keyword like `to_timestamp`.
    assert_ok(&prog(
        "    auto t = datetime.from_timestamp(0)\n    auto f = datetime.to_timestamp_float(dt=t)\n",
    ));
    assert_ok(&prog(
        "    auto t = datetime.from_timestamp(0)\n    auto f = datetime.to_timestamp_float(t)\n",
    ));
}

#[test]
fn datetime_timezone_keyword_and_positional() {
    // Timezone surface (#1045, D-0225): keyword binding + reordering.
    assert_ok(&prog("    auto z = datetime.zone(name=\"UTC\")\n"));
    assert_ok(&prog("    auto z = datetime.fixed_offset(minutes=330)\n"));
    assert_ok(&prog(
        "    auto t = datetime.from_timestamp(0)\n    auto s = datetime.isoformat(dt=t)\n",
    ));
    assert_ok(&prog(
        "    auto t = datetime.from_timestamp(0)\n    auto s = datetime.rfc3339(dt=t)\n",
    ));
    assert_ok(&prog(
        "    auto t = datetime.rfc3339_parse(s=\"2021-01-01T00:00:00Z\")\n",
    ));
    // astimezone — bind the DateTime/TimeZone to vars first (a nested call as a
    // kwarg value does not parse), then reorder the two keywords.
    assert_ok(&prog(
        "    auto t = datetime.from_timestamp(0)\n    auto z = datetime.fixed_offset(330)\n    auto a = datetime.astimezone(dt=t, tz=z)\n",
    ));
    assert_ok(&prog(
        "    auto t = datetime.from_timestamp(0)\n    auto z = datetime.fixed_offset(330)\n    auto a = datetime.astimezone(tz=z, dt=t)\n",
    ));
    // Positional unchanged.
    assert_ok(&prog(
        "    auto t = datetime.from_timestamp(0)\n    auto z = datetime.fixed_offset(330)\n    auto a = datetime.astimezone(t, z)\n",
    ));
    // A misspelled keyword is rejected (no longer silently ignored).
    assert_code(&prog("    auto z = datetime.zone(nm=\"UTC\")\n"), "ZAP4023");
}

#[test]
fn datetime_date_time_types_keyword_and_positional() {
    // date/time constructors (#1046, D-0226): keyword binding + reorder.
    assert_ok(&prog("    auto d = datetime.date(2020, 2, 29)\n"));
    assert_ok(&prog(
        "    auto d = datetime.date(day=1, year=2020, month=6)\n",
    ));
    assert_ok(&prog(
        "    auto t = datetime.time(hour=1, minute=2, second=3)\n",
    ));
    assert_ok(&prog(
        "    auto dt = datetime.from_timestamp(0)\n    auto d = datetime.to_date(dt=dt)\n",
    ));
    assert_ok(&prog(
        "    auto dt = datetime.from_timestamp(0)\n    auto t = datetime.to_time(dt=dt)\n",
    ));
    // combine — bind the Date/Time to vars first, then reorder the keywords.
    assert_ok(&prog(
        "    auto d = datetime.date(2020, 1, 1)\n    auto t = datetime.time(1, 2, 3)\n    auto dt = datetime.combine(time=t, date=d)\n",
    ));
    // Unknown keyword rejected.
    assert_code(
        &prog("    auto d = datetime.date(yr=2020, month=1, day=1)\n"),
        "ZAP4023",
    );
}

#[test]
fn datetime_zone_resolution_keyword_and_positional() {
    // Named-zone civil resolution (#1149).
    // resolve — the TimeZone is positional first, then the six civil ints, with
    // an optional trailing `fold` (keyword or positional). Bespoke binding, so
    // it is NOT in the seam signatures (like `replace`).
    assert_ok(&prog(
        "    auto z = datetime.zone(\"America/New_York\")\n    auto d = datetime.resolve(z, 2024, 3, 10, 2, 30, 0)\n",
    ));
    assert_ok(&prog(
        "    auto z = datetime.zone(\"America/New_York\")\n    auto d = datetime.resolve(z, 2024, 11, 3, 1, 30, 0, fold=1)\n",
    ));
    // The trailing fold may also be positional.
    assert_ok(&prog(
        "    auto z = datetime.zone(\"America/New_York\")\n    auto d = datetime.resolve(z, 2024, 11, 3, 1, 30, 0, 1)\n",
    ));
    // #1361 — a keyword-only `nanosecond=` fraction, standalone, with `fold=`,
    // with a positional fold, and in either keyword order.
    assert_ok(&prog(
        "    auto z = datetime.zone(\"America/New_York\")\n    auto d = datetime.resolve(z, 2024, 11, 3, 1, 30, 0, nanosecond=123456789)\n",
    ));
    assert_ok(&prog(
        "    auto z = datetime.zone(\"America/New_York\")\n    auto d = datetime.resolve(z, 2024, 11, 3, 1, 30, 0, fold=1, nanosecond=123456789)\n",
    ));
    assert_ok(&prog(
        "    auto z = datetime.zone(\"America/New_York\")\n    auto d = datetime.resolve(z, 2024, 11, 3, 1, 30, 0, nanosecond=1, fold=0)\n",
    ));
    assert_ok(&prog(
        "    auto z = datetime.zone(\"America/New_York\")\n    auto d = datetime.resolve(z, 2024, 11, 3, 1, 30, 0, 1, nanosecond=500)\n",
    ));
    // `nanosecond` is keyword-only — a 9th positional is rejected.
    assert_code(
        &prog("    auto z = datetime.zone(\"UTC\")\n    auto d = datetime.resolve(z, 2024, 1, 1, 0, 0, 0, 1, 500)\n"),
        "ZAP4023",
    );
    // The TimeZone must be positional (a `tz=` keyword in slot 0 is rejected).
    assert_code(
        &prog("    auto z = datetime.zone(\"UTC\")\n    auto d = datetime.resolve(tz=z, 2024, 1, 1, 0, 0, 0)\n"),
        "ZAP4023",
    );
    // A stray keyword other than the trailing `fold` is rejected.
    assert_code(
        &prog("    auto z = datetime.zone(\"UTC\")\n    auto d = datetime.resolve(z, 2024, 1, 1, 0, 0, 0, fld=1)\n"),
        "ZAP4023",
    );
    // Wrong arity is rejected.
    assert_code(
        &prog(
            "    auto z = datetime.zone(\"UTC\")\n    auto d = datetime.resolve(z, 2024, 1, 1)\n",
        ),
        "ZAP4025",
    );

    // is_ambiguous / is_imaginary / resolve_imaginary — a single DateTime, so
    // they bind the `dt=` keyword like the other DateTime-consuming facets.
    assert_ok(&prog(
        "    auto z = datetime.zone(\"America/New_York\")\n    auto d = datetime.resolve(z, 2024, 11, 3, 1, 30, 0)\n    auto b = datetime.is_ambiguous(dt=d)\n",
    ));
    assert_ok(&prog(
        "    auto z = datetime.zone(\"America/New_York\")\n    auto d = datetime.resolve(z, 2024, 3, 10, 2, 30, 0)\n    auto b = datetime.is_imaginary(dt=d)\n",
    ));
    assert_ok(&prog(
        "    auto z = datetime.zone(\"America/New_York\")\n    auto d = datetime.resolve(z, 2024, 3, 10, 2, 30, 0)\n    auto r = datetime.resolve_imaginary(dt=d)\n",
    ));
    // Positional unchanged.
    assert_ok(&prog(
        "    auto z = datetime.zone(\"America/New_York\")\n    auto d = datetime.resolve(z, 2024, 3, 10, 2, 30, 0)\n    auto b = datetime.is_imaginary(d)\n",
    ));
    // A misspelled keyword is rejected.
    assert_code(
        &prog("    auto z = datetime.zone(\"UTC\")\n    auto d = datetime.resolve(z, 2024, 1, 1, 0, 0, 0)\n    auto b = datetime.is_ambiguous(x=d)\n"),
        "ZAP4023",
    );
}

#[test]
fn datetime_subsecond_keyword_and_positional() {
    // #1148 — replace()'s new fractional keywords. Bespoke binder (not a seam
    // row, like the civil fields): microsecond= / nanosecond= are optional,
    // any-subset, any-order keywords alongside the civil fields.
    assert_ok(&prog(
        "    auto t = datetime.from_timestamp(0)\n    auto r = datetime.replace(t, microsecond=5)\n",
    ));
    assert_ok(&prog(
        "    auto t = datetime.from_timestamp(0)\n    auto r = datetime.replace(t, nanosecond=5)\n",
    ));
    assert_ok(&prog(
        "    auto t = datetime.from_timestamp(0)\n    auto r = datetime.replace(t, hour=1, microsecond=250000)\n",
    ));
    // microsecond= and nanosecond= both set the one stored fraction -> at most one.
    assert_code(
        &prog("    auto t = datetime.from_timestamp(0)\n    auto r = datetime.replace(t, microsecond=1, nanosecond=2)\n"),
        "ZAP4023",
    );

    // #1171 — local_zone() binds as a 0-arg call (no seam row, like now()).
    assert_ok(&prog("    auto z = datetime.local_zone()\n"));
    assert_code(
        &prog("    auto z = datetime.local_zone(\"UTC\")\n"),
        "ZAP4025",
    );
}

#[test]
fn datetime_time_refinements_keyword_and_positional() {
    // #1055 refinements: keyword binding for the new 1-arg helpers.
    assert_ok(&prog(
        "    auto d = time.seconds(1)\n    auto s = time.format(d=d)\n",
    ));
    assert_ok(&prog(
        "    auto st = time.monotonic_ns()\n    auto e = time.since(start=st)\n",
    ));
    assert_ok(&prog(
        "    auto dd = datetime.date(2021, 1, 1)\n    auto w = datetime.date_weekday(d=dd)\n",
    ));
    assert_code(
        &prog("    auto dd = datetime.date(2021, 1, 1)\n    auto w = datetime.date_weekday(date=dd)\n"),
        "ZAP4023",
    );
}

#[test]
fn fs_glob_fnmatch_keyword_and_positional() {
    // Path matching (#1033, D-0216): keyword binding, reordering, positional.
    assert_ok(&prog(
        "    auto hit = fs.fnmatch(name=\"a.txt\", pattern=\"*.txt\")\n",
    ));
    assert_ok(&prog(
        "    auto hit = fs.fnmatch(pattern=\"*.txt\", name=\"a.txt\")\n",
    ));
    assert_ok(&prog("    auto hit = fs.fnmatch(\"a.txt\", \"*.txt\")\n"));
    assert_ok(&prog(
        "    auto ps = fs.glob(root_dir=\"/tmp\", pattern=\"**/*.zap\")\n",
    ));
    assert_ok(&prog("    auto ps = fs.glob(\"*.zap\", \"/tmp\")\n"));
    assert_code(
        &prog("    auto hit = fs.fnmatch(name=\"a\", glob=\"*\")\n"),
        "ZAP4023",
    );
}

#[test]
fn uuid_namespaced_keyword_and_positional() {
    // uuid3/uuid5 (#975, D-0232; #1958): CPython keyword names `namespace`/`name`,
    // with reordering and positional still accepted.
    assert_ok(&prog(
        "    auto u = uuid.uuid5(namespace=uuid.NAMESPACE_DNS, name=\"example.com\")\n",
    ));
    assert_ok(&prog(
        "    auto u = uuid.uuid5(name=\"example.com\", namespace=uuid.NAMESPACE_DNS)\n",
    ));
    assert_ok(&prog(
        "    auto u = uuid.uuid3(uuid.namespace_url(), \"https://example.com\")\n",
    ));
    // The old `ns=` spelling is gone → unknown keyword (ZAP4023).
    assert_code(
        &prog("    auto u = uuid.uuid5(ns=uuid.NAMESPACE_DNS, name=\"x\")\n"),
        "ZAP4023",
    );
}

#[test]
fn uuid_parse_keyword_and_positional() {
    assert_ok(&prog(
        "    auto u = uuid.parse(s=\"6ba7b810-9dad-11d1-80b4-00c04fd430c8\")\n",
    ));
    assert_ok(&prog(
        "    auto u = uuid.parse(\"6ba7b810-9dad-11d1-80b4-00c04fd430c8\")\n",
    ));
    assert_code(&prog("    auto u = uuid.parse(value=\"x\")\n"), "ZAP4023");
}

#[test]
fn uuid_generators_and_constructors_keywords() {
    // uuid1/uuid6: node/clock_seq keywords, including the interior-hole case
    // `clock_seq=` alone (the binder fills `node` with the omitted marker).
    assert_ok(&prog("    auto u = uuid.uuid1(node=1, clock_seq=2)\n"));
    assert_ok(&prog("    auto u = uuid.uuid1(clock_seq=2)\n"));
    assert_ok(&prog("    auto u = uuid.uuid6(node=1)\n"));
    assert_code(&prog("    auto u = uuid.uuid1(nod=1)\n"), "ZAP4023");
    // uuid8: a/b/c keywords, interior-hole `c=` alone.
    assert_ok(&prog("    auto u = uuid.uuid8(a=1, b=2, c=3)\n"));
    assert_ok(&prog("    auto u = uuid.uuid8(c=3)\n"));
    // UUID(hex=, version=) and the from_* constructors.
    assert_ok(&prog(
        "    auto u = uuid.UUID(hex=\"00000000000000000000000000000000\", version=4)\n",
    ));
    assert_ok(&prog(
        "    auto u = uuid.from_bytes(data=uuid.nil().to_bytes(), version=4)\n",
    ));
    assert_ok(&prog(
        "    auto u = uuid.from_bytes_le(bytes_le=uuid.nil().to_bytes())\n",
    ));
    assert_ok(&prog("    auto u = uuid.from_int(value=1, version=4)\n"));
    assert_ok(&prog(
        "    auto u = uuid.from_fields(time_low=1, time_mid=2, time_hi_version=3, \
         clock_seq_hi_variant=4, clock_seq_low=5, node=6)\n",
    ));
    // A misspelled constructor keyword is ZAP4023.
    assert_code(&prog("    auto u = uuid.UUID(hexx=\"x\")\n"), "ZAP4023");
}

// ---------------------------------------------------------------------------
// The `process` surface (CPython `subprocess`; #976, D-0237; epic #2058: #2045
// #2052, and the PR 2 surface #2050 #2053 #2054 #2055 #2056 #2057). Every
// public function is a prelude function reached through the seam callee
// rewrite, so its own signature binds keywords and type-checks every argument.
// The command (`args`: `list[str]`, a `str` with `shell=True` / `run_shell`) is
// positional-or-keyword; the options are keyword-only, as in CPython. A
// literal `text=True` / `universal_newlines=True` / `encoding=` / `errors=`
// selects text mode (`str` results) and a literal `shell=True` the shell
// variant; `text=` / `universal_newlines=` / `shell=` must be literals.
// ---------------------------------------------------------------------------

/// Every sema error message for `body`, for asserting on the wording.
fn messages(body: &str) -> Vec<String> {
    sema_errors(&prog(body))
        .into_iter()
        .map(|(_, m)| m)
        .collect()
}

#[test]
fn process_run_bare_positional_is_bytes() {
    assert_ok(&prog("    auto r = process.run([\"/bin/echo\", \"hi\"])\n"));
    // #2054: output is `bytes` unless text mode is requested.
    assert_ok(&prog(
        "    process.CompletedProcess[bytes] r = process.run([\"/bin/echo\"])\n    int64 c = r.returncode\n    bytes o = r.stdout\n    bytes e = r.stderr\n    list[str] a = r.args\n",
    ));
    assert_code(
        &prog("    auto r = process.run([\"/bin/echo\"])\n    str o = r.stdout\n"),
        "ZAP4001",
    );
}

#[test]
fn process_run_text_mode_is_str() {
    // #2054: each spelling of text mode yields `str` output and takes `str`
    // input.
    for opt in [
        "text=True",
        "universal_newlines=True",
        "encoding=\"utf-8\"",
        "errors=\"replace\"",
        "encoding=\"latin-1\", errors=\"strict\"",
    ] {
        assert_ok(&prog(&format!(
            "    auto r = process.run([\"/bin/cat\"], input=\"x\", capture_output=True, {opt})\n    str o = r.stdout\n    str e = r.stderr\n"
        )));
    }
    assert_ok(&prog(
        "    process.CompletedProcess[str] r = process.run([\"/bin/echo\"], text=True)\n",
    ));
    // text=False / encoding=None are the bytes variant.
    assert_ok(&prog(
        "    auto r = process.run([\"/bin/cat\"], input=b\"x\", text=False, encoding=None, errors=None, universal_newlines=False)\n    bytes o = r.stdout\n",
    ));
    // Text mode does not take bytes input, nor bytes mode str input.
    assert_code(
        &prog("    auto r = process.run([\"/bin/cat\"], input=b\"x\", text=True)\n"),
        "ZAP4022",
    );
    assert_code(
        &prog("    auto r = process.run([\"/bin/cat\"], input=\"x\")\n"),
        "ZAP4022",
    );
}

#[test]
fn process_text_and_shell_must_be_literals() {
    for opt in ["text=flag", "universal_newlines=flag", "shell=flag"] {
        let body =
            format!("    bool flag = True\n    auto r = process.run([\"/bin/true\"], {opt})\n");
        assert_code(&prog(&body), "ZAP4024");
        assert!(messages(&body)
            .iter()
            .any(|m| m.contains("must be the literal True or False")));
    }
    assert_code(
        &prog("    bool t = True\n    auto p = process.Popen([\"/bin/true\"], text=t)\n"),
        "ZAP4024",
    );
}

#[test]
fn process_run_unpacks_in_field_order() {
    assert_ok(&prog(
        "    auto a, c, o, e = process.run([\"/bin/echo\"])\n    list[str] args = a\n    int64 code = c\n    bytes out = o\n    bytes err = e\n",
    ));
    assert_ok(&prog(
        "    auto a, c, o, e = process.run([\"/bin/echo\"], text=True)\n    str out = o\n    str err = e\n",
    ));
    // The former three-element unpacking no longer matches the four fields.
    assert_code(
        &prog("    auto c, o, e = process.run([\"/bin/echo\"])\n"),
        "ZAP5094",
    );
}

#[test]
fn process_run_timeout_forms() {
    // #2045: a float, an int literal, an int64 variable, None and an Optional.
    for t in ["0.5", "5", "-1", "None"] {
        assert_ok(&prog(&format!(
            "    auto r = process.run([\"/bin/sleep\", \"1\"], timeout={t})\n"
        )));
    }
    assert_ok(&prog(
        "    int64 t = 3\n    auto r = process.check_run([\"/bin/true\"], timeout=t)\n",
    ));
    assert_ok(&prog(
        "    Optional[float64] t = None\n    auto r = process.run_shell(\"true\", timeout=t)\n",
    ));
    assert_code(
        &prog("    auto r = process.run([\"x\"], timeout=\"1\")\n"),
        "ZAP4022",
    );
}

#[test]
fn process_run_input_forms() {
    assert_ok(&prog(
        "    auto r = process.run([\"/bin/cat\"], input=b\"hi\")\n",
    ));
    assert_ok(&prog(
        "    auto r = process.run([\"/bin/cat\"], input=b\"\")\n",
    ));
    assert_ok(&prog(
        "    auto r = process.run([\"/bin/cat\"], input=None)\n",
    ));
    assert_ok(&prog(
        "    Optional[bytes] i = None\n    auto r = process.run([\"/bin/cat\"], input=i)\n",
    ));
    assert_ok(&prog(
        "    Optional[str] i = None\n    auto r = process.run([\"/bin/cat\"], input=i, text=True)\n",
    ));
    assert_code(
        &prog("    auto r = process.run([\"x\"], input=5)\n"),
        "ZAP4022",
    );
}

#[test]
fn process_run_env_forms() {
    // #2055: env replaces the environment; None (the default) inherits.
    assert_ok(&prog(
        "    auto m = {\"K\": \"V\"}\n    auto r = process.run([\"/bin/env\"], env=m)\n",
    ));
    assert_ok(&prog("    auto r = process.run([\"/bin/env\"], env={})\n"));
    assert_ok(&prog(
        "    auto r = process.run([\"/bin/env\"], env=None)\n",
    ));
    assert_ok(&prog(
        "    auto m = os.environ()\n    m[\"EXTRA\"] = \"1\"\n    auto r = process.run([\"/bin/env\"], env=m)\n",
    ));
    assert_ok(&prog(
        "    Optional[dict[str, str]] m = None\n    auto r = process.check_output([\"/bin/env\"], env=m)\n",
    ));
    assert_code(
        &prog("    dict[str, int64] m = {\"A\": 1}\n    auto r = process.run([\"x\"], env=m)\n"),
        "ZAP4022",
    );
    assert_code(
        &prog("    auto r = process.run_shell(\"x\", env=[\"A\"])\n"),
        "ZAP4022",
    );
}

#[test]
fn process_run_stream_constants_and_descriptors() {
    // #2056: PIPE / STDOUT / DEVNULL, a descriptor, or None for each stream.
    assert_ok(&prog(
        "    auto r = process.run([\"x\"], stdin=process.DEVNULL, stdout=process.PIPE, stderr=process.STDOUT)\n",
    ));
    assert_ok(&prog(
        "    auto r = process.run([\"x\"], stdin=0, stdout=1, stderr=2)\n",
    ));
    assert_ok(&prog(
        "    Optional[int64] s = None\n    auto r = process.run([\"x\"], stdout=s, stderr=None)\n",
    ));
    assert_ok(&prog(
        "    int64 a = process.PIPE\n    int64 b = process.STDOUT\n    int64 c = process.DEVNULL\n",
    ));
    // A bool is not a stream (the former Popen spelling stdin=True).
    assert_code(
        &prog("    auto r = process.run([\"x\"], stdout=True)\n"),
        "ZAP4022",
    );
    assert_code(
        &prog("    auto r = process.run([\"x\"], stdin=\"/dev/null\")\n"),
        "ZAP4022",
    );
}

#[test]
fn process_run_spawn_options() {
    // #2056: the provided spawn options, by keyword.
    assert_ok(&prog(
        "    auto r = process.run([\"x\"], executable=\"/bin/sh\", pass_fds=[3, 4], start_new_session=True)\n",
    ));
    assert_ok(&prog(
        "    auto r = process.run([\"x\"], process_group=0, cwd=\"/\", merge_stderr=True, check=True, capture_output=True)\n",
    ));
    for body in [
        "    auto r = process.run([\"x\"], pass_fds=[\"3\"])\n",
        "    auto r = process.run([\"x\"], start_new_session=1)\n",
        "    auto r = process.run([\"x\"], process_group=\"0\")\n",
        "    auto r = process.run([\"x\"], executable=7)\n",
        "    auto r = process.run([\"x\"], cwd=7)\n",
        "    auto r = process.run([\"x\"], check=\"yes\")\n",
        "    auto r = process.run([\"x\"], capture_output=\"yes\")\n",
        "    auto r = process.run([\"x\"], merge_stderr=1)\n",
        "    Optional[str] d = None\n    auto r = process.run([\"x\"], cwd=d)\n",
        "    Optional[bool] b = None\n    auto r = process.run([\"x\"], capture_output=b)\n",
    ] {
        assert_code(&prog(body), "ZAP4022");
    }
    // Deliberately omitted CPython options are unknown keywords.
    for opt in [
        "user=\"nobody\"",
        "group=\"staff\"",
        "extra_groups=[]",
        "umask=18",
        "preexec_fn=None",
        "close_fds=False",
        "restore_signals=False",
        "startupinfo=None",
        "creationflags=0",
        "bufsize=0",
        "pipesize=0",
    ] {
        assert_code(
            &prog(&format!("    auto r = process.run([\"x\"], {opt})\n")),
            "ZAP4023",
        );
    }
}

#[test]
fn process_run_all_options_by_keyword_reordered() {
    assert_ok(&prog(
        "    auto m = {\"K\": \"V\"}\n    auto r = process.run(merge_stderr=False, args=[\"/bin/env\"], env=m, cwd=\"/tmp\", timeout=1.0, input=b\"\", capture_output=True, check=False, executable=\"/usr/bin/env\", pass_fds=[], start_new_session=False, process_group=None, shell=False, text=False, encoding=None, errors=None, universal_newlines=False)\n",
    ));
}

#[test]
fn process_run_options_are_keyword_only() {
    // CPython: `run(args, *, ...)`.
    assert!(!sema_errors(&prog(
        "    auto r = process.run([\"/bin/env\"], None, None)\n"
    ))
    .is_empty());
}

#[test]
fn process_run_unknown_keyword_rejected() {
    assert_code(
        &prog("    auto r = process.run([\"/bin/echo\"], bogus=1)\n"),
        "ZAP4023",
    );
    // The diagnostic names the public function, not the prelude variant (a
    // shell=True run reports as its `process.run_shell` spelling).
    for (body, shown) in [
        (
            "    auto r = process.run([\"/bin/echo\"], bogus=1)\n",
            "process.run",
        ),
        (
            "    auto r = process.run([\"/bin/echo\"], bogus=1, text=True)\n",
            "process.run",
        ),
        (
            "    auto r = process.run(\"echo\", bogus=1, shell=True)\n",
            "process.run_shell",
        ),
        (
            "    auto r = process.check_output([\"x\"], bogus=1, text=True)\n",
            "process.check_output",
        ),
        (
            "    auto p = process.Popen([\"x\"], bogus=1, text=True)\n",
            "process.Popen",
        ),
    ] {
        let want = format!("'{shown}' has no parameter named 'bogus'");
        assert!(
            messages(body).iter().any(|m| m.contains(&want)),
            "{body}: {:?}",
            messages(body)
        );
    }
}

#[test]
fn process_run_duplicate_value_rejected() {
    // `args` supplied both positionally and by keyword (#2524): a located
    // ZAP4020 naming the call the user wrote.
    assert!(
        messages("    auto r = process.run([\"/bin/echo\"], args=[\"/bin/x\"])\n")
            .iter()
            .any(|m| m.contains("'process.run' got multiple values for parameter 'args'"))
    );
    assert_code(
        &prog("    auto r = process.run([\"/bin/echo\"], args=[\"/bin/x\"])\n"),
        "ZAP4020",
    );
}

#[test]
fn process_run_missing_args_rejected() {
    // Only keyword options and no command (#2524).
    assert!(messages("    auto r = process.run(timeout=1.0)\n")
        .iter()
        .any(|m| m.contains("missing required argument 'args' to 'process.run'")));
    assert_code(
        &prog("    auto r = process.run_shell(input=b\"x\")\n"),
        "ZAP4020",
    );
}

#[test]
fn process_popen_close_and_close_underscore() {
    // `close` is an ordinary name (#2525); `close_()` stays an alias, on the
    // handle and on each stream.
    assert_ok(&prog(
        "    auto p = process.Popen([\"/bin/cat\"], stdin=process.PIPE)\n    p.stdin.close()\n    p.stdin.close_()\n    p.close()\n    p.close_()\n",
    ));
}

#[test]
fn process_run_too_many_positional_rejected() {
    assert!(!sema_errors(&prog(
        "    auto r = process.run([\"x\"], {}, \"\", 1.0, \"\", True, False, 9)\n"
    ))
    .is_empty());
}

#[test]
fn process_run_wrong_command_types_rejected() {
    // #2045: a `str` command without shell=True, a list with it, an int.
    assert_code(&prog("    auto r = process.run(\"ls -l\")\n"), "ZAP4021");
    assert_code(&prog("    auto r = process.check_run(\"ls\")\n"), "ZAP4021");
    assert_code(&prog("    auto r = process.run(42)\n"), "ZAP4021");
    assert_code(
        &prog("    auto r = process.run_shell([\"ls\"])\n"),
        "ZAP4021",
    );
    assert_code(
        &prog("    auto r = process.run([\"ls\"], shell=True)\n"),
        "ZAP4021",
    );
    assert_code(&prog("    auto r = process.run(args=\"ls\")\n"), "ZAP4022");
    assert_code(
        &prog("    list[int64] c = [1]\n    auto r = process.run(c)\n"),
        "ZAP4021",
    );
    assert_code(
        &prog("    Optional[list[str]] c = None\n    auto r = process.run(c)\n"),
        "ZAP4021",
    );
    assert!(messages("    auto r = process.run(\"ls -l\")\n")
        .iter()
        .any(|m| m.contains("argument 1 to 'process.run' has type str, expected list[str]")));
}

#[test]
fn process_shell_true_and_run_shell() {
    // #2057: shell=True takes one command string, like run_shell.
    assert_ok(&prog(
        "    auto r = process.run(\"echo hi\", shell=True, capture_output=True)\n    bytes o = r.stdout\n",
    ));
    assert_ok(&prog(
        "    auto r = process.run(\"echo hi\", shell=True, text=True)\n    str o = r.stdout\n",
    ));
    assert_ok(&prog(
        "    auto r = process.run_shell(\"echo hi\", merge_stderr=True)\n",
    ));
    assert_ok(&prog(
        "    auto r = process.run_shell(args=\"echo hi\", input=b\"x\", timeout=2, shell=True)\n",
    ));
    assert_ok(&prog(
        "    auto r = process.check_run(\"exit 0\", shell=True, text=True)\n    str o = r.stdout\n",
    ));
}

#[test]
fn process_check_run_and_check_keyword() {
    // #2057: CPython's run(..., check=True) and the check_run spelling.
    assert_ok(&prog(
        "    auto r = process.check_run([\"/bin/false\"], timeout=1.0)\n",
    ));
    assert_ok(&prog(
        "    auto r = process.run([\"/bin/false\"], check=True)\n",
    ));
    assert_ok(&prog(
        "    auto r = process.check_run([\"/bin/false\"], check=False)\n",
    ));
}

#[test]
fn process_check_output_forms() {
    // #2057: check_output returns stdout: bytes, or str in text mode.
    assert_ok(&prog(
        "    bytes o = process.check_output([\"/bin/echo\", \"x\"])\n",
    ));
    assert_ok(&prog(
        "    str o = process.check_output([\"/bin/echo\", \"x\"], text=True)\n",
    ));
    assert_ok(&prog(
        "    str o = process.check_output(\"echo x\", shell=True, encoding=\"utf-8\", stderr=process.STDOUT)\n",
    ));
    assert_ok(&prog(
        "    bytes o = process.check_output([\"/bin/cat\"], input=b\"x\", timeout=1, env={}, cwd=\"/\")\n",
    ));
    // CPython: stdout is not an argument of check_output (it is the result).
    assert_code(
        &prog("    auto o = process.check_output([\"x\"], stdout=process.PIPE)\n"),
        "ZAP4023",
    );
    assert_code(
        &prog("    auto o = process.check_output([\"x\"], capture_output=True)\n"),
        "ZAP4023",
    );
    assert_code(
        &prog("    str o = process.check_output([\"x\"])\n"),
        "ZAP4001",
    );
}

#[test]
fn process_call_and_check_call_forms() {
    // #2057: the return code; streams, timeout and the spawn options apply.
    assert_ok(&prog("    int64 c = process.call([\"/bin/true\"])\n"));
    assert_ok(&prog(
        "    int64 c = process.call(\"exit 3\", shell=True, stdout=process.DEVNULL, timeout=2.0)\n",
    ));
    assert_ok(&prog(
        "    int64 c = process.check_call([\"/bin/true\"], stderr=process.STDOUT, env={\"A\": \"b\"})\n",
    ));
    // No input / capture / text: there is no output to return.
    for opt in ["input=b\"x\"", "capture_output=True", "text=True"] {
        assert_code(
            &prog(&format!("    auto c = process.call([\"x\"], {opt})\n")),
            "ZAP4023",
        );
    }
}

#[test]
fn process_getoutput_and_getstatusoutput() {
    // #2057: a shell command string; text output; (status, output).
    assert_ok(&prog("    str o = process.getoutput(\"echo hi\")\n"));
    assert_ok(&prog(
        "    auto code, o = process.getstatusoutput(\"echo hi\")\n    int64 c = code\n    str s = o\n",
    ));
    assert_ok(&prog(
        "    str o = process.getoutput(\"echo hi\", encoding=\"utf-8\", errors=\"replace\")\n",
    ));
    assert_ok(&prog("    str o = process.getoutput(cmd=\"echo hi\")\n"));
    assert_code(
        &prog("    auto o = process.getoutput([\"echo\"])\n"),
        "ZAP4021",
    );
    assert_code(
        &prog("    auto o = process.getoutput(\"echo\", timeout=1)\n"),
        "ZAP4023",
    );
}

#[test]
fn process_completed_process_constructor() {
    // CPython's CompletedProcess(args, returncode, stdout, stderr); `T` is
    // inferred from the output.
    assert_ok(&prog(
        "    auto r = process.CompletedProcess([\"x\"], 3, b\"\", b\"\")\n    r.check_returncode()\n",
    ));
    assert_ok(&prog(
        "    process.CompletedProcess[str] r = process.CompletedProcess(args=[], returncode=0, stdout=\"o\", stderr=\"e\")\n",
    ));
    assert_code(
        &prog("    auto r = process.CompletedProcess([\"x\"], \"3\", b\"\", b\"\")\n"),
        "ZAP4021",
    );
}

#[test]
fn process_internal_primitives_are_private() {
    // The primitives behind the prelude are not callable from user code
    // (#1971 / #2483 discipline).
    for call in [
        "process._run([\"x\"], {}, False, \"\", 0.0, False, b\"\", False, -4, -4, -4, \"\", [], 0, -1)",
        "process._run_shell(\"x\", {}, False, \"\", 0.0, False, b\"\", False, -4, -4, -4, \"\", [], 0, -1)",
    ] {
        assert_code(&prog(&format!("    auto t = {call}\n")), "ZAP3003");
    }
}

#[test]
fn process_popen_surface_typechecks() {
    // #2050 #2054: the CPython stream objects and methods.
    assert_ok(&prog(
        "    auto p = process.Popen([\"/bin/cat\"], stdin=process.PIPE, stdout=process.PIPE)\n    auto n = p.stdin.write(b\"hi\")\n    p.stdin.close_()\n    bytes out = p.stdout.read()\n    bytes some = p.stdout.read(4)\n    bytes one = p.stdout.read1(4)\n    bytes line = p.stdout.readline()\n    list[bytes] lines = p.stdout.readlines()\n    int64 fd = p.stdout.fileno()\n    bool piped = p.stderr.piped()\n    int64 rc = p.wait()\n",
    ));
    assert_ok(&prog(
        "    auto p = process.Popen([\"/bin/ls\"], stdout=process.PIPE)\n    for line in p.stdout:\n        bytes l = line\n",
    ));
    assert_ok(&prog(
        "    auto p = process.Popen([\"/bin/cat\"], stdin=process.PIPE, stdout=process.PIPE, stderr=process.PIPE)\n    auto out, err = p.communicate(b\"data\", timeout=5.0)\n    bytes o = out\n    bytes e = err\n",
    ));
    assert_ok(&prog(
        "    auto p = process.Popen([\"/bin/cat\"])\n    auto out, err = p.communicate()\n    auto o2, e2 = p.communicate(input=None, timeout=None)\n",
    ));
    assert_ok(&prog(
        "    auto p = process.Popen([\"/bin/sleep\", \"9\"])\n    p.send_signal(signal.SIGINT)\n    p.send_signal(Signal.SIGTERM)\n    p.terminate()\n    p.kill()\n    int64 w = p.wait(timeout=1.0)\n    int64 w2 = p.wait(1)\n    list[str] a = p.args\n    Optional[int64] r = p.returncode()\n    Optional[int64] q = p.poll()\n    int64 pid = p.pid()\n    p.close_()\n",
    ));
    // The D-0237 spellings are kept.
    assert_ok(&prog(
        "    auto p = process.Popen([\"/bin/cat\"], stdin=process.PIPE, stdout=process.PIPE)\n    auto n = p.write(b\"hi\")\n    p.close_stdin()\n    bytes a = p.read_stdout(10)\n    bytes b = p.read_stdout_all()\n    bytes c = p.read_stderr(10)\n    bytes d = p.read_stderr_all()\n    bool done = p.done()\n",
    ));
    assert_code(
        &prog("    auto p = process.Popen([\"/bin/true\"])\n    int64 a = p.poll()\n"),
        "ZAP4001",
    );
    assert_code(
        &prog("    auto p = process.Popen([\"/bin/cat\"], stdin=process.PIPE)\n    p.stdin.write(\"text\")\n"),
        "ZAP4021",
    );
    assert_code(
        &prog("    auto p = process.Popen([\"/bin/true\"])\n    p.send_signal(15)\n"),
        "ZAP4021",
    );
}

#[test]
fn process_popen_with_statement() {
    // #2050: `with` closes the pipes and waits.
    assert_ok(&prog(
        "    with process.Popen([\"/bin/cat\"], stdin=process.PIPE, stdout=process.PIPE) as p:\n        auto out, err = p.communicate(b\"x\")\n",
    ));
    assert_ok(&prog(
        "    with process.Popen([\"/bin/ls\"], stdout=process.PIPE, text=True) as p:\n        for line in p.stdout:\n            str l = line\n",
    ));
}

#[test]
fn process_popen_text_mode() {
    // #2054: text mode streams read and write `str`.
    assert_ok(&prog(
        "    auto p = process.Popen([\"/bin/cat\"], stdin=process.PIPE, stdout=process.PIPE, text=True)\n    p.stdin.write(\"hi\\n\")\n    str line = p.stdout.readline()\n    str rest = p.stdout.read()\n    str some = p.stdout.read(3)\n    list[str] lines = p.stdout.readlines()\n    auto out, err = p.communicate(\"more\")\n    str o = out\n",
    ));
    assert_ok(&prog(
        "    process.TextPopen p = process.Popen([\"/bin/cat\"], universal_newlines=True)\n",
    ));
    assert_ok(&prog(
        "    auto p = process.Popen(\"echo hi\", shell=True, stdout=process.PIPE, encoding=\"utf-8\", errors=\"replace\")\n    str o = p.stdout.read()\n",
    ));
    assert_ok(&prog(
        "    auto p = process.TextPopen([\"/bin/cat\"], stdin=process.PIPE)\n    p.stdin.write(\"x\")\n",
    ));
    assert_code(
        &prog("    auto p = process.Popen([\"/bin/cat\"], stdin=process.PIPE, text=True)\n    p.stdin.write(b\"x\")\n"),
        "ZAP4021",
    );
}

#[test]
fn process_popen_options_bind_by_keyword() {
    // #2056: every Popen option, by keyword.
    assert_ok(&prog(
        "    auto p = process.Popen(args=[\"/bin/true\"], stdin=process.DEVNULL, stdout=process.PIPE, stderr=process.STDOUT, env={}, cwd=\"/\", executable=\"/bin/true\", pass_fds=[3], start_new_session=True, process_group=None, merge_stderr=False, shell=False, text=False, encoding=None, errors=None, universal_newlines=False)\n",
    ));
    assert_ok(&prog(
        "    auto a = process.Popen([\"/bin/ls\"], stdout=process.PIPE)\n    auto b = process.Popen([\"/usr/bin/wc\", \"-l\"], stdin=a.stdout.fileno(), stderr=process.DEVNULL)\n",
    ));
    assert_code(
        &prog("    auto p = process.Popen([\"/bin/true\"], stdout=True)\n"),
        "ZAP4022",
    );
    assert_code(
        &prog("    auto p = process.Popen([\"/bin/true\"], input=b\"x\")\n"),
        "ZAP4023",
    );
    assert_code(
        &prog("    auto p = process.Popen([\"/bin/true\"], timeout=1)\n"),
        "ZAP4023",
    );
}

#[test]
fn process_exceptions_typecheck() {
    // #2053: the failure types, their fields, and their bases.
    assert_ok(&prog(
        "    try:\n        process.run([\"x\"], check=True)\n    except process.CalledProcessError as e:\n        int64 rc = e.returncode\n        list[str] cmd = e.cmd\n        bytes o = e.output\n        bytes s = e.stdout\n        bytes err = e.stderr\n        str m = str(e)\n",
    ));
    assert_ok(&prog(
        "    try:\n        process.run([\"x\"], timeout=1)\n    except process.TimeoutExpired as e:\n        float64 t = e.timeout\n        list[str] cmd = e.cmd\n        bytes o = e.output\n        bytes s = e.stdout\n        bytes err = e.stderr\n",
    ));
    assert_ok(&prog(
        "    try:\n        process.run([\"x\"])\n    except process.SubprocessError as e:\n        print(e)\n",
    ));
    // Constructed directly, positionally or by keyword.
    assert_ok(&prog(
        "    auto e = process.CalledProcessError(1, [\"x\"])\n    auto e2 = process.CalledProcessError(returncode=2, cmd=[\"x\"], output=b\"o\", stderr=b\"e\")\n    auto e3 = process.CalledProcessError(3, [\"x\"], stdout=\"text\")\n    int64 rc = e2.returncode\n",
    ));
    assert_ok(&prog(
        "    auto t = process.TimeoutExpired([\"x\"], 2)\n    auto t2 = process.TimeoutExpired(cmd=[\"x\"], timeout=0.5, output=None, stderr=b\"e\")\n    float64 v = t2.timeout\n    raise t\n",
    ));
    assert_code(
        &prog("    auto e = process.CalledProcessError(\"1\", [\"x\"])\n"),
        "ZAP4024",
    );
    assert_code(
        &prog("    auto e = process.CalledProcessError(1, \"ls\")\n"),
        "ZAP4024",
    );
    assert_code(
        &prog("    auto e = process.CalledProcessError(1)\n"),
        "ZAP4025",
    );
    assert_code(
        &prog("    auto e = process.TimeoutExpired([\"x\"], 1, bogus=2)\n"),
        "ZAP4023",
    );
    assert_code(
        &prog("    auto e = process.TimeoutExpired([\"x\"], 1, b\"o\", b\"e\", b\"x\")\n"),
        "ZAP4025",
    );
    assert_code(
        &prog("    auto e = process.TimeoutExpired([\"x\"], \"1\")\n"),
        "ZAP4024",
    );
}

#[test]
fn process_exception_bases() {
    // #2053: RuntimeError and TimeoutError keep catching the process failures;
    // the typed values upcast to their bases.
    assert_ok(&prog(
        "    RuntimeError a = process.CalledProcessError(1, [\"x\"])\n    process.SubprocessError b = process.TimeoutExpired([\"x\"], 1)\n    TimeoutError c = process.TimeoutExpired([\"x\"], 1)\n    OSError d = process.TimeoutExpired([\"x\"], 1)\n    Exception f = process.SubprocessError(\"m\")\n",
    ));
    assert_code(
        &prog("    TimeoutError c = process.CalledProcessError(1, [\"x\"])\n"),
        "ZAP4001",
    );
    assert_code(
        &prog("    ValueError c = process.SubprocessError(\"m\")\n"),
        "ZAP4001",
    );
}

// ---------------------------------------------------------------------------
// fs tempfile (#979, D-0239): mkstemp / gettempdir / write_atomic keyword binding
// ---------------------------------------------------------------------------

#[test]
fn fs_mkstemp_no_args() {
    // All three parameters optional — the bare call returns the (fd, path) tuple.
    assert_ok(&prog("    auto fd, p = fs.mkstemp()\n"));
}

#[test]
fn fs_mkstemp_positional_prefix() {
    assert_ok(&prog("    auto fd, p = fs.mkstemp(\"build-\")\n"));
}

#[test]
fn fs_mkstemp_positional_prefix_suffix() {
    assert_ok(&prog("    auto fd, p = fs.mkstemp(\"build-\", \".tmp\")\n"));
}

#[test]
fn fs_mkstemp_positional_all_three() {
    assert_ok(&prog(
        "    auto fd, p = fs.mkstemp(\"build-\", \".tmp\", \"/tmp\")\n",
    ));
}

#[test]
fn fs_mkstemp_keyword_prefix_only() {
    assert_ok(&prog("    auto fd, p = fs.mkstemp(prefix=\"build-\")\n"));
}

#[test]
fn fs_mkstemp_keyword_suffix_only_fills_prefix_hole() {
    // `prefix` sits before `suffix`; the binder must default it (no hole error)
    // when only `suffix` is supplied by keyword.
    assert_ok(&prog("    auto fd, p = fs.mkstemp(suffix=\".log\")\n"));
}

#[test]
fn fs_mkstemp_keyword_dir_only_fills_prefix_and_suffix_holes() {
    // `prefix` and `suffix` both precede `dir`; both must default when only `dir`
    // is supplied.
    assert_ok(&prog("    auto fd, p = fs.mkstemp(dir=\"/var/tmp\")\n"));
}

#[test]
fn fs_mkstemp_all_keywords_reordered() {
    // Reordered keywords must still land in the right slots.
    assert_ok(&prog(
        "    auto fd, p = fs.mkstemp(dir=\"/tmp\", suffix=\".tmp\", prefix=\"build-\")\n",
    ));
}

#[test]
fn fs_mkstemp_positional_and_keyword_mix() {
    assert_ok(&prog(
        "    auto fd, p = fs.mkstemp(\"build-\", dir=\"/tmp\")\n",
    ));
}

#[test]
fn fs_mkstemp_unknown_keyword_rejected() {
    assert_code(
        &prog("    auto fd, p = fs.mkstemp(prefx=\"typo\")\n"),
        "ZAP4023",
    );
}

#[test]
fn fs_mkstemp_duplicate_value_rejected() {
    // `prefix` supplied both positionally and by keyword.
    assert_code(
        &prog("    auto fd, p = fs.mkstemp(\"a\", prefix=\"b\")\n"),
        "ZAP4023",
    );
}

#[test]
fn fs_mkstemp_too_many_args_rejected() {
    assert_code(
        &prog("    auto fd, p = fs.mkstemp(\"a\", \"b\", \"c\", \"d\")\n"),
        "ZAP4025",
    );
}

#[test]
fn fs_gettempdir_ok() {
    assert_ok(&prog("    auto d = fs.gettempdir()\n"));
}

#[test]
fn fs_gettempdir_rejects_args() {
    assert_code(&prog("    auto d = fs.gettempdir(\"x\")\n"), "ZAP4025");
}

#[test]
fn fs_write_atomic_positional() {
    assert_ok(&prog("    fs.write_atomic(\"out.txt\", \"hello\")\n"));
}

#[test]
fn fs_write_atomic_keywords_reordered() {
    assert_ok(&prog(
        "    fs.write_atomic(data=\"hello\", path=\"out.txt\")\n",
    ));
}

#[test]
fn fs_write_atomic_unknown_keyword_rejected() {
    assert_code(
        &prog("    fs.write_atomic(\"out.txt\", contents=\"hello\")\n"),
        "ZAP4023",
    );
}

#[test]
fn fs_write_atomic_wrong_arity_rejected() {
    assert_code(&prog("    fs.write_atomic(\"out.txt\")\n"), "ZAP4025");
}

// temp_file (#1077, #2434): five optional args (prefix, suffix, dir, delete,
// binary) — three optional str kwargs plus the bool `delete` and `binary` slots.
// Mirrors the mkstemp binding matrix, and adds the bool slots (interior-hole
// fill when a later keyword is supplied alone) and the prelude `TempFile`
// method / `with` surface.

#[test]
fn fs_temp_file_no_args() {
    // All four parameters optional — the bare call returns a `TempFile`.
    assert_ok(&prog("    auto t = fs.temp_file()\n"));
}

#[test]
fn fs_temp_file_positional_prefix() {
    assert_ok(&prog("    auto t = fs.temp_file(\"build-\")\n"));
}

#[test]
fn fs_temp_file_positional_prefix_suffix() {
    assert_ok(&prog("    auto t = fs.temp_file(\"build-\", \".tmp\")\n"));
}

#[test]
fn fs_temp_file_positional_three_strings() {
    assert_ok(&prog(
        "    auto t = fs.temp_file(\"build-\", \".tmp\", \"/tmp\")\n",
    ));
}

#[test]
fn fs_temp_file_positional_all_four() {
    // The fourth positional is the bool `delete`.
    assert_ok(&prog(
        "    auto t = fs.temp_file(\"build-\", \".tmp\", \"/tmp\", False)\n",
    ));
}

#[test]
fn fs_temp_file_keyword_prefix_only() {
    assert_ok(&prog("    auto t = fs.temp_file(prefix=\"build-\")\n"));
}

#[test]
fn fs_temp_file_keyword_delete_only_fills_holes() {
    // `delete` is the last parameter; supplying it alone by keyword must default
    // prefix/suffix/dir (fill all three interior holes) with no hole error.
    assert_ok(&prog("    auto t = fs.temp_file(delete=False)\n"));
}

#[test]
fn fs_temp_file_keyword_dir_only_fills_prefix_and_suffix_holes() {
    assert_ok(&prog("    auto t = fs.temp_file(dir=\"/var/tmp\")\n"));
}

#[test]
fn fs_temp_file_all_keywords_reordered() {
    // Reordered keywords (including the trailing bool) must land in the right slots.
    assert_ok(&prog(
        "    auto t = fs.temp_file(delete=False, dir=\"/tmp\", suffix=\".tmp\", prefix=\"build-\")\n",
    ));
}

#[test]
fn fs_temp_file_positional_and_keyword_mix() {
    assert_ok(&prog(
        "    auto t = fs.temp_file(\"build-\", delete=False)\n",
    ));
}

#[test]
fn fs_temp_file_unknown_keyword_rejected() {
    assert_code(
        &prog("    auto t = fs.temp_file(prefx=\"typo\")\n"),
        "ZAP4023",
    );
}

#[test]
fn fs_temp_file_duplicate_value_rejected() {
    // `prefix` supplied both positionally and by keyword.
    assert_code(
        &prog("    auto t = fs.temp_file(\"a\", prefix=\"b\")\n"),
        "ZAP4023",
    );
}

#[test]
fn fs_temp_file_too_many_args_rejected() {
    // #2434: temp_file now takes five optionals (prefix, suffix, dir, delete,
    // binary); a sixth positional is rejected.
    assert_code(
        &prog("    auto t = fs.temp_file(\"a\", \"b\", \"c\", True, False, \"f\")\n"),
        "ZAP4025",
    );
}

#[test]
fn fs_temp_file_methods_and_with_typecheck() {
    // The prelude `TempFile` surface: `write` returns int64, `name` is a public
    // str field, `flush`/`close_` return unit, and the `with` form drives
    // __enter__/__exit__. Exercising all of it keeps the prelude struct's types
    // pinned (sema only; the golden covers runtime behaviour).
    assert_ok(
        "def f():\n\
         \x20   with fs.temp_file(prefix=\"log-\", suffix=\".txt\") as t:\n\
         \x20       auto wrote = t.write(\"hello\")\n\
         \x20       t.flush()\n\
         \x20       auto name = t.name\n\
         \x20   auto t2 = fs.temp_file(delete=False)\n\
         \x20   t2.write(\"x\")\n\
         \x20   t2.close_()\n",
    );
}

// ---------------------------------------------------------------------------
// statistics (#980, D-0243): keyword binding, defaults, and arg-type checks.
// ---------------------------------------------------------------------------

#[test]
fn statistics_list_keyword_binds() {
    // `data` is canonical. Existing `xs` calls remain valid.
    assert_ok(&prog("    auto a = statistics.mean(xs=[1.0, 2.0, 3.0])\n"));
    assert_ok(&prog(
        "    auto b = statistics.median(xs=[1.0, 2.0, 3.0])\n",
    ));
    assert_ok(&prog("    auto c = statistics.mode(xs=[1.0, 1.0, 2.0])\n"));
    assert_ok(&prog("    auto d = statistics.multimode(xs=[1.0, 2.0])\n"));
}

#[test]
fn statistics_int_lists_accepted() {
    // An int list is accepted alongside a float list (D-0243).
    assert_ok(&prog("    auto a = statistics.mean(xs=[1, 2, 3])\n"));
    assert_ok(&prog("    auto b = statistics.pstdev([1, 2, 3, 4])\n"));
}

#[test]
fn statistics_unknown_keyword_rejected() {
    assert_code(
        &prog("    auto a = statistics.mean(values=[1.0, 2.0])\n"),
        "ZAP4023",
    );
}

#[test]
fn statistics_accepts_iterables_and_data_keywords() {
    for call in [
        "mean(data=(1, 2, 3))",
        "median({1, 2, 3})",
        "geometric_mean(range(1, 4))",
        "variance(data=iter([1, 2, 3]))",
        "fmean(x * 2 for x in [1, 2, 3])",
        "mean([True, False])",
        "quantiles(method=\"inclusive\", data=(1.0, 2.0))",
        "covariance(y=range(3), x=(1, 2, 3))",
    ] {
        assert_ok(&prog(&format!("    auto a = statistics.{call}\n")));
    }
    for (call, code) in [
        ("mean(data=1)", "ZAP4024"),
        ("mean(data=None)", "ZAP4024"),
        ("mean((1, \"two\"))", "ZAP4024"),
        ("mean(iter([\"one\"]))", "ZAP4024"),
        ("mean(data=[1], xs=[2])", "ZAP4023"),
        ("covariance(x=[1, 2], xs=[1, 2], y=[1, 2])", "ZAP4023"),
    ] {
        assert_code(&prog(&format!("    auto a = statistics.{call}\n")), code);
    }
}

#[test]
fn statistics_non_numeric_list_rejected() {
    // A list of str is not a numeric sequence.
    assert_code(
        &prog("    auto a = statistics.mean([\"a\", \"b\"])\n"),
        "ZAP4024",
    );
}

#[test]
fn statistics_selection_preserves_element_type() {
    assert_ok(&prog(
        "    int64 lo = statistics.median_low(data=[1, 2])\n\
         \x20   str hi = statistics.median_high((\"a\", \"b\"))\n\
         \x20   list[str] modes = statistics.multimode([\"a\", \"b\"])\n\
         \x20   char most = statistics.mode(\"abba\")\n\
         \x20   bool selected = statistics.mode([True, False])\n",
    ));
    for method in ["mode", "multimode", "median_low", "median_high"] {
        assert_code(
            &prog(&format!("    auto a = statistics.{method}([[1], [2]])\n")),
            "ZAP4024",
        );
    }
}

#[test]
fn statistics_error_supports_bare_and_qualified_constructors() {
    assert_ok(&prog(
        "    try:\n\
         \x20       raise statistics.StatisticsError(\"bad data\")\n\
         \x20   except StatisticsError:\n\
         \x20       pass\n\
         \x20   try:\n\
         \x20       raise StatisticsError(\"bad data\")\n\
         \x20   except ValueError:\n\
         \x20       pass\n",
    ));
}

#[test]
fn statistics_spread_optional_centre_keyword() {
    // `variance`/`stdev` bind their optional `xbar`; `pvariance`/`pstdev` bind `mu`.
    assert_ok(&prog("    auto a = statistics.variance([1.0, 2.0, 3.0])\n"));
    assert_ok(&prog(
        "    auto b = statistics.variance([1.0, 2.0, 3.0], xbar=2.0)\n",
    ));
    assert_ok(&prog(
        "    auto c = statistics.stdev([1.0, 2.0, 3.0], xbar=2.0)\n",
    ));
    assert_ok(&prog(
        "    auto d = statistics.pvariance([1.0, 2.0], mu=1.5)\n",
    ));
    assert_ok(&prog(
        "    auto e = statistics.pstdev([1.0, 2.0], mu=1.5)\n",
    ));
}

#[test]
fn statistics_scalar_arguments_are_type_checked() {
    for (call, code) in [
        ("variance([1.0, 2.0], xbar=True)", "ZAP4022"),
        ("variance([1.0, 2.0], \"x\")", "ZAP4021"),
        ("pvariance([1, 2], mu=[1])", "ZAP4022"),
        ("stdev([1, 2], xbar=False)", "ZAP4022"),
        ("pstdev([1, 2], [1.0])", "ZAP4021"),
        ("quantiles([1, 2], n=2.5)", "ZAP4022"),
        ("quantiles([1, 2], 2.5)", "ZAP4021"),
        ("quantiles([1, 2], n=True)", "ZAP4022"),
        ("quantiles([1, 2], n=None)", "ZAP4022"),
        ("quantiles([1, 2], n=\"4\")", "ZAP4022"),
        ("quantiles([1, 2], method=7)", "ZAP4022"),
        ("quantiles([1, 2], 4, 7)", "ZAP4021"),
        (
            "linear_regression([1, 2], [2, 4], proportional=\"no\")",
            "ZAP4022",
        ),
        ("linear_regression([1, 2], [2, 4], 1)", "ZAP4021"),
    ] {
        assert_code(&prog(&format!("    auto a = statistics.{call}\n")), code);
    }
}

#[test]
fn statistics_centres_accept_none_and_optional_float() {
    for (method, keyword) in [
        ("variance", "xbar"),
        ("pvariance", "mu"),
        ("stdev", "xbar"),
        ("pstdev", "mu"),
    ] {
        assert_ok(&prog(&format!(
            "    Optional[float64] centre = Optional.Some(0.0)\n\
             \x20   auto a = statistics.{method}([1, 2], {keyword}=centre)\n\
             \x20   auto b = statistics.{method}([1, 2], None)\n\
             \x20   auto c = statistics.{method}([1, 2], {keyword}=None)\n"
        )));
    }
}

#[test]
fn statistics_variance_unknown_keyword_rejected() {
    assert_code(
        &prog("    auto a = statistics.variance([1.0, 2.0], centre=1.0)\n"),
        "ZAP4023",
    );
}

#[test]
fn statistics_quantiles_keywords_and_defaults() {
    // `quantiles(xs, n=4, method='exclusive')`: all three bindings, plus the
    // interior `n` default when only `method` is given by keyword (D-0243).
    assert_ok(&prog(
        "    auto a = statistics.quantiles([1.0, 2.0, 3.0, 4.0])\n",
    ));
    assert_ok(&prog(
        "    auto b = statistics.quantiles([1.0, 2.0, 3.0], n=3)\n",
    ));
    assert_ok(&prog(
        "    auto c = statistics.quantiles([1.0, 2.0, 3.0], method=\"inclusive\")\n",
    ));
    assert_ok(&prog(
        "    auto d = statistics.quantiles(xs=[1.0, 2.0, 3.0], n=4, method=\"exclusive\")\n",
    ));
    // Reordered keywords still land in the right slots.
    assert_ok(&prog(
        "    auto e = statistics.quantiles(method=\"inclusive\", xs=[1.0, 2.0, 3.0], n=5)\n",
    ));
}

#[test]
fn statistics_quantiles_unknown_keyword_rejected() {
    assert_code(
        &prog("    auto a = statistics.quantiles([1.0, 2.0], buckets=4)\n"),
        "ZAP4023",
    );
}

#[test]
fn statistics_relationship_keywords() {
    // Two-list relationships name their lists `xs`/`ys`; `linear_regression`
    // carries the optional `proportional` flag.
    assert_ok(&prog(
        "    auto a = statistics.covariance(xs=[1.0, 2.0, 3.0], ys=[1.0, 2.0, 3.0])\n",
    ));
    assert_ok(&prog(
        "    auto b = statistics.correlation([1.0, 2.0, 3.0], [1.0, 2.0, 3.0])\n",
    ));
    assert_ok(&prog(
        "    auto c = statistics.linear_regression([1.0, 2.0, 3.0], [2.0, 4.0, 6.0])\n",
    ));
    assert_ok(&prog(
        "    auto d = statistics.linear_regression([1.0, 2.0], [2.0, 4.0], proportional=True)\n",
    ));
}

#[test]
fn statistics_linear_regression_unknown_keyword_rejected() {
    assert_code(
        &prog("    auto a = statistics.linear_regression([1.0], [2.0], prop=True)\n"),
        "ZAP4023",
    );
}

#[test]
fn statistics_too_many_args_rejected() {
    assert_code(
        &prog("    auto a = statistics.mean([1.0, 2.0], [3.0, 4.0])\n"),
        "ZAP4025",
    );
}

// ---------------------------------------------------------------------------
// statistics epic finish (#1827/#1828/#1829/#1830): NormalDist, kde /
// kde_random, median_grouped, weighted means, ranked correlation.
// ---------------------------------------------------------------------------

#[test]
fn statistics_normaldist_keywords_bind_and_reorder() {
    // `mu` / `sigma` bind by name and reorder; both default.
    assert_ok(&prog(
        "    auto a = statistics.NormalDist(mu=100.0, sigma=15.0)\n",
    ));
    assert_ok(&prog(
        "    auto b = statistics.NormalDist(sigma=15.0, mu=100.0)\n",
    ));
    assert_ok(&prog("    auto c = statistics.NormalDist(sigma=2.0)\n"));
    assert_ok(&prog("    auto d = statistics.NormalDist()\n"));
    assert_ok(&prog("    auto e = statistics.NormalDist(100.0, 15.0)\n"));
}

#[test]
fn statistics_normaldist_unknown_keyword_rejected() {
    assert_code(
        &prog("    auto a = statistics.NormalDist(mean=1.0)\n"),
        "ZAP4023",
    );
}

#[test]
fn statistics_kde_keywords_and_defaults() {
    // `h` binds by name; `kernel` / `cumulative` default and skip holes.
    assert_ok(&prog(
        "    auto f = statistics.kde([1.0, 2.0, 3.0], h=1.5)\n",
    ));
    assert_ok(&prog(
        "    auto g = statistics.kde([1.0, 2.0, 3.0], 1.5, cumulative=True)\n",
    ));
    assert_ok(&prog(
        "    auto h = statistics.kde(data=[1, 2, 3], h=1.5, kernel=\"logistic\")\n",
    ));
    assert_ok(&prog(
        "    auto r = statistics.kde_random([1.0, 2.0], 1.5, seed=7)\n",
    ));
}

#[test]
fn statistics_kde_unknown_keyword_rejected() {
    assert_code(
        &prog("    auto f = statistics.kde([1.0, 2.0], h=1.0, bw=2.0)\n"),
        "ZAP4023",
    );
}

#[test]
fn statistics_median_grouped_interval_keyword() {
    assert_ok(&prog(
        "    auto a = statistics.median_grouped([1, 2, 2, 3])\n",
    ));
    assert_ok(&prog(
        "    auto b = statistics.median_grouped([1, 2, 2, 3], interval=2.0)\n",
    ));
    assert_ok(&prog(
        "    auto c = statistics.median_grouped(data=[1.0, 2.0], interval=1.0)\n",
    ));
}

#[test]
fn statistics_weighted_means_keyword_binds() {
    assert_ok(&prog(
        "    auto a = statistics.fmean([85.0, 92.0], weights=[0.2, 0.8])\n",
    ));
    assert_ok(&prog(
        "    auto b = statistics.harmonic_mean([40.0, 60.0], weights=[5.0, 30.0])\n",
    ));
    // An int weight list is accepted.
    assert_ok(&prog(
        "    auto c = statistics.harmonic_mean([40.0, 60.0], weights=[5, 30])\n",
    ));
}

#[test]
fn statistics_correlation_method_keyword() {
    assert_ok(&prog(
        "    auto a = statistics.correlation([1.0, 2.0, 3.0], [1.0, 4.0, 9.0], method=\"ranked\")\n",
    ));
    assert_ok(&prog(
        "    auto b = statistics.correlation([1.0, 2.0], [1.0, 2.0], method=\"linear\")\n",
    ));
    assert_code(
        &prog("    auto c = statistics.correlation([1.0, 2.0], [1.0, 2.0], bogus=\"ranked\")\n"),
        "ZAP4023",
    );
}

#[test]
fn statistics_exact_numeric_inputs_keep_type() {
    // Fraction/Decimal data keeps its type through the arithmetic + selection
    // reductions (#1827); stdev over Fraction rounds to float64.
    assert_ok(
        "import fractions\n\
         def f():\n\
         \x20   auto xs = [fractions.Fraction(1, 2), fractions.Fraction(1, 3)]\n\
         \x20   fractions.Fraction m = statistics.mean(xs)\n\
         \x20   fractions.Fraction v = statistics.variance(xs)\n\
         \x20   fractions.Fraction md = statistics.median(xs)\n\
         \x20   float64 s = statistics.stdev(xs)\n",
    );
    assert_ok(
        "import decimal\n\
         def f():\n\
         \x20   auto xs = [decimal.Decimal(\"0.5\"), decimal.Decimal(\"0.25\")]\n\
         \x20   decimal.Decimal m = statistics.mean(xs)\n\
         \x20   decimal.Decimal s = statistics.stdev(xs)\n",
    );
}

#[test]
fn statistics_linear_regression_named_result_unpacks() {
    // `.slope` / `.intercept` and tuple unpacking both work (#1828).
    assert_ok(&prog(
        "    auto fit = statistics.linear_regression([1.0, 2.0, 3.0], [2.0, 4.0, 6.0])\n\
         \x20   float64 sl = fit.slope\n\
         \x20   float64 ic = fit.intercept\n\
         \x20   auto s2, i2 = fit\n",
    ));
}

// ---------------------------------------------------------------------------
// decimal (#981, #981) — the two seam constructors bind their single value by
// keyword. (The Decimal arithmetic / quantize / div surface is prelude-struct
// methods, so their keyword arguments ride method_param_info, not the seam.)
// ---------------------------------------------------------------------------

#[test]
fn decimal_constructor_keyword_binds() {
    assert_ok("import decimal\ndef f():\n    auto a = decimal.Decimal(value=\"1.50\")\n");
    assert_ok("import decimal\ndef f():\n    auto a = decimal.Decimal(value=42)\n");
    assert_ok("import decimal\ndef f(Decimal x):\n    auto a = decimal.Decimal(value=x)\n");
    assert_ok("import decimal\ndef f(uint64 x):\n    auto a = decimal.Decimal(value=x)\n");
    assert_ok("import decimal\ndef f(bigint x):\n    auto a = Decimal.from_float(f=x)\n");

    assert_ok("import decimal\ndef f():\n    auto a = decimal.from_float(f=1.25)\n");
}

#[test]
fn decimal_method_python_keywords_bind() {
    assert_ok("import decimal\ndef f(Decimal a, Decimal b):\n    print(a.quantize(rounding=\"ROUND_DOWN\", exp=b), a.compare(other=b), a.copy_sign(other=b))\n");
    assert_ok("import decimal\ndef f(Decimal a, Decimal b):\n    print(a.quantize(exemplar=b))\n");
    assert_code(
        "import decimal\ndef f(Decimal a, Decimal b):\n    print(a.quantize(exem=b))\n",
        "ZAP4023",
    );
}

#[test]
fn decimal_div_integral_and_extrema_bind_keywords() {
    assert_ok(
        "import decimal\ndef f(Decimal a, Decimal b):\n    print(a.div(rounding=\"ROUND_DOWN\", prec=5, other=b))\n    print(a.to_integral(rounding=\"ROUND_UP\"))\n    print(a.min(other=b), a.max(other=b))\n",
    );
    for (call, diagnostic) in [
        ("a.div(b, precision=5)", "ZAP4023"),
        ("a.to_integral(mode=\"ROUND_UP\")", "ZAP4023"),
        ("a.min(value=b)", "ZAP4023"),
        ("a.max(value=b)", "ZAP4023"),
        ("a.div(b, prec=\"5\")", "ZAP4022"),
        ("a.to_integral(rounding=1)", "ZAP4022"),
        ("a.min(other=1)", "ZAP4022"),
        ("a.max(other=1)", "ZAP4022"),
    ] {
        assert_code(
            &format!("import decimal\ndef f(Decimal a, Decimal b):\n    print({call})\n"),
            diagnostic,
        );
    }
}

#[test]
fn decimal_math_methods_accept_named_precision_and_rounding() {
    assert_ok("import decimal\ndef f(Decimal d):\n    print(d.sqrt(rounding=decimal.ROUND_UP, prec=3), d.exp(prec=8), d.ln(prec=8), d.log10(prec=8), d.logb(prec=8))\n    print(d.fma(third=d, other=d, prec=5), d.scaleb(other=d, prec=4))\n");
    assert_code(
        "import decimal\ndef f(Decimal d):\n    print(d.sqrt(prec=\"5\"))\n",
        "ZAP4022",
    );
    assert_code(
        "import decimal\ndef f(Decimal d):\n    print(d.fma(third=3, other=d))\n",
        "ZAP4022",
    );
}

#[test]
fn decimal_constructor_unknown_keyword_rejected() {
    assert_code(
        "import decimal\ndef f():\n    auto a = decimal.Decimal(val=\"1.50\")\n",
        "ZAP4023",
    );
}

#[test]
fn decimal_too_many_args_rejected() {
    assert_code(
        "import decimal\ndef f():\n    auto a = decimal.Decimal(\"1\", \"2\")\n",
        "ZAP4025",
    );
}

// ---------------------------------------------------------------------------
// fractions (#982) — the `Fraction` constructor binds `numerator` /
// `denominator` by keyword; `denominator` is the trailing optional dropped by
// the single-argument int / str forms. (The Fraction arithmetic /
// limit_denominator / to_float surface is prelude-struct methods, so their
// keyword arguments ride method_param_info, not the seam.)
// ---------------------------------------------------------------------------

#[test]
fn fractions_constructor_keyword_binds() {
    assert_ok(
        "import fractions\ndef f():\n    auto a = fractions.Fraction(numerator=3, denominator=4)\n",
    );
    assert_ok("import fractions\ndef f():\n    auto a = fractions.Fraction(numerator=5)\n");
    assert_ok("import fractions\ndef f():\n    auto a = fractions.Fraction(numerator=\"3/4\")\n");
    // reordered keywords bind by name, not position
    assert_ok(
        "import fractions\ndef f():\n    auto a = fractions.Fraction(denominator=4, numerator=3)\n",
    );
}

#[test]
fn fractions_conversion_keywords_bind() {
    assert_ok("import decimal\nimport fractions\ndef f():\n    auto a = fractions.from_float(f=0.1)\n    auto b = Fraction.from_decimal(dec=decimal.Decimal(\"0.1\"))\n    auto c = fractions.Fraction(denominator=7)\n");
    assert_code(
        "import fractions\ndef f():\n    auto a = fractions.from_float(value=1.5)\n",
        "ZAP4023",
    );
    assert_code("import decimal\nimport fractions\ndef f():\n    auto a = fractions.from_decimal(value=decimal.Decimal(1))\n", "ZAP4023");
}

#[test]
fn fractions_constructor_unknown_keyword_rejected() {
    assert_code(
        "import fractions\ndef f():\n    auto a = fractions.Fraction(num=3, den=4)\n",
        "ZAP4023",
    );
}

#[test]
fn fractions_too_many_args_rejected() {
    assert_code(
        "import fractions\ndef f():\n    auto a = fractions.Fraction(1, 2, 3)\n",
        "ZAP4025",
    );
}

// ---------------------------------------------------------------------------
// collections (#972, epic #966) — Counter / defaultdict / OrderedDict.
//
// Unlike the `fractions`/`decimal` constructors (seam MODULE-facet functions
// bound by `bind_seam_args` + a `seam_sigs.rs` row), every collections
// convenience is a GENERIC prelude struct, so its `collections.Type[K](...)`
// spelling is seam-GENERIC sugar (D-0202) rewritten to a bare prelude free
// constructor (`new_counter` / `new_defaultdict` / `new_ordered_dict`) BEFORE
// module dispatch — exactly like `concurrent.Queue`. Keyword binding therefore
// comes from the ordinary prelude function/method machinery (I#298/I#481), NOT
// the seam registry, so these take NO `seam_sigs.rs` rows. These cases pin that
// the keyword surface (`items=` on the constructor, `n=` on `most_common`,
// `key=`/`n=` on `add`/`subtract`, `factory=` on `defaultdict`) binds by name.
// ---------------------------------------------------------------------------

#[test]
fn collections_counter_constructor_keyword_binds() {
    assert_ok(
        "import collections\ndef f():\n    auto c = collections.Counter[str](items=[\"a\", \"a\"])\n    print(c.total())\n",
    );
}

#[test]
fn collections_counter_method_keywords_bind() {
    assert_ok(
        "import collections\ndef f():\n    collections.Counter[str] c = collections.Counter()\n    c.add(key=\"a\", n=2)\n    c.subtract(key=\"a\", n=1)\n    auto top = c.most_common(n=1)\n    print(len(top))\n",
    );
}

#[test]
fn collections_defaultdict_constructor_keyword_binds() {
    assert_ok(
        "import collections\ndef zero() -> int64:\n    return 0\ndef f():\n    auto d = collections.defaultdict[str, int64](factory=zero)\n    print(len(d))\n",
    );
}

// ---------------------------------------------------------------------------
// dict/set initial-capacity hint (#1083) — `capacity=` constructor keyword +
// `reserve(n)` method.
//
// These are BUILT-IN collection constructors/methods, handled directly in the
// sema/lowering dispatch (like every `dict`/`set` form), NOT seam-module
// functions — there is no `dict`/`set` seam module, so they carry NO
// `seam_sigs.rs` row and do not flow through `bind_seam_args`. `capacity` is
// keyword-only by construction; `reserve`'s single arg stays POSITIONAL
// (Rust-style, one obvious arg). The acceptance/rejection behaviour is still
// pinned here alongside the other keyword-surface tests.
// ---------------------------------------------------------------------------

#[test]
fn dict_capacity_keyword_is_accepted() {
    assert_ok(&prog(
        "    dict[str, int64] d = dict[str, int64](capacity=200000)\n    print(len(d))\n",
    ));
}

#[test]
fn set_capacity_keyword_is_accepted() {
    assert_ok(&prog(
        "    set[str] s = set[str](capacity=1000)\n    print(len(s))\n",
    ));
}

#[test]
fn dict_capacity_zero_is_accepted() {
    // Zero is a valid hint (behaves as the default / no pre-size).
    assert_ok(&prog(
        "    dict[int64, int64] d = dict[int64, int64](capacity=0)\n    print(len(d))\n",
    ));
}

#[test]
fn dict_capacity_unknown_keyword_is_rejected() {
    // Only `capacity` is accepted; a misspelled keyword is the #998 footgun.
    assert_code(
        &prog("    auto d = dict[int64, int64](capcity=8)\n"),
        "ZAP4023",
    );
}

#[test]
fn dict_positional_capacity_is_rejected() {
    // The hint is keyword-only; a bare positional argument is rejected (a
    // populated dict uses a `{...}` literal).
    assert_code(&prog("    auto d = dict[int64, int64](8)\n"), "ZAP4025");
}

#[test]
fn dict_capacity_negative_literal_is_rejected() {
    assert_code(
        &prog("    auto d = dict[int64, int64](capacity=-1)\n"),
        "ZAP4024",
    );
}

#[test]
fn set_capacity_negative_literal_is_rejected() {
    assert_code(&prog("    auto s = set[int64](capacity=-5)\n"), "ZAP4024");
}

#[test]
fn dict_capacity_non_integer_is_rejected() {
    assert_code(
        &prog("    auto d = dict[int64, int64](capacity=\"big\")\n"),
        "ZAP4024",
    );
}

#[test]
fn set_still_accepts_positional_iterable() {
    // The capacity keyword must not break the existing `set[T](iterable)` form.
    assert_ok(&prog(
        "    set[int64] s = set[int64]([1, 2, 3])\n    print(len(s))\n",
    ));
}

#[test]
fn dict_reserve_positional_is_accepted() {
    assert_ok(&prog(
        "    dict[int64, int64] d = {}\n    d.reserve(1000)\n    print(len(d))\n",
    ));
}

#[test]
fn dict_reserve_negative_literal_is_rejected() {
    assert_code(
        &prog("    dict[int64, int64] d = {}\n    d.reserve(-1)\n"),
        "ZAP4024",
    );
}

#[test]
fn dict_reserve_wrong_arity_is_rejected() {
    assert_code(
        &prog("    dict[int64, int64] d = {}\n    d.reserve(1, 2)\n"),
        "ZAP4025",
    );
}

#[test]
fn dict_reserve_non_integer_is_rejected() {
    assert_code(
        &prog("    dict[int64, int64] d = {}\n    d.reserve(\"big\")\n"),
        "ZAP4024",
    );
}

// ---------------------------------------------------------------------------
// url.unquote / url.unquote_plus — optional `errors` kwarg (#1242).
// ---------------------------------------------------------------------------

#[test]
fn url_unquote_errors_by_keyword() {
    assert_ok(&prog(
        "    auto s = url.unquote(\"A%FFB\", errors=\"replace\")\n",
    ));
}

#[test]
fn url_unquote_plus_errors_by_keyword() {
    assert_ok(&prog(
        "    auto s = url.unquote_plus(\"a+b%FF\", errors=\"replace\")\n",
    ));
}

#[test]
fn url_unquote_errors_positional_is_accepted() {
    // `errors` is positional-or-keyword in the first cut (keyword-only is the
    // recommended-but-not-yet-enforced shape), so a second positional binds it.
    assert_ok(&prog("    auto s = url.unquote(\"A%FFB\", \"replace\")\n"));
}

#[test]
fn url_unquote_errors_omitted_is_accepted() {
    // The trailing `errors` slot stays unbound when omitted — the common one-arg
    // strict decode.
    assert_ok(&prog("    auto s = url.unquote(\"A%20B\")\n"));
}

#[test]
fn url_unquote_strict_keyword_is_accepted() {
    assert_ok(&prog(
        "    auto s = url.unquote(\"A%20B\", errors=\"strict\")\n",
    ));
}

#[test]
fn url_unquote_unknown_keyword_is_rejected() {
    assert_code(
        &prog("    auto s = url.unquote(\"A%FFB\", errorz=\"replace\")\n"),
        "ZAP4023",
    );
}

#[test]
fn url_unquote_too_many_args_is_rejected() {
    assert_code(
        &prog("    auto s = url.unquote(\"A%FFB\", \"replace\", \"extra\")\n"),
        "ZAP4025",
    );
}

#[test]
fn url_unquote_non_str_errors_is_rejected() {
    assert_code(
        &prog("    auto s = url.unquote(\"A%FFB\", errors=7)\n"),
        "ZAP4024",
    );
}

#[test]
fn url_unquote_plus_unknown_keyword_is_rejected() {
    assert_code(
        &prog("    auto s = url.unquote_plus(\"a+b\", mode=\"replace\")\n"),
        "ZAP4023",
    );
}

#[test]
fn threading_constructors_bind_and_check_arguments() {
    let source = |call: &str| {
        format!(
            "import threading\ndef work():\n    pass\ndef takes_arg(int64 n):\n    pass\ndef returns_int() -> int64:\n    return 1\ndef f():\n    auto result = {call}\n"
        )
    };
    for call in [
        "threading.Thread(target=work)",
        "threading.Thread(daemon=True, target=work)",
        "threading.Thread(target=lambda: work())",
        "threading.Semaphore()",
        "threading.Lock()",
        "threading.Semaphore(2)",
        "threading.Semaphore(value=2)",
    ] {
        assert_ok(&source(call));
    }
    for (call, code) in [
        ("threading.Thread(None, work)", "ZAP4023"),
        ("threading.Thread(work)", "ZAP4023"),
        ("threading.Thread(daemon=True)", "ZAP4025"),
        ("threading.Thread(target=work, args=(1, 2))", "ZAP4023"),
        ("threading.Thread(target=work, kwargs={})", "ZAP4023"),
        ("threading.Thread(target=work, bogus=True)", "ZAP4023"),
        ("threading.Thread(target=work, target=work)", "ZAP4023"),
        ("threading.Thread(target=work, daemon=\"yes\")", "ZAP4024"),
        ("threading.Thread(target=takes_arg)", "ZAP4024"),
        ("threading.Thread(target=returns_int)", "ZAP4024"),
        ("threading.Thread(target=lambda x: work())", "ZAP4024"),
        ("threading.Thread(target=lambda: 1)", "ZAP4024"),
        ("threading.Thread(target=None)", "ZAP4024"),
        ("threading.Semaphore(valu=3)", "ZAP4023"),
        ("threading.Semaphore(1, value=3)", "ZAP4023"),
        ("threading.Semaphore(\"three\")", "ZAP4024"),
        ("threading.Semaphore(True)", "ZAP4024"),
        ("threading.Semaphore(None)", "ZAP4024"),
        ("threading.Thread(target=work, daemon=None)", "ZAP4024"),
        ("threading.Semaphore(1.5)", "ZAP4024"),
    ] {
        let errors = sema_errors(&source(call));
        assert!(
            errors.iter().any(|(actual, _)| actual == code),
            "{call}: expected {code}, got {errors:?}"
        );
    }
}

#[test]
fn threading_wrapper_cannot_be_forged_or_shadowed() {
    for wrapper in ["Thread", "Lock", "RLock", "Event", "Condition", "Semaphore"] {
        let bare = format!("import threading\ndef f():\n    auto result = {wrapper}()\n");
        assert_code(&bare, "ZAP4025");
        let user = format!(
            "struct {wrapper}:\n    int64 id\n\ndef f():\n    auto result = {wrapper}(3)\n"
        );
        assert_ok(&user);
        let args = if wrapper == "Thread" {
            "target=lambda: work()"
        } else {
            ""
        };
        let module = format!(
            "import threading\nstruct {wrapper}:\n    int64 id\ndef work():\n    pass\ndef f():\n    auto result = threading.{wrapper}({args})\n"
        );
        assert_code(&module, "ZAP4024");
    }
}

#[test]
fn threading_condition_binds_only_builtin_locks() {
    let source = |call: &str| {
        format!("import threading\ndef f():\n    auto result = threading.Condition({call})\n")
    };
    for call in [
        "",
        "None",
        "lock=None",
        "lock=threading.Lock()",
        "threading.RLock()",
    ] {
        assert_ok(&source(call));
    }
    assert_code(&source("lock=threading.Event()"), "ZAP4024");
    assert_code(&source("lock=3"), "ZAP4024");
    assert_code(&source("lck=threading.Lock()"), "ZAP4023");
    assert_code(&source("None, lock=None"), "ZAP4023");
}

#[test]
fn threading_names_and_attributes_are_typed() {
    let source =
        |body: &str| format!("import threading\ndef work():\n    pass\ndef f():\n{body}\n");
    assert_ok(&source(
        "    auto t = threading.Thread(name=\"worker\", target=work)\n    str name = t.name\n    Optional[int64] ident = t.ident\n    Optional[int64] native = t.native_id\n    bool daemon = t.daemon\n    t.daemon = True\n    t.run()\n    list[Thread] alive = threading.enumerate()",
    ));
    assert_ok(&source(
        "    auto t = threading.Thread(target=work, name=None)",
    ));
    assert_code(
        &source("    auto t = threading.Thread(target=work, name=3)"),
        "ZAP4024",
    );
    assert_code(
        &source("    auto t = threading.Thread(name=\"worker\")"),
        "ZAP4025",
    );
    assert_code(
        &source("    auto t = threading.Thread(target=work)\n    t.ident = 1"),
        "ZAP4001",
    );
    assert_code(
        &source("    auto t = threading.Thread(target=work)\n    t.daemon = 1"),
        "ZAP4001",
    );
    for call in [
        "active_count",
        "current_thread",
        "main_thread",
        "enumerate",
        "get_ident",
        "get_native_id",
    ] {
        assert_code(&source(&format!("    threading.{call}(bad=1)")), "ZAP4025");
    }
}

#[test]
fn threading_extra_constructors_and_properties_are_typed() {
    let source =
        |body: &str| format!("import threading\ndef work():\n    pass\ndef f():\n{body}\n");
    assert_ok(&source(
        "    auto b = threading.Barrier(timeout=0.5, parties=2)\n    int64 parties = b.parties\n    bool broken = b.broken\n    auto t = threading.Timer(function=work, interval=0.5)\n    auto s = threading.BoundedSemaphore(value=2)\n    auto local_data = threading.local[int64]()\n    local_data.set(4)",
    ));
    for body in [
        "    auto b = threading.Barrier(party=2)",
        "    auto b = threading.Barrier(parties=\"two\")",
        "    auto b = threading.Barrier(parties=2, action=3)",
        "    auto b = threading.Barrier(parties=2, timeout=\"later\")",
        "    auto b = threading.Barrier(2)\n    b.parties = 3",
        "    auto t = threading.Timer(0.1, work, args=())",
        "    auto t = threading.Timer(interval=\"later\", function=work)",
        "    auto s = threading.BoundedSemaphore(value=0.25)",
        "    auto s = threading.BoundedSemaphore(1, value=3)",
        "    auto local_data = threading.local[int64](1)",
    ] {
        let errors = sema_errors(&source(body));
        assert!(!errors.is_empty(), "expected a diagnostic for {body}");
    }
}

#[test]
fn hex_codecs_bind_separator_keywords_and_accept_binary_buffers() {
    for encode in ["hex.encode", "crypto.hex"] {
        for args in [
            "data=\"café\"",
            "bytearray(b\"abc\"), b\":\", -2",
            "sep=\":\", bytes_per_sep=2, data=b\"abc\".view(1, 3)",
            "bytes_per_sep=-2, sep=\":\", data=b\"abc\"",
        ] {
            assert_ok(&prog(&format!("    str out = {encode}({args})\n")));
        }
        for (args, code) in [
            ("", "ZAP4025"),
            ("sep=\":\", bytes_per_sep=2", "ZAP4025"),
            ("b\"abc\", \":\", 2, 3", "ZAP4025"),
            // `bytes_per_sep` is meaningless without a separator (#1932 review).
            ("b\"abc\", bytes_per_sep=2", "ZAP4025"),
            ("data=b\"abc\", bytes_per_sep=-1", "ZAP4025"),
            ("42", "ZAP4024"),
            ("b\"abc\", 1", "ZAP4024"),
            ("b\"abc\", sep=None", "ZAP4024"),
            ("b\"abc\", bytes_per_sep=1.5", "ZAP4024"),
            ("b\"abc\", sepp=\":\"", "ZAP4023"),
            ("b\"abc\", \":\", sep=\".\"", "ZAP4023"),
        ] {
            assert_code(&prog(&format!("    auto out = {encode}({args})\n")), code);
        }
    }

    for decode in ["hex.decode", "crypto.unhex"] {
        for data in ["bytearray(b\"61\")", "b\"x61y\".view(1, 3)"] {
            assert_ok(&prog(&format!("    bytes out = {decode}({data})\n")));
        }
        assert_code(&prog(&format!("    auto out = {decode}(1)\n")), "ZAP4024");
        assert_code(
            &prog(&format!("    auto out = {decode}(b\"61\", \":\")\n")),
            "ZAP4025",
        );
    }
}

#[test]
fn hex_method_keywords_and_located_diagnostics() {
    for receiver in ["b\"ab\"", "bytearray(b\"ab\")", "b\"xaby\".view(1, 3)"] {
        for args in [
            "",
            "b\".\"",
            "\":\", -2",
            "\":\", bytes_per_sep=2",
            "bytes_per_sep=-2, sep=\":\"",
        ] {
            assert_ok(&prog(&format!("    str out = {receiver}.hex({args})\n")));
        }
        for (args, code) in [
            ("1", "ZAP4024"),
            ("sep=None", "ZAP4024"),
            ("bytes_per_sep=\"2\"", "ZAP4024"),
            ("bytes_per_sep=None", "ZAP4024"),
            ("\":\", 2, 3", "ZAP4025"),
            // `bytes_per_sep` without a separator is rejected (#1932 review).
            ("bytes_per_sep=2", "ZAP4025"),
            ("count=1", "ZAP4023"),
            ("b\".\", sep=\":\"", "ZAP4023"),
        ] {
            let src = prog(&format!("    auto out = {receiver}.hex({args})\n"));
            assert_located_code(&src, code);
        }
    }
}

#[test]
fn fromhex_types_and_arity() {
    assert_ok(&prog(
        "    bytes data = bytes.fromhex(\"61 62\")\n    bytearray mutable = bytearray.fromhex(\"61 62\")\n",
    ));
    for ty in ["bytes", "bytearray"] {
        for (args, code) in [
            ("", "ZAP4025"),
            ("\"61\", \"62\"", "ZAP4025"),
            ("1", "ZAP4024"),
            ("b\"61\"", "ZAP4024"),
            ("bytearray(b\"61\")", "ZAP4024"),
            ("b\"61\".view()", "ZAP4024"),
            ("None", "ZAP4024"),
            ("s=\"61\"", "ZAP4023"),
        ] {
            let src = prog(&format!("    auto out = {ty}.fromhex({args})\n"));
            assert_located_code(&src, code);
        }
    }
}

#[track_caller]
fn assert_located_code(src: &str, code: &str) {
    let (errors, parse, lex) = check_str(src);
    assert!(parse.is_empty() && lex.is_empty(), "{parse:?} {lex:?}");
    assert!(
        errors
            .iter()
            .any(|e| e.code.to_string() == code && e.span.start > 0 && e.span.end > e.span.start),
        "expected located error {code}, got {errors:?}"
    );
}

#[test]
fn fromhex_respects_shadowing() {
    assert_ok(
        r#"struct Reader:
    int64 offset
    def fromhex(self, int64 value) -> int64:
        return self.offset + value

struct bytearray:
    def fromhex(int64 value) -> int64:
        return value + 1

def f():
    auto bytes = Reader(offset=5)
    int64 a = bytes.fromhex(7)
    int64 b = bytearray.fromhex(7)
"#,
    );
    assert_located_code(
        "struct bytearray:\n    int64 val\n\ndef f():\n    auto result = bytearray.fromhex(\"61\")\n",
        "ZAP4087",
    );
}

// ---------------------------------------------------------------------------
// os epic (#1776): the kwargful os functions bind by name and reject typos.
// ---------------------------------------------------------------------------

#[test]
fn os_get_terminal_size_fd_keyword() {
    assert_ok(&prog("    auto t = os.get_terminal_size(fd=2)\n"));
    assert_ok(&prog("    auto t = os.get_terminal_size()\n"));
}

#[test]
fn os_get_terminal_size_unknown_keyword_rejected() {
    assert_code(
        &prog("    auto t = os.get_terminal_size(descriptor=2)\n"),
        "ZAP4023",
    );
}

#[test]
fn os_open_mode_keyword() {
    // mode binds by name and defaults when omitted (0o777 via the seam).
    assert_ok(&prog(
        "    auto fd = os.open(\"f\", os.O_WRONLY | os.O_CREAT, mode=420)\n",
    ));
    assert_ok(&prog("    auto fd = os.open(\"f\", os.O_RDONLY)\n"));
    // path and flags also bind by name.
    assert_ok(&prog(
        "    auto fd = os.open(path=\"f\", flags=os.O_RDONLY)\n",
    ));
}

#[test]
fn os_open_unknown_keyword_rejected() {
    assert_code(
        &prog("    auto fd = os.open(\"f\", os.O_RDONLY, perm=420)\n"),
        "ZAP4023",
    );
}

#[test]
fn base64_python_alphabet_and_validation_keywords() {
    assert_ok(&prog(
        r#"    bytes a = base64.b64encode(altchars=b"-_", s=b"foo")
    bytes b = base64.b64decode(validate=True, s="Zm9v")
    bytes c = base64.b64decode(b, None, False)
    bytes d = base64.b64decode(s=a, altchars=b"-_")
    bytes e = base64.b64encode(s=d, altchars=None)
"#,
    ));
    for (call, code) in [
        (r#"base64.b64encode(data=b"foo")"#, "ZAP4023"),
        (r#"base64.b64decode("Zg==", bogus=True)"#, "ZAP4023"),
        (r#"base64.b64decode("Zg==", s="Zg==")"#, "ZAP4023"),
        ("base64.b64decode(validate=True)", "ZAP4025"),
        (r#"base64.b64decode("Zg==", validate=1)"#, "ZAP4024"),
        (r#"base64.b64decode("Zg==", validate=None)"#, "ZAP4024"),
        (r#"base64.b64encode("foo")"#, "ZAP4024"),
        (r#"base64.b64encode(b"foo", altchars="-_")"#, "ZAP4024"),
        ("base64.b64decode(None)", "ZAP4024"),
    ] {
        assert_code(&prog(&format!("    auto result = {call}\n")), code);
    }
}

#[test]
fn base64_python_wrappers_bind_s() {
    assert_ok(&prog(
        r#"    bytes a = base64.standard_b64encode(s=b"foo")
    bytes b = base64.standard_b64decode(s="Zm9v")
    bytes c = base64.urlsafe_b64encode(s=b)
    bytes d = base64.urlsafe_b64decode(s=c)
    bytes e = base64.encodebytes(s=d)
    bytes f = base64.decodebytes(s=e)
"#,
    ));
    for method in [
        "standard_b64encode",
        "urlsafe_b64encode",
        "encodebytes",
        "decodebytes",
    ] {
        assert_code(
            &prog(&format!("    auto result = base64.{method}(s=\"foo\")\n")),
            "ZAP4024",
        );
    }
    assert_code(
        &prog("    auto result = base64.urlsafe_b64decode(data=\"Zg==\")\n"),
        "ZAP4023",
    );
}

#[test]
fn base64_rfc4648_casefold_and_mapping_keywords() {
    assert_ok(&prog(
        r#"    bytes a = base64.b16encode(s=b"foo")
    bytes b = base64.b16decode(casefold=True, s=a)
    bytes c = base64.b32encode(s=b)
    bytes d = base64.b32decode(map01="L", s="M1======")
    bytes e = base64.b32decode(s=c, casefold=False, map01=None)
    bytes f = base64.b32hexencode(s=e)
    bytes g = base64.b32hexdecode(casefold=True, s=f)
"#,
    ));
    for (call, code) in [
        (r#"base64.b32hexdecode("M1======", map01="L")"#, "ZAP4023"),
        (r#"base64.b32decode("M1======", map01=1)"#, "ZAP4024"),
        (r#"base64.b16decode("00", casefold="yes")"#, "ZAP4024"),
        (r#"base64.b32hexdecode("00", casefold=None)"#, "ZAP4024"),
        (r#"base64.b32encode(s="foo")"#, "ZAP4024"),
        (r#"base64.b16decode(casefold=True)"#, "ZAP4025"),
    ] {
        assert_code(&prog(&format!("    auto result = {call}\n")), code);
    }
}

#[test]
fn base64_base85_keywords_and_defaults() {
    assert_ok(&prog(
        r#"    bytes a = base64.a85encode(adobe=True, b=b"foo")
    bytes b = base64.a85decode(ignorechars=b" ", adobe=True, b=a)
    bytes c = base64.a85encode(b, wrapcol=5, pad=True, foldspaces=True)
    bytes d = base64.a85decode(c, foldspaces=True)
    bytes e = base64.b85encode(pad=True, b=d)
    bytes f = base64.b85decode(b=e)
    bytes g = base64.z85encode(b=f)
    bytes h = base64.z85decode(b=g)
"#,
    ));
    for (call, code) in [
        (r#"base64.a85encode(b"x", True)"#, "ZAP4025"),
        (r#"base64.a85decode(b"x", True)"#, "ZAP4025"),
        (r#"base64.a85encode(b"x", wrapcol=1.5)"#, "ZAP4024"),
        (r#"base64.a85encode(b"x", pad=1)"#, "ZAP4024"),
        (r#"base64.a85decode(b"x", ignorechars=" ")"#, "ZAP4024"),
        (r#"base64.a85decode(b"x", ignorechars=None)"#, "ZAP4024"),
        (r#"base64.b85encode(b"x", adobe=True)"#, "ZAP4023"),
        (r#"base64.z85encode(b"x", pad=True)"#, "ZAP4023"),
        (r#"base64.z85encode(s=b"x")"#, "ZAP4023"),
        (r#"base64.z85decode(s="x")"#, "ZAP4023"),
    ] {
        assert_code(&prog(&format!("    auto result = {call}\n")), code);
    }
}

#[test]
fn time_numeric_domains() {
    for method in [
        "sleep", "sleep_ns", "seconds", "millis", "micros", "nanos", "since",
    ] {
        for value in [
            "1",
            "int8(1)",
            "int16(1)",
            "int32(1)",
            "int64(1)",
            "uint8(1)",
            "uint16(1)",
            "uint32(1)",
            "uint64(1)",
            "bigint(1)",
        ] {
            assert_ok(&prog(&format!("    time.{method}({value})\n")));
        }
        for value in ["1.5", "float32(1.5)", "float64(1.5)"] {
            let src = prog(&format!("    time.{method}({value})\n"));
            if matches!(method, "sleep_ns" | "nanos" | "since") {
                assert_code(&src, "ZAP4024");
            } else {
                assert_ok(&src);
            }
        }
        for value in ["complex(1.0, 2.0)", "True", "\"1\""] {
            assert_code(&prog(&format!("    time.{method}({value})\n")), "ZAP4024");
        }
    }
}

#[test]
fn compress_levels_require_integers() {
    for (module, keyword) in [("zlib", "level"), ("gzip", "compresslevel")] {
        assert_ok(&prog(&format!(
            "    {module}.compress(b\"x\", bigint(5))\n"
        )));
        for level in ["1.5", "float32(1.5)", "complex(1.0, 2.0)", "None"] {
            assert_code(
                &prog(&format!(
                    "    {module}.compress(b\"x\", {keyword}={level})\n"
                )),
                "ZAP4024",
            );
        }
    }
}

#[test]
fn time_cpu_and_performance_clocks() {
    for name in ["perf_counter", "process_time", "thread_time"] {
        assert_ok(&prog(&format!("    float64 t = time.{name}()\n")));
        assert_ok(&prog(&format!("    int64 t = time.{name}_ns()\n")));
        assert_code(&prog(&format!("    time.{name}(1)\n")), "ZAP4025");
        assert_code(&prog(&format!("    time.{name}_ns(value=1)\n")), "ZAP4025");
    }
}

#[test]
fn time_clock_id_shape_and_positional_arguments() {
    assert_ok(&prog("    int64 id = time.CLOCK_MONOTONIC\n    float64 s = time.clock_gettime(id)\n    int64 ns = time.clock_gettime_ns(id)\n    float64 tick = time.clock_getres(id)\n"));
    assert_ok(&prog("    ClockInfo c = time.get_clock_info(\"monotonic\")\n    str impl = c.implementation\n    bool steady = c.monotonic\n    bool adjustable = c.adjustable\n    float64 tick = c.resolution\n"));
    for name in ["clock_gettime", "clock_gettime_ns", "clock_getres"] {
        assert_code(&prog(&format!("    time.{name}()\n")), "ZAP4025");
        assert_code(&prog(&format!("    time.{name}(1, 2)\n")), "ZAP4025");
        assert_code(&prog(&format!("    time.{name}(1.5)\n")), "ZAP4024");
        assert_code(&prog(&format!("    time.{name}(clk_id=1)\n")), "ZAP4023");
    }
    assert_code(&prog("    time.get_clock_info(1)\n"), "ZAP4021");
    assert_code(
        &prog("    time.get_clock_info(name=\"monotonic\")\n"),
        "ZAP4023",
    );
}

#[test]
fn time_struct_time_fields_and_calendar_signature() {
    assert_ok(&prog("    StructTime t = time.gmtime(-0.5)\n    int64 s = t.tm_sec\n    int64 off = t.tm_gmtoff\n    str zone = t.tm_zone\n    int64 west = time.timezone\n    int64 alt = time.altzone\n    int64 dst = time.daylight\n    auto names = time.tzname\n    str a = names[0]\n    time.tzset()\n    float64 epoch = time.mktime(time.localtime(0))\n    str text = time.asctime(t)\n    str now = time.ctime()\n    StructTime copy = time.struct_time((1970, 1, 1, 0, 0, 0, 3, 1, -1))\n"));
    for name in ["gmtime", "localtime", "ctime"] {
        assert_ok(&prog(&format!("    time.{name}()\n")));
        assert_code(&prog(&format!("    time.{name}(\"epoch\")\n")), "ZAP4024");
        assert_code(&prog(&format!("    time.{name}(1, 2)\n")), "ZAP4025");
        assert_code(&prog(&format!("    time.{name}(secs=0)\n")), "ZAP4023");
    }
    assert_code(&prog("    time.asctime(0)\n"), "ZAP4021");
    assert_code(&prog("    time.mktime()\n"), "ZAP4025");
    assert_code(&prog("    time.mktime(0)\n"), "ZAP4021");
    assert_code(&prog("    time.struct_time((1970, 1))\n"), "ZAP4021");
    assert_code(&prog("    time.tzset(0)\n"), "ZAP4025");
}

#[test]
fn time_format_parse_shapes_and_positional_arguments() {
    assert_ok(&prog("    str now = time.strftime(\"%H:%M\")\n    str epoch = time.strftime(\"%Y\", time.gmtime(0))\n    StructTime t = time.strptime(\"Thu Jan  1 00:00:00 1970\")\n    StructTime date = time.strptime(\"2024-02-29\", \"%Y-%m-%d\")\n"));
    assert_code(&prog("    time.strftime()\n"), "ZAP4025");
    assert_code(&prog("    time.strptime()\n"), "ZAP4025");
    assert_code(&prog("    time.strftime(\"%Y\", 0)\n"), "ZAP4021");
    assert_code(&prog("    time.strptime(\"2024\", 1)\n"), "ZAP4021");
    assert_code(&prog("    time.strftime(format=\"%Y\")\n"), "ZAP4023");
    assert_code(
        &prog("    time.strptime(\"2024\", format=\"%Y\")\n"),
        "ZAP4023",
    );
}

#[test]
fn bisect_bounds_and_aliases_bind_positionally_and_by_name() {
    for method in [
        "bisect_left",
        "bisect_right",
        "bisect",
        "insort_left",
        "insort_right",
        "insort",
    ] {
        for arguments in [
            "xs, 3",
            "xs, 3, 1",
            "xs, 3, 1, 3",
            "xs, 3, hi=3",
            "hi=None, lo=1, x=3, a=xs",
        ] {
            assert_ok(&prog(&format!(
                "{SORTED}    bisect.{method}({arguments})\n"
            )));
        }
        for (arguments, code) in [
            ("xs, 3, lo=1.5", "ZAP4024"),
            ("xs, 3, hi=\"3\"", "ZAP4024"),
            ("xs, 3, 1, lo=2", "ZAP4023"),
            ("a=xs, hi=2", "ZAP4025"),
            ("xs, 3, upper=2", "ZAP4023"),
        ] {
            assert_code(
                &prog(&format!("{SORTED}    bisect.{method}({arguments})\n")),
                code,
            );
        }
    }
}

#[test]
fn bisect_ordered_element_types_and_generic_calls() {
    let source = r#"enum Color:
    Red
    Green

def find[T: Comparable](list[T] a, T x) -> int64:
    bisect.insort_left(a, x)
    bisect.insort_right(a, x)
    return bisect.bisect_left(a, x) + bisect.bisect_right(a, x)

def main():
    auto b = [b"a", b"b"]
    auto t = [False, True]
    auto e = [Color.Red, Color.Green]
    auto p = [(1, "a"), (2, "b")]
    print(find(b, b"b"), find(t, True), find(e, Color.Green), find(p, (1, "a")))
    print(bisect.bisect_left(b, b"b"), bisect.bisect_right(t, True))
    bisect.insort_left(e, Color.Red)
    bisect.insort_right(p, (1, "b"))
"#;
    assert_ok(source);
    assert_code(
        "struct Unordered:\n    int64 id\n\ndef main():\n    list[(int64, Unordered)] xs = [(1, Unordered(id=1))]\n    bisect.bisect(xs, (1, Unordered(id=1)))\n",
        "ZAP4024",
    );
}

#[test]
fn bisect_key_is_keyword_only_and_checks_the_projection() {
    let header = r#"def size(str s) -> int64:
    return len(s)

def wrong(int64 s) -> int64:
    return s

def unordered(str s) -> list[str]:
    return [s]

def two(str s, str t) -> int64:
    return len(s) + len(t)

def f():
    auto xs = ["a", "bbb"]
    fn(str) -> int64 closure = lambda s: len(s)
"#;
    for call in [
        "bisect.bisect_left(xs, 3, key=size)",
        "bisect.bisect_right(key=lambda s: len(s), x=3, a=xs)",
        "bisect.bisect(xs, 3, hi=1, key=len)",
        "bisect.insort(xs, \"cc\", key=closure)",
        "bisect.insort_left(xs, \"cc\", lo=1, key=size)",
        "bisect.insort_right(xs, \"cc\", key=None)",
    ] {
        assert_ok(&format!("{header}    {call}\n"));
    }
    for call in [
        "bisect.bisect_left(xs, \"bbb\", key=size)",
        "bisect.insort_right(xs, 3, key=size)",
        "bisect.bisect_right(xs, 3, key=wrong)",
        "bisect.bisect_right(xs, 3, key=unordered)",
        "bisect.bisect_right(xs, 3, key=two)",
        "bisect.bisect_right(xs, 3, key=123)",
        "bisect.bisect_right(xs, 3, key=lambda s: [s])",
        "bisect.bisect_right(xs, 3, key=lambda a, b: len(a))",
    ] {
        assert_code(&format!("{header}    {call}\n"), "ZAP4024");
    }
    assert_code(
        &format!("{header}    bisect.bisect(xs, 3, 0, 2, size)\n"),
        "ZAP4025",
    );
}

#[test]
fn bisect_accepts_indexable_sequences_and_requires_insert_for_insort() {
    let source = r#"struct Sequence:
    list[int64] items

    def __len__(self) -> int64:
        return len(self.items)

    def __getitem__(self, int64 i) -> int64:
        return self.items[i]

    def insert(self, int64 i, int64 x):
        self.items.insert(i, x)

struct ReadOnly:
    def __len__(self) -> int64:
        return 1

    def __getitem__(self, int64 i) -> int64:
        return i

struct WrongIndex:
    def __len__(self) -> int64:
        return 1

    def __getitem__(self, str i) -> int64:
        return len(i)

def f():
    auto d = deque[int64]()
    tuple[int64] t = tuple([1, 3, 5])
    auto a = array[int64]([1, 3, 5])
    auto m = array[int64]([[1, 3], [4, 5]])
    auto s = Sequence(items=[1, 3, 5])
    auto r = ReadOnly()
    auto w = WrongIndex()
"#;
    for call in [
        "bisect.bisect_left(d, 3)",
        "bisect.bisect_right(t, 3)",
        "bisect.bisect_left((1, 3, 5), 3)",
        "bisect.bisect_left(\"αβγ\", chr(946))",
        "bisect.bisect_left(b\"ace\", 98)",
        "bisect.bisect_left(range(10), 3)",
        "bisect.bisect_left(a, 3)",
        "bisect.bisect_left(s, 3)",
        "bisect.bisect_left(r, 0)",
        "bisect.insort_left(d, 3)",
        "bisect.insort_right(s, 3)",
        "d.insert(0, 1)",
    ] {
        assert_ok(&format!("{source}    {call}\n"));
    }
    for call in [
        "bisect.insort(t, 3)",
        "bisect.insort(a, 3)",
        "bisect.insort(\"ace\", chr(98))",
        "bisect.insort(b\"ace\", 98)",
        "bisect.insort(range(10), 3)",
        "bisect.insort(r, 0)",
        "bisect.bisect_left((1, \"b\"), 3)",
        "bisect.bisect_left(\"ace\", \"b\")",
        "bisect.bisect_left(b\"ace\", b\"b\")",
        "bisect.bisect_left(w, 0)",
        "bisect.bisect_left(m, 3)",
    ] {
        assert_code(&format!("{source}    {call}\n"), "ZAP4024");
    }
}

// ---------------------------------------------------------------------------
// linalg lstsq/pinv keyword arguments (zaplang-io/zap#2137).
// ---------------------------------------------------------------------------

const MAT_SRC: &str =
    "    auto m = array[f64]([[1.0, 0.0], [0.0, 1.0]])\n    auto v = array[f64]([1.0, 1.0])\n";

#[test]
fn lstsq_rcond_keyword_binds_and_reorders() {
    assert_ok(&prog(&format!(
        "{MAT_SRC}    auto t = linalg.lstsq(m, v, rcond=1e-10)\n"
    )));
    assert_ok(&prog(&format!(
        "{MAT_SRC}    auto t = linalg.lstsq(m, v, rcond=None)\n"
    )));
    // Reordered keywords still bind to the right slots.
    assert_ok(&prog(&format!(
        "{MAT_SRC}    auto t = linalg.lstsq(rcond=1e-10, b=v, a=m)\n"
    )));
    assert_ok(&prog(&format!(
        "{MAT_SRC}    auto t = linalg.lstsq(m, v)\n"
    )));
}

#[test]
fn lstsq_rejects_unknown_keyword_and_bad_rcond() {
    assert_code(
        &prog(&format!(
            "{MAT_SRC}    auto t = linalg.lstsq(m, v, rcnod=1e-10)\n"
        )),
        "ZAP4023",
    );
    assert_code(
        &prog(&format!(
            "{MAT_SRC}    auto t = linalg.lstsq(m, v, rcond=\"x\")\n"
        )),
        "ZAP4024",
    );
}

#[test]
fn pinv_option_keywords_bind() {
    assert_ok(&prog(&format!(
        "{MAT_SRC}    auto p = linalg.pinv(m, rcond=1e-10)\n"
    )));
    assert_ok(&prog(&format!(
        "{MAT_SRC}    auto p = linalg.pinv(m, rtol=1e-10)\n"
    )));
    assert_ok(&prog(&format!(
        "{MAT_SRC}    auto p = linalg.pinv(m, hermitian=True)\n"
    )));
    assert_ok(&prog(&format!(
        "{MAT_SRC}    auto p = linalg.pinv(m, rcond=1e-10, hermitian=True)\n"
    )));
    assert_ok(&prog(&format!("{MAT_SRC}    auto p = linalg.pinv(m)\n")));
}

#[test]
fn pinv_rejects_unknown_keyword_and_bad_types() {
    assert_code(
        &prog(&format!(
            "{MAT_SRC}    auto p = linalg.pinv(m, rcnod=1e-10)\n"
        )),
        "ZAP4023",
    );
    assert_code(
        &prog(&format!(
            "{MAT_SRC}    auto p = linalg.pinv(m, rcond=\"x\")\n"
        )),
        "ZAP4024",
    );
    assert_code(
        &prog(&format!(
            "{MAT_SRC}    auto p = linalg.pinv(m, hermitian=1.5)\n"
        )),
        "ZAP4024",
    );
}

// ---------------------------------------------------------------------------
// linalg #2148 surface keyword arguments (matrix_rank / cond / trace / diagonal).
// ---------------------------------------------------------------------------

#[test]
fn linalg_2148_keywords_bind_and_reorder() {
    let m = "    auto m = array[f64]([[3.0, 4.0], [1.0, 2.0]])\n";
    assert_ok(&prog(&format!(
        "{m}    int r = linalg.matrix_rank(m, hermitian=True)\n"
    )));
    assert_ok(&prog(&format!(
        "{m}    int r = linalg.matrix_rank(m, rtol=1e-9)\n"
    )));
    assert_ok(&prog(&format!(
        "{m}    int r = linalg.matrix_rank(A=m, tol=1e-9)\n"
    )));
    assert_ok(&prog(&format!("{m}    float c = linalg.cond(m, p=1.0)\n")));
    assert_ok(&prog(&format!(
        "{m}    auto t = linalg.trace(m, offset=1)\n"
    )));
    assert_ok(&prog(&format!(
        "{m}    auto d = linalg.diagonal(x=m, offset=-1)\n"
    )));
}

#[test]
fn linalg_2148_rejects_unknown_keyword() {
    let m = "    auto m = array[f64]([[3.0, 4.0], [1.0, 2.0]])\n";
    assert_code(
        &prog(&format!(
            "{m}    int r = linalg.matrix_rank(m, hermitean=True)\n"
        )),
        "ZAP4023",
    );
    assert_code(
        &prog(&format!("{m}    auto t = linalg.trace(m, offest=1)\n")),
        "ZAP4023",
    );
}

// ---------------------------------------------------------------------------
// linalg #2144 decomposition-option keywords (svd/cholesky/eigh/eigvalsh).
// ---------------------------------------------------------------------------

#[test]
fn linalg_2144_decomp_option_keywords() {
    let m = "    auto m = array[f64]([[4.0, 2.0], [2.0, 5.0]])\n";
    let r = "    auto r = array[f64]([[1.0, 0.0], [0.0, 1.0], [0.0, 0.0]])\n";
    assert_ok(&prog(&format!(
        "{m}    auto l = linalg.cholesky(m, upper=True)\n"
    )));
    assert_ok(&prog(&format!(
        "{m}    auto w, v = linalg.eigh(m, UPLO=\"U\")\n"
    )));
    assert_ok(&prog(&format!(
        "{m}    auto w = linalg.eigvalsh(a=m, UPLO=\"L\")\n"
    )));
    assert_ok(&prog(&format!(
        "{r}    auto u, s, vt = linalg.svd(r, full_matrices=False)\n"
    )));
}

#[test]
fn linalg_2144_rejects_unknown_keyword() {
    let m = "    auto m = array[f64]([[4.0, 2.0], [2.0, 5.0]])\n";
    assert_code(
        &prog(&format!("{m}    auto l = linalg.cholesky(m, uper=True)\n")),
        "ZAP4023",
    );
}

// ---------------------------------------------------------------------------
// linalg #2146 norm family keywords (norm/vector_norm/matrix_norm).
// ---------------------------------------------------------------------------

#[test]
fn linalg_2146_norm_family_keywords() {
    let m = "    auto m = array[f64]([[3.0, 4.0], [6.0, 8.0]])\n";
    assert_ok(&prog(&format!("{m}    auto r = linalg.norm(m, axis=1)\n")));
    assert_ok(&prog(&format!(
        "{m}    auto r = linalg.norm(m, axis=0, keepdims=True)\n"
    )));
    assert_ok(&prog(&format!(
        "{m}    auto r = linalg.norm(m, ord=\"fro\")\n"
    )));
    assert_ok(&prog(&format!(
        "{m}    auto r = linalg.vector_norm(m, ord=1.0)\n"
    )));
    assert_ok(&prog(&format!(
        "{m}    auto r = linalg.vector_norm(x=m, axis=0)\n"
    )));
    assert_ok(&prog(&format!(
        "{m}    auto r = linalg.matrix_norm(m, keepdims=True)\n"
    )));
}

#[test]
fn linalg_2146_rejects_unknown_keyword() {
    let m = "    auto m = array[f64]([[3.0, 4.0], [6.0, 8.0]])\n";
    assert_code(
        &prog(&format!("{m}    auto r = linalg.norm(m, axes=1)\n")),
        "ZAP4023",
    );
}

// ---------------------------------------------------------------------------
// linalg #2150 products keyword binding (fixed-arity ones have seam rows).
// ---------------------------------------------------------------------------

#[test]
fn linalg_2150_product_keywords() {
    let m = "    auto m = array[f64]([[1.0, 2.0], [3.0, 4.0]])\n";
    assert_ok(&prog(&format!(
        "{m}    auto r = linalg.matmul(x1=m, x2=m)\n"
    )));
    assert_ok(&prog(&format!(
        "{m}    auto r = linalg.tensordot(m, m, axes=1)\n"
    )));
    assert_ok(&prog(&format!(
        "{m}    auto r = linalg.tensorinv(m, ind=1)\n"
    )));
    assert_ok(&prog(&format!("{m}    auto r = linalg.kron(a=m, b=m)\n")));
}

// --- random / crypto keyword tests merged from origin/main (#1814/#2356) ---

#[test]
fn crypto_digest_keywords_bind_by_name() {
    for algo in [
        "md5", "sha1", "sha224", "sha256", "sha384", "sha512", "sha3_256", "sha3_512", "blake2b",
        "blake2s",
    ] {
        assert_ok(&prog(&format!(
            "    auto d = crypto.{algo}(data=b\"abc\")\n"
        )));
        assert_code(
            &prog(&format!("    auto d = crypto.{algo}(input=b\"abc\")\n")),
            "ZAP4023",
        );
        assert_code(
            &prog(&format!(
                "    auto d = crypto.{algo}(b\"abc\", data=b\"x\")\n"
            )),
            "ZAP4023",
        );
    }
    let h = "    auto h = crypto.sha256_new()\n";
    assert_ok(&prog(&format!(
        "{h}    crypto.update(data=b\"abc\", h=h)\n    auto d = crypto.digest(h=h)\n    auto s = crypto.hexdigest(h=h)\n"
    )));
    for call in [
        "update(handle=h, data=b\"x\")",
        "digest(handle=h)",
        "hexdigest(handle=h)",
    ] {
        assert_code(&prog(&format!("{h}    crypto.{call}\n")), "ZAP4023");
    }
}

#[test]
fn digest_input_accepts_only_text_and_byte_buffers() {
    for function in [
        "crypto.md5",
        "crypto.sha1",
        "crypto.sha224",
        "crypto.sha256",
        "crypto.sha384",
        "crypto.sha512",
        "crypto.sha3_256",
        "crypto.sha3_512",
        "crypto.blake2b",
        "crypto.blake2s",
        "hash.crc32c",
    ] {
        for value in ["a", "b.view()", "b", "\"abc\""] {
            assert_ok(&prog(&format!(
                "    bytes b = b\"abc\"\n    auto a = bytearray(b)\n    auto s = {function}(data={value})\n"
            )));
        }
        for value in ["12", "True", "\"abc\".view()"] {
            let src = prog(&format!(
                "    bytes b = b\"abc\"\n    {function}(data={value})\n"
            ));
            assert_code(&src, "ZAP4024");
        }
    }
    assert_ok(&prog(
        "    bytes b = b\"abc\"\n    auto h = crypto.sha256_new()\n    crypto.update(data=bytearray(b), h=h)\n    crypto.update(h, b.view())\n",
    ));
    assert_code(&prog("    hash.crc32c(input=b\"abc\")\n"), "ZAP4023");
}

#[test]
fn crypto_hash_object_keywords() {
    for algo in ["md5", "sha1", "sha224", "sha256", "sha384", "sha512"] {
        assert_ok(&prog(&format!(
            "    auto h = crypto.{algo}_new(data=b\"ab\")\n    h.update(data=b\"c\")\n"
        )));
        assert_code(
            &prog(&format!("    auto h = crypto.{algo}_new(input=b\"ab\")\n")),
            "ZAP4023",
        );
        assert_code(
            &prog(&format!(
                "    auto h = crypto.{algo}_new(usedforsecurity=False)\n"
            )),
            "ZAP4023",
        );
    }
}

#[test]
fn crypto_scoped_hash_keywords_and_lifetime() {
    for algo in ["sha3_256", "sha3_512", "blake2b", "blake2s"] {
        assert_ok(&prog(&format!(
            "    with crypto.{algo}_new(data=b\"ab\") as h:\n        h.update(data=b\"c\")\n        crypto.update(data=b\"d\", h=h)\n        bytes raw = crypto.digest(h=h)\n        str hex = h.hexdigest()\n        with h.copy() as copy:\n            str name = copy.name\n"
        )));
        for (args, code) in [
            ("input=b\"x\"", "ZAP4023"),
            ("42", "ZAP4024"),
            ("b\"x\", b\"y\"", "ZAP4025"),
        ] {
            assert_code(
                &prog(&format!(
                    "    with crypto.{algo}_new({args}) as h:\n        pass\n"
                )),
                code,
            );
        }
        assert_code(
            &prog(&format!("    auto h = crypto.{algo}_new()\n")),
            "ZAP5128",
        );
    }
    assert_code(
        &prog("    with crypto.sha3_256_new() as h:\n        auto clone = h.copy()\n"),
        "ZAP5128",
    );
    assert_code(
        &prog("    with crypto.sha3_256_new() as h:\n        with h as same:\n            pass\n"),
        "ZAP5128",
    );
    assert_code(
        &prog("    with crypto.sha3_256_new(crypto.blake2b_new()) as h:\n        pass\n"),
        "ZAP5128",
    );
    assert_code(
        "import crypto\n\ndef stream():\n    with crypto.sha3_256_new() as h:\n        yield h.digest()\n",
        "ZAP5128",
    );
}

#[test]
fn sha3_and_shake_keywords_and_input_types() {
    for name in ["sha3_224", "sha3_384"] {
        assert_ok(&prog(&format!(
            "    auto d = crypto.{name}(data=bytearray())\n"
        )));
        assert_code(
            &prog(&format!("    crypto.{name}(input=b\"abc\")\n")),
            "ZAP4023",
        );
    }
    for name in ["shake_128", "shake_256"] {
        assert_ok(&prog(&format!(
            "    bytes b = b\"abc\"\n    str s = crypto.{name}(length=16, data=b.view())\n"
        )));
        for (args, code) in [
            ("b\"abc\"", "ZAP4025"),
            ("b\"abc\", 2, 3", "ZAP4025"),
            ("b\"abc\", len=16", "ZAP4023"),
            ("b\"abc\", length=\"16\"", "ZAP4024"),
            ("data=42, length=16", "ZAP4024"),
        ] {
            assert_code(&prog(&format!("    crypto.{name}({args})\n")), code);
        }
    }
}

#[test]
fn crypto_named_and_file_digests_validate_arguments() {
    assert_ok(&prog(
        "    auto h = crypto.new(data=bytearray(b\"hi\"), name=\"Sha256\")\n    auto f = crypto.file_digest(digest=\"sha256\", path=\"file\")\n    auto d = f.digest()\n    auto n = h.name\n    set[str] g = crypto.algorithms_guaranteed\n    set[str] a = crypto.algorithms_available\n",
    ));
    for (call, code) in [
        ("new()", "ZAP4025"),
        ("new(data=b\"x\")", "ZAP4025"),
        ("new(hash_name=\"sha256\")", "ZAP4023"),
        ("new(123)", "ZAP4024"),
        ("new(\"sha256\", None)", "ZAP4024"),
        ("new(\"sha256\", b\"x\", b\"y\")", "ZAP4025"),
        ("file_digest(path=\"f\")", "ZAP4025"),
        ("file_digest(file=\"f\", digest=\"sha256\")", "ZAP4023"),
        ("file_digest(b\"f\", \"sha256\")", "ZAP4024"),
        ("file_digest(\"f\", 123)", "ZAP4024"),
    ] {
        assert_code(&prog(&format!("    crypto.{call}\n")), code);
    }
}

#[test]
fn random_module_keywords_bind_without_interfering_with_numpy_overloads() {
    assert_ok(&prog(
        r#"    random.seed(a=1)
    random.seed(n=1)
    auto u = random.uniform(b=2.0, a=1)
    auto v = random.uniform(1.0, b=2)
    auto n = random.randint(b=3, a=2)
    auto selected = random.choice(seq=[7])
    random.shuffle(x=[7])
    auto g = random.default_rng(seed=42)
    auto xs = random.uniform(g, -3.0, 7.0, size=5)
    auto ys = random.normal(g, size=(2, 3), scale=2.0, loc=1.0)
    auto zs = random.integers(g, 0, 3, size=5, endpoint=True)
    auto picked = random.choice(g, 3, size=2, replace=False)
"#,
    ));
    for call in [
        "random.uniform(1.0, bogus=2)",
        "random.uniform(1.0, a=2)",
        "random.choice(x=[1])",
        "random.shuffle(seq=[1])",
        "random.random(size=2)",
        "random.seed(1, n=2)",
        "random.seed(a=1, n=2)",
        "random.normal(random.default_rng(42), nope=0)",
        "random.normal(random.default_rng(42), 1, loc=2)",
        "random.shuffle(random.default_rng(42), array[int64]([1]), size=3)",
    ] {
        assert_code(&prog(&format!("    {call}")), "ZAP4023");
    }
    for call in [
        "random.uniform(b=2)",
        "random.randint(b=2)",
        "random.choice()",
        "random.shuffle()",
    ] {
        assert_code(&prog(&format!("    {call}")), "ZAP4025");
    }
}

#[test]
fn random_seed_and_state_keywords() {
    assert_ok(&prog(
        r#"    random.seed()
    random.seed(None)
    random.seed(a=None)
    random.seed(a=-1)
    random.seed(a=uint64(1))
    random.seed(a=100000000000000000000)
    random.seed(a=1.5)
    random.seed(a="hello")
    random.seed(a=b"hello")
    random.seed(a=bytearray(b"hello"))
    auto saved = random.getstate()
    random.setstate(state=saved)
"#,
    ));
    assert_code(&prog("    random.seed(1, version=2)"), "ZAP4023");
    assert_code(&prog("    random.setstate()"), "ZAP4025");
    assert_code(&prog("    random.setstate(b\"state\")"), "ZAP4024");
    assert_code(
        &prog("    random.setstate(random.default_rng(1))"),
        "ZAP4024",
    );
    assert_code(&prog("    random.seed(random.getstate())"), "ZAP4024");
}

#[test]
fn random_integer_draws_use_python_signatures() {
    assert_ok(&prog(
        r#"    int64 a = random.randrange(5)
    int64 b = random.randrange(step=-2, stop=1, start=9)
    int64 c = random.randrange(start=4, stop=None)
    bigint bits = random.getrandbits(200)
    bytes data = random.randbytes(n=16)
"#,
    ));
    for call in [
        "random.randrange(1.5)",
        "random.randrange(0, \"5\")",
        "random.randrange(0, 5, 0.5)",
        "random.getrandbits(1.5)",
        "random.randbytes(None)",
        "random.randbytes(b\"5\")",
    ] {
        assert_code(&prog(&format!("    {call}")), "ZAP4024");
    }
    assert_code(&prog("    random.randrange(stop=5)"), "ZAP4025");
    assert_code(&prog("    random.getrandbits(k=5)"), "ZAP4023");
    assert_code(&prog("    random.randbytes(count=5)"), "ZAP4023");
}

#[test]
fn random_sampling_enforces_keyword_only_options_and_weight_types() {
    assert_ok(&prog(
        r#"    list[int64] a = random.sample(population=[1], k=1, counts=[4])
    list[str] b = random.choices(["x"], [1], k=3)
    list[str] c = random.choices(["x"], cum_weights=[1.0], k=0)
    list[int64] d = random.choices(k=2, population=[7])
    list[int64] e = random.choices([7], None, cum_weights=None)
    list[int64] f = random.sample([7], 1, counts=None)
    list[str] g = random.sample("ab", 1)
    list[int64] h = random.choices(population=(1, 2), weights=[1, 2])
    list[int64] i = random.sample(b"ab", 1)
    list[int64] j = random.sample(range(3), k=2)
    list[int64] m = random.sample((), k=0)
    list[int64] n = random.choices(array[int64]([1, 2]), k=1)
"#,
    ));
    for (call, code) in [
        ("random.sample([1], 1, [1])", "ZAP4025"),
        ("random.choices([1], [1], None, 1)", "ZAP4025"),
        ("random.sample([1], counts=[1])", "ZAP4025"),
        ("random.sample([1], 1, counts=[1.0])", "ZAP4024"),
        ("random.sample([1], 1.5)", "ZAP4024"),
        ("random.sample({1, 2}, 1)", "ZAP4024"),
        ("random.sample((1, \"a\"), 1)", "ZAP4024"),
        ("random.sample(None, 0)", "ZAP4024"),
        ("random.choices({1: 2})", "ZAP4024"),
        ("random.sample(array[uint8]([1, 2]), 1)", "ZAP4024"),
        ("random.choices([1], weights=[\"x\"])", "ZAP4024"),
        (
            "random.choices([1], cum_weights=[2], weights=[1])",
            "ZAP4024",
        ),
        ("random.choices([1], k=None)", "ZAP4024"),
        ("random.choices([1], nope=1)", "ZAP4023"),
    ] {
        assert_code(&prog(&format!("    {call}")), code);
    }
}

#[test]
fn random_distributions_bind_python_parameter_names_and_defaults() {
    assert_ok(&prog(
        r#"    float64 a = random.triangular()
    float64 b = random.triangular(mode=None, high=2)
    float64 c = random.gauss(sigma=2)
    float64 d = random.normalvariate(mu=1)
    float64 e = random.lognormvariate(sigma=2, mu=1)
    float64 f = random.expovariate(lambd=5)
    float64 g = random.gammavariate(beta=4, alpha=3)
    float64 h = random.betavariate(beta=4, alpha=3)
    float64 i = random.paretovariate(alpha=3)
    float64 j = random.weibullvariate(beta=4, alpha=3)
    float64 l = random.vonmisesvariate(kappa=1, mu=2)
    int64 first = random.binomialvariate()
    int64 second = random.binomialvariate(p=0.2)
"#,
    ));
    for (call, code) in [
        ("random.gauss(scale=1)", "ZAP4023"),
        ("random.normalvariate(1, mu=2)", "ZAP4023"),
        ("random.gammavariate(alpha=1)", "ZAP4025"),
        ("random.lognormvariate()", "ZAP4025"),
        ("random.paretovariate(None)", "ZAP4024"),
        ("random.triangular(high=\"10\")", "ZAP4024"),
        ("random.binomialvariate(n=2.5)", "ZAP4024"),
        ("random.binomialvariate(p=b\"x\")", "ZAP4024"),
    ] {
        assert_code(&prog(&format!("    {call}")), code);
    }
}

#[test]
fn random_instance_methods_share_module_signatures() {
    assert_ok(&prog(
        r#"    auto r = random.Random(seed="fixed")
    auto s = random.SystemRandom()
    r.seed(a=4)
    s.seed(None)
    auto saved = r.getstate()
    r.setstate(state=saved)
    auto x = r.uniform(b=2, a=1)
    int64 y = s.randint(b=3, a=2)
    str z = s.choice(seq="🦎")
    r.shuffle(x=[1, 2])
    auto a = r.sample(population=[1, 2], k=1)
    auto b = s.choices([1, 2], k=2)
    auto c = r.randrange(start=10)
    bigint d = s.getrandbits(90)
    bytes e = r.randbytes(n=4)
    auto f = s.normalvariate(sigma=2)
"#,
    ));
    for (stmt, code) in [
        ("random.Random(nope=1)", "ZAP4023"),
        ("random.Random([1])", "ZAP4024"),
        ("random.SystemRandom(1)", "ZAP4025"),
        ("r.choice(x=[1])", "ZAP4023"),
        ("r.getrandbits(k=1)", "ZAP4023"),
        ("r.setstate(b\"state\")", "ZAP4024"),
        ("r.integers(1, 2)", "ZAP4080"),
        ("random.random(r)", "ZAP4025"),
        ("random.normal(r)", "ZAP4024"),
    ] {
        assert_code(
            &prog(&format!("    auto r = random.Random(1)\n    {stmt}")),
            code,
        );
    }
}

fn fft_program(call: &str) -> String {
    prog(&format!(
        "    auto a = array[f64]([1.0, 0.0])\n    str mode = \"ortho\"\n    auto result = fft.{call}\n"
    ))
}

#[test]
fn fft_binds_names_and_normalization() {
    for call in [
        "fft(norm=mode, a=a)",
        "ifft(a, None)",
        "fft2(a=a, norm=\"backward\")",
        "ifft2(a, norm=\"forward\")",
        "fftn(a=a)",
        "ifftn(norm=None, a=a)",
        "rfft(a, norm=\"ortho\")",
        "irfft(norm=mode, a=a)",
        "irfft(a, 2, norm=\"ortho\")",
        "fftfreq(d=0.5, n=4)",
        "rfftfreq(4, 0.5)",
    ] {
        assert_ok(&fft_program(call));
    }
}

#[test]
fn fft_rejects_invalid_bindings_at_the_call_site() {
    for (call, code) in [
        ("fft(a, nrom=\"ortho\")", "ZAP4023"),
        ("rfftfreq(4, spacing=0.5)", "ZAP4023"),
        ("fft(a, a=a)", "ZAP4023"),
        ("fft(a, norm=None, norm=None)", "ZAP4023"),
        ("fft(norm=\"ortho\")", "ZAP4025"),
        ("fftfreq()", "ZAP4025"),
        ("fftfreq(4, 1.0, 2)", "ZAP4025"),
        ("fftn(a, norm=\"orto\")", "ZAP4024"),
        ("rfft(a, norm=3)", "ZAP4024"),
    ] {
        let (errors, parse, lex) = check_str(&fft_program(call));
        assert!(
            parse.is_empty() && lex.is_empty(),
            "{call}: {parse:?} {lex:?}"
        );
        assert!(
            errors
                .iter()
                .any(|e| e.code.to_string() == code && e.span.end > e.span.start),
            "{call}: {errors:?}"
        );
    }
}

#[test]
fn fft_checks_array_length_and_spacing_types() {
    for call in [
        "fft([1.0, 2.0])",
        "ifft(5)",
        "fft2(\"abc\")",
        "ifft2(None)",
        "fftn((1.0, 2.0))",
        "ifftn(False)",
        "rfft(array[f64]([1.0]), norm=b\"ortho\")",
        "irfft(a, n=4.7)",
        "irfft(a, n=uint64(4))",
        "fftfreq(uint64(4))",
        "fftfreq(4.7)",
        "rfftfreq(n=\"4\")",
        "fftfreq(None)",
        "rfftfreq(4, d=complex(1.0))",
        "fftfreq(4, d=None)",
    ] {
        assert_code(&fft_program(call), "ZAP4024");
    }
    for dtype in [
        "bool", "i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64", "f32", "f64", "complex",
    ] {
        assert_ok(&prog(&format!(
            "    auto a = array[{dtype}]([])\n    auto x = fft.fft(a)\n    auto y = fft.irfft(x, n=None)\n"
        )));
    }
    assert_ok(&fft_program("fftfreq(n=uint32(4), d=int16(2))"));
}

#[test]
fn fft_binds_transform_shape_and_checks_axis_types() {
    for call in [
        "fft(a, 4, -1, None)",
        "ifft(axis=0, a=a)",
        "rfft(a=a, n=4, axis=0)",
        "irfft(a, None, 0, \"forward\")",
        "fft2(a, (2, 4), (0, 1), \"ortho\")",
        "ifftn(axes=[0, 0], a=a, s=[2, 4])",
        "fftn(a, axes=(), s=())",
        "ifft2(a, norm=None)",
    ] {
        assert_ok(&fft_program(call));
    }
    for call in [
        "fft(a, n=1.5)",
        "ifft(a, axis=\"last\")",
        "rfft(a, axis=None)",
        "rfft(a, axis=uint64(0))",
        "fftn(a, s=(uint64(2),))",
        "ifftn(a, axes=[uint64(0)])",
        "fftn(a, s=(2, 3.0))",
        "ifftn(a, axes=[0.0])",
        "fft2(a, axes=0)",
        "ifft2(a, s=\"2\")",
    ] {
        assert_code(&fft_program(call), "ZAP4024");
    }
}

#[test]
fn fft_binds_real_hermitian_and_shift_calls() {
    for call in [
        "rfft2(a, (2, 3), (0, 1), \"forward\")",
        "irfft2(axes=(0, 1), a=a, s=(2, 3))",
        "rfftn(a, axes=[0, 1])",
        "irfftn(a, norm=None)",
        "hfft(a, n=5, axis=-1)",
        "ihfft(a, None, -1, \"ortho\")",
        "fftshift(axes=(0, -1), x=a)",
        "ifftshift(a, 0)",
        "ifftshift(x=a, axes=None)",
    ] {
        assert_ok(&fft_program(call));
    }
    for (call, code) in [
        ("rfftn(a, s=3)", "ZAP4024"),
        ("irfftn(a, norm=\"forwards\")", "ZAP4024"),
        ("hfft(a, axis=1.0)", "ZAP4024"),
        ("ihfft(None)", "ZAP4024"),
        ("fftshift(a, axes=[\"last\"])", "ZAP4024"),
        ("ifftshift(a, axes=1.5)", "ZAP4024"),
        ("ifftshift(a=a)", "ZAP4023"),
    ] {
        assert_code(&fft_program(call), code);
    }
}

#[test]
fn random_generator_explicit_none_uses_optional_defaults() {
    assert_ok(&prog(concat!(
        "    auto g = random.default_rng(seed=None)\n",
        "    float64 draw = random.normal(g, size=None)\n",
        "    float64 uniform = random.random(g, size=None)\n",
        "    int64 integer = random.integers(g, 0, 10, size=None)\n",
        "    int64 pick = random.choice(g, 10, p=None, size=None)\n",
        "    auto picks = random.choice(g, 10, size=(2, 3), p=None)\n",
    )));
    for (call, code) in [
        ("random.normal(g, size=None, size=2)", "ZAP4023"),
        ("random.choice(g, 10, p=None, p=None)", "ZAP4023"),
        ("random.choice(g, 10, p=0.5)", "ZAP4024"),
        ("random.normal(g, size=\"large\")", "ZAP4024"),
        ("random.integers(g, 0, 10, endpoint=None)", "ZAP4024"),
    ] {
        assert_code(
            &prog(&format!(
                "    auto g = random.default_rng(42)\n    auto draw = {call}\n"
            )),
            code,
        );
    }
}

#[test]
fn heap_merge_binds_only_its_options_by_keyword() {
    assert_ok(&prog("    auto it = heap.merge()\n"));
    assert_ok(&prog(
        "    auto it = heap.merge([1], [2], [3], [4], reverse=True, key=None)\n",
    ));
    assert_ok(&prog(
        "    auto it = heap.merge([1], [2], key=lambda x: -x, reverse=True)\n",
    ));
    for call in [
        "heap.merge(iterables=[1])",
        "heap.merge(key=None, [1])",
        "heap.merge([1], ascending=True)",
        "heap.merge([1], reverse=True, reverse=False)",
        "heap.merge([1], key=None, key=None)",
    ] {
        assert_code(&prog(&format!("    auto it = {call}\n")), "ZAP4023");
    }
    for call in [
        "heap.merge([1], reverse=1)",
        "heap.merge([1], True)",
        "heap.merge([1], [\"x\"])",
    ] {
        assert_code(&prog(&format!("    auto it = {call}\n")), "ZAP4024");
    }
}

// ---------------------------------------------------------------------------
// net (epic #2000): the keyword/default-bearing surface added in PR B.
// `recv`'s `peek` and `connect`'s `timeout_ms` are optional trailing keywords
// with SeamDefaults; `set_timeout`/`get_timeout`/`getpeername` bind by name.
// ---------------------------------------------------------------------------

#[test]
fn net_recv_peek_keyword() {
    // Bound by keyword, by position, and omitted (the SeamDefault fills it).
    assert_ok(&prog(
        "    auto c = net.connect(\"127.0.0.1\", 80)\n    \
         auto a = net.recv(c, 4, peek=True)\n    \
         auto b = net.recv(conn=c, n=4)\n    \
         auto d = net.recv(c, 4)\n",
    ));
    // A misspelled keyword is rejected (the footgun seam binding closes).
    assert_code(
        &prog(
            "    auto c = net.connect(\"127.0.0.1\", 80)\n    \
             auto a = net.recv(c, 4, peck=True)\n",
        ),
        "ZAP4023",
    );
    // Wrong type for the keyword value.
    assert_code(
        &prog(
            "    auto c = net.connect(\"127.0.0.1\", 80)\n    \
             auto a = net.recv(c, 4, peek=5)\n",
        ),
        "ZAP4024",
    );
}

#[test]
fn net_connect_timeout_ms_keyword() {
    assert_ok(&prog(
        "    auto c = net.connect(\"127.0.0.1\", 80, timeout_ms=3000)\n",
    ));
    assert_ok(&prog(
        "    auto c = net.connect(host=\"127.0.0.1\", port=80)\n",
    ));
    assert_code(
        &prog("    auto c = net.connect(\"127.0.0.1\", 80, timeoutms=3000)\n"),
        "ZAP4023",
    );
}

#[test]
fn net_set_timeout_and_getpeername_keywords() {
    assert_ok(&prog(
        "    auto c = net.connect(\"127.0.0.1\", 80)\n    \
         net.set_timeout(sock=c, ms=50)\n    \
         auto t = net.get_timeout(sock=c)\n    \
         auto h, p = net.getpeername(sock=c)\n",
    ));
    assert_code(
        &prog(
            "    auto c = net.connect(\"127.0.0.1\", 80)\n    \
             net.set_timeout(socket=c, ms=50)\n",
        ),
        "ZAP4023",
    );
}

// ---------------------------------------------------------------------------
// net (epic #2000 PR C): listen options (#1988), connect source address (#1988),
// and the join_multicast interface (#1993) are optional-trailing keywords with
// SeamDefaults; the resolver helpers bind by name.
// ---------------------------------------------------------------------------

#[test]
fn net_listen_options_keywords() {
    // Each option bound by keyword (any subset), by position, and all omitted
    // (the SeamDefaults fill backlog=128, reuse_port=False, dualstack=False).
    assert_ok(&prog("    auto a = net.listen(\"::\", 0)\n"));
    assert_ok(&prog("    auto a = net.listen(\"::\", 0, backlog=512)\n"));
    assert_ok(&prog(
        "    auto a = net.listen(\"::\", 0, reuse_port=True, dualstack=True)\n",
    ));
    assert_ok(&prog(
        "    auto a = net.listen(\"::\", 0, 512, True, False)\n",
    ));
    assert_ok(&prog(
        "    auto a = net.listen(host=\"::\", port=0, dualstack=True)\n",
    ));
    // A misspelled option keyword is rejected.
    assert_code(
        &prog("    auto a = net.listen(\"::\", 0, backlg=1)\n"),
        "ZAP4023",
    );
    // Wrong value type for an option.
    assert_code(
        &prog("    auto a = net.listen(\"::\", 0, backlog=True)\n"),
        "ZAP4024",
    );
}

#[test]
fn net_connect_source_keywords() {
    // source_host / source_port bound by keyword, skipping the interior
    // timeout_ms (filled from its SeamDefault), and by position.
    assert_ok(&prog(
        "    auto c = net.connect(\"h\", 80, source_host=\"10.0.0.2\")\n",
    ));
    assert_ok(&prog(
        "    auto c = net.connect(\"h\", 80, source_port=5000)\n",
    ));
    assert_ok(&prog(
        "    auto c = net.connect(\"h\", 80, timeout_ms=5, source_host=\"::1\", source_port=1)\n",
    ));
    assert_ok(&prog(
        "    auto c = net.connect(\"h\", 80, 1000, \"10.0.0.2\", 0)\n",
    ));
    assert_code(
        &prog("    auto c = net.connect(\"h\", 80, source=\"x\")\n"),
        "ZAP4023",
    );
    assert_code(
        &prog("    auto c = net.connect(\"h\", 80, source_host=10)\n"),
        "ZAP4024",
    );
}

#[test]
fn net_join_multicast_iface_keyword() {
    assert_ok(&prog(
        "    auto u = net.udp_socket()\n    \
         net.join_multicast(u, \"239.1.2.3\")\n    \
         net.join_multicast(u, \"239.1.2.3\", iface=\"10.0.0.2\")\n    \
         net.join_multicast(u, \"239.1.2.3\", \"10.0.0.2\")\n",
    ));
    // `interface` is a reserved keyword; the parameter is `iface`.
    assert_code(
        &prog(
            "    auto u = net.udp_socket()\n    \
             net.join_multicast(u, \"239.1.2.3\", ifce=\"x\")\n",
        ),
        "ZAP4023",
    );
}

#[test]
fn net_resolver_helpers_keywords() {
    assert_ok(&prog(
        "    auto ai = net.getaddrinfo(host=\"localhost\", port=80)\n    \
         auto ni = net.getnameinfo(ip=\"127.0.0.1\", port=80)\n    \
         auto sp = net.getservbyname(name=\"https\")\n    \
         auto sn = net.getservbyport(port=443)\n",
    ));
    assert_code(
        &prog("    auto ai = net.getaddrinfo(hostname=\"localhost\", port=80)\n"),
        "ZAP4023",
    );
}

#[test]
fn sync_object_parameter_names_and_flat_positional_only_calls() {
    assert_ok(
        r#"import sync
def main():
    auto m = sync.Mutex()
    m.acquire(timeout=0.0, blocking=True)
    m.release()
    auto s = sync.Semaphore(value=1)
    s.release(n=1)
    sync.WaitGroup().wait(timeout=0.0)
"#,
    );
    assert_code(
        "import sync\ndef main():\n    sync.Semaphore(count=1)\n",
        "ZAP4023",
    );
    assert_code(
        "import sync\ndef main():\n    sync.wait(wg=sync.waitgroup())\n",
        "ZAP4023",
    );
}

#[test]
fn compression_accepts_binary_buffer_inputs() {
    for call in [
        "gzip.compress",
        "gzip.decompress",
        "zlib.compress",
        "zlib.decompress",
        "zlib.crc32",
        "zlib.adler32",
    ] {
        for data in [
            "b\"abc\"",
            "bytearray(b\"abc\")",
            "b\"xabcx\".view(1, 4)",
            "\"abc\"",
        ] {
            assert_ok(&prog(&format!("    {call}({data})\n")));
        }
        for data in ["42", "None", "[1, 2]"] {
            assert_code(&prog(&format!("    {call}({data})\n")), "ZAP4024");
        }
    }
}

#[test]
fn gzip_compress_keyword_only_mtime_and_level_default() {
    for call in [
        "gzip.compress(b\"x\")",
        "gzip.compress(b\"x\", 1, mtime=0)",
        "gzip.compress(mtime=4294967295, data=b\"x\")",
        "gzip.compress(mtime=None, compresslevel=9, data=b\"x\")",
        "gzip.compress(b\"x\", mtime=bigint(10))",
    ] {
        assert_ok(&prog(&format!("    {call}\n")));
    }
    for (call, code) in [
        ("gzip.compress(b\"x\", 6, 0)", "ZAP4025"),
        ("gzip.compress(b\"x\", level=6)", "ZAP4023"),
        ("gzip.compress(b\"x\", mtime=1.25)", "ZAP4024"),
        ("gzip.compress(b\"x\", mtime=\"now\")", "ZAP4024"),
        ("zlib.compress(b\"x\", mtime=0)", "ZAP4023"),
    ] {
        assert_code(&prog(&format!("    {call}\n")), code);
    }
}

#[test]
fn gzip_open_uses_literal_text_modes_and_keyword_only_text_options() {
    assert_ok(&prog(
        "    GzipFile reader = gzip.open(filename=\"file.gz\")",
    ));
    assert_ok(&prog(
        "    GzipFile writer = gzip.open(\"file.gz\", \"xb\", 1)",
    ));
    assert_ok(&prog(
        "    GzipTextFile writer = gzip.open(errors=\"strict\", filename=\"file.gz\", mode=\"wt\")",
    ));
    assert_ok(&prog(
        "    GzipTextFile reader = gzip.open(\"file.gz\", \"rt\", encoding=None, newline=None)",
    ));
    assert_code(
        &prog("    gzip.open(\"file.gz\", \"rb\", encoding=\"utf-8\")"),
        "ZAP4024",
    );
    assert_code(
        &prog("    gzip.open(\"file.gz\", \"rt\", 6, \"utf-8\")"),
        "ZAP4025",
    );
    assert_code(
        &prog("    gzip.open(\"file.gz\", \"rt\", errors=1)"),
        "ZAP4024",
    );
    assert_code(&prog("    gzip.open(mode=\"rt\")"), "ZAP4025");
}

#[test]
fn gzip_file_accepts_structural_streams_and_named_constructor_arguments() {
    let stream = r#"struct Memory:
    def read(self, int64 n) -> bytes:
        return b""
    def write(self, bytes data) -> int64:
        return len(data)
    def flush(self):
        pass
    def seek(self, int64 offset, int64 whence) -> int64:
        return 0
    def seekable(self) -> bool:
        return True

"#;
    let src = prog(
        "    auto file = gzip.GzipFile(mtime=12, mode=\"wb\", fileobj=Memory())\n    auto same = gzip.open(Memory())\n    auto text = gzip.open(Memory(), \"rt\")\n    auto value = file.mtime\n    bool closed = file.closed\n",
    );
    assert_ok(&format!("{stream}{src}"));
    for (call, code) in [
        ("gzip.GzipFile()", "ZAP4025"),
        ("gzip.GzipFile(mode=\"rb\")", "ZAP4025"),
        ("gzip.GzipFile(fileobj=5)", "ZAP4024"),
        ("gzip.GzipFile(fileobj=\"file.gz\")", "ZAP4024"),
        ("gzip.GzipFile(\"file.gz\", mtime=1.5)", "ZAP4024"),
        ("gzip.GzipFile(\"file.gz\", unknown=0)", "ZAP4023"),
        ("gzip.open(None)", "ZAP4024"),
    ] {
        assert_code(&prog(&format!("    {call}\n")), code);
    }
}

// ---------------------------------------------------------------------------
// fs path & pattern layer (epic #2011 PR2: #2025 / #2027 / #2028 / #2029).
// ---------------------------------------------------------------------------

#[test]
fn fs_glob_argument_order_and_defaults() {
    // CPython glob.glob order: pattern, then optional root_dir / include_hidden.
    assert_ok("import fs\ndef f():\n    auto a = fs.glob(\"*.txt\")\n");
    assert_ok("import fs\ndef f():\n    auto a = fs.glob(\"*.txt\", \"sub\")\n");
    assert_ok("import fs\ndef f():\n    auto a = fs.glob(pattern=\"*.txt\", root_dir=\"sub\")\n");
    assert_ok("import fs\ndef f():\n    auto a = fs.glob(\"*.txt\", include_hidden=True)\n");
    assert_ok("import fs\ndef f():\n    auto a = fs.glob(root_dir=\"sub\", pattern=\"*.txt\")\n");
}

#[test]
fn fs_glob_unknown_keyword_rejected() {
    assert_code(
        "import fs\ndef f():\n    auto a = fs.glob(\"*.txt\", recursive=True)\n",
        "ZAP4023",
    );
}

#[test]
fn fs_glob_wrong_type_keyword_checks() {
    assert_code(
        "import fs\ndef f():\n    auto a = fs.glob(\"*.txt\", include_hidden=\"yes\")\n",
        "ZAP4022",
    );
}

#[test]
fn fs_fnmatch_family_binds() {
    assert_ok("import fs\ndef f():\n    auto a = fs.fnmatch(name=\"x\", pattern=\"*\")\n");
    assert_ok("import fs\ndef f():\n    auto a = fs.fnmatchcase(\"x\", \"*\")\n");
    assert_ok("import fs\ndef f():\n    auto a = fs.translate(pattern=\"*.py\")\n");
    assert_ok("import fs\ndef f():\n    auto a = fs.escape(pathname=\"a*b\")\n");
}

#[test]
fn fs_filter_takes_a_list_and_pattern() {
    assert_ok(
        "import fs\ndef f():\n    list[str] names = [\"a.txt\"]\n    auto a = fs.filter(names, \"*.txt\")\n",
    );
    assert_code(
        "import fs\ndef f():\n    auto a = fs.filter(\"a.txt\", \"*.txt\")\n",
        "ZAP4021",
    );
}

#[test]
fn os_path_join_is_variadic() {
    assert_ok("import os\ndef f():\n    auto a = os.path_join(\"a\", \"b\")\n");
    assert_ok("import os\ndef f():\n    auto a = os.path_join(\"a\", \"b\", \"c\", \"d\")\n");
    assert_code(
        "import os\ndef f():\n    auto a = os.path_join(\"a\")\n",
        "ZAP4025",
    );
}

#[test]
fn os_path_realpath_strict_keyword() {
    assert_ok("import os\ndef f():\n    auto a = os.path_realpath(\"x\")\n");
    assert_ok("import os\ndef f():\n    auto a = os.path_realpath(\"x\", strict=True)\n");
    assert_ok("import os\ndef f():\n    auto a = os.path_realpath(path=\"x\", strict=False)\n");
}

#[test]
fn os_path_2029_additions_bind() {
    assert_ok("import os\ndef f():\n    auto a = os.path_getsize(path=\"x\")\n");
    assert_ok("import os\ndef f():\n    auto a = os.path_isdir(\"x\")\n");
    assert_ok("import os\ndef f():\n    auto a = os.path_islink(\"x\")\n");
    assert_ok("import os\ndef f():\n    auto a = os.path_lexists(\"x\")\n");
    assert_ok("import os\ndef f():\n    auto a = os.path_getmtime(\"x\")\n");
    assert_ok("import os\ndef f():\n    auto a = os.path_samefile(\"a\", \"b\")\n");
    assert_ok("import os\ndef f():\n    auto a = os.path_samefile(path1=\"a\", path2=\"b\")\n");
    assert_ok("import os\ndef f():\n    list[str] ps = [\"a/b\", \"a/c\"]\n    auto a = os.path_commonpath(ps)\n");
    assert_ok("import os\ndef f():\n    list[str] ps = [\"ab\", \"ac\"]\n    auto a = os.path_commonprefix(ps)\n");
    assert_ok("import os\ndef f():\n    auto a = os.path_expandvars(\"$HOME/x\")\n");
    assert_ok("import os\ndef f():\n    auto a = os.path_normcase(\"X\")\n");
    assert_ok("import os\ndef f():\n    auto a, b = os.path_splitdrive(\"x\")\n");
    assert_ok("import os\ndef f():\n    auto d, r, t = os.path_splitroot(\"/x\")\n");
}

#[test]
fn os_path_getmtime_is_float() {
    // get*time return float64 (sub-second), not the whole-second fs.mtime int.
    assert_ok("import os\ndef f():\n    float64 t = os.path_getmtime(\"x\")\n");
}

// ---------------------------------------------------------------------------
// crypto PR2 (#1947/#1948/#1949/#1950): the hmac and secrets modules, and the
// new crypto KDF/AEAD functions, with their keyword surface.
// ---------------------------------------------------------------------------

#[test]
fn hmac_new_and_digest_keyword_binding() {
    // All positional, Python order (key, msg, digestmod).
    assert_ok(&prog("    auto h = hmac.new(b\"k\", b\"m\", \"sha256\")\n"));
    // msg is an interior optional: omit it and name digestmod.
    assert_ok(&prog(
        "    auto h = hmac.new(b\"k\", digestmod=\"sha256\")\n",
    ));
    // Fully reordered keywords land in the right slots.
    assert_ok(&prog(
        "    auto h = hmac.new(digestmod=\"sha256\", key=b\"k\", msg=b\"m\")\n",
    ));
    assert_ok(&prog(
        "    auto d = hmac.digest(key=b\"k\", msg=b\"m\", digest=\"sha256\")\n",
    ));
    assert_ok(&prog(
        "    auto d = hmac.digest(digest=\"sha256\", key=b\"k\", msg=b\"m\")\n",
    ));
}

#[test]
fn hmac_new_requires_digestmod() {
    // Omitting digesthmod entirely is rejected (Python requires digestmod).
    assert_code(&prog("    auto h = hmac.new(b\"k\")\n"), "ZAP4025");
    assert_code(&prog("    auto h = hmac.new(b\"k\", b\"m\")\n"), "ZAP4025");
}

#[test]
fn hmac_unknown_keyword_rejected() {
    assert_code(
        &prog("    auto h = hmac.new(b\"k\", b\"m\", digestmd=\"sha256\")\n"),
        "ZAP4023",
    );
    assert_code(
        &prog("    auto d = hmac.digest(b\"k\", b\"m\", algo=\"sha256\")\n"),
        "ZAP4023",
    );
}

#[test]
fn hmac_compare_digest_rejects_mixed_types() {
    assert_ok(&prog("    auto e = hmac.compare_digest(b\"a\", b\"a\")\n"));
    assert_ok(&prog("    auto e = hmac.compare_digest(\"a\", \"a\")\n"));
    // Mixed str / bytes is a TypeError in Python → ZAP4024 here.
    assert_code(
        &prog("    auto e = hmac.compare_digest(\"a\", b\"a\")\n"),
        "ZAP4024",
    );
    assert_code(
        &prog("    auto e = hmac.compare_digest(b\"a\", \"a\")\n"),
        "ZAP4024",
    );
}

#[test]
fn secrets_keyword_binding_and_optionals() {
    assert_ok(&prog("    auto t = secrets.token_bytes()\n"));
    assert_ok(&prog("    auto t = secrets.token_bytes(nbytes=16)\n"));
    assert_ok(&prog("    auto t = secrets.token_hex()\n"));
    assert_ok(&prog("    auto t = secrets.token_urlsafe(nbytes=8)\n"));
    assert_ok(&prog("    auto r = secrets.randbits(k=8)\n"));
    assert_ok(&prog(
        "    auto r = secrets.randbelow(exclusive_upper_bound=10)\n",
    ));
    assert_ok(&prog("    auto c = secrets.choice(seq=[1, 2, 3])\n"));
}

#[test]
fn secrets_unknown_keyword_rejected() {
    assert_code(
        &prog("    auto t = secrets.token_bytes(nbyte=16)\n"),
        "ZAP4023",
    );
    assert_code(
        &prog("    auto r = secrets.randbelow(bound=10)\n"),
        "ZAP4023",
    );
}

#[test]
fn crypto_scrypt_maxmem_and_hkdf_expand_keywords() {
    // maxmem is the new trailing optional (#1949).
    assert_ok(&prog(
        "    auto k = crypto.scrypt(password=\"pw\", salt=\"s\", n=16384, r=8, p=1, maxmem=0)\n",
    ));
    assert_ok(&prog(
        "    auto k = crypto.scrypt(\"pw\", \"s\", 16384, 8, 1, 64, 268435456)\n",
    ));
    // hkdf_expand(hash_name, prk, length, info="").
    assert_ok(&prog(
        "    auto k = crypto.hkdf_expand(hash_name=\"sha256\", prk=\"p\", length=32)\n",
    ));
    assert_ok(&prog(
        "    auto k = crypto.hkdf_expand(length=32, hash_name=\"sha256\", prk=\"p\", info=\"ctx\")\n",
    ));
}

#[test]
fn crypto_generate_key_keywords() {
    assert_ok(&prog(
        "    auto k = crypto.aesgcm_generate_key(bit_length=128)\n",
    ));
    assert_ok(&prog(
        "    auto k = crypto.chacha20poly1305_generate_key()\n",
    ));
    assert_code(
        &prog("    auto k = crypto.aesgcm_generate_key(bits=128)\n"),
        "ZAP4023",
    );
}

// ---------------------------------------------------------------------------
// crypto PR3 (#1951, #1952): key management + signature-interop kwargs.
// ---------------------------------------------------------------------------

#[test]
fn crypto_pss_salt_length_keyword_and_reorder() {
    // salt_length binds by name (the new optional 3rd arg), with the module-
    // constant codes, and reorders ahead of the positional data/pem slots.
    assert_ok(&prog(
        "    auto s = crypto.rsa_pss_sha256_sign(\"pem\", \"d\", salt_length=crypto.PSS_SALT_MAX)\n",
    ));
    assert_ok(&prog(
        "    auto s = crypto.rsa_pss_sha384_sign(salt_length=crypto.PSS_SALT_DIGEST, pem_key=\"pem\", data=\"d\")\n",
    ));
    // sha224 PSS gained the same optional salt_length.
    assert_ok(&prog(
        "    auto s = crypto.rsa_pss_sha224_sign(\"pem\", \"d\", salt_length=crypto.PSS_SALT_DIGEST)\n",
    ));
}

#[test]
fn crypto_pss_salt_length_omitted_is_two_args() {
    // Existing 2-argument PSS calls are unchanged (salt_length defaults).
    assert_ok(&prog(
        "    auto s = crypto.rsa_pss_sha512_sign(\"pem\", \"d\")\n",
    ));
}

#[test]
fn crypto_pss_salt_length_wrong_type_type_checks() {
    assert_code(
        &prog("    auto s = crypto.rsa_pss_sha256_sign(\"pem\", \"d\", salt_length=\"max\")\n"),
        "ZAP4024",
    );
}

#[test]
fn crypto_pss_unknown_keyword_rejected() {
    assert_code(
        &prog("    auto s = crypto.rsa_pss_sha256_sign(\"pem\", \"d\", bogus=1)\n"),
        "ZAP4023",
    );
}

#[test]
fn crypto_pss_salt_constants_are_ints() {
    // PSS_SALT_DIGEST / PSS_SALT_MAX are int module constants.
    assert_ok(&prog(
        "    int64 a = crypto.PSS_SALT_DIGEST\n    int64 b = crypto.PSS_SALT_MAX\n",
    ));
}

#[test]
fn crypto_load_private_key_password_keyword() {
    assert_ok(&prog(
        "    auto k = crypto.load_pem_private_key(\"pem\", password=\"pw\")\n",
    ));
    assert_ok(&prog("    auto k = crypto.load_pem_private_key(\"pem\")\n"));
    assert_ok(&prog(
        "    auto k = crypto.load_der_private_key(data=\"der\", password=\"pw\")\n",
    ));
    // password type-checks (an int is not bytes-like).
    assert_code(
        &prog("    auto k = crypto.load_pem_private_key(\"pem\", password=3)\n"),
        "ZAP4024",
    );
}

#[test]
fn crypto_load_private_key_unknown_keyword_rejected() {
    assert_code(
        &prog("    auto k = crypto.load_pem_private_key(\"pem\", pass=\"pw\")\n"),
        "ZAP4023",
    );
}

#[test]
fn crypto_rsa_generate_bits_keyword_and_omitted() {
    assert_ok(&prog("    auto k = crypto.rsa_generate(bits=3072)\n"));
    assert_ok(&prog("    auto k = crypto.rsa_generate()\n"));
    assert_code(
        &prog("    auto k = crypto.rsa_generate(bits=\"big\")\n"),
        "ZAP4024",
    );
    assert_code(
        &prog("    auto k = crypto.rsa_generate(size=2048)\n"),
        "ZAP4023",
    );
}

#[test]
fn crypto_ec_generate_curve_keyword() {
    assert_ok(&prog("    auto k = crypto.ec_generate(curve=\"P-256\")\n"));
    assert_ok(&prog("    auto k = crypto.ec_generate(\"secp256k1\")\n"));
    assert_code(
        &prog("    auto k = crypto.ec_generate(name=\"P-256\")\n"),
        "ZAP4023",
    );
}

#[test]
fn crypto_encrypt_pem_private_key_keywords() {
    assert_ok(&prog(
        "    auto k = crypto.encrypt_pem_private_key(private_pem=\"pem\", password=\"pw\")\n",
    ));
    assert_code(
        &prog("    auto k = crypto.encrypt_pem_private_key(\"pem\", pw=\"x\")\n"),
        "ZAP4023",
    );
}

#[test]
fn crypto_ecdsa_converter_curve_keyword() {
    assert_ok(&prog(
        "    auto d = crypto.ecdsa_rs_to_der(\"rs\", curve=\"P-256\")\n",
    ));
    assert_ok(&prog(
        "    auto r = crypto.ecdsa_der_to_rs(sig=\"der\", curve=\"secp256k1\")\n",
    ));
    assert_code(
        &prog("    auto d = crypto.ecdsa_rs_to_der(\"rs\", curv=\"P-256\")\n"),
        "ZAP4023",
    );
}

#[test]
fn crypto_new_curve_sign_verify_keywords() {
    assert_ok(&prog(
        "    auto s = crypto.secp256k1_sha256_sign(private_pem=\"pem\", msg=\"m\")\n",
    ));
    assert_ok(&prog(
        "    auto v = crypto.secp256k1_sha256_verify(\"pem\", \"m\", sig=\"s\")\n",
    ));
    assert_ok(&prog(
        "    auto s = crypto.ed448_sign(\"pem\", msg=\"m\")\n",
    ));
    assert_ok(&prog(
        "    auto v = crypto.ed448_verify(public_pem=\"pem\", msg=\"m\", sig=\"s\")\n",
    ));
    assert_ok(&prog(
        "    auto v = crypto.rsa_sha1_verify(\"pem\", \"m\", \"s\")\n",
    ));
    assert_code(
        &prog("    auto s = crypto.ed448_sign(\"pem\", message=\"m\")\n"),
        "ZAP4023",
    );
}

#[test]
fn crypto_jwk_export_returns_list_of_bytes() {
    // rsa_public_numbers -> list[bytes]: an element is indexable as bytes.
    assert_ok(&prog(
        "    auto c = crypto.rsa_public_numbers(\"pem\")\n    bytes n = c[0]\n",
    ));
    assert_ok(&prog(
        "    auto c = crypto.ec_public_numbers(pem=\"pem\")\n    bytes x = c[0]\n",
    ));
    assert_ok(&prog("    bytes d = crypto.ec_private_value(\"pem\")\n"));
    assert_code(
        &prog("    auto c = crypto.rsa_public_numbers(key=\"pem\")\n"),
        "ZAP4023",
    );
}

#[test]
fn crypto_new_private_builders_keyword() {
    assert_ok(&prog("    auto k = crypto.p384_private_key_pem(d=\"x\")\n"));
    assert_ok(&prog("    auto k = crypto.p521_private_key_pem(\"x\")\n"));
    assert_ok(&prog(
        "    auto k = crypto.secp256k1_private_key_pem(d=\"x\")\n",
    ));
    assert_ok(&prog("    auto k = crypto.ed448_private_key_pem(\"x\")\n"));
    assert_ok(&prog(
        "    auto k = crypto.secp256k1_public_key_pem(x=\"x\", y=\"y\")\n",
    ));
    assert_ok(&prog("    auto k = crypto.ed448_public_key_pem(x=\"x\")\n"));
}

// ---------------------------------------------------------------------------
// fs tempfile + shutil extras (epic #2011, PR3: #2033/#2034/#2035).
// ---------------------------------------------------------------------------

#[test]
fn fs_mkdtemp_no_args() {
    assert_ok(&prog("    str d = fs.mkdtemp()\n"));
}

#[test]
fn fs_mkdtemp_positional_prefix() {
    assert_ok(&prog("    str d = fs.mkdtemp(\"build-\")\n"));
}

#[test]
fn fs_mkdtemp_positional_all_three() {
    assert_ok(&prog(
        "    str d = fs.mkdtemp(\"build-\", \".d\", \"/tmp\")\n",
    ));
}

#[test]
fn fs_mkdtemp_keyword_prefix_only() {
    assert_ok(&prog("    str d = fs.mkdtemp(prefix=\"build-\")\n"));
}

#[test]
fn fs_mkdtemp_keyword_suffix_only_fills_prefix_hole() {
    assert_ok(&prog("    str d = fs.mkdtemp(suffix=\".d\")\n"));
}

#[test]
fn fs_mkdtemp_keyword_dir_only_fills_prefix_and_suffix_holes() {
    assert_ok(&prog("    str d = fs.mkdtemp(dir=\"/var/tmp\")\n"));
}

#[test]
fn fs_mkdtemp_all_keywords_reordered() {
    assert_ok(&prog(
        "    str d = fs.mkdtemp(dir=\"/tmp\", prefix=\"p\", suffix=\"s\")\n",
    ));
}

#[test]
fn fs_temp_dir_no_args_context_manager() {
    // `with fs.temp_dir() as d:` binds `d` to the path STRING (Python parity).
    assert_ok(&prog("    with fs.temp_dir() as d:\n        print(d)\n"));
}

#[test]
fn fs_temp_dir_keyword_prefix_only() {
    assert_ok(&prog(
        "    with fs.temp_dir(prefix=\"t-\") as d:\n        print(d)\n",
    ));
}

#[test]
fn fs_temp_dir_keyword_dir_only_fills_holes() {
    assert_ok(&prog(
        "    with fs.temp_dir(dir=\"/var/tmp\") as d:\n        print(d)\n",
    ));
}

#[test]
fn fs_temp_dir_all_keywords_reordered() {
    assert_ok(&prog(
        "    with fs.temp_dir(dir=\"/tmp\", suffix=\"s\", prefix=\"p\") as d:\n        print(d)\n",
    ));
}

#[test]
fn fs_temp_dir_explicit_cleanup_and_name() {
    assert_ok(&prog(
        "    auto t = fs.temp_dir()\n    print(t.name)\n    t.cleanup()\n",
    ));
}

#[test]
fn fs_which_cmd_only_returns_optional() {
    // `which` returns Optional[str]: usable with `is not None`.
    assert_ok(&prog(
        "    auto w = fs.which(\"sh\")\n    if w is not None:\n        print(w)\n",
    ));
}

#[test]
fn fs_which_positional_cmd_mode() {
    assert_ok(&prog("    auto w = fs.which(\"sh\", 1)\n"));
}

#[test]
fn fs_which_positional_all_three() {
    assert_ok(&prog("    auto w = fs.which(\"sh\", 0, \"/usr/bin\")\n"));
}

#[test]
fn fs_which_keyword_mode_only() {
    assert_ok(&prog("    auto w = fs.which(\"sh\", mode=0)\n"));
}

#[test]
fn fs_which_keyword_path_only_fills_mode_hole() {
    // `mode` precedes the trailing `path`; it must default when only `path` is
    // supplied by keyword.
    assert_ok(&prog("    auto w = fs.which(\"sh\", path=\"/usr/bin\")\n"));
}

#[test]
fn fs_which_all_keywords_reordered() {
    assert_ok(&prog(
        "    auto w = fs.which(\"sh\", path=\"/usr/bin\", mode=1)\n",
    ));
}

#[test]
fn fs_disk_usage_positional_fields() {
    assert_ok(&prog(
        "    auto u = fs.disk_usage(\".\")\n    print(u.total)\n    print(u.used)\n    print(u.free)\n",
    ));
}

#[test]
fn fs_disk_usage_keyword_path() {
    assert_ok(&prog("    auto u = fs.disk_usage(path=\".\")\n"));
}

#[test]
fn fs_write_file_returns_byte_count() {
    // #2033: write_file/write_bytes/append now return int64.
    assert_ok(&prog("    int64 n = fs.write_file(\"a\", \"b\")\n"));
}

#[test]
fn fs_write_bytes_and_append_return_byte_count() {
    assert_ok(&prog(
        "    int64 n = fs.write_bytes(\"a\", b\"xy\")\n    int64 m = fs.append(\"a\", \"z\")\n",
    ));
}

// ---------------------------------------------------------------------------
// #2433 — fs.read_file keyword-only encoding / errors / newline (routed through
// the shared io text decode path). path stays positional; the three options are
// keyword-only (seam_keyword_only_start = 1).
// ---------------------------------------------------------------------------

#[test]
fn fs_read_file_text_options_by_name() {
    assert_ok(&prog(
        "    str s = fs.read_file(\"a\", encoding=\"ascii\")\n",
    ));
    assert_ok(&prog(
        "    str s = fs.read_file(\"a\", errors=\"replace\")\n",
    ));
    assert_ok(&prog("    str s = fs.read_file(\"a\", newline=\"\")\n"));
    assert_ok(&prog(
        "    str s = fs.read_file(\"a\", newline=\"\", errors=\"ignore\", encoding=\"latin-1\")\n",
    ));
}

#[test]
fn fs_read_file_bare_path_unchanged() {
    assert_ok(&prog("    str s = fs.read_file(\"a\")\n"));
}

#[test]
fn fs_read_file_options_are_keyword_only() {
    // Passing an option positionally is rejected (keyword-only after path).
    assert_code(
        &prog("    str s = fs.read_file(\"a\", \"utf-8\")\n"),
        "ZAP4025",
    );
}

#[test]
fn fs_read_file_unknown_keyword_rejected() {
    assert_code(
        &prog("    str s = fs.read_file(\"a\", enc=\"ascii\")\n"),
        "ZAP4023",
    );
}

#[test]
fn fs_read_file_wrong_type_option_rejected() {
    assert_code(
        &prog("    str s = fs.read_file(\"a\", encoding=1)\n"),
        "ZAP4022",
    );
}

// ---------------------------------------------------------------------------
// #2434 — temp_file gains `binary`; temporary_file takes `binary`.
// ---------------------------------------------------------------------------

#[test]
fn fs_temp_file_binary_keyword() {
    assert_ok(&prog("    auto t = fs.temp_file(binary=True)\n"));
    assert_ok(&prog(
        "    auto t = fs.temp_file(delete=False, binary=True)\n",
    ));
}

#[test]
fn fs_temp_file_binary_unknown_keyword_rejected() {
    assert_code(&prog("    auto t = fs.temp_file(bin=True)\n"), "ZAP4023");
}

#[test]
fn fs_temporary_file_binary_keyword() {
    assert_ok(&prog("    auto t = fs.temporary_file(binary=False)\n"));
    assert_ok(&prog("    auto t = fs.temporary_file()\n"));
}

// ---------------------------------------------------------------------------
// #2441 — bz2 / lzma one-shot codecs. `compresslevel` / `preset` are trailing
// optionals, bindable positionally or by keyword.
// ---------------------------------------------------------------------------

#[test]
fn bz2_compress_level_keyword() {
    assert_ok(&prog(
        "    auto c = bz2.compress(b\"hi\", compresslevel=1)\n",
    ));
    assert_ok(&prog("    auto c = bz2.compress(b\"hi\")\n"));
    assert_ok(&prog("    auto c = bz2.compress(b\"hi\", 9)\n"));
    assert_ok(&prog("    auto d = bz2.decompress(b\"hi\")\n"));
}

#[test]
fn bz2_compress_unknown_keyword_rejected() {
    assert_code(
        &prog("    auto c = bz2.compress(b\"hi\", level=1)\n"),
        "ZAP4023",
    );
}

#[test]
fn lzma_compress_preset_keyword() {
    assert_ok(&prog("    auto c = lzma.compress(b\"hi\", preset=0)\n"));
    assert_ok(&prog("    auto c = lzma.compress(b\"hi\")\n"));
    assert_ok(&prog("    auto d = lzma.decompress(b\"hi\")\n"));
}

#[test]
fn lzma_compress_unknown_keyword_rejected() {
    assert_code(
        &prog("    auto c = lzma.compress(b\"hi\", level=0)\n"),
        "ZAP4023",
    );
}

#[test]
fn collections_parity_constructor_and_ordering_keywords_bind() {
    assert_ok(
        r#"
import collections

def zero() -> int64:
    return 0

def main():
    auto deque_value = collections.deque[str](["a"], maxlen=3)
    auto defaults = collections.defaultdict[str, int64](zero, {"a": 1})
    auto ordered = collections.OrderedDict[str, int64]([("a", 1)])
    ordered.move_to_end(key="a", last=False)
    ordered.popitem(last=False)
    auto chain = collections.ChainMap({"a": 1})
    auto child = chain.new_child(m={"b": 2})
    collections.Counter[str] counter = collections.Counter(["a"])
    auto top = counter.most_common(n=1)
    counter.subtract(key="a", n=2)
"#,
    );
}

/// CPython takes `defaultdict(default_factory, mapping)`, `OrderedDict(pairs)`
/// and `dict.get(key, default)` positionally only (a keyword would become an
/// entry or a TypeError), and names `ChainMap.new_child`'s parameter `m`. The
/// prelude matches, so the former Zap-only names are rejected (#1753).
#[test]
fn collections_parity_positional_only_arguments_reject_keywords() {
    let prefix = "import collections\n\ndef zero() -> int64:\n    return 0\n\ndef main():\n";
    for (body, want) in [
        ("    auto d = collections.defaultdict(factory=zero)\n", "ZAP4034"),
        ("    auto d = collections.defaultdict(zero, base={\"a\": 1})\n", "ZAP4034"),
        ("    auto o = collections.OrderedDict(items=[(\"a\", 1)])\n", "ZAP4034"),
        (
            "    auto c = collections.Counter([\"a\"])\n    int64 n = c.get(\"a\", fallback=0)\n",
            "ZAP4034",
        ),
        (
            "    auto m = collections.ChainMap({\"a\": 1})\n    auto k = m.new_child(first={\"b\": 2})\n",
            "ZAP4023",
        ),
    ] {
        assert_code(&format!("{prefix}{body}"), want);
    }
}

// ---- stdlib(io) epic #1790: #1792 positioning, #1793 open() surface ----------

#[test]
fn io_open_mode_defaults_and_binds_by_name() {
    // #1793: io.open's mode is optional (defaults to "r", padded in lowering).
    assert_ok(&prog("    int64 fd = io.open(\"/tmp/x\")\n"));
    assert_ok(&prog("    int64 fd = io.open(path=\"/tmp/x\")\n"));
    assert_ok(&prog("    int64 fd = io.open(\"/tmp/x\", mode=\"xb\")\n"));
    assert_ok(&prog(
        "    int64 fd = io.open(mode=\"r+\", path=\"/tmp/x\")\n",
    ));
    assert_code(&prog("    int64 fd = io.open()\n"), "ZAP4025");
    assert_code(
        &prog("    int64 fd = io.open(\"/tmp/x\", \"r\", \"extra\")\n"),
        "ZAP4025",
    );
    assert_code(
        &prog("    int64 fd = io.open(\"/tmp/x\", flags=\"r\")\n"),
        "ZAP4023",
    );
    // the argument types are checked (#1785 for io.open)
    assert_code(&prog("    int64 fd = io.open(5)\n"), "ZAP4021");
    assert_code(&prog("    int64 fd = io.open(\"/tmp/x\", 1)\n"), "ZAP4021");
}

#[test]
fn io_seek_tell_truncate_keywords() {
    // #1792: raw-descriptor positioning; `whence` is optional.
    assert_ok(&prog("    int64 p = io.seek(3, 0)\n"));
    assert_ok(&prog("    int64 p = io.seek(3, 0, io.SEEK_END)\n"));
    assert_ok(&prog("    int64 p = io.seek(fd=3, offset=4)\n"));
    assert_ok(&prog(
        "    int64 p = io.seek(whence=io.SEEK_CUR, offset=-1, fd=3)\n",
    ));
    assert_ok(&prog(
        "    int64 p = io.seek(3, offset=2, whence=io.SEEK_SET)\n",
    ));
    assert_ok(&prog("    int64 p = io.tell(fd=3)\n"));
    assert_ok(&prog("    int64 p = io.tell(3)\n"));
    assert_ok(&prog("    int64 p = io.truncate(fd=3, size=0)\n"));
    assert_ok(&prog("    int64 p = io.truncate(size=10, fd=3)\n"));
    assert_ok(&prog("    int64 p = io.truncate(3, 10)\n"));
    assert_code(&prog("    int64 p = io.seek(fd=3, pos=4)\n"), "ZAP4023");
    assert_code(
        &prog("    int64 p = io.seek(fd=3, offset=4, how=0)\n"),
        "ZAP4023",
    );
    assert_code(&prog("    int64 p = io.tell(descriptor=3)\n"), "ZAP4023");
    assert_code(
        &prog("    int64 p = io.truncate(fd=3, length=0)\n"),
        "ZAP4023",
    );
    assert_code(&prog("    int64 p = io.seek(3)\n"), "ZAP4025");
    assert_code(&prog("    int64 p = io.truncate(3)\n"), "ZAP4025");
    assert_code(&prog("    int64 p = io.tell()\n"), "ZAP4025");
    assert_code(&prog("    int64 p = io.seek(\"3\", 0)\n"), "ZAP4021");
    assert_code(&prog("    int64 p = io.seek(3, \"0\")\n"), "ZAP4021");
    assert_code(&prog("    int64 p = io.tell(\"3\")\n"), "ZAP4021");
    assert_code(&prog("    int64 p = io.truncate(3, 1.5)\n"), "ZAP4021");
}

#[test]
fn io_seek_constants_are_int64() {
    assert_ok(&prog(
        "    int64 a = io.SEEK_SET\n    int64 b = io.SEEK_CUR\n    int64 c = io.SEEK_END\n    \
         int64 d = io.DEFAULT_BUFFER_SIZE\n",
    ));
    assert_code(&prog("    int64 a = io.SEEK_MIDDLE\n"), "ZAP3003");
}

#[test]
fn open_builtin_full_cpython_signature() {
    // #1793: open(file, mode, buffering, encoding, errors, newline, closefd),
    // every parameter positional-or-keyword in CPython's order.
    for call in [
        "open(\"/tmp/x\")",
        "open(\"/tmp/x\", \"rb\")",
        "open(\"/tmp/x\", mode=\"w\")",
        "open(file=\"/tmp/x\")",
        "open(path=\"/tmp/x\")",
        "open(mode=\"x\", file=\"/tmp/x\")",
        "open(\"/tmp/x\", \"r\", -1)",
        "open(\"/tmp/x\", \"r\", 1, \"utf-8\")",
        "open(\"/tmp/x\", \"r\", -1, \"utf-8\", \"strict\", \"\\n\")",
        "open(\"/tmp/x\", \"r\", -1, \"utf-8\", \"strict\", None, True)",
        "open(\"/tmp/x\", buffering=0, mode=\"rb\")",
        "open(\"/tmp/x\", encoding=None, errors=None, newline=None)",
        "open(\"/tmp/x\", closefd=True)",
        "open(3)",
        "open(3, \"w\", closefd=False)",
        "open(file=3, mode=\"rb\")",
    ] {
        assert_ok(&prog(&format!("    auto f = {call}\n")));
    }
}

#[test]
fn open_builtin_rejects_bad_arguments() {
    assert_code(&prog("    auto f = open()\n"), "ZAP4025");
    assert_code(&prog("    auto f = open(mode=\"r\")\n"), "ZAP4025");
    assert_code(
        &prog("    auto f = open(\"/x\", \"r\", -1, \"utf-8\", \"strict\", None, True, 1)\n"),
        "ZAP4025",
    );
    assert_code(&prog("    auto f = open(\"/x\", opener=1)\n"), "ZAP4023");
    assert_code(&prog("    auto f = open(\"/x\", flags=\"r\")\n"), "ZAP4023");
    assert_code(
        &prog("    auto f = open(\"/x\", \"r\", mode=\"w\")\n"),
        "ZAP4023",
    );
    assert_code(&prog("    auto f = open(\"/x\", file=\"/y\")\n"), "ZAP4023");
    assert_code(&prog("    auto f = open(1.5)\n"), "ZAP4024");
    assert_code(&prog("    auto f = open(\"/x\", 1)\n"), "ZAP4024");
    assert_code(
        &prog("    auto f = open(\"/x\", buffering=\"big\")\n"),
        "ZAP4024",
    );
    assert_code(&prog("    auto f = open(\"/x\", closefd=1)\n"), "ZAP4024");
    assert_code(&prog("    auto f = open(\"/x\", encoding=8)\n"), "ZAP4024");
    assert_code(
        &prog("    auto f = open(\"/x\", \"r\", \"utf-8\")\n"),
        "ZAP4024",
    );
}

#[test]
fn json_dump_format_options_are_keyword_only_and_type_checked() {
    for call in [
        "json.dumps(ensure_ascii=True, obj=JsonValue.Null)",
        "json.dumps(JsonValue.Null, sort_keys=True, indent=\"\\t\")",
        "json.dumps(JsonValue.Null, separators=(\",\", \":\"), indent=2)",
        "json.dumps(JsonValue.Null, separators=None, indent=None)",
    ] {
        assert_ok(&prog(&format!("    str rendered = {call}\n")));
    }
    for call in [
        "json.dumps(JsonValue.Null, indent=[])",
        "json.dumps(JsonValue.Null, separators=(\",\", 1))",
        "json.dumps(JsonValue.Null, ensure_ascii=\"yes\")",
        "json.dumps(JsonValue.Null, sort_keys=1)",
    ] {
        assert_code(&prog(&format!("    str rendered = {call}\n")), "ZAP4024");
    }
    assert_code(
        &prog("    str s = json.dumps(JsonValue.Null, 2)\n"),
        "ZAP4025",
    );
    assert_code(
        &prog("    str s = json.dumps(JsonValue.Null, padding=2)\n"),
        "ZAP4023",
    );
}

#[test]
fn json_stream_and_prefix_keywords() {
    assert_ok(&prog("    auto fp = open(\"data.json\")\n    auto dom = json.load(parse_float=\"decimal\", fp=fp)\n    json.dump(fp=fp, sort_keys=True, obj=dom)\n    auto (value, end) = json.raw_decode(idx=2, s=\"  1\")\n"));
    assert_ok(&prog(
        "    auto (value, end) = json.raw_decode(\"1.23\", parse_float=\"decimal\")\n",
    ));
    assert_code(&prog("    json.load(path=\"data.json\")\n"), "ZAP4023");
    assert_code(&prog("    json.load(fp=1)\n"), "ZAP4024");
    // A reader is the typed `io.Reader` handle (#1805), never arbitrary bytes.
    assert_ok(&prog(
        "    auto dom = json.load(io.reader(0), parse_float=\"decimal\")\n    json.dump(dom, io.writer(1), indent=2)\n",
    ));
    assert_code(&prog("    json.load(b\"[1]\")\n"), "ZAP4024");
    assert_code(
        &prog("    json.dump(JsonValue.Null, fp=\"path\")\n"),
        "ZAP4024",
    );
    assert_code(&prog("    json.raw_decode(b\"123\")\n"), "ZAP4024");
    assert_code(
        &prog("    json.raw_decode(\"123\", idx=\"0\")\n"),
        "ZAP4024",
    );
}

#[test]
fn json_load_dump_accept_in_memory_streams() {
    // #2509: json.load reads io.StringIO (text) and io.BytesIO (bytes);
    // json.dump writes to io.StringIO. Positional and keyword forms bind alike.
    for stream in ["io.StringIO(\"[1]\")", "io.BytesIO(b\"[1]\")"] {
        for call in [
            format!("json.load({stream})"),
            format!("json.load(fp={stream})"),
            format!("json.load({stream}, parse_float=\"decimal\")"),
            format!("json.load(parse_float=\"float\", fp={stream})"),
        ] {
            assert_ok(&prog(&format!("    auto dom = {call}\n")));
        }
    }
    // parse_float stays keyword-only with a buffer, as with every stream.
    for stream in ["io.StringIO(\"1\")", "io.BytesIO(b\"1\")"] {
        assert_code(
            &prog(&format!("    json.load({stream}, \"decimal\")\n")),
            "ZAP4025",
        );
    }
    // A named variable (the usual shape), and the value type is JsonValue.
    assert_ok(&prog(
        "    auto buf = io.StringIO(\"{\\\"a\\\": 1}\")\n    JsonValue dom = json.load(buf)\n",
    ));
    assert_ok(&prog(
        "    auto raw = io.BytesIO(b\"\\xef\\xbb\\xbf[1]\")\n    JsonValue dom = json.load(fp=raw)\n",
    ));
    // dump to a StringIO with every formatting keyword, in any order.
    for call in [
        "json.dump(JsonValue.Null, buf)",
        "json.dump(JsonValue.Null, fp=buf)",
        "json.dump(fp=buf, obj=JsonValue.Null)",
        "json.dump({\"b\": [1, 2], \"a\": None}, buf, indent=2, sort_keys=True)",
        "json.dump([1, 2], buf, separators=(\",\", \":\"), ensure_ascii=True)",
        "json.dump(obj=(1, \"x\"), fp=buf, indent=\"\\t\")",
        "json.dump(json.load(io.StringIO(\"[1]\")), buf)",
    ] {
        assert_ok(&prog(&format!(
            "    auto buf = io.StringIO()\n    {call}\n"
        )));
    }
    // The existing streams still type-check next to the new ones.
    assert_ok(&prog(
        "    auto dom = json.load(io.reader(0))\n    json.dump(dom, io.writer(1))\n",
    ));
}

#[test]
fn json_dump_rejects_bytesio_and_other_non_streams() {
    // #2509: dump writes str; CPython raises TypeError from BytesIO.write, Zap
    // rejects it at compile time with a hint toward json.dumps(obj).encode().
    for call in [
        "json.dump(JsonValue.Null, io.BytesIO())",
        "json.dump(JsonValue.Null, fp=io.BytesIO())",
        "json.dump(fp=io.BytesIO(b\"x\"), obj=[1], indent=2)",
    ] {
        let errs = sema_errors(&prog(&format!("    {call}\n")));
        assert!(
            errs.iter().any(|(code, msg)| code == "ZAP4024"
                && msg.contains("BytesIO")
                && msg.contains("text stream")
                && msg.contains("json.dumps(obj).encode()")),
            "expected the BytesIO dump diagnostic for `{call}`, got: {errs:?}"
        );
    }
    // A BytesIO held in a variable is rejected the same way.
    assert_code(
        &prog("    auto raw = io.BytesIO()\n    json.dump([1], raw)\n"),
        "ZAP4024",
    );
    // Writing the encoded text to a BytesIO is the supported spelling.
    assert_ok(&prog(
        "    auto raw = io.BytesIO()\n    raw.write(json.dumps([1]).encode())\n",
    ));
    // The general stream list now names StringIO; BytesIO stays load-only.
    let errs = sema_errors(&prog("    json.dump([1], fp=1)\n"));
    assert!(
        errs.iter().any(|(code, msg)| code == "ZAP4024"
            && msg.contains("StringIO")
            && !msg.contains("BytesIO")),
        "expected the dump stream list to name StringIO only, got: {errs:?}"
    );
    let errs = sema_errors(&prog("    json.load(fp=1)\n"));
    assert!(
        errs.iter().any(|(code, msg)| code == "ZAP4024"
            && msg.contains("StringIO")
            && msg.contains("BytesIO")),
        "expected the load stream list to name both buffers, got: {errs:?}"
    );
    // Raw text / bytes are still not streams: use json.loads for those.
    assert_code(&prog("    json.load(\"[1]\")\n"), "ZAP4024");
    assert_code(&prog("    json.load(b\"[1]\")\n"), "ZAP4024");
    // Unknown keywords and a bad parse_float type still fail with a buffer.
    assert_code(
        &prog("    json.load(io.StringIO(\"1\"), object_hook=1)\n"),
        "ZAP4023",
    );
    assert_code(
        &prog("    json.load(io.BytesIO(b\"1\"), parse_float=1)\n"),
        "ZAP4024",
    );
    assert_code(
        &prog("    auto buf = io.StringIO()\n    json.dump([1], buf, cls=1)\n"),
        "ZAP4023",
    );
    assert_code(
        &prog("    auto buf = io.StringIO()\n    json.dump(b\"x\", buf)\n"),
        "ZAP4024",
    );
    // Arity: a stream is required.
    assert_code(&prog("    json.dump([1])\n"), "ZAP4025");
}

#[test]
fn json_dump_and_dumps_name_the_value_obj() {
    // #2520: CPython's json.dump(obj, fp, ...) / json.dumps(obj, ...).
    for call in [
        "str t = json.dumps(obj=[1, 2])",
        "str t = json.dumps([1, 2])",
        "str t = json.dumps(indent=2, obj={\"a\": 1})",
        "str t = json.dumps(sort_keys=True, ensure_ascii=True, obj=JsonValue.Null)",
        "json.dump(obj=[1], fp=io.StringIO())",
        "json.dump(fp=io.StringIO(), obj=[1], indent=2)",
        "json.dump([1], fp=io.StringIO())",
        "json.dump([1], io.StringIO(), sort_keys=True)",
    ] {
        assert_ok(&prog(&format!("    {call}\n")));
    }
    // The pre-#2520 spelling `v=` is gone, as `obj` is the only name.
    for call in [
        "str t = json.dumps(v=[1, 2])",
        "json.dump(v=[1], fp=io.StringIO())",
    ] {
        let errs = sema_errors(&prog(&format!("    {call}\n")));
        assert!(
            errs.iter()
                .any(|(code, msg)| code == "ZAP4023" && msg.contains("no parameter named 'v'")),
            "expected `v=` to be rejected for `{call}`, got: {errs:?}"
        );
    }
    // obj given twice.
    assert_code(&prog("    str t = json.dumps([1], obj=[2])\n"), "ZAP4023");
    assert_code(
        &prog("    json.dump([1], io.StringIO(), obj=[2])\n"),
        "ZAP4023",
    );
    // obj is required.
    assert_code(&prog("    json.dump(fp=io.StringIO())\n"), "ZAP4025");
}

#[test]
fn json_native_values_use_the_same_keywords_and_reject_unsupported_types() {
    for call in [
        "json.dumps(obj=None)",
        "json.dumps(obj=({\"a\": [1, 2]}, True), indent=0)",
        "json.dumps(sort_keys=True, obj={\"a\": [1, 2]})",
        "json.dumps(obj=[1, 2], ensure_ascii=False)",
    ] {
        assert_ok(&prog(&format!("    str rendered = {call}\n")));
    }
    for call in [
        "json.dumps({1: \"value\"})",
        "json.dumps(({1, 2}, 3))",
        "json.dumps(b\"data\")",
        "json.dumps([b\"data\"])",
    ] {
        assert_code(&prog(&format!("    str rendered = {call}\n")), "ZAP4024");
    }
    for keyword in ["default", "skipkeys", "cls"] {
        assert_code(
            &prog(&format!("    json.dumps(1, {keyword}=True)\n")),
            "ZAP4023",
        );
    }
    for keyword in ["object_hook", "object_pairs_hook", "cls"] {
        assert_code(
            &prog(&format!("    json.loads(\"1\", {keyword}=True)\n")),
            "ZAP4023",
        );
    }
}

#[test]
fn io_stringio_bytesio_keywords() {
    // #1809: io.StringIO(initial_value="", newline="\n") / io.BytesIO(initial_bytes=b"").
    assert_ok(&prog("    auto s = io.StringIO(initial_value=\"x\")\n"));
    assert_ok(&prog("    auto s = io.StringIO(newline=\"\")\n"));
    assert_ok(&prog("    auto s = io.StringIO(newline=None)\n"));
    assert_ok(&prog(
        "    auto s = io.StringIO(newline=\"\\r\\n\", initial_value=\"x\")\n",
    ));
    assert_ok(&prog("    auto s = io.StringIO(\"x\", newline=\"\\r\")\n"));
    assert_ok(&prog(
        "    auto s = io.StringIO()\n    auto t = io.StringIO(\"x\", \"\\n\")\n",
    ));
    assert_ok(&prog(
        "    auto b = io.BytesIO(initial_bytes=b\"x\")\n    auto c = io.BytesIO()\n",
    ));
    assert_code(
        &prog("    auto s = io.StringIO(initial=\"x\")\n"),
        "ZAP4023",
    );
    assert_code(
        &prog("    auto s = io.StringIO(newlines=\"\")\n"),
        "ZAP4023",
    );
    assert_code(
        &prog("    auto b = io.BytesIO(initial=b\"x\")\n"),
        "ZAP4023",
    );
    assert_code(
        &prog("    auto s = io.StringIO(\"a\", initial_value=\"b\")\n"),
        "ZAP4023",
    );
}

#[test]
fn yaml_stream_and_format_keywords_bind_by_name() {
    assert_ok(&prog(
        "    auto doc = yaml.load(stream=\"a: 1\")\n\
         \x20   auto via_old_name = yaml.load(s=b\"a: 1\")\n\
         \x20   auto via_reader = yaml.safe_load(stream=io.reader(0))\n\
         \x20   auto docs = yaml.safe_load_all(stream=io.StringIO(\"--- a\\n--- b\\n\"))\n\
         \x20   auto text = yaml.dump(explicit_end=True, v=doc, width=16)\n\
         \x20   auto flow = yaml.safe_dump(data={\"a\": 1}, default_flow_style=True)\n\
         \x20   auto many = yaml.safe_dump_all(explicit_start=True, documents=docs)\n\
         \x20   yaml.dump_all(stream=io.BytesIO(), documents=docs, indent=4, sort_keys=False)\n\
         \x20   yaml.dump(doc, io.StringIO(), allow_unicode=True)\n",
    ));
}

#[test]
fn yaml_rejects_invalid_arguments_and_error_fields_are_typed() {
    for (source, code) in [
        ("yaml.load()", "ZAP4025"),
        ("yaml.load(1)", "ZAP4024"),
        ("yaml.safe_load(Loader=1, stream=\"x\")", "ZAP4023"),
        ("yaml.load(\"x\", s=\"y\")", "ZAP4023"),
        (
            "yaml.dump(v=JsonValue.Null, data=JsonValue.Null)",
            "ZAP4023",
        ),
        ("yaml.dump(JsonValue.Null, None, True)", "ZAP4025"),
        ("yaml.dump(JsonValue.Null, indent=False)", "ZAP4024"),
        ("yaml.dump(JsonValue.Null, allow_unicode=1)", "ZAP4024"),
        ("yaml.dump(JsonValue.Null, stream=1)", "ZAP4024"),
        ("yaml.dump_all([1])", "ZAP4024"),
        ("yaml.dump(JsonValue.Null, encoding=\"utf-8\")", "ZAP4023"),
        ("yaml.dump(decimal.Decimal(\"0.1\"))", "ZAP4024"),
        ("yaml.safe_dump(data=[decimal.Decimal(\"0.1\")])", "ZAP4024"),
        ("yaml.dump({\"a\": decimal.Decimal(\"0.1\")})", "ZAP4024"),
        ("yaml.dump((1, decimal.Decimal(\"0.1\")))", "ZAP4024"),
    ] {
        assert_code(&prog(&format!("    {source}\n")), code);
    }
    assert_ok(&prog(
        "    try:\n        yaml.load(\"[\")\n    except yaml.YAMLError as e:\n        str p = e.problem\n        str m = e.msg\n        int64 l = e.lineno\n        int64 c = e.colno\n        raise yaml.YAMLError(p)\n",
    ));
}

#[test]
fn xml_mutation_constructors_bind_keywords() {
    assert_ok(&prog(
        "    auto root = xml.element(attrib={\"id\": \"1\"}, name=\"r\")\n    auto node = xml.SubElement(name=\"child\", parent=root)\n    print(xml.iselement(element=node), len(root))",
    ));
    assert_code(
        &prog("    xml.element(name=\"a\", attrs={\"id\": \"1\"})"),
        "ZAP4023",
    );
    assert_code(
        &prog("    xml.subelement(parent=\"not an element\", name=\"a\")"),
        "ZAP4022",
    );
}

#[test]
fn xml_serialization_binds_exported_keywords() {
    assert_ok(&prog(
        "    auto node = xml.Comment(text=\"note\")\n    auto data = xml.dumps(method=\"xml\", short_empty_elements=False, e=node, xml_declaration=True)\n    auto raw = xml.tostring(encoding=\"utf-16\", element=node)\n    print(xml.escape(data=data), raw)",
    ));
    assert_code(
        &prog("    xml.dumps(e=xml.element(\"a\"), short_empty=True)"),
        "ZAP4023",
    );
    assert_code(
        &prog("    xml.tostring(element=xml.element(\"a\"), encoding=42)"),
        "ZAP4022",
    );
}

#[test]
fn xml_source_and_pull_parser_bind_keywords() {
    assert_ok(&prog(
        "    auto root = xml.fromstring(text=b\"<r/>\")\n    auto parser = xml.XMLPullParser(retain_tree=False, events=[\"start\"])\n    parser.feed(b\"<r/>\")\n    xml.write(encoding=\"utf-8\", file=\"out.xml\", element=root)\n    for kind, element in xml.iterparse(events=[\"end\"], source=\"out.xml\"):\n        print(kind, element.name)",
    ));
    assert_code(&prog("    xml.fromstring(source=\"<r/>\")"), "ZAP4023");
    assert_code(&prog("    xml.XMLPullParser(events=42)"), "ZAP4022");
}

#[test]
fn xml_review_covers_remaining_exported_keywords() {
    assert_ok(
        r#"def main():
    auto root = xml.Element(attrib={"a": "1"}, name="r")
    auto sub = xml.subelement(attrib={"b": "2"}, name="s", parent=root)
    root.append(subelement=xml.PI(text="data", target="pi"))
    root.insert(subelement=xml.processing_instruction(text="other", target="pi"), index=0)
    root.append(subelement=xml.ProcessingInstruction(text="text", target="pi"))
    root.append(subelement=xml.comment(text="note"))
    root.remove(subelement=sub)
    auto target = root.makeelement(tag="target")
    root.append(subelement=target)
    auto child = root.find(path="target")
    auto children = root.find_all(path="target")
    auto text = xml.unescape(entities={"&x;": "x"}, data="&x;")
    auto quoted = xml.quoteattr(entities={"x": "X"}, data="x")
    list[bytes] encoded = xml.tostringlist(encoding="utf-8", element=target)
    list[str] decoded = xml.tostringlist(encoding="unicode", element=target)
    str unicode = xml.tostring(encoding="UNICODE", default_namespace="urn:x", element=xml.element("{urn:x}a"))
    if False:
        xml.dump(elem=root)
        xml.indent(level=1, tree=root, space=" ")
        xml.write(default_namespace="urn:x", file="out.xml", element=xml.element("{urn:x}a"))
        xml.parse_file(source="out.xml")
        with open("out.xml", "rb") as stream:
            xml.load(source=stream)
    print(xml.XML(text="<a/>"), xml.fromstringlist(sequence=["<", "a/>"]))
"#,
    );
    for call in [
        r#"xml.Element(tag="a")"#,
        r#"xml.subelement(xml.element("p"), tag="a")"#,
        r#"xml.PI("target", data="value")"#,
        r#"xml.ProcessingInstruction("target", data="value")"#,
        r#"xml.processing_instruction("target", data="value")"#,
        r#"xml.comment(data="value")"#,
        r#"xml.unescape("a", replacements={})"#,
        r#"xml.quoteattr("a", replacements={})"#,
        r#"xml.tostringlist(xml.element("r"), codec="utf-8")"#,
        r#"xml.dump(element=xml.element("r"))"#,
        r#"xml.indent(xml.element("r"), prefix=" ")"#,
        r#"xml.parse_file(path="out.xml")"#,
        r#"xml.load(file="out.xml")"#,
        r#"xml.XML(source="<a/>")"#,
        r#"xml.fromstringlist(parts=["<a/>"])"#,
    ] {
        assert_code(&prog(&format!("    {call}")), "ZAP4023");
    }
}

#[test]
fn xml_parse_error_attributes_and_iterator_arity_have_located_diagnostics() {
    for (source, want) in [
        (
            r#"def main():
    try:
        xml.parse("<a>")
    except xml.ParseError as err:
        print(err.unknown)
"#,
            "ZAP4065",
        ),
        (
            r#"def main():
    for event, element, extra in xml.iterparse("out.xml"):
        pass
"#,
            "ZAP4024",
        ),
    ] {
        let (errs, parse, lex) = check_str(source);
        assert!(parse.is_empty() && lex.is_empty());
        assert!(
            errs.iter()
                .any(|err| err.code.to_string() == want && err.span.start < err.span.end),
            "expected located {want}: {errs:?}"
        );
    }
}

#[test]
fn xml_parser_targets_bind_keywords_and_check_types() {
    assert_ok(&prog(
        r#"    auto builder = xml.TreeBuilder(insert_pis=True, insert_comments=True)
    xml.XMLParser(target=builder).feed(data=b"<r/>")"#,
    ));
    assert_code(&prog("    xml.XMLParser(target=42)"), "ZAP4022");
    assert_code(&prog("    xml.TreeBuilder(element_fatory=None)"), "ZAP4023");
    assert_code(&prog("    xml.TreeBuilder(insert_pis=42)"), "ZAP4022");
    assert_code(&prog("    xml.TreeBuilder(None, True)"), "ZAP4029");
}

/// #2548: explicit encodings, namespace hooks and comment/PI factories bind by
/// keyword only and check their types.
#[test]
fn xml_parser_extensions_bind_keyword_only_and_check_types() {
    let hooks = r#"struct Hooks:
    list[str] seen

    def start_ns(self, str prefix, str uri):
        self.seen.append(prefix)

    def end_ns(self, str prefix):
        self.seen.append(prefix)

def note(str text) -> XmlElement:
    return xml.Comment(text)

def instruction(str target, str text) -> XmlElement:
    return xml.PI(target, text)

"#;
    let with_hooks = |body: &str| format!("{hooks}{}", prog(body));
    assert_ok(&with_hooks(
        r#"    auto parser = xml.XMLParser(namespace_target=Hooks(seen=[]), encoding="latin-1")
    parser.feed(data=b"<r/>")
    auto text = xml.XMLParser(target=xml.TreeBuilder(pi_factory=instruction, comment_factory=note, insert_comments=True))
    text.feed_text(text="<r/>")
    xml.XMLPullParser().feed_text("<r/>")"#,
    ));
    assert_code(&prog("    xml.XMLParser(None, \"utf-8\")"), "ZAP4029");
    assert_code(&prog("    xml.XMLParser(encoding=8)"), "ZAP4022");
    assert_code(&prog("    xml.XMLParser(namespace_target=42)"), "ZAP4022");
    assert_code(&prog("    xml.XMLParser(namespaces=None)"), "ZAP4023");
    assert_code(&with_hooks("    xml.TreeBuilder(None, note)"), "ZAP4029");
    // A mismatched factory signature is rejected at lowering; sema does not
    // check `Optional[fn]` payloads yet (#2554).
    assert_code(&prog("    xml.XMLParser().feed_text(b\"<r/>\")"), "ZAP4021");
    assert_code(&prog("    xml.XMLParser().feed(\"<r/>\")"), "ZAP4021");
}

/// #2549: ElementTree search delegates take the Element keyword names.
#[test]
fn xml_element_tree_search_delegates_bind_keywords() {
    assert_ok(&prog(
        r#"    auto tree = xml.ElementTree(element=xml.Element("r"))
    dict[str, str] ns = {"p": "urn:p"}
    Optional[XmlElement] one = tree.find(path="p:a", namespaces=ns)
    list[XmlElement] many = tree.findall(namespaces=ns, path="a")
    Optional[str] text = tree.findtext("a", default="none", namespaces=ns)
    for hit in tree.iterfind(path="a"):
        print(hit.name)
    for node in tree.iter(tag="a"):
        print(node.name)"#,
    ));
    assert_code(&prog("    xml.ElementTree().find(42)"), "ZAP4021");
    assert_code(
        &prog("    xml.ElementTree().findtext(\"a\", default=1)"),
        "ZAP4022",
    );
    assert_code(&prog("    xml.ElementTree().iter(name=\"a\")"), "ZAP4023");
}

#[test]
fn xml_element_tree_binds_keywords_and_checks_sources() {
    assert_ok(&prog(
        r#"    auto tree = xml.ElementTree(file="in.xml", element=xml.Element("initial"))
    tree.parse(source="more.xml")
    tree.write(encoding="utf-16", file="out.xml", xml_declaration=True)
    tree.write("out.xml", "utf-8", True)
    tree.write("out.xml", "utf-8", None, "urn:d", "xml", short_empty_elements=False)
    auto stream = io.BytesIO(b"<root/>")
    tree.parse(stream=stream)
    tree.write(stream=stream)"#,
    ));
    assert_code(
        &prog("    xml.ElementTree(root=xml.Element(\"r\"))"),
        "ZAP4023",
    );
    assert_code(&prog("    xml.ElementTree(file=42)"), "ZAP4022");
    assert_code(&prog("    xml.ElementTree().parse(stream=42)"), "ZAP4022");
    assert_code(&prog("    xml.ElementTree().write(stream=42)"), "ZAP4022");
    assert_code(
        &prog(r#"    xml.ElementTree().write("out.xml", "utf-8", None, None, "xml", False)"#),
        "ZAP4029",
    );
}

#[test]
fn xml_canonicalize_binds_keyword_only_options_and_checks_streams() {
    assert_ok(&prog(
        r#"    str string_unused = xml.canonicalize(with_comments=True, xml_data="<r/>", rewrite_prefixes=True, out=io.StringIO())
    str text = xml.canonicalize(strip_text=True, stream=io.BytesIO(b"<r/>"))
    print(text)"#,
    ));
    assert_code(&prog("    xml.canonicalize(xml_data=42)"), "ZAP4022");
    assert_code(&prog("    xml.canonicalize(comments=True)"), "ZAP4023");
    assert_code(&prog("    xml.canonicalize(out=io.BytesIO())"), "ZAP4022");
}
