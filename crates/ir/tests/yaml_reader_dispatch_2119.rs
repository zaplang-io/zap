//! YAML loaders over `io.Reader` (#2131, #2119): the reader must be drained
//! before parsing.
//!
//! `bytes` and an opaque `io.Reader` handle have the same IR type, so a call
//! that loses the source type hands the handle itself to the lexer. Reading
//! stdin that way gave null, and other descriptors gave a bogus syntax error.
//! Every spelling that reaches a loader is pinned here. The `yaml` golden runs
//! them under LLVM.

use zapc_ir::{lower_module_opts_with_types, Inst, Module};
use zapc_syntax::parser::parse_str;

const LOADERS: [&str; 4] = ["load", "safe_load", "load_all", "safe_load_all"];

fn lower(src: &str) -> (Module, Vec<String>) {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
    let (terrs, _, types) = zapc_sema::analyze_types(&ast);
    assert!(terrs.is_empty(), "sema errors: {terrs:?}\n{src}");
    let (module, errs) = lower_module_opts_with_types(&ast, false, &types);
    (module, errs.iter().map(|e| format!("{e:?}")).collect())
}

/// (reader drains, YAML parses) called from user functions of `src`. Prelude
/// functions whose names start with `__yaml` are the callees, not callers.
fn calls(src: &str) -> (usize, usize) {
    let (module, errs) = lower(src);
    assert!(errs.is_empty(), "lower errors: {errs:?}\n{src}");
    let mut counts = (0, 0);
    for func in module.funcs.iter().filter(|f| !f.name.starts_with("__")) {
        for inst in func.blocks.iter().flat_map(|b| &b.insts) {
            if let Inst::Call { func, .. } | Inst::Invoke { func, .. } = inst {
                counts.0 += usize::from(func == "__yaml_read_reader");
                counts.1 += usize::from(func == "__yaml_loads" || func == "__yaml_load_all");
            }
        }
    }
    counts
}

#[track_caller]
fn drains(src: &str, loads: usize) {
    assert_eq!(calls(src), (loads, loads), "each load must drain:\n{src}");
}

#[track_caller]
fn parses_directly(src: &str, loads: usize) {
    assert_eq!(calls(src), (0, loads), "no load may drain:\n{src}");
}

#[test]
fn every_loader_drains_positional_and_keyword_readers() {
    for loader in LOADERS {
        for arg in ["r", "stream=r", "io.reader(0)", "stream=io.reader(0)"] {
            drains(
                &format!("def main():\n    io.Reader r = io.reader(0)\n    yaml.{loader}({arg})\n"),
                1,
            );
        }
    }
    for loader in ["load", "safe_load"] {
        drains(
            &format!("def main():\n    yaml.{loader}(s=io.reader(0))\n"),
            1,
        );
    }
}

#[test]
fn an_inferred_local_and_a_module_alias_keep_the_reader_type() {
    drains(
        "import yaml as y\ndef main():\n    auto r = io.reader(0)\n    y.load(r)\n    y.safe_load_all(stream=r)\n",
        2,
    );
}

#[test]
fn readers_from_an_optional_drain() {
    drains(
        "def main():\n    Optional[io.Reader] o = Optional.Some(io.reader(0))\n    yaml.load(o.unwrap())\n    yaml.load(stream=o.unwrap())\n",
        2,
    );
    drains(
        "def main():\n    Optional[io.Reader] o = Optional.Some(io.reader(0))\n    match o:\n        case Optional.Some(r):\n            yaml.load(r)\n            yaml.load(stream=r)\n        case _:\n            pass\n",
        2,
    );
    drains(
        "def main():\n    Optional[io.Reader] o = Optional.Some(io.reader(0))\n    if o is not None:\n        yaml.load(o)\n        yaml.load(stream=o)\n",
        2,
    );
}

#[test]
fn readers_from_containers_fields_calls_and_conditionals_drain() {
    drains(
        "struct Holder:\n    io.Reader r\ndef pick(io.Reader r) -> io.Reader:\n    return r\ndef main():\n    auto h = Holder(io.reader(0))\n    list[io.Reader] rs = [h.r]\n    dict[str, io.Reader] m = {\"a\": h.r}\n    yaml.load(stream=h.r)\n    yaml.load(stream=rs[0])\n    yaml.load(stream=m[\"a\"])\n    yaml.load(stream=pick(h.r))\n    yaml.load(stream=h.r if True else rs[0])\n    for r in rs:\n        yaml.load(stream=r)\n",
        6,
    );
}

#[test]
fn a_generic_loader_dispatches_on_each_instance() {
    let src = "def parse[T](T s) -> JsonValue:\n    return yaml.load(stream=s)\ndef main():\n    list[io.Reader] rs = [io.reader(0)]\n    parse(rs[0])\n    parse(b\"a\")\n    parse(\"a\")\n";
    assert_eq!(calls(src), (1, 3), "only the io.Reader instance drains");
}

#[test]
fn text_and_bytes_are_parsed_directly() {
    parses_directly(
        "def main():\n    bytes b = b\"a: 1\"\n    Optional[bytes] o = Optional.Some(b)\n    yaml.load(b)\n    yaml.load(stream=b)\n    yaml.load(stream=b[0:1])\n    yaml.load(stream=\"a\".encode())\n    yaml.load(o.unwrap())\n    yaml.load(stream=\"a: 1\")\n    yaml.safe_load_all(stream=b)\n    match o:\n        case Optional.Some(x):\n            yaml.load(stream=x)\n        case _:\n            pass\n",
        8,
    );
}

#[test]
fn a_local_named_yaml_is_not_the_module() {
    parses_directly(
        "struct Other:\n    int64 n\n    def load(self, io.Reader stream) -> int64:\n        return self.n\ndef main():\n    auto yaml = Other(1)\n    print(yaml.load(io.reader(0)))\n",
        0,
    );
}
