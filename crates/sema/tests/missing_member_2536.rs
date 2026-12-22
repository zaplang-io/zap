use zapc_sema::check_str;

#[track_caller]
fn unknown_member(src: &str, member: &str, message: &str) {
    let (errors, parse, lex) = check_str(src);
    assert!(parse.is_empty() && lex.is_empty(), "{parse:?} {lex:?}");
    assert_eq!(errors.len(), 1, "{errors:?}");
    let error = &errors[0];
    assert_eq!(error.code.to_string(), "ZAP4065");
    assert_eq!(error.message, message);
    assert_eq!(
        &src[error.span.start as usize..error.span.end as usize],
        member
    );
}

#[test]
fn missing_struct_methods_point_at_the_method() {
    unknown_member(
        "struct Box:\n    int64 x\ndef main():\n    auto b = Box(x=1)\n    print(b.missing(3))\n",
        "missing",
        "value of type 'Box' has no method 'missing'",
    );
    unknown_member(
        "import process\ndef main():\n    auto p = process.Popen([\"echo\"], stdout=process.PIPE, text=True)\n    print(p.stdout.read1(3))\n",
        "read1",
        "value of type 'TextPopenPipe' has no method 'read1'",
    );
}

#[test]
fn missing_exception_attributes_point_at_the_attribute() {
    for (class, member) in [
        ("json.JSONDecodeError", "returncode"),
        ("process.CalledProcessError", "timeout"),
        ("process.TimeoutExpired", "returncode"),
        ("yaml.YAMLError", "doc"),
        ("xml.ParseError", "stderr"),
        ("FileNotFoundError", "returncode"),
        ("TimeoutError", "returncode"),
        ("tls.SSLError", "timeout"),
    ] {
        let src = format!("def f({class} e):\n    print(e.{member})\ndef main():\n    pass\n");
        unknown_member(
            &src,
            member,
            &format!("exception '{class}' has no attribute '{member}'"),
        );
        let src = format!(
            "def main():\n    try:\n        raise Exception(\"test\")\n    except {class} as e:\n        print(e.{member})\n"
        );
        unknown_member(
            &src,
            member,
            &format!("exception '{class}' has no attribute '{member}'"),
        );
    }
}

#[test]
fn declared_methods_and_exception_fields_still_type_check() {
    let src = r#"import process

struct Box:
    int64 x

    def get(self) -> int64:
        return self.x

def main():
    int64 value = Box(x=3).get()
    auto p = process.Popen(["echo"], stdout=process.PIPE)
    bytes chunk = p.stdout.read1(3)
    auto t = process.Popen(["echo"], stdout=process.PIPE, text=True)
    str line = t.stdout.readline()
    try:
        raise FileNotFoundError("missing")
    except FileNotFoundError as e:
        Optional[int64] n = e.errno
        Optional[str] f = e.filename
        Optional[str] f2 = e.filename2
        Optional[str] message = e.strerror
        print(e, e.cause, e.exceptions)
    json.JSONDecodeError j = json.JSONDecodeError("message", "doc", 2)
    int64 pos = j.pos
    str doc = j.doc
    auto err = process.CalledProcessError(2, ["echo"])
    bytes output = err.stdout
    int64 status = err.returncode
    auto timeout = process.TimeoutExpired(["echo"], 0.5)
    float64 seconds = timeout.timeout
    TimeoutError os_timeout = TimeoutError("timeout")
    Optional[int64] timeout_errno = os_timeout.errno
"#;
    let (errors, parse, lex) = check_str(src);
    assert!(parse.is_empty() && lex.is_empty(), "{parse:?} {lex:?}");
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn calling_a_function_typed_field_names_the_field() {
    // `h.cb(3)` with `cb` a field (not a method) is still unsupported (#2556),
    // but the located error must say `cb` is a field and how to call it.
    let field = "struct Holder:\n    fn(int64) -> int64 cb\ndef dbl(int64 x) -> int64:\n    return x * 2\ndef main():\n    auto h = Holder(cb=dbl)\n    print(h.cb(3))\n";
    unknown_member(
        field,
        "cb",
        "'cb' is a field of type fn(int64) -> int64 on 'Holder', not a method; \
         bind it first (`auto f = value.cb`) and call `f(...)`",
    );
    // Inside a method, through `self`.
    let via_self = "struct Holder:\n    fn(int64) -> int64 cb\n\n    def run(self, int64 x) -> int64:\n        return self.cb(x)\ndef main():\n    pass\n";
    unknown_member(
        via_self,
        "cb",
        "'cb' is a field of type fn(int64) -> int64 on 'Holder', not a method; \
         bind it first (`auto f = value.cb`) and call `f(...)`",
    );
    // A non-callable field keeps the plain wording.
    unknown_member(
        "struct Box:\n    int64 x\ndef main():\n    print(Box(x=1).x(2))\n",
        "x",
        "value of type 'Box' has no method 'x'",
    );
}

#[test]
fn bound_function_field_still_calls() {
    let src = "struct Holder:\n    fn(int64) -> int64 cb\ndef dbl(int64 x) -> int64:\n    return x * 2\ndef main():\n    auto h = Holder(cb=dbl)\n    auto f = h.cb\n    int64 r = f(3)\n    print(r)\n";
    let (errors, parse, lex) = check_str(src);
    assert!(parse.is_empty() && lex.is_empty(), "{parse:?} {lex:?}");
    assert!(errors.is_empty(), "{errors:?}");
}
