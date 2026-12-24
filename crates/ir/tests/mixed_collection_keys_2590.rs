use zapc_ir::{lower_module_opts_with_types, Inst, Module};
use zapc_syntax::parser::parse_str;

fn lower(src: &str) -> Module {
    let (ast, parse, lex) = parse_str(src);
    assert!(parse.is_empty() && lex.is_empty(), "{parse:?} {lex:?}");
    let (errors, _, types) = zapc_sema::analyze_types(&ast);
    assert!(errors.is_empty(), "{errors:?}");
    let (module, errors) = lower_module_opts_with_types(&ast, false, &types);
    assert!(errors.is_empty(), "{errors:?}");
    module
}

fn calls(module: &Module, name: &str) -> usize {
    module
        .funcs
        .iter()
        .find(|func| func.name == "main")
        .expect("main")
        .blocks
        .iter()
        .flat_map(|block| &block.insts)
        .filter(|inst| matches!(inst, Inst::Call { func, .. } | Inst::Invoke { func, .. } if func == name))
        .count()
}

#[test]
fn disjoint_keys_need_no_probe_and_numeric_keys_probe_the_destination() {
    let module = lower(
        r#"def main():
    set[int64] ints = {1}
    set[str] strings = {"1"}
    dict[int64, int64] left = {1: 2}
    dict[float64, int64] right = {1.0: 2}
    print(ints == strings, left == right, right == left)
"#,
    );
    assert_eq!(calls(&module, "zap_set_items"), 0);
    assert_eq!(calls(&module, "zap_dict_contains_f64"), 1);
    assert_eq!(calls(&module, "zap_dict_contains_i64"), 1);
}

#[test]
fn mixed_tuple_keys_probe_the_destination_tuple_layout() {
    let module = lower(
        r#"def main():
    set[(int64, int64)] ints = {(1, 2)}
    set[(float64, int64)] floats = {(1.0, 2)}
    print(ints == floats, floats == ints)
"#,
    );
    assert_eq!(calls(&module, "zap_set_contains_fn"), 2);
}

#[test]
fn collection_regressions_lower_with_the_host_compiler() {
    lower(include_str!(
        "../../../tests/golden/collection_mixed_key_cmp_2590.zap"
    ));
    lower(include_str!(
        "../../../tests/golden/oset_empty_list_2591.zap"
    ));
}

#[test]
fn tuple_kind_constructor_accepts_the_parenthesized_form() {
    lower(
        r#"def main():
    oset[(int64, str)] pairs = oset[(int64, str)]([])
    print(len(pairs))
"#,
    );
}

#[test]
fn distinct_nominal_and_variadic_key_types_report_located_errors() {
    let src = r#"@derive(Hash, Eq)
struct Left:
    int64 value

@derive(Hash, Eq)
struct Right:
    int64 value

def nominal(set[Left] left, set[Right] right):
    print(left == right)

def variadic(set[tuple[int64]] ints, set[tuple[float64]] floats):
    print(ints <= floats)

def predicate(set[Left] left, set[Right] right):
    print(left.isdisjoint(right))
"#;
    let (ast, parse, lex) = parse_str(src);
    assert!(parse.is_empty() && lex.is_empty(), "{parse:?} {lex:?}");
    let (errors, _, types) = zapc_sema::analyze_types(&ast);
    assert!(errors.is_empty(), "{errors:?}");
    let (_, errors) = lower_module_opts_with_types(&ast, false, &types);
    assert_eq!(errors.len(), 3, "{errors:?}");
    for error in errors {
        assert_eq!(error.code, zapc_diag::ErrorCode::ZAP4024);
        assert!(error.span.is_some(), "{error:?}");
        assert!(error.message.contains("same declared type"), "{error:?}");
    }
}

#[test]
fn dict_ordering_stays_a_located_type_error_with_disjoint_keys() {
    let src = r#"def main():
    dict[int64, int64] empty = {}
    dict[str, int64] strings = {"x": 1}
    print(empty < strings, strings > empty)
"#;
    let (ast, parse, lex) = parse_str(src);
    assert!(parse.is_empty() && lex.is_empty(), "{parse:?} {lex:?}");
    let (errors, _, _) = zapc_sema::analyze_types(&ast);
    assert_eq!(errors.len(), 2, "{errors:?}");
    for error in errors {
        assert_eq!(error.code, zapc_diag::ErrorCode::ZAP4012);
        assert!(error.span.start < error.span.end, "{error:?}");
    }
}

#[test]
fn mixed_unsigned_tuple_fields_need_an_explicit_conversion() {
    let src = r#"def compare(set[(uint64, int64)] words, set[(float64, int64)] floats):
    print(words == floats)
"#;
    let (ast, parse, lex) = parse_str(src);
    assert!(parse.is_empty() && lex.is_empty(), "{parse:?} {lex:?}");
    let (errors, _, types) = zapc_sema::analyze_types(&ast);
    assert!(errors.is_empty(), "{errors:?}");
    let (_, errors) = lower_module_opts_with_types(&ast, false, &types);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0].code, zapc_diag::ErrorCode::ZAP4024);
    assert!(errors[0].span.is_some());
    assert!(errors[0].message.contains("explicit conversion"));
}

#[test]
fn collection_key_diagnostics_use_source_type_names() {
    let src = r#"@derive(Hash, Eq)
struct P:
    int64 value

def empty_return():
    pass

def wrong_set_element():
    set[str] strings = set[str]([1, 2])

def wrong_oset_element():
    oset[str] strings = oset[str]([empty_return() for _ in range(0)])

def compare_optionals(set[Optional[int64]] ints, set[Optional[float64]] floats):
    print(ints == floats)

def compare_existential_keys(set[Hashable] keys, set[int64] ints):
    print(keys == ints)

def wrong_tuple_element():
    set[(int64, str)] pairs = set[(int64, str)]([1])

def compare_tuple_and_struct(set[(int64, str)] pairs, set[P] values):
    print(pairs == values)

def compare_tuple_and_existential(set[Hashable] keys, set[((int64,), str)] pairs):
    print(keys.issuperset(pairs))
"#;
    let (ast, parse, lex) = parse_str(src);
    assert!(parse.is_empty() && lex.is_empty(), "{parse:?} {lex:?}");
    let (errors, _, types) = zapc_sema::analyze_types(&ast);
    assert!(errors.is_empty(), "{errors:?}");
    let (_, errors) = lower_module_opts_with_types(&ast, false, &types);
    assert_eq!(errors.len(), 7, "{errors:?}");
    for error in &errors {
        assert_eq!(error.code, zapc_diag::ErrorCode::ZAP4024);
        assert!(error.span.is_some(), "{error:?}");
    }
    for expected in [
        "expects elements of type 'str', found 'int64'",
        "expects elements of type 'str', found 'None'",
        "keys of type 'Optional[int64]' and 'Optional[float64]'",
        "keys of type 'Hashable' and 'int64'",
        "expects elements of type '(int64, str)', found 'int64'",
        "keys of type '(int64, str)' and 'P'",
        "keys of type '((int64,), str)' and 'Hashable'",
    ] {
        assert!(
            errors.iter().any(|error| error.message.contains(expected)),
            "missing {expected:?} in {errors:?}"
        );
    }
}
