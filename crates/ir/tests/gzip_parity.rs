//! gzip and zlib must preserve unwind edges and their binary return types.

use zapc_ir::{lower_module, Inst, Ty};
use zapc_syntax::parser::parse_str;

#[test]
fn compression_calls_unwind_only_when_a_handler_is_active() {
    let source = r#"def exercise():
    auto a = gzip.compress(b"x")
    auto b = gzip.decompress(a)
    auto c = zlib.compress(b)
    auto d = zlib.decompress(c)
    try:
        auto e = gzip.compress(d)
        auto f = gzip.decompress(e)
        auto g = zlib.compress(f)
        auto h = zlib.decompress(g)
    except Exception:
        pass
"#;
    let (ast, parse, lex) = parse_str(source);
    assert!(parse.is_empty() && lex.is_empty(), "{parse:?} {lex:?}");
    let errors = zapc_sema::check(&ast);
    assert!(errors.is_empty(), "{errors:?}");
    let (module, errors) = lower_module(&ast);
    assert!(errors.is_empty(), "{errors:?}");
    let function = module.funcs.iter().find(|f| f.name == "exercise").unwrap();
    for symbol in [
        "zap_gzip_compress",
        "zap_gzip_decompress",
        "zap_zlib_compress",
        "zap_zlib_decompress",
    ] {
        let calls: Vec<_> = function
            .blocks
            .iter()
            .flat_map(|b| &b.insts)
            .filter_map(|inst| match inst {
                Inst::Call {
                    func,
                    dest: Some(dest),
                    ..
                } if func == symbol => Some((false, function.value_ty(*dest))),
                Inst::Invoke {
                    func,
                    dest: Some(dest),
                    ..
                } if func == symbol => Some((true, function.value_ty(*dest))),
                _ => None,
            })
            .collect();
        assert_eq!(calls, [(false, Ty::Bytes), (true, Ty::Bytes)], "{symbol}");
    }
}
