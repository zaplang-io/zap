//! #2525: `close` and `range` are ordinary identifiers, not reserved keywords.
//!
//! Neither word ever had a statement or type form: `close(ch)` and `range(n)`
//! are built-in *calls* that the parser already turned into `Expr::Name`. As hard
//! keywords they only blocked declaration slots — a method named `close`, a field
//! named `range`, a `range=` keyword argument. These tests pin both halves:
//!
//! 1. every name slot accepts `close` / `range` (method, interface method, enum
//!    method, module function, field, parameter, keyword-argument label,
//!    class-pattern label, enum variant / payload field, import path and alias,
//!    local, loop target, lambda / comprehension variable, walrus target);
//! 2. every pre-existing use parses to the very same AST it did before
//!    (`close(ch)`, `for i in range(n)`, `range(a, b, step)`, `@range(...)`
//!    field decorator, `os.close(fd)`, `f.close()`).

use zapc_syntax::ast::{Expr, Import, Item, Module, Pattern, Stmt, StructDef};
use zapc_syntax::parser::parse_str;
use zapc_syntax::token::{Keyword, TokenKind};

const WORDS: [&str; 2] = ["close", "range"];

fn parse_ok(src: &str) -> Module {
    let (m, perrs, lerrs) = parse_str(src);
    assert!(
        perrs.is_empty() && lerrs.is_empty(),
        "unexpected errors for:\n{src}\nparse: {perrs:?}\nlex: {lerrs:?}"
    );
    m
}

fn struct_named<'m>(m: &'m Module, name: &str) -> &'m StructDef {
    m.items
        .iter()
        .find_map(|i| match i {
            Item::Struct(s) if s.name == name => Some(s),
            _ => None,
        })
        .expect("struct")
}

fn fn_body<'m>(m: &'m Module, name: &str) -> &'m [Stmt] {
    m.items
        .iter()
        .find_map(|i| match i {
            Item::Function(f) if f.name == name => Some(&f.body.stmts[..]),
            _ => None,
        })
        .expect("function")
}

fn call_of(e: &Expr) -> (&Expr, &[zapc_syntax::ast::Arg]) {
    match e {
        Expr::Call { callee, args, .. } => (callee, args),
        other => panic!("expected a call, got {other:?}"),
    }
}

fn is_name(e: &Expr, n: &str) -> bool {
    matches!(e, Expr::Name(x, _) if x == n)
}

// --- the lexer ----------------------------------------------------------------

#[test]
fn lexer_no_longer_reserves_close_or_range() {
    for w in WORDS {
        assert_eq!(
            Keyword::from_ident(w),
            None,
            "`{w}` must lex as an identifier"
        );
        let toks = zapc_syntax::lexer::tokenize(w).0;
        assert!(
            matches!(&toks[0].kind, TokenKind::Ident(n) if n == w),
            "`{w}` lexed as {:?}",
            toks[0].kind
        );
    }
}

#[test]
fn neighbouring_keywords_stay_reserved() {
    // Walled garden: only `close` / `range` moved. The other value-position
    // keywords that live in type position (#2544) stay reserved.
    for w in [
        "channel", "list", "dict", "set", "bytes", "str", "int64", "heap",
    ] {
        assert!(
            Keyword::from_ident(w).is_some(),
            "`{w}` must stay a keyword"
        );
    }
}

// --- declaration slots ------------------------------------------------------------

#[test]
fn struct_method_named_close_or_range() {
    for w in WORDS {
        let src = format!(
            "struct S:\n    int64 x\n\n    def {w}(self):\n        print(self.x)\n\n    def {w}_twice(self, int64 n) -> int64:\n        return n\n"
        );
        let m = parse_ok(&src);
        let s = struct_named(&m, "S");
        assert_eq!(s.methods[0].name, w);
        assert_eq!(s.methods[1].name, format!("{w}_twice"));
    }
}

#[test]
fn interface_method_named_close_or_range() {
    for w in WORDS {
        let src = format!("interface Closer:\n    def {w}(self)\n    def other(self) -> int64\n");
        let m = parse_ok(&src);
        let Item::Interface(i) = &m.items[0] else {
            panic!("interface");
        };
        assert_eq!(i.methods[0].name, w);
        assert_eq!(i.methods[1].name, "other");
    }
}

#[test]
fn enum_method_variant_and_payload_field_named_close_or_range() {
    for w in WORDS {
        let src = format!(
            "enum Ev:\n    Open\n    {w}\n    Done(int64 {w})\n\n    def {w}(self) -> int64:\n        return 1\n"
        );
        let m = parse_ok(&src);
        let Item::Enum(e) = &m.items[0] else {
            panic!("enum");
        };
        assert_eq!(e.variants[1].name, w);
        assert_eq!(e.methods[0].name, w);
    }
}

