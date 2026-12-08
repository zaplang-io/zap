use zapc_sema::check_str;

fn diagnostics(body: &str) -> Vec<String> {
    let source = format!("import random\ndef check():\n{body}\n");
    let (errors, parse, lex) = check_str(&source);
    assert!(
        parse.is_empty() && lex.is_empty(),
        "{source}\n{parse:?} {lex:?}"
    );
    errors.into_iter().map(|e| e.code.to_string()).collect()
}

#[test]
fn scalar_calls_require_types_that_match_their_runtime_abi() {
    for call in [
        "random.randint(1.5, 3.9)",
        "random.randint(\"1\", 6)",
        "random.randint(1, \"6\")",
        "random.randint(1, a)",
        "random.randint(1, 100000000000000000000)",
        "random.randint(uint64(1), 2)",
        "random.uniform(\"a\", 2.0)",
        "random.uniform(b\"a\", 2.0)",
        "random.uniform(1.0, \"b\")",
        "random.uniform(1.0, a)",
        "random.seed([1])",
        "random.default_rng(b\"seed\")",
        "random.normal(b\"fake\")",
        "random.integers(\"fake\", 0, 1)",
        "random.uniform(random.default_rng(1), \"a\", 2.0)",
        "random.choice(random.default_rng(1), \"a\")",
    ] {
        let body = format!("    Optional[int64] a = None\n    {call}");
        assert!(diagnostics(&body).contains(&"ZAP4024".into()), "{call}");
    }
}

#[test]
fn module_and_generator_accept_supported_numeric_types() {
    let body = r#"    int8 lo = 0
    uint32 hi = 1
    float32 real = 1.0
    float64 x = random.uniform(lo, real)
    float64 y = random.uniform(True, hi)
    int64 z = random.randint(False, hi)
    random.seed(True)
    auto g = random.default_rng(lo)
    float64 a = random.random(g)
    float64 b = random.uniform(g, lo, real)
    int64 c = random.integers(g, lo, hi)
"#;
    assert_eq!(diagnostics(body), Vec::<String>::new());
}

#[test]
fn generator_and_bytes_cannot_be_interchanged() {
    for statement in [
        "bytes data = g",
        "g = b\"data\"",
        "auto b = g[0]",
        "auto b = g[:]",
    ] {
        let body = format!("    auto g = random.default_rng(1)\n    {statement}");
        assert!(!diagnostics(&body).is_empty(), "{statement}");
    }
}

#[test]
fn choice_returns_the_type_of_an_indexed_sequence() {
    let body = r#"    str a = random.choice("hé")
    int64 b = random.choice(b"\xff")
    int64 c = random.choice(bytearray(b"\xff"))
    int64 d = random.choice((1, 2))
    int64 e = random.choice(range(10))
    tuple[int64] items = tuple([1, 2])
    int64 f = random.choice(items)
    random.choice(())
"#;
    assert_eq!(diagnostics(body), Vec::<String>::new());
    for call in [
        "random.choice((1, \"x\"))",
        "random.choice({1, 2})",
        "random.choice(None)",
        "random.choice(1)",
        "random.shuffle(\"hi\")",
        "random.shuffle((1, 2))",
        "random.shuffle(range(1))",
        "random.shuffle(None)",
    ] {
        assert!(
            diagnostics(&format!("    {call}")).contains(&"ZAP4024".into()),
            "{call}"
        );
    }
}
