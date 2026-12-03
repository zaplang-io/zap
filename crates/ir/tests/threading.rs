use zapc_ir::lower_module;
use zapc_syntax::parser::parse_str;

#[test]
fn threading_constructor_lowers_a_keyword_bound_closure() {
    let (ast, parse, lex) = parse_str(
        "import threading\ndef work(int64 n):\n    print(n)\ndef main():\n    int64 capture = 5\n    auto t = threading.Thread(daemon=True, target=lambda: work(capture))\n    t.start()\n",
    );
    assert!(parse.is_empty() && lex.is_empty(), "{parse:?}, {lex:?}");
    let (_, errors) = lower_module(&ast);
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn threading_constructor_does_not_lower_to_shadowed_type() {
    let (ast, parse, lex) = parse_str(
        "import threading\nstruct Event:\n    int64 fake\ndef main():\n    auto e = threading.Event()\n",
    );
    assert!(parse.is_empty() && lex.is_empty(), "{parse:?}, {lex:?}");
    let (_, errors) = lower_module(&ast);
    assert!(
        errors
            .iter()
            .any(|e| e.message.contains("built-in prelude type")),
        "{errors:?}"
    );
}

#[test]
fn consolidated_threading_program_lowers() {
    let source = include_str!("../../../tests/golden/threading.zap");
    let (typed, _, _) = zapc_sema::check_str(source);
    assert!(typed.is_empty(), "{typed:?}");
    let (ast, parse, lex) = parse_str(source);
    assert!(parse.is_empty() && lex.is_empty(), "{parse:?}, {lex:?}");
    let (_, errors) = lower_module(&ast);
    assert!(errors.is_empty(), "{errors:?}");
}
