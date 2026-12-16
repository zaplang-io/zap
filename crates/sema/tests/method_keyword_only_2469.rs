//! #2469: a keyword-only parameter (after a bare `*`, I#496) cannot be filled
//! positionally — for **methods** exactly as for free functions. Before #2469
//! only the free-function path (`check_user_call_plain`) enforced the rule; a
//! struct, generic struct, enum or interface method accepted `s.sh(False, True)`
//! for `def sh(self, bool wait = True, *, bool cancel = False)`. Host-only.

use zapc_sema::check_str;

#[track_caller]
fn sema_errors(src: &str) -> Vec<(String, String, usize)> {
    let (terrs, perrs, lerrs) = check_str(src);
    assert!(lerrs.is_empty(), "unexpected lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "unexpected parse errors: {perrs:?}");
    terrs
        .into_iter()
        .map(|e| (e.code.to_string(), e.message, e.span.start as usize))
        .collect()
}

#[track_caller]
fn assert_ok(src: &str) {
    let errs = sema_errors(src);
    assert!(errs.is_empty(), "expected no sema errors, got: {errs:?}");
}

/// Assert exactly one ZAP4029 naming `param`, located at the first occurrence
/// of `at` in the source.
#[track_caller]
fn assert_kw_only(src: &str, param: &str, at: &str) {
    let errs = sema_errors(src);
    let hits: Vec<_> = errs.iter().filter(|(c, _, _)| c == "ZAP4029").collect();
    assert_eq!(hits.len(), 1, "expected one ZAP4029, got: {errs:?}");
    let (_, msg, start) = hits[0];
    assert!(
        msg.contains(&format!("parameter '{param}'")) && msg.contains("keyword-only"),
        "{msg}"
    );
    assert_eq!(
        *start,
        src.find(at).expect("anchor"),
        "wrong span: {errs:?}"
    );
}

const LIB: &str = "\
interface Shower:
    def sh(self, bool wait = True, *, bool cancel = False)

struct S:
    int64 n

    def sh(self, bool wait = True, *, bool cancel = False):
        print(wait)

    def two(self, int64 a, *, int64 b = 0, int64 c = 0) -> int64:
        return a + b + c

    def make(int64 a, *, int64 b = 0) -> S:
        return S(a + b)

struct G[T]:
    T v

    def put(self, T x, *, bool force = False):
        self.v = x

enum E:
    A
    B

    def go(self, int64 a, *, int64 b = 0) -> int64:
        return a + b

";

#[test]
fn struct_method_keyword_only_rejected_positionally() {
    let src = format!("{LIB}def main():\n    S(1).sh(False, True)\n");
    assert_kw_only(&src, "cancel", "True)\n");
}

#[test]
fn struct_method_second_keyword_only_rejected_positionally() {
    let src = format!("{LIB}def main():\n    print(S(1).two(1, 2))\n");
    assert_kw_only(&src, "b", "2))\n");
}

#[test]
fn generic_struct_method_keyword_only_rejected_positionally() {
    let src = format!("{LIB}def main():\n    G[int64](v=1).put(2, True)\n");
    assert_kw_only(&src, "force", "True)\n");
}

#[test]
fn enum_method_keyword_only_rejected_positionally() {
    let src = format!("{LIB}def main():\n    print(E.A.go(1, 2))\n");
    assert_kw_only(&src, "b", "2))\n");
}

#[test]
fn interface_method_keyword_only_rejected_positionally() {
    let src =
        format!("{LIB}def via(Shower s):\n    s.sh(False, True)\n\ndef main():\n    via(S(1))\n");
    assert_kw_only(&src, "cancel", "True)\n");
}

#[test]
fn associated_function_keyword_only_still_rejected() {
    let src = format!("{LIB}def main():\n    print(S.make(1, 2).n)\n");
    assert_kw_only(&src, "b", "2).n");
}

#[test]
fn keyword_only_passed_by_name_is_accepted_everywhere() {
    assert_ok(&format!(
        "{LIB}def via(Shower s):\n    s.sh(False, cancel=True)\n\ndef main():\n    S(1).sh(False, cancel=True)\n    S(1).sh(cancel=True)\n    S(1).sh()\n    print(S(1).two(1, c=3, b=2))\n    G[int64](v=1).put(2, force=True)\n    print(E.A.go(1, b=2))\n    print(S.make(1, b=2).n)\n    via(S(1))\n"
    ));
}

#[test]
fn positional_or_keyword_parameters_still_take_positionals() {
    // Only the parameters after `*` are keyword-only; `wait` is not.
    assert_ok(&format!(
        "{LIB}def main():\n    S(1).sh(False)\n    S(1).sh(wait=False)\n"
    ));
}

#[test]
fn stdlib_executor_shutdown_cancel_futures_is_keyword_only() {
    // Python's `ThreadPoolExecutor.shutdown(wait=True, *, cancel_futures=False)`.
    let src = "import concurrent\n\ndef main():\n    auto ex = concurrent.ThreadPoolExecutor()\n    ex.shutdown(True, True)\n";
    let errs = sema_errors(src);
    assert!(
        errs.iter()
            .any(|(c, m, _)| c == "ZAP4029" && m.contains("cancel_futures")),
        "{errs:?}"
    );
    assert_ok("import concurrent\n\ndef main():\n    auto ex = concurrent.ThreadPoolExecutor()\n    ex.shutdown(True, cancel_futures=True)\n");
}
