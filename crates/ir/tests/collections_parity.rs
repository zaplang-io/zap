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
    // Sema accepts this today (a sema ↔ lowering gap tracked by #2622, probe
    // tests/sema_lower/2622_aug_index_no_setitem.zap), so the operator-dunder
    // backstop's debug assertion (#2621) would fire. Off here to pin the
    // lowering error until #2622 moves the check into sema.
    let (_, errors) = zapc_ir::without_backstop_assertions(|| lower_module(&module));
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

/// Lower `src` and return the textual ZIR of `main` (panicking on any error).
#[track_caller]
fn main_ir(src: &str) -> String {
    let (module, parse, lex) = parse_str(src);
    assert!(parse.is_empty(), "{parse:?}");
    assert!(lex.is_empty(), "{lex:?}");
    let (zir, errors) = lower_module(&module);
    assert!(errors.is_empty(), "{errors:?}");
    let text = zir.to_string();
    let start = text.find("func @main(").expect("main lowered");
    let end = text[start..].find("\n}").map_or(text.len(), |i| start + i);
    text[start..end].to_string()
}

#[test]
fn specialized_mismatches_are_located_at_the_offending_expression() {
    let src = r#"
struct Box[T]:
    list[T] values

    def add(self, T value):
        self.values.append(value)

    def first(self) -> T:
        return self.values[0]

def main():
    list[str] names = ["sample"]
    Box[str] box = Box(values=names)
    box.add(12345)
    int64 number = box.first()
"#;
    let (module, _, _) = parse_str(src);
    let (_, errors) = lower_module(&module);
    let located: Vec<_> = errors
        .iter()
        .filter_map(|e| e.span.map(|s| (&src[s.start as usize..s.end as usize], e)))
        .collect();
    assert!(
        located.iter().any(|(text, e)| *text == "12345"
            && e.message.contains("`str`")
            && !e.message.contains("ptr")),
        "{errors:?}"
    );
    // A specialized RESULT flowing into the wrong type is located at the call.
    let (module, _, _) = parse_str(&src.replace("    box.add(12345)\n", ""));
    let (_, errors) = lower_module(&module);
    assert!(
        errors.iter().any(|e| e
            .span
            .is_some_and(|s| src.replace("    box.add(12345)\n", "")
                [s.start as usize..s.end as usize]
                == *"box.first()")
            && e.message.contains("`int64`")),
        "{errors:?}"
    );
}

#[test]
fn located_lower_message_prefixes_file_line_and_column() {
    let src = "def main():\n    é = 1\n    box.add(12345)\n";
    let start = src.find("12345").unwrap() as u32;
    let error = zapc_ir::LowerError {
        code: zapc_diag::ErrorCode::ZAP4021,
        message: "bad".into(),
        derive: None,
        span: Some(zapc_syntax::span::Span::new(start, start + 5)),
    };
    let loc = Some(zapc_ir::SourceLoc { file: "m.zap", src });
    assert_eq!(
        zapc_ir::located_lower_message(&error, loc),
        "m.zap:3:13: bad"
    );
    // No source or no span: the bare message, exactly as before.
    assert_eq!(zapc_ir::located_lower_message(&error, None), "bad");
    let spanless = zapc_ir::LowerError {
        span: None,
        ..error
    };
    assert_eq!(zapc_ir::located_lower_message(&spanless, loc), "bad");
}

#[test]
fn user_struct_get_is_never_redirected_to_get_optional() {
    let ir = main_ir(
        r#"
struct Store:
    dict[str, int64] d

    def get(self, str k) -> int64:
        return self.d.get(k, 7)

    def get_optional(self, str k) -> Optional[int64]:
        return None

def main():
    Store s = Store(d={})
    int64 v = s.get("a")
"#,
    );
    assert!(ir.contains("@Store__get("), "{ir}");
    assert!(!ir.contains("@Store__get_optional("), "{ir}");
}

