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
        // Sema accepts the unbounded generic `==` and lowering rejects it at
        // specialization: a sema ↔ lowering gap tracked by #2632 (probe
        // tests/sema_lower/2632_generic_method_dict_eq.zap). The backstop's
        // debug assertion (#2621) is off to pin today's located error.
        let (_, errors) = zapc_ir::without_backstop_assertions(|| lower(&src));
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

#[test]
fn direct_call_substitutes_arguments_in_a_destructured_receiver() {
    let module = lower_ok(
        "\
struct Cell[K]:
    K value

    def same(self, Cell[K] other) -> K:
        return self.value - other.value

struct Node[K]:
    Cell[K] cell

struct Map[K]:
    Node[K] head

    def pair(self) -> (Node[K], Node[K]):
        return (self.head, self.head)

    def check(self) -> K:
        auto a, b = self.pair()
        return a.cell.same(b.cell)

def main():
    Map[int64] m = Map(Node(Cell(1)))
    print(m.check())
",
    );
    assert!(has_function(&module, "Cell$int64__same"));
    assert_no_unsubstituted_owner(&module, &["K"]);
}

fn assert_no_unsubstituted_owner(module: &Module, parameters: &[&str]) {
    for name in module
        .structs
        .iter()
        .map(|s| &s.name)
        .chain(module.funcs.iter().map(|f| &f.name))
    {
        let owner = name.split("__").next().unwrap();
        assert!(
            !owner
                .split('$')
                .skip(1)
                .any(|part| parameters.contains(&part)),
            "{name}"
        );
    }
}

#[test]
fn concurrent_map_never_emits_unsubstituted_optional_owners() {
    for src in [
        include_str!("../../../tests/golden/concurrent.zap"),
        include_str!("../../../tests/golden/concurrent_sensitive.zap"),
    ] {
        let module = lower_ok(src);
        assert_no_unsubstituted_owner(&module, &["K", "V", "T"]);
        assert!(module
            .funcs
            .iter()
            .any(|f| f.name.starts_with("ConcurrentMap$")));
    }
}

