//! `yaml.dump` of native values (#2131): the values are encoded by
//! `__yaml_native`, which reports the shared JSON encoder's failures as YAML
//! errors, and `json.dumps` keeps calling the JSON encoder itself.

use zapc_ir::{lower_module_opts_with_types, Inst};
use zapc_syntax::parser::parse_str;

/// Names of the encoder instances `main` calls directly.
fn encoders(body: &str) -> Vec<String> {
    let src = format!("def main():\n{body}");
    let (ast, perrs, lerrs) = parse_str(&src);
    assert!(lerrs.is_empty() && perrs.is_empty(), "{lerrs:?} {perrs:?}");
    let (terrs, _, types) = zapc_sema::analyze_types(&ast);
    assert!(terrs.is_empty(), "sema errors: {terrs:?}\n{src}");
    let (module, errs) = lower_module_opts_with_types(&ast, false, &types);
    assert!(errs.is_empty(), "lower errors: {errs:?}\n{src}");
    let main = module.funcs.iter().find(|f| f.is_main).expect("main");
    main.blocks
        .iter()
        .flat_map(|b| &b.insts)
        .filter_map(|i| match i {
            Inst::Call { func, .. } | Inst::Invoke { func, .. } if func.contains("_native$") => {
                Some(func.clone())
            }
            _ => None,
        })
        .collect()
}

#[track_caller]
fn uses(prefix: &str, count: usize, body: &str) {
    let found = encoders(body);
    assert_eq!(found.len(), count, "{found:?}\n{body}");
    assert!(found.iter().all(|f| f.starts_with(prefix)), "{found:?}");
}

#[test]
fn yaml_dump_encodes_through_the_yaml_adapter() {
    for body in [
        "    yaml.dump(1.5)\n",
        "    yaml.safe_dump(data=\"a\")\n",
        "    list[float64] xs = [1.5]\n    yaml.dump(xs)\n",
        "    auto t = (1, \"a\", 2.5)\n    yaml.dump(t)\n",
        "    dict[str, list[int64]] d = {}\n    yaml.dump(d, indent=4)\n",
        "    Optional[int64] o = None\n    yaml.dump(o)\n",
    ] {
        uses("__yaml_native$", 1, body);
    }
    uses(
        "__yaml_native$",
        3,
        "    yaml.dump({\"a\": [1, 2.5], \"b\": True, \"c\": None})\n",
    );
}

#[test]
fn json_dumps_keeps_the_json_encoder() {
    uses("__json_native$", 1, "    json.dumps(1.5)\n");
    uses("__json_native$", 2, "    json.dumps([1, 2.5])\n");
}

#[test]
fn a_dom_value_needs_no_encoder() {
    uses(
        "",
        0,
        "    yaml.dump(JsonValue.Null)\n    yaml.dump(None)\n",
    );
}