#[test]
fn counter_update_from_mappings_adds_values_not_key_tallies() {
    let ir = main_ir(
        r#"
import collections

def zero() -> int64:
    return 0

def main():
    collections.Counter[str] c = collections.Counter()
    collections.Counter[str] other = collections.Counter(["a"])
    collections.OrderedDict[str, int64] o = collections.OrderedDict([("a", 5)])
    collections.defaultdict[str, int64] d = collections.defaultdict(zero)
    dict[str, int64] plain = {"a": 2}
    auto chain = collections.ChainMap(plain)
    c.update(o)
    c.update(d)
    c.update(chain)
    c.subtract(o)
    c.update(plain)
    c.update(other)
    c.subtract(other)
    c.update()
    c.subtract()
"#,
    );
    for call in [
        "@OrderedMap$str$int64__items(",
        "@DefaultDict$str$int64__items(",
        "@ChainMap$str$int64__items(",
        "@CounterMap$str__update_pairs(",
        "@CounterMap$str__subtract_pairs(",
        "@CounterMap$str__update_counts(",
        "@CounterMap$str__update_counter(",
        "@CounterMap$str__subtract_counter(",
        "@CounterMap$str__update(",
        "@CounterMap$str__subtract_items(",
    ] {
        assert!(ir.contains(call), "missing {call}:\n{ir}");
    }
    // No mapping is ever flattened to a key list for tallying.
    assert!(!ir.contains("__keys("), "{ir}");
}

#[test]
fn deque_augmented_assignment_mutates_the_same_deque() {
    let ir = main_ir(
        r#"
def main():
    auto q = deque[int64]()
    auto alias = q
    q += [1, 2]
    q += q
    q *= 3
    assert len(alias) == 12
"#,
    );
    assert!(!ir.contains("zap_deque_concat"), "{ir}");
    assert!(!ir.contains("zap_deque_repeat"), "{ir}");
    assert!(ir.contains("@zap_deque_imul("), "{ir}");
    // `q += q` extends from a snapshot of the right side.
    assert!(ir.contains("@zap_deque_items("), "{ir}");
    // The binary forms still build fresh deques.
    let ir = main_ir(
        "def main():\n    auto q = deque[int64]()\n    auto r = q + q\n    auto s = q * 2\n",
    );
    assert!(
        ir.contains("@zap_deque_concat(") && ir.contains("@zap_deque_repeat("),
        "{ir}"
    );
}

#[test]
fn rich_comparison_reflects_to_the_right_operands_mirror() {
    let ir = main_ir(
        r#"
struct P:
    int64 v

    def __lt__(self, P o) -> bool:
        return self.v < o.v

    def __le__(self, P o) -> bool:
        return self.v <= o.v

def main():
    P a = P(v=1)
    P b = P(v=2)
    assert b > a
    assert b >= a
    assert a < b
"#,
    );
    assert_eq!(ir.matches("@P____lt__(").count(), 2, "{ir}");
    assert_eq!(ir.matches("@P____le__(").count(), 1, "{ir}");
    assert!(!ir.contains("__cmp__"), "{ir}");
}

#[test]
fn mapping_equality_is_expanded_only_where_used() {
    // A value type with no `__eq__` instantiates every mapping (#1753).
    lower_ok(
        r#"
import collections

struct P:
    int64 v

def mk() -> P:
    return P(v=0)

def main():
    collections.OrderedDict[str, P] o = collections.OrderedDict()
    o["a"] = P(v=1)
    collections.defaultdict[str, P] d = collections.defaultdict(mk)
    assert d["x"].v == 0
    dict[str, P] base = {"x": P(v=1)}
    auto chain = collections.ChainMap(base)
    assert chain["x"].v == 1
"#,
    );
    let ir = main_ir(
        r#"
import collections

def zero() -> int64:
    return 0

def main():
    collections.OrderedDict[str, int64] a = collections.OrderedDict([("a", 1)])
    collections.defaultdict[str, int64] d = collections.defaultdict(zero)
    dict[str, int64] base = {"a": 1}
    auto chain = collections.ChainMap(base)
    assert a == a and not (d != d) and chain == chain
"#,
    );
    assert!(ir.contains("@OrderedMap$str$int64__items("), "{ir}");
    assert!(ir.contains("@DefaultDict$str$int64___mapping("), "{ir}");
    assert!(ir.contains("@ChainMap$str$int64___mapping("), "{ir}");
}

#[test]
fn chain_map_mutable_mapping_surface_lowers() {
    lower_ok(
        r#"
import collections

def main():
    dict[str, int64] base = {"a": 1}
    auto chain = collections.ChainMap(base)
    list[int64] values = chain.values()
    int64 popped = chain.pop("a")
    chain["b"] = 2
    (str, int64) item = chain.popitem()
    chain.clear()
    int64 kept = chain.setdefault("z", 3)
    chain.update({"y": 4})
    auto copy = chain.copy()
    str shown = repr(chain)
    assert not (chain == copy) or len(shown) > 0
"#,
    );
}