#[test]
fn module_function_named_close_or_range() {
    for w in WORDS {
        let src = format!("def {w}(int64 fd) -> int64:\n    return fd\n");
        let m = parse_ok(&src);
        let Item::Function(f) = &m.items[0] else {
            panic!("fn");
        };
        assert_eq!(f.name, w);
    }
}

#[test]
fn struct_field_named_close_or_range() {
    for w in WORDS {
        let src = format!("struct S:\n    int64 {w}\n    Optional[str] other_{w} = None\n");
        let m = parse_ok(&src);
        let s = struct_named(&m, "S");
        assert_eq!(s.fields[0].name, w);
        assert_eq!(s.fields[1].name, format!("other_{w}"));
    }
}

#[test]
fn field_named_range_with_a_range_decorator_on_another_field() {
    // The `@range(lo, hi)` field decorator (D-0036) and a field named `range`
    // coexist in one struct.
    let m = parse_ok("struct S:\n    @range(0, 10)\n    int64 n\n    str range\n");
    let s = struct_named(&m, "S");
    assert_eq!(s.fields[0].decorators[0].name, "range");
    assert_eq!(s.fields[0].decorators[0].args.len(), 2);
    assert_eq!(s.fields[1].name, "range");
}

#[test]
fn parameter_named_close_or_range() {
    for w in WORDS {
        let src = format!(
            "def g(int64 {w}, bool flag = False) -> int64:\n    return {w} + 1\n\ndef h(int64 a, *, bool {w} = True) -> bool:\n    return {w}\n"
        );
        let m = parse_ok(&src);
        let Item::Function(g) = &m.items[0] else {
            panic!("g");
        };
        assert_eq!(g.params[0].name, w);
        let Item::Function(h) = &m.items[1] else {
            panic!("h");
        };
        assert_eq!(h.params[1].name, w);
    }
}

#[test]
fn keyword_argument_label_close_or_range() {
    for w in WORDS {
        let src = format!("def main():\n    f(1, {w}=True)\n    S({w}=2)\n    g({w}={w})\n");
        let m = parse_ok(&src);
        let st = fn_body(&m, "main");
        for (i, stmt) in st.iter().enumerate() {
            let Stmt::Expr(e) = stmt else {
                panic!("stmt {i}");
            };
            let (_, args) = call_of(e);
            let last = args.last().unwrap();
            assert_eq!(last.name.as_deref(), Some(w), "stmt {i}");
        }
        // `g(close=close)`: the value side is the identifier.
        let Stmt::Expr(e) = &st[2] else { panic!() };
        assert!(is_name(&call_of(e).1[0].value, w));
    }
}

#[test]
fn keyword_argument_label_is_not_confused_with_equality() {
    // `f(close == 1)` is a positional comparison, not a label.
    for w in WORDS {
        let m = parse_ok(&format!("def main():\n    f({w} == 1)\n"));
        let Stmt::Expr(e) = &fn_body(&m, "main")[0] else {
            panic!()
        };
        assert_eq!(call_of(e).1[0].name, None);
    }
}

#[test]
fn class_pattern_label_and_capture_named_close_or_range() {
    for w in WORDS {
        let src = format!(
            "def main():\n    match s:\n        case S({w}=1):\n            pass\n        case S({w}={w}):\n            print({w})\n        case {w}:\n            pass\n"
        );
        let m = parse_ok(&src);
        let Stmt::Match { arms, .. } = &fn_body(&m, "main")[0] else {
            panic!("match");
        };
        let Pattern::Struct { args: Some(a), .. } = &arms[0].pattern else {
            panic!("struct pattern");
        };
        assert_eq!(a[0].name.as_deref(), Some(w));
        let Pattern::Struct { args: Some(a), .. } = &arms[1].pattern else {
            panic!("struct pattern");
        };
        assert!(matches!(&a[0].pattern, Pattern::Capture { name, .. } if name == w));
        assert!(matches!(&arms[2].pattern, Pattern::Capture { name, .. } if name == w));
    }
}

#[test]
fn qualified_pattern_member_close_or_range() {
    // `Ev.close` in a pattern path (already accepted via member_name, #1782).
    for w in WORDS {
        let m = parse_ok(&format!(
            "def main():\n    match e:\n        case Ev.{w}:\n            pass\n"
        ));
        let Stmt::Match { arms, .. } = &fn_body(&m, "main")[0] else {
            panic!()
        };
        assert!(
            matches!(&arms[0].pattern, Pattern::Struct { path, .. } if path == &vec!["Ev".to_string(), w.to_string()])
        );
    }
}

