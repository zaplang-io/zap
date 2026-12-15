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
        errors
            .iter()
            .any(|error| error.message.contains("__setitem__")),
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

#[test]
fn specialized_method_arguments_and_results_reject_wrong_representations() {
    let common = r#"
import collections

struct Box[T]:
    list[T] values

    def add(self, T value):
        self.values.append(value)

    def first(self) -> T:
        return self.values[0]

def zero() -> int64:
    return 0

def main():
    list[str] names = ["sample"]
    list[int64] numbers = [1, 2]
    dict[int64, int64] counts = {1: 2}
    Box[str] box = Box(values=names)
    collections.Counter[str] counter = collections.Counter(["a"])
    collections.defaultdict[str, int64] defaults = collections.defaultdict(zero)
"#;
    for bad in [
        "box.add(1)",
        "box.add(value=1)",
        "box.add([1])",
        "int64 number = box.first()",
        "counter.update(numbers)",
        r#"counter.update("ab")"#,
        "counter.update(counts)",
        "counter.add(1)",
        "print(1 in counter)",
        "print(counter.get(1))",
        "print(defaults.get(\"a\", \"bad\"))",
        "str name = defaults[\"a\"]",
    ] {
        let (module, parse, lex) = parse_str(&format!("{common}    {bad}\n"));
        assert!(parse.is_empty(), "{bad}: {parse:?}");
        assert!(lex.is_empty(), "{bad}: {lex:?}");
        let (_, errors) = lower_module(&module);
        assert!(
            errors
                .iter()
                .any(|error| matches!(error.code.to_string().as_str(), "ZAP4001" | "ZAP4021")),
            "{bad}: {errors:?}"
        );
    }
}

#[test]
fn specialized_method_arguments_and_results_allow_widening() {
    lower_ok(
        r#"
struct Box[T]:
    T value

    def replace(self, T value) -> T:
        self.value = value
        return self.value

def main():
    Box[int64] box = Box(value=2)
    int32 small = 3
    int64 large = box.replace(value=small)
    assert large == 3
"#,
    );
}

#[test]
fn standalone_deque_maxlen_requests_optional_layout() {
    lower_ok("def main():\n    auto d = deque[int64]()\n    assert d.maxlen.is_none()\n");
}
