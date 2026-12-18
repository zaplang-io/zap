//! `close` is an ordinary name, not a reserved keyword (#2525, found under
//! epic #2058). A type can declare `def close(self)` (Python's `file.close()`
//! spelling), `close` can be a variable, field, parameter, keyword label or
//! free function, and the built-in channel `close(ch)` keeps working. The
//! stdlib types that used to spell it `close_()` gain `close()` and keep
//! `close_()` as an alias.

use zapc_sema::check_str;

#[track_caller]
fn assert_ok(src: &str) {
    let (terrs, perrs, lerrs) = check_str(src);
    assert!(lerrs.is_empty(), "unexpected lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "unexpected parse errors: {perrs:?}");
    assert!(terrs.is_empty(), "unexpected sema errors: {terrs:?}");
}

#[test]
fn struct_declares_and_calls_close() {
    assert_ok(
        "struct S:\n    int64 x\n\n    def close(self):\n        print(\"closed\")\n\ndef main():\n    auto s = S(x=1)\n    s.close()\n",
    );
}

#[test]
fn close_method_with_arguments_and_result() {
    assert_ok(
        "struct S:\n    int64 x\n\n    def close(self, bool force=False) -> int64:\n        return self.x\n\ndef main():\n    auto s = S(x=1)\n    int64 a = s.close()\n    int64 b = s.close(force=True)\n",
    );
}

#[test]
fn builtin_channel_close_still_works() {
    assert_ok(
        "def main():\n    channel[int64] ch = channel[int64](1)\n    ch <- 1\n    close(ch)\n",
    );
}

#[test]
fn close_as_variable_field_parameter_and_label() {
    assert_ok(
        "struct T:\n    bool close = False\n\ndef f(bool close) -> bool:\n    return close\n\ndef main():\n    auto t = T(close=True)\n    bool b = t.close\n    auto r = f(close=b)\n",
    );
}

#[test]
fn stdlib_types_accept_close_and_close_underscore() {
    assert_ok(
        "def main():\n    auto f = open(\"/tmp/x\", \"w\")\n    f.close()\n    auto g = open(\"/tmp/x\")\n    g.close_()\n",
    );
    assert_ok("import io\ndef main():\n    auto s = io.StringIO()\n    s.close()\n");
    assert_ok("import io\ndef main():\n    auto b = io.BytesIO()\n    b.close()\n");
}
