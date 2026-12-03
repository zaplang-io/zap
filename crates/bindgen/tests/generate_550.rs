//! FFI-10 (#550) `zap bindgen` host tests — hermetic from a committed clang AST
//! fixture (no `clang` needed on the test machine), plus a gated live-clang
//! drift check that refreshes the fixture when run deliberately.
//!
//! Intent-as-documentation: the committed `demo.h` is a curated header that
//! exercises every v1 construct and one of each deferred construct, and
//! `demo_sys.zap.expected` is the byte-for-byte binding we promise to emit. A
//! change in the mapping or the emitter shows up as a diff here.

use std::path::Path;
use zapc_bindgen::{
    generate_from_ast_json, Define, DefineValue, GenOptions, GlobSet, LinkDirective, LinkKind,
};

const AST: &str = include_str!("fixtures/demo.ast.json");
const EXPECTED: &str = include_str!("fixtures/demo_sys.zap.expected");

/// The integer `#define`s clang's `-dM -E` yields for `demo.h` (the values a
/// `parse_defines` run produces; pinned here so the AST-only path is hermetic).
fn demo_defines() -> Vec<Define> {
    vec![
        Define {
            name: "DEMO_VERSION".into(),
            value: DefineValue::Int(3),
        },
        Define {
            name: "DEMO_FLAG".into(),
            value: DefineValue::Int(0x10),
        },
        Define {
            name: "DEMO_NAME".into(),
            value: DefineValue::Str("\"demo\"".into()),
        },
        Define {
            name: "DEMO_PI".into(),
            value: DefineValue::Float("3.14159".into()),
        },
    ]
}

/// One-shot regenerator for the committed `demo_sys.zap.expected` golden. Run
/// deliberately after editing `demo.h`/`demo.ast.json`:
/// `ZAP_BINDGEN_REGEN=1 cargo test -p zapc_bindgen --test generate_550 regen -- --ignored`.
#[test]
#[ignore = "regenerates the committed expected golden; run deliberately"]
fn regen_expected_golden() {
    if std::env::var("ZAP_BINDGEN_REGEN").is_err() {
        return;
    }
    let got = generate_from_ast_json(AST, demo_defines(), Path::new("demo.h"), &demo_opts())
        .expect("generates");
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/demo_sys.zap.expected");
    std::fs::write(&path, got).expect("write expected golden");
}

fn demo_opts() -> GenOptions {
    let mut o = GenOptions::new("demo.h");
    o.module = Some("demo_sys".into());
    o.links = vec![LinkDirective {
        kind: LinkKind::System,
        value: "demo".into(),
    }];
    o
}

#[test]
fn emits_the_expected_binding_byte_for_byte() {
    let got = generate_from_ast_json(AST, demo_defines(), Path::new("demo.h"), &demo_opts())
        .expect("generates from the committed AST");
    assert_eq!(
        got, EXPECTED,
        "emitted binding drifted from the committed golden"
    );
}

#[test]
fn emitted_binding_is_fmt_idempotent() {
    let got = generate_from_ast_json(AST, demo_defines(), Path::new("demo.h"), &demo_opts())
        .expect("generates");
    // The emitter canonicalizes through `zap fmt`, so re-formatting is a no-op.
    assert_eq!(zapc_fmt::format_source(&got).unwrap(), got);
}

#[test]
fn covers_every_v1_construct_and_notes_the_deferred_one() {
    let got =
        generate_from_ast_json(AST, demo_defines(), Path::new("demo.h"), &demo_opts()).unwrap();
    // integer #defines (sorted) + enum members (implicit + explicit + running).
    assert!(got.contains("const c_int DEMO_VERSION = 3"));
    assert!(got.contains("const c_int DEMO_FLAG = 16"));
    assert!(got.contains("const c_int DEMO_OK = 0"));
    assert!(got.contains("const c_int DEMO_ERR = 5"));
    assert!(got.contains("const c_int DEMO_BUSY = 6"));
    // @repr(c) struct with const char* -> cstr, long -> c_long.
    assert!(got.contains("@repr(c)\nstruct demo_point:"));
    assert!(got.contains("cstr label"));
    assert!(got.contains("c_long y"));
    // opaque handle pointer, by-value struct param, unsigned -> uint32.
    assert!(got.contains("def demo_open(cstr path) -> cptr[demo_ctx]"));
    assert!(got.contains("def demo_count(demo_point p) -> uint32"));
    // variadic function skipped with a tracked NOTE, never emitted.
    assert!(!got.contains("def demo_printf"));
    assert!(got.contains("# NOTE: skipped function `demo_printf`"));
    // link block.
    assert!(got.contains("link:\n    system \"demo\""));
}

