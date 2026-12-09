//! `http` argument type-checking — sema acceptance for zaplang-io/zap#1990
//! (decisions/stdlib/1990-http-argument-types.md).
//!
//! Host-only (parse + sema, no LLVM): before #1990 the `http` facet checked only
//! argument *counts*, so a wrongly typed value (an int URL, a str where a headers
//! dict is expected, a str status code, a non-handle accessor receiver) passed
//! sema and reached the runtime — where a scalar mismatch failed LLVM
//! verification and a pointer mismatch read the wrong object. These checks pin
//! that each positional and keyword argument is now type-checked.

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
fn assert_type_error(src: &str) {
    let errs = sema_errors(src);
    assert!(
        errs.iter()
            .any(|(code, _)| code == "ZAP4021" || code == "ZAP4022"),
        "expected a ZAP4021/ZAP4022 argument-type error, got: {errs:?}"
    );
}

// ---- well-typed calls still pass ------------------------------------------

#[test]
fn well_typed_client_calls_ok() {
    assert_ok(
        "import http\n\
         def main():\n    \
         auto a = http.get(\"http://x/\")\n    \
         auto b = http.get(\"http://x/\", {\"k\": \"v\"})\n    \
         auto c = http.post(\"http://x/\", \"body\")\n    \
         auto d = http.post(\"http://x/\", b\"body\")\n    \
         auto e = http.get(\"http://x/\", timeout=5)\n    \
         auto f = http.request(\"DELETE\", \"http://x/\", \"\")\n",
    );
}

#[test]
fn well_typed_accessors_and_server_ok() {
    assert_ok(
        "import http\nimport net\n\
         def main():\n    \
         auto r = http.get(\"http://x/\")\n    \
         print(http.status(r))\n    \
         print(http.body(r))\n    \
         print(http.header(r, \"Vary\"))\n    \
         auto l = net.listen(\"127.0.0.1\", 0)\n    \
         auto conn = net.accept(l)\n    \
         auto req = http.read_request(conn)\n    \
         print(http.path(req))\n    \
         http.respond(conn, 200, \"ok\")\n    \
         http.respond(conn, 204, b\"\")\n    \
         auto u = http.url(\"127.0.0.1\", 8080, \"/p\")\n",
    );
}

// ---- wrongly typed arguments are rejected ---------------------------------

#[test]
fn int_url_rejected() {
    assert_type_error("import http\ndef main():\n    auto a = http.get(123)\n");
}

#[test]
fn str_as_headers_rejected() {
    assert_type_error("import http\ndef main():\n    auto a = http.get(\"http://x/\", \"nope\")\n");
}

#[test]
fn dict_str_int_as_headers_rejected() {
    assert_type_error(
        "import http\ndef main():\n    auto a = http.get(\"http://x/\", {\"k\": 1})\n",
    );
}

#[test]
fn str_as_response_handle_rejected() {
    assert_type_error("import http\ndef main():\n    print(http.status(\"nope\"))\n");
}

#[test]
fn int_body_rejected() {
    assert_type_error("import http\ndef main():\n    auto a = http.post(\"http://x/\", 5)\n");
}

#[test]
fn str_status_code_rejected() {
    assert_type_error(
        "import http\nimport net\n\
         def main():\n    \
         auto conn = net.accept(net.listen(\"127.0.0.1\", 0))\n    \
         http.respond(conn, \"200\", \"ok\")\n",
    );
}

#[test]
fn int_url_host_rejected() {
    assert_type_error("import http\ndef main():\n    auto u = http.url(42, 80, \"/p\")\n");
}
