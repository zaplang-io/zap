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