#[test]
fn import_path_segment_and_alias_close_or_range() {
    for w in WORDS {
        let src = format!("import pkg.{w}\nimport pkg.{w} as m\nimport m as {w}\nimport {w}\n");
        let m = parse_ok(&src);
        let imports: Vec<(&str, Option<&str>)> = m
            .items
            .iter()
            .map(|i| match i {
                Item::Import(Import::Module { path, alias, .. }) => {
                    (path.as_str(), alias.as_deref())
                }
                other => panic!("import, got {other:?}"),
            })
            .collect();
        assert_eq!(
            imports,
            vec![
                (format!("pkg.{w}").as_str(), None),
                (format!("pkg.{w}").as_str(), Some("m")),
                ("m", Some(w)),
                (w, None),
            ]
        );
    }
}

#[test]
fn locals_loop_targets_lambdas_comprehensions_and_walrus() {
    for w in WORDS {
        let src = format!(
            "def main():\n    int64 {w} = 1\n    auto {w}2 = {w}\n    for {w} in xs:\n        print({w})\n    auto f = lambda {w}: {w} + 1\n    auto ys = [{w} for {w} in xs]\n    if ({w} := 3) > 1:\n        pass\n    {w} = 4\n    {w} += 1\n"
        );
        let m = parse_ok(&src);
        let st = fn_body(&m, "main");
        assert!(matches!(&st[0], Stmt::Let { name, ty: Some(_), .. } if name == w));
        assert!(matches!(&st[1], Stmt::Let { value, .. } if is_name(value, w)));
        assert!(matches!(&st[2], Stmt::For { target, .. } if is_name(target, w)));
        let Stmt::Let {
            value: Expr::Lambda { params, .. },
            ..
        } = &st[3]
        else {
            panic!("lambda");
        };
        assert_eq!(params, &vec![w.to_string()]);
    }
}

// --- existing uses are unchanged ------------------------------------------------

#[test]
fn channel_close_call_is_unchanged() {
    let m = parse_ok(
        "def main():\n    channel[int64] ch = channel[int64](1)\n    close(ch)\n    auto r = close(ch)\n",
    );
    let st = fn_body(&m, "main");
    let Stmt::Expr(e) = &st[1] else {
        panic!("close(ch) stmt, got {:?}", st[1]);
    };
    let (callee, args) = call_of(e);
    assert!(is_name(callee, "close"));
    assert!(is_name(&args[0].value, "ch"));
    let Stmt::Let { value, .. } = &st[2] else {
        panic!()
    };
    assert!(is_name(call_of(value).0, "close"));
}

#[test]
fn range_calls_are_unchanged() {
    let m = parse_ok(
        "def main():\n    for i in range(3):\n        print(i)\n    auto r = range(1, 10, 2)\n    print(len(range(5)))\n",
    );
    let st = fn_body(&m, "main");
    let Stmt::For { iter, .. } = &st[0] else {
        panic!("for")
    };
    let (callee, args) = call_of(iter);
    assert!(is_name(callee, "range"));
    assert_eq!(args.len(), 1);
    let Stmt::Let { value, .. } = &st[1] else {
        panic!()
    };
    let (callee, args) = call_of(value);
    assert!(is_name(callee, "range"));
    assert_eq!(args.len(), 3);
}

#[test]
fn attribute_and_method_calls_are_unchanged() {
    for w in WORDS {
        let m = parse_ok(&format!(
            "def main():\n    f.{w}()\n    os.{w}(3)\n    auto x = a.b.{w}\n"
        ));
        let st = fn_body(&m, "main");
        let Stmt::Expr(e) = &st[0] else { panic!() };
        assert!(matches!(call_of(e).0, Expr::Attr { name, .. } if name == w));
        let Stmt::Expr(e) = &st[1] else { panic!() };
        assert!(matches!(call_of(e).0, Expr::Attr { name, .. } if name == w));
        assert!(matches!(&st[2], Stmt::Let { value: Expr::Attr { name, .. }, .. } if name == w));
    }
}

#[test]
fn every_meaning_in_one_program() {
    // The walled-garden program: method, field, parameter, label, local, the
    // channel built-in and the range built-in, all in one module.
    let src = "\
struct Stream:
    int64 range
    bool closed = False

    def close(self):
        self.closed = True

    def __exit__(self):
        self.close()

def drain(int64 close, int64 range = 2) -> int64:
    return close + range

def main():
    auto s = Stream(range=4)
    s.close()
    channel[int64] ch = channel[int64](1)
    close(ch)
    for i in range(s.range):
        print(drain(close=i, range=1))
";
    let m = parse_ok(src);
    let s = struct_named(&m, "Stream");
    assert_eq!(s.fields[0].name, "range");
    assert_eq!(s.methods[0].name, "close");
    let st = fn_body(&m, "main");
    let Stmt::Expr(e) = &st[3] else { panic!() };
    assert!(is_name(call_of(e).0, "close"));
    let Stmt::For { iter, .. } = &st[4] else {
        panic!()
    };
    assert!(is_name(call_of(iter).0, "range"));
}
