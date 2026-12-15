//! Host-side regressions for the collections parity epic (#1753).

use zapc_ir::lower_module;
use zapc_syntax::parser::parse_str;

#[track_caller]
fn lower_ok(src: &str) {
    let (module, parse, lex) = parse_str(src);
    assert!(parse.is_empty(), "{parse:?}");
    assert!(lex.is_empty(), "{lex:?}");
    let (_, errors) = lower_module(&module);
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn dict_items_preserves_boolean_and_character_fields() {
    lower_ok(
        r#"
def main():
    dict[char, bool] first = {}
    dict[bool, char] second = {}
    list[char] chars = []
    list[bool] flags = []
    for key, value in first.items():
        chars.append(key)
        flags.append(value)
    for key, value in second.items():
        flags.append(key)
        chars.append(value)
"#,
    );
}

#[test]
fn aug_index_requires_a_writer() {
    let (module, parse, lex) = parse_str(
        r#"
struct Reader:
    def __getitem__(self, int64 key) -> int64:
        return key

def main():
    auto view = Reader()
    view[0] += 1
"#,
    );
    assert!(parse.is_empty(), "{parse:?}");
    assert!(lex.is_empty(), "{lex:?}");
    let (_, errors) = lower_module(&module);
    assert!(
        errors.iter().any(|error| error.message.contains("__setitem__")),
        "{errors:?}"
    );
}

#[test]
fn inferred_defaultdict_specializes_qualified_factory_returns() {
    lower_ok(
        r#"
import collections

def counter() -> collections.Counter[str]:
    return collections.Counter()

def nested_list() -> list[collections.Counter[str]]:
    return []

def main():
    collections.defaultdict[str, collections.Counter[str]] counts = collections.defaultdict(counter)
    counts["x"].add("y")
    collections.defaultdict[str, list[collections.Counter[str]]] groups = collections.defaultdict(nested_list)
    groups["x"].append(counter())
"#,
    );
}