#[test]
fn reflection_keeps_default_metadata_for_uncalled_methods() {
    let module = lower_ok(
        "\
struct Box[T]:
    T value

    def scaled(self, int64 factor = 2, *, int64 offset = 1) -> int64:
        return factor + offset

def main():
    Box[int64] b = Box(1)
    print(reflect_sig(\"Box$int64.scaled\"))
    print(reflect_param_has_default(\"Box$int64.scaled\", \"factor\"))
",
    );
    assert!(!has_function(&module, "Box$int64__scaled"));
    let formatted = module.to_string();
    assert!(
        formatted.contains("(factor: int64 = ..., offset: int64 = ...)"),
        "{formatted}"
    );
    let main = module.funcs.iter().find(|f| f.name == "main").unwrap();
    let mut strings = std::collections::HashMap::new();
    let mut integers = std::collections::HashMap::new();
    let mut defaults = Vec::new();
    for inst in main.blocks.iter().flat_map(|b| &b.insts) {
        match inst {
            Inst::StrConst { dest, bytes } => {
                strings.insert(*dest, std::str::from_utf8(bytes).unwrap());
            }
            Inst::IConst { dest, val } => {
                integers.insert(*dest, *val);
            }
            Inst::Call { func, args, .. }
                if func == "zap_reflect_param_register"
                    && strings.get(&args[0]) == Some(&"Box$int64.scaled") =>
            {
                defaults.push((strings[&args[1]], integers[&args[3]]));
            }
            _ => {}
        }
    }
    assert_eq!(defaults, [("factor", 1), ("offset", 1)]);
}

#[test]
fn golden_references_all_have_bodies_and_lowering_is_deterministic() {
    // The runtime is linked by codegen, so these fixture dependencies have no
    // ZIR bodies. Every other target must resolve in the module.
    const RUNTIME: &[&str] = &[
        "zap_bool_to_str",
        "zap_dict_index_fn_i64",
        "zap_dict_new",
        "zap_dict_set_fn_i64",
        "zap_list_get_ptr",
        "zap_list_new",
        "zap_list_push_ptr",
        "zap_list_sort_cmp",
        "zap_panic",
        "zap_panic_typed",
        "zap_print_check",
        "zap_reflect_param_has_default",
        "zap_reflect_param_register",
        "zap_reflect_sig",
        "zap_reflect_sig_register",
        "zap_signal_init",
        "zap_str_concat",
        "zap_str_eq",
        "zap_uncaught",
    ];
    let src = include_str!("../../../tests/golden/generic_method_reachability_2471.zap");
    let module = lower_ok(src);
    let functions: std::collections::HashSet<_> =
        module.funcs.iter().map(|f| f.name.as_str()).collect();
    let externs: std::collections::HashSet<_> =
        module.extern_fns.iter().map(|f| f.name.as_str()).collect();
    for inst in module
        .funcs
        .iter()
        .flat_map(|f| &f.blocks)
        .flat_map(|b| &b.insts)
    {
        match inst {
            Inst::Call { func, .. }
            | Inst::Invoke { func, .. }
            | Inst::FuncAddr { func, .. }
            | Inst::ClosureMake { func, .. }
            | Inst::Spawn { func, .. } => {
                assert!(
                    functions.contains(func.as_str())
                        || externs.contains(func.as_str())
                        || RUNTIME.contains(&func.as_str()),
                    "unresolved call target {func}"
                );
            }
            Inst::IfaceMake {
                concrete_sid, iid, ..
            } => {
                let owner = &module.structs[*concrete_sid as usize].name;
                for slot in &module.interfaces[*iid as usize].methods {
                    let target = format!("{owner}__{}", slot.name);
                    assert!(
                        functions.contains(target.as_str()),
                        "unresolved interface slot {target}"
                    );
                }
                if let Some(renderer) = module.iface_renderers.get(concrete_sid) {
                    assert!(
                        functions.contains(renderer.as_str()),
                        "unresolved renderer {renderer}"
                    );
                }
            }
            _ => {}
        }
    }
    assert!(module
        .iface_renderers
        .values()
        .any(|symbol| symbol == "Box$str____str__"));
    assert_eq!(module.to_string(), lower_ok(src).to_string());
}

#[test]
fn implicit_protocols_and_spawn_request_their_bodies() {
    let module = lower_ok(
        "\
struct Box[T]:
    T value

    def helper(self) -> T:
        return self.value

    def work(self):
        print(self.value)

    def __len__(self) -> int64:
        return 1

    def __getitem__(self, int64 index) -> T:
        return self.value

    def __contains__(self, T value) -> bool:
        return self.helper() == value

    def __lt__(self, Box[T] other) -> bool:
        return self.value < other.value

    def __enter__(self) -> Box[T]:
        return self

    def __exit__(self):
        pass

    def unused(self) -> T:
        return self.value

def main():
    Box[int64] box = Box(1)
    print(len(box), box[0], 1 in box, box < box)
    with box as active:
        print(active.value)
    scope:
        spawn box.work()
",
    );
    for name in [
        "helper",
        "work",
        "__len__",
        "__getitem__",
        "__contains__",
        "__lt__",
        "__enter__",
        "__exit__",
    ] {
        assert!(
            has_function(&module, &format!("Box$int64__{name}")),
            "{name}"
        );
    }
    assert!(!has_function(&module, "Box$int64__unused"));
    assert!(module
        .funcs
        .iter()
        .flat_map(|f| &f.blocks)
        .flat_map(|b| &b.insts)
        .any(|inst| matches!(inst, Inst::Spawn { func, .. } if func == "Box$int64__work")));
}

#[test]
fn lowering_diagnostics_are_deferred_even_when_independent_of_the_type_argument() {
    let decl = "\
struct Box[T]:
    T value

    def spawn_gen(self):
        scope:
            spawn self.items()

    def items(self):
        yield 1

";
    let main = "def main():\n    Box[int64] b = Box(41)\n";
    let unused = lower_ok(&format!("{decl}{main}    print(b.value)\n"));
    assert!(!has_function(&unused, "Box$int64__spawn_gen"));
    let (_, errors) = lower(&format!("{decl}{main}    b.spawn_gen()\n"));
    assert!(
        errors.iter().any(|e| e.code.to_string() == "ZAP5076"),
        "{errors:?}"
    );
}

#[test]
fn a_long_direct_call_chain_is_specialized_before_the_first_lowering_round() {
    use std::fmt::Write;
    let mut src = "struct Box[T]:\n    T value\n\n".to_owned();
    for i in 0..40 {
        writeln!(
            src,
            "    def step{i}(self) -> T:\n        return self.step{}()\n",
            i + 1
        )
        .unwrap();
    }
    src.push_str("    def step40(self) -> T:\n        return self.value\n\n");
    src.push_str("def main():\n    Box[int64] b = Box(1)\n    print(b.step0())\n");
    let (ast, perrs, lerrs) = parse_str(&src);
    assert!(perrs.is_empty() && lerrs.is_empty(), "{perrs:?} {lerrs:?}");
    let mut deferred = std::collections::HashMap::new();
    zapc_mono::monomorphize_for_lowering(
        &ast,
        &Default::default(),
        &Default::default(),
        &mut deferred,
    )
    .expect("the direct worklist reaches every method");
    assert!(deferred.is_empty(), "{:?}", deferred.keys());
    assert!(has_function(&lower_ok(&src), "Box$int64__step40"));
}

#[test]
fn prelude_ordered_dict_can_store_values_without_equality() {
    let module = lower_ok(
        "\
struct P:
    int64 value

def main():
    collections.OrderedDict[str, P] values = collections.OrderedDict()
    values[\"item\"] = P(7)
    print(values[\"item\"].value)
",
    );
    assert!(!has_function(&module, "OrderedMap$str$P____eq__"));
}

#[test]
fn growing_recursive_specializations_report_located_errors() {
    let method_program = "\
struct Box[T]:
    T value

    def depth(self, int64 n) -> int64:
        if n == 0:
            return 0
        Box[list[T]] inner = Box([self.value])
        return 1 + inner.depth(n - 1)

def main():
    Box[int64] b = Box(1)
    print(b.depth(3))
";
    let operator_program = method_program
        .replace("def depth(", "def __add__(")
        .replace("inner.depth(n - 1)", "(inner + (n - 1))")
        .replace("b.depth(3)", "b + 3");
    let free_program = "\
def depth[T](T value, int64 n) -> int64:
    if n == 0:
        return 0
    return 1 + depth[list[T]]([value], n - 1)

def main():
    print(depth[int64](1, 3))
";
    for src in [method_program, &operator_program, free_program] {
        let (_, errors) = lower(src);
        assert!(
            errors.iter().any(|err| err.span.is_some()
                && err
                    .message
                    .contains("generic specialization limit exceeded")
                && err.message.contains("polymorphic recursion")),
            "{errors:?}"
        );
    }
}

#[test]
fn generic_associated_calls_resolve_and_keep_only_the_selected_body() {
    let module = lower_ok(
        "\
struct Bag[T]:
    list[T] items

    def make(T value) -> Bag[T]:
        return Bag([value])

    def empty() -> Bag[T]:
        return Bag([])

    def unused() -> int64:
        return 0

enum Marker[T]:
    Value(T value)

    def make(T value) -> Marker[T]:
        return Marker.Value(value)

def main():
    auto inferred = Bag.make(3)
    Bag[int64] empty = Bag.empty()
    Bag[str] explicit = Bag[str].make(\"item\")
    Marker[int64] marker = Marker[int64].make(4)
    print(len(inferred.items), len(empty.items), len(explicit.items))
",
    );
    for name in [
        "Bag$int64__make",
        "Bag$int64__empty",
        "Bag$str__make",
        "Marker$int64__make",
    ] {
        assert!(has_function(&module, name), "{name}");
    }
    assert!(!has_function(&module, "Bag$int64__unused"));
}

#[test]
fn generator_calls_fill_defaults_and_reorder_named_captures() {
    lower_ok(
        "\
struct Box[T]:
    T value

    def items(self, int64 first = 2, int64 second = 3):
        for i in range(first + second):
            yield self.value

enum Marker:
    Value(int64 tag)

    def items(self, int64 count = 1):
        for i in range(count):
            yield i

def items(int64 count = 1):
    for i in range(count):
        yield i

def main():
    Box[str] box = Box(\"item\")
    for value in box.items(second=1, first=2):
        print(value)
    for value in box.items():
        print(value)
    for value in Marker.Value(7).items():
        print(value)
    for value in items():
        print(value)
",
    );
}

#[test]
fn generator_defaults_follow_the_ordinary_default_scope() {
    // Default-expression scoping is not settled (#2596). Until it is, a
    // generator default cannot name an earlier parameter, exactly like an
    // ordinary function's default. Both call paths must report the same error.
    for (decl, call) in [
        (
            "def total(int64 first, int64 second = first) -> int64:\n    return first + second\n",
            "    print(total(2))\n",
        ),
        (
            "def total(int64 first, int64 second = first):\n    yield first + second\n",
            "    for value in total(2):\n        print(value)\n",
        ),
        (
            "struct Box[T]:\n    T value\n\n    def total(self, int64 first, int64 second = first):\n        yield first + second\n",
            "    Box[str] box = Box(\"item\")\n    for value in box.total(2):\n        print(value)\n",
        ),
    ] {
        let src = format!("{decl}\ndef main():\n{call}");
        let (_, errors) = lower(&src);
        assert!(
            errors
                .iter()
                .any(|error| error.message.contains("unknown variable 'first'")),
            "{src}\n{errors:?}"
        );
    }
}

#[test]
fn generic_comparator_is_visible_to_collection_ordering() {
    let module = lower_ok(
        "\
struct Bag[T]:
    list[T] items

    def __cmp__(self, Bag[T] other) -> int64:
        return len(self.items) - len(other.items)

def main():
    list[Bag[int64]] values = [Bag([1])]
    values.sort()
    print(len(sorted(values)), len(min(values).items), len(max(values).items))
",
    );
    assert!(has_function(&module, "Bag$int64____cmp__"));
}

#[test]
fn generic_rich_order_derived_order_and_enum_order_feed_collection_dispatch() {
    let module = lower_ok(
        "\
struct Rich[T]:
    int64 rank

    def __lt__(self, Rich[T] other) -> bool:
        return self.rank < other.rank

@derive(Ord)
value struct Derived[T]:
    int64 rank

enum Ranked[T]:
    Item(T value)

    def __cmp__(self, Ranked[T] other) -> int64:
        return 0

def main():
    list[Rich[str]] rs = [Rich[str](rank=1)]
    rs.sort()
    print(len(sorted(rs)), min(rs).rank, max(rs).rank)
    print(bisect.bisect_left(rs, rs[0]))
    list[Derived[int64]] ds = [Derived[int64](rank=1)]
    ds.sort()
    list[Ranked[int64]] es = [Ranked[int64].Item(1)]
    es.sort()
",
    );
    assert!(has_function(&module, "Rich$str____lt__"));
    assert!(has_function(&module, "Derived$int64____cmp__"));
    assert!(has_function(&module, "Ranked$int64____cmp__"));
}

#[test]
fn unordered_generic_elements_and_mismatched_associated_results_are_rejected() {
    let (ast, perrs, lerrs) = parse_str(
        "\
struct Box[T]:
    T value

    def make(T value) -> Box[T]:
        return Box(value)

def main():
    list[Box[int64]] xs = [Box(1)]
    xs.sort()
    Box[str] b = Box[int64].make(1)
",
    );
    assert!(perrs.is_empty() && lerrs.is_empty(), "{perrs:?} {lerrs:?}");
    let (errors, _, _) = zapc_sema::analyze_types(&ast);
    for code in ["ZAP4024", "ZAP4001"] {
        assert!(
            errors
                .iter()
                .any(|error| error.code.to_string() == code && !error.span.is_empty()),
            "{errors:?}"
        );
    }
}