#[test]
fn only_allowlist_restricts_to_matching_names() {
    let mut o = demo_opts();
    o.only = GlobSet::parse("demo_add,demo_point,DEMO_OK");
    let got = generate_from_ast_json(AST, demo_defines(), Path::new("demo.h"), &o).unwrap();
    assert!(got.contains("def demo_add("));
    assert!(got.contains("struct demo_point:"));
    assert!(got.contains("const c_int DEMO_OK = 0"));
    // Filtered out.
    assert!(!got.contains("def demo_open"));
    assert!(!got.contains("const c_int DEMO_VERSION"));
    assert!(!got.contains("const c_int DEMO_ERR"));
}

/// FFI-10e (#2277): a bound main-file root pulls in a record it references from
/// an **included** header (transitive-dependency closure), even though the main
/// header only forward-declares the dependency's use.
#[test]
fn transitive_dependency_from_an_included_header_is_pulled_in() {
    // `lib.h` (main) uses `struct Config`, defined in the included `types.h`.
    let ast = r#"{"kind":"TranslationUnitDecl","inner":[
      {"kind":"RecordDecl","loc":{"file":"/usr/include/types.h"},"tagUsed":"struct",
       "completeDefinition":true,"name":"Config",
       "inner":[{"kind":"FieldDecl","name":"timeout","type":{"qualType":"int"}}]},
      {"kind":"RecordDecl","loc":{"file":"lib.h"},"tagUsed":"struct",
       "completeDefinition":true,"name":"Session",
       "inner":[{"kind":"FieldDecl","name":"cfg","type":{"qualType":"struct Config *"}}]},
      {"kind":"FunctionDecl","loc":{"file":"lib.h"},"name":"lib_open",
       "type":{"qualType":"struct Session *(struct Config *)"},
       "inner":[{"kind":"ParmVarDecl","name":"c","type":{"qualType":"struct Config *"}}]}
    ]}"#;
    let mut o = GenOptions::new("lib.h");
    o.module = Some("lib_sys".into());
    let got = generate_from_ast_json(ast, vec![], Path::new("lib.h"), &o).unwrap();
    // `Config` lives in types.h but is emitted because `Session`/`lib_open` use it.
    assert!(
        got.contains("struct Config:"),
        "included dep pulled in:\n{got}"
    );
    assert!(got.contains("c_int timeout"));
    assert!(got.contains("struct Session:"));
    assert!(got.contains("cptr[Config] cfg"));
    assert!(got.contains("def lib_open(cptr[Config] c) -> cptr[Session]"));
}

#[test]
fn an_unused_included_declaration_is_not_pulled_in() {
    // `types.h` also defines `Unused`, which no main-file root references — it
    // must NOT appear (the main-file filter is preserved; only deps are pulled).
    let ast = r#"{"kind":"TranslationUnitDecl","inner":[
      {"kind":"RecordDecl","loc":{"file":"/usr/include/types.h"},"tagUsed":"struct",
       "completeDefinition":true,"name":"Unused",
       "inner":[{"kind":"FieldDecl","name":"z","type":{"qualType":"int"}}]},
      {"kind":"FunctionDecl","loc":{"file":"lib.h"},"name":"lib_tick",
       "type":{"qualType":"void (void)"},"inner":[]}
    ]}"#;
    let mut o = GenOptions::new("lib.h");
    o.module = Some("lib_sys".into());
    let got = generate_from_ast_json(ast, vec![], Path::new("lib.h"), &o).unwrap();
    assert!(
        !got.contains("Unused"),
        "unused included decl must not leak:\n{got}"
    );
    assert!(got.contains("def lib_tick() -> void"));
}

/// Live-clang fixture refresh / drift check. Ignored on the default run (keeps
/// the suite hermetic); run with `cargo test -p zapc_bindgen -- --ignored` on a
/// machine with clang to regenerate the committed AST + expected golden.
#[test]
#[ignore = "requires clang; refreshes the committed fixture"]
fn live_clang_matches_committed_fixture() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let header = dir.join("demo.h");
    let mut opts = GenOptions::new(&header);
    opts.module = Some("demo_sys".into());
    opts.links = vec![LinkDirective {
        kind: LinkKind::System,
        value: "demo".into(),
    }];
    let live = zapc_bindgen::generate(&opts).expect("live clang generate");
    // The live output must equal the committed golden (regenerate if clang's
    // JSON schema changed and re-review the diff).
    assert_eq!(
        live, EXPECTED,
        "committed golden is stale; re-review and recommit"
    );
}
