use zapc_ir::{lower_module_opts_with_types, Inst, Module};
use zapc_syntax::parser::parse_str;

const HOLDER: &str = "\
struct P:
    int64 v

struct Holder[V]:
    dict[str, V] store

    def same(self, Holder[V] other) -> bool:
        return self.store == other.store

";

const ENUM_HOLDER: &str = "\
struct P:
    int64 v

enum Holder[V]:
    Empty
    Full(V value)

    def same(self, dict[str, V] first, dict[str, V] second) -> bool:
        return first == second

";

#[track_caller]
fn lower(src: &str) -> (Module, Vec<zapc_ir::LowerError>) {
    let (ast, parse_errors, lex_errors) = parse_str(src);
    assert!(lex_errors.is_empty(), "{lex_errors:?}");
    assert!(parse_errors.is_empty(), "{parse_errors:?}");
    let (type_errors, _, types) = zapc_sema::analyze_types(&ast);
    assert!(type_errors.is_empty(), "{type_errors:?}");
    lower_module_opts_with_types(&ast, false, &types)
}

#[track_caller]
fn lower_ok(src: &str) -> Module {
    let (module, errors) = lower(src);
    assert!(errors.is_empty(), "{errors:?}");
    module
}

fn has_function(module: &Module, name: &str) -> bool {
    module.funcs.iter().any(|f| f.name == name)
}

#[test]
fn unused_method_does_not_require_equality_on_the_type_argument() {
    let src = format!("{HOLDER}def main():\n    Holder[P] h = Holder(store={{}})\n");
    let module = lower_ok(&src);
    assert!(!has_function(&module, "Holder$P__same"));
}

#[test]
fn unused_generic_enum_method_does_not_require_equality_on_the_payload() {
    let src = format!("{ENUM_HOLDER}def main():\n    Holder[P] h = Holder[P].Empty\n");
    let module = lower_ok(&src);
    assert!(!has_function(&module, "Holder$P__same"));
}

#[test]
fn calling_the_method_enforces_equality_at_the_comparison() {
    for (fixture, call, comparison) in [
        (
            HOLDER,
            "    Holder[P] h = Holder(store={})\n    print(h.same(h))\n",
            "self.store == other.store",
        ),
        (
            ENUM_HOLDER,
            "    Holder[P] h = Holder[P].Empty\n    print(h.same({}, {}))\n",
            "first == second",
        ),
    ] {
        let src = format!("{fixture}def main():\n{call}");
        let (_, errors) = lower(&src);
        let [error] = errors.as_slice() else {
            panic!("expected one error, got {errors:?}");
        };
        assert_eq!(error.code.to_string(), "ZAP6001");
        assert!(error.message.contains("type 'P' does not define '__eq__'"));
        assert_eq!(
            error.span.map(|span| span.start as usize),
            src.find(comparison)
        );
    }
}

#[test]
fn body_demand_is_per_concrete_owner() {
    let src = format!(
        "{HOLDER}def main():\n    Holder[P] p = Holder(store={{}})\n    \
         Holder[int64] i = Holder(store={{\"a\": 1}})\n    print(i.same(i), i.same(i))\n"
    );
    let module = lower_ok(&src);
    let (ast, _, _) = parse_str(&src);
    let mut deferred = std::collections::HashMap::new();
    zapc_mono::monomorphize_for_lowering(
        &ast,
        &Default::default(),
        &Default::default(),
        &mut deferred,
    )
    .expect("direct calls resolve during monomorphization");
    assert!(deferred.contains_key("Holder$P__same"));
    assert!(!deferred.contains_key("Holder$int64__same"));
    assert!(!has_function(&module, "Holder$P__same"));
    assert_eq!(
        module
            .funcs
            .iter()
            .filter(|f| f.name == "Holder$int64__same")
            .count(),
        1
    );
}

#[test]
fn equality_dunder_is_deferred_until_operator_dispatch() {
    let fixture = HOLDER.replace("def same(", "def __eq__(");
    let module = lower_ok(&format!(
        "{fixture}def main():\n    Holder[P] h = Holder(store={{}})\n    \
         Holder[int64] i = Holder(store={{}})\n    print(i == i)\n"
    ));
    assert!(has_function(&module, "Holder$int64____eq__"));
    assert!(!has_function(&module, "Holder$P____eq__"));
}

#[test]
fn collection_keys_request_their_method_addresses() {
    let module = lower_ok(
        "\
struct Key[T]:
    T value

    def __hash__(self) -> int64:
        return 42

    def __eq__(self, Key[T] other) -> bool:
        return self.value == other.value

def main():
    Key[str] k = Key(\"x\")
    dict[Key[str], int64] values = {k: 1}
    print(values[k])
",
    );
    for symbol in ["Key$str____hash__", "Key$str____eq__"] {
        assert!(has_function(&module, symbol));
        assert!(module
            .funcs
            .iter()
            .flat_map(|f| &f.blocks)
            .flat_map(|b| &b.insts)
            .any(|inst| { matches!(inst, Inst::FuncAddr { func, .. } if func == symbol) }));
    }
}

#[test]
fn recursive_and_generic_method_calls_discover_transitive_bodies() {
    let module = lower_ok(
        "\
struct Box[T]:
    T value

    def read(self, int64 remaining = 1) -> T:
        if remaining == 0:
            return self.value
        return self.again(remaining - 1)

    def again(self, int64 remaining) -> T:
        return self.read(remaining)

    def pair[U](self, U other) -> (T, U):
        return (self.read(), other)

    def unused(self) -> T:
        return self.value

def main():
    Box[int64] b = Box(4)
    print(b.pair[str](\"x\"))
",
    );
    for name in ["Box$int64__read", "Box$int64__again", "Box$int64__pair$str"] {
        assert!(has_function(&module, name), "{name}");
    }
    assert!(!has_function(&module, "Box$int64__unused"));
}

#[test]
fn dispatch_table_and_selected_operator_overload_request_their_bodies() {
    let module = lower_ok(
        "\
interface Readable:
    def read(self) -> int64

struct Item[T]:
    T value

    def read(self) -> int64:
        return 7

    def __add__(self, int64 increment) -> int64:
        return increment + 1

    def __add__(self, str suffix) -> str:
        return suffix + \"!\"

    def unused(self) -> T:
        return self.value

def main():
    Item[str] item = Item(\"x\")
    Readable r = item
    print(r.read(), item + \"y\")
",
    );
    assert!(has_function(&module, "Item$str__read"));
    assert!(has_function(&module, "Item$str____add__$ov1"));
    assert!(!has_function(&module, "Item$str____add__"));
    assert!(!has_function(&module, "Item$str__unused"));
    assert!(module.funcs.iter().flat_map(|f| &f.blocks).flat_map(|b| &b.insts).any(|inst| {
        matches!(inst, Inst::Call { func, .. } | Inst::Invoke { func, .. } if func == "Item$str____add__$ov1")
    }));
}

#[test]
fn enum_dispatch_table_requests_the_method_behind_the_box_thunk() {
    let module = lower_ok(
        "\
interface Readable:
    def read(self) -> int64

enum Marker[T]:
    Ready

    def read(self) -> int64:
        return 7

    def unused(self) -> int64:
        return 8

def main():
    Readable r = Marker[str].Ready
    print(r.read())
",
    );
    assert!(has_function(&module, "Marker$str__read"));
    assert!(has_function(&module, "Marker$str$box__read"));
    assert!(!has_function(&module, "Marker$str__unused"));
}

#[test]
fn generator_body_is_specialized_when_its_iterator_is_constructed() {
    let module = lower_ok(
        "\
struct Box[T]:
    T value

    def items(self):
        yield self.value

    def unused(self):
        yield self.value

def main():
    Box[str] b = Box(\"x\")
    for item in b.items():
        print(item)
",
    );
    assert!(has_function(&module, "$gen:Box$str__items____next__"));
    assert!(!has_function(&module, "$gen:Box$str__unused____next__"));
}

#[test]
fn generic_enum_generator_is_iterable_through_the_instantiated_method() {
    let module = lower_ok(
        "\
enum Box[T]:
    Item(T value)

    def items(self):
        yield 7

def main():
    Box[str] b = Box[str].Item(\"x\")
    auto it = b.items()
    print(next(it))
",
    );
    assert!(has_function(&module, "$gen:Box$str__items____next__"));
}
