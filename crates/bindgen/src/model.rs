//! The C-AST model the generator works with, and the ingestion of clang's
//! `-ast-dump=json` (read with the in-house `zapc_json`) into it.
//!
//! We keep only the handful of declaration kinds the v1 subset emits
//! (functions, complete records, enums, typedefs) and carry raw clang
//! `qualType` strings; the type mapping to Zap happens later, in
//! [`crate::ctype`], once the whole translation unit is known (a `struct Foo`
//! by value needs to know `Foo` will be emitted).
//!
//! ### Main-file filtering
//!
//! A real header pulls in system/compiler declarations we must not bind. clang
//! emits `loc.file` on the first node from each file and then omits it (sticky)
//! on later nodes from the same file. We walk the top-level decls tracking the
//! current file and keep only those whose current file is the header we were
//! asked about. Implicit builtins (`isImplicit: true`, `loc: {}`) are skipped.

use zapc_json::Json;

/// A single C declaration we can (attempt to) bind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CDecl {
    Func {
        name: String,
        /// `(param-name, qualType)` in order; the name is synthesized (`arg0`…)
        /// when C left it anonymous.
        params: Vec<(String, String)>,
        ret: String,
        variadic: bool,
    },
    Record {
        name: String,
        /// `(field-name, qualType)` in declaration order.
        fields: Vec<CField>,
    },
    Enum {
        /// Empty for an anonymous enum (`enum { A, B };`) — its constants are
        /// still emitted as module-level consts.
        name: String,
        /// `(constant-name, value)` in declaration order.
        consts: Vec<(String, i64)>,
    },
    Typedef {
        name: String,
        underlying: String,
    },
    /// A named C `union` (FFI-10b / #2274). Zap has no union type and a `@repr(c)`
    /// field cannot be a by-value byte blob (no fixed-size array field), so a
    /// union is **not bound by value**; the emitter records a `# NOTE:` for it so
    /// the drop is never silent. A union used behind a pointer still maps as an
    /// opaque `cptr[Name]` handle at the use site.
    Union {
        name: String,
    },
}

/// One field of a C record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CField {
    pub name: String,
    pub qual: String,
    /// `Some(width)` for a C bitfield (`int x : 3`), else `None`. A struct that is
    /// **all** bitfields of eligible base types summing to ≤64 bits is emitted as
    /// a `@repr(c) value struct` (FFI-10b / #2274, the I#173 subset); a struct
    /// that *mixes* bitfield and full-width fields is dropped whole.
    pub bits: Option<u32>,
}

/// The decls parsed from a translation unit, in source order.
#[derive(Default, Debug)]
pub struct Unit {
    /// Declarations from the **main** header — the roots the generator binds
    /// (subject to `--only`/`--allowlist-file`).
    pub decls: Vec<CDecl>,
    /// Record / enum / typedef declarations from **included** headers, available
    /// to be pulled in as transitive dependencies of a bound root (FFI-10e /
    /// #2277). Functions from included headers are never pulled.
    pub deps: Vec<CDecl>,
}

/// Parse clang's `-ast-dump=json` output, keeping only decls whose sticky
/// `loc.file` matches `main_file`.
pub fn parse_ast(ast_json: &str, main_file: &str) -> Result<Unit, String> {
    let root = zapc_json::parse(ast_json)?;
    let inner = root.get("inner").and_then(|i| i.as_array()).unwrap_or(&[]);

    let mut unit = Unit::default();
    let mut current_file: Option<String> = None;

    for node in inner {
        // Track the sticky current file from this node's own location.
        if let Some(f) = node_file(node) {
            current_file = Some(f);
        }
        if is_true(node, "isImplicit") {
            continue;
        }
        let in_main = current_file
            .as_deref()
            .map(|f| same_file(f, main_file))
            .unwrap_or(false);
        if in_main {
            unit.decls.extend(parse_decl(node));
        } else {
            // An included header's records/enums/typedefs are candidate transitive
            // dependencies of a bound root; its functions are never pulled.
            for d in parse_decl(node) {
                if !matches!(d, CDecl::Func { .. } | CDecl::Union { .. }) {
                    unit.deps.push(d);
                }
            }
        }
    }
    Ok(unit)
}

/// The `file` of a node's location, if clang printed one here (it is sticky, so
/// absent means "same file as the previous node").
fn node_file(node: &Json) -> Option<String> {
    // clang records it either on `loc.file` or, for the first token, on
    // `range.begin.file`.
    if let Some(f) = node
        .get("loc")
        .and_then(|l| l.get("file"))
        .and_then(|f| f.as_str())
    {
        return Some(f.to_string());
    }
    node.get("range")
        .and_then(|r| r.get("begin"))
        .and_then(|b| b.get("file"))
        .and_then(|f| f.as_str())
        .map(|s| s.to_string())
}

fn same_file(a: &str, b: &str) -> bool {
    // clang echoes the path we passed; compare canonicalized, falling back to a
    // raw compare (and a basename compare) when canonicalization is unavailable
    // (e.g. in a host-hermetic fixture test where the path does not exist).
    if a == b {
        return true;
    }
    let ca = std::fs::canonicalize(a).ok();
    let cb = std::fs::canonicalize(b).ok();
    if let (Some(ca), Some(cb)) = (&ca, &cb) {
        if ca == cb {
            return true;
        }
    }
    basename(a) == basename(b)
}

fn basename(p: &str) -> &str {
    p.rsplit(['/', '\\']).next().unwrap_or(p)
}

fn parse_decl(node: &Json) -> Vec<CDecl> {
    match node.get("kind").and_then(|k| k.as_str()) {
        Some("FunctionDecl") => parse_func(node).into_iter().collect(),
        Some("RecordDecl") => parse_record(node, None),
        Some("EnumDecl") => parse_enum(node).into_iter().collect(),
        Some("TypedefDecl") => parse_typedef(node).into_iter().collect(),
        _ => Vec::new(),
    }
}

fn parse_func(node: &Json) -> Option<CDecl> {
    let name = node.get("name")?.as_str()?.to_string();
    let qual = node
        .get("type")
        .and_then(|t| t.get("qualType"))
        .and_then(|q| q.as_str())?;
    // The return type is the qualType up to the first `(`: `int (int, char *)`.
    let ret = qual.split('(').next().unwrap_or("void").trim().to_string();
    let variadic = qual.contains("...");

    let mut params = Vec::new();
    let mut auto_ix = 0usize;
    if let Some(children) = node.get("inner").and_then(|i| i.as_array()) {
        for c in children {
            if c.get("kind").and_then(|k| k.as_str()) != Some("ParmVarDecl") {
                continue;
            }
            let pty = c
                .get("type")
                .and_then(|t| t.get("qualType"))
                .and_then(|q| q.as_str())
                .unwrap_or("void")
                .to_string();
            let pname = match c.get("name").and_then(|n| n.as_str()) {
                Some(n) if !n.is_empty() => n.to_string(),
                _ => {
                    let n = format!("arg{auto_ix}");
                    auto_ix += 1;
                    n
                }
            };
            params.push((pname, pty));
        }
    }
    Some(CDecl::Func {
        name,
        params,
        ret,
        variadic,
    })
}

/// Parse a `struct` RecordDecl into a `CDecl::Record`, plus any **nested** record
/// definitions it contains (FFI-10b / #2274). A nested aggregate is emitted as
/// its own `@repr(c) struct`: a named one keeps its name; an anonymous one
/// (`struct { … } inner;`) is given a synthesized name `<outer>_<field>`. The
/// returned vec is nested-records-first (so a by-value member references an
/// already-defined struct), then the outer record.
///
/// `forced_name` overrides `node.name` (used to name a synthesized nested record
/// from its enclosing field).
fn parse_record(node: &Json, forced_name: Option<String>) -> Vec<CDecl> {
    let tag = node.get("tagUsed").and_then(|t| t.as_str());
    if !is_true(node, "completeDefinition") {
        return Vec::new(); // a forward declaration binds nothing
    }
    // A named complete `union` is recorded (not bound) so its drop is noted; an
    // anonymous nested union is left to the outer struct to drop whole (no Zap
    // union type — FFI-10b decision).
    if tag == Some("union") {
        return match node.get("name").and_then(|n| n.as_str()) {
            Some(n) if !n.is_empty() && forced_name.is_none() => {
                vec![CDecl::Union {
                    name: n.to_string(),
                }]
            }
            _ => Vec::new(),
        };
    }
    if tag != Some("struct") {
        return Vec::new();
    }
    let name = match forced_name.or_else(|| {
        node.get("name")
            .and_then(|n| n.as_str())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
    }) {
        Some(n) => n,
        None => return Vec::new(), // a top-level anonymous struct has no name to bind
    };

    let mut extra: Vec<CDecl> = Vec::new();
    let mut fields: Vec<CField> = Vec::new();
    // The most recent nested RecordDecl, awaiting the FieldDecl that uses it (the
    // `struct { … } field;` pattern emits the RecordDecl immediately before the
    // field). Named nested records are emitted immediately and not held here.
    let mut pending_anon: Option<&Json> = None;

    if let Some(children) = node.get("inner").and_then(|i| i.as_array()) {
        for c in children {
            match c.get("kind").and_then(|k| k.as_str()) {
                Some("RecordDecl") => {
                    let nested_named = c
                        .get("name")
                        .and_then(|n| n.as_str())
                        .is_some_and(|s| !s.is_empty());
                    if nested_named {
                        // A named inline aggregate — emit it under its own name; a
                        // field referencing it resolves normally (`struct Name`).
                        extra.extend(parse_record(c, None));
                        pending_anon = None;
                    } else {
                        // Hold an anonymous aggregate for the next field to name.
                        pending_anon = Some(c);
                    }
                }
                Some("FieldDecl") => {
                    let fname = c
                        .get("name")
                        .and_then(|n| n.as_str())
                        .unwrap_or("")
                        .to_string();
                    let mut qual = c
                        .get("type")
                        .and_then(|t| t.get("qualType"))
                        .and_then(|q| q.as_str())
                        .unwrap_or("")
                        .to_string();
                    let bits = field_bits(c);

                    // An anonymous aggregate member: `struct { … } inner;`. Give
                    // the pending anonymous record a synthesized name and type the
                    // field to it. A member with no name (fully anonymous,
                    // field-injecting) or an anonymous union is left with its raw
                    // `(unnamed …)` qualType, which is unmappable → the outer
                    // struct is dropped whole.
                    if qual.contains("(unnamed") || qual.contains("(anonymous") {
                        if let (Some(anon), false) = (pending_anon.take(), fname.is_empty()) {
                            let synth = format!("{name}_{fname}");
                            extra.extend(parse_record(anon, Some(synth.clone())));
                            qual = synth;
                        }
                    }
                    pending_anon = None;
                    fields.push(CField {
                        name: fname,
                        qual,
                        bits,
                    });
                }
                _ => {}
            }
        }
    }

    extra.push(CDecl::Record { name, fields });
    extra
}

/// The declared width of a bitfield `FieldDecl` (`int x : 3` → `Some(3)`), or
/// `None` for a non-bitfield. clang carries the width as a constant-expression
/// child of the field; we read the first integer value under it.
fn field_bits(field: &Json) -> Option<u32> {
    if !is_true(field, "isBitfield") {
        return None;
    }
    field
        .get("inner")
        .and_then(|i| i.as_array())
        .and_then(|xs| xs.iter().find_map(find_constant_value))
        .and_then(|v| u32::try_from(v).ok())
}

fn parse_enum(node: &Json) -> Option<CDecl> {
    // An anonymous enum has no name but still contributes its constants.
    let name = node
        .get("name")
        .and_then(|n| n.as_str())
        .unwrap_or("")
        .to_string();
    let mut consts = Vec::new();
    let mut running: i64 = 0;
    if let Some(children) = node.get("inner").and_then(|i| i.as_array()) {
        for c in children {
            if c.get("kind").and_then(|k| k.as_str()) != Some("EnumConstantDecl") {
                continue;
            }
            let cname = match c.get("name").and_then(|n| n.as_str()) {
                Some(n) => n.to_string(),
                None => continue,
            };
            // An explicit initializer shows up as a ConstantExpr child carrying
            // a decimal `value` string; otherwise the value is the running
            // counter (previous + 1, starting at 0).
            let explicit = c
                .get("inner")
                .and_then(|i| i.as_array())
                .and_then(|xs| xs.iter().find_map(find_constant_value));
            let value = match explicit {
                Some(v) => v,
                None => running,
            };
            consts.push((cname, value));
            running = value.wrapping_add(1);
        }
    }
    Some(CDecl::Enum { name, consts })
}

/// Recursively look for a `ConstantExpr`/`IntegerLiteral` `value` under an enum
/// constant's initializer and parse it as a decimal integer.
fn find_constant_value(node: &Json) -> Option<i64> {
    if let Some(v) = node.get("value").and_then(|v| v.as_str()) {
        if let Ok(n) = v.parse::<i64>() {
            return Some(n);
        }
    }
    if let Some(children) = node.get("inner").and_then(|i| i.as_array()) {
        for c in children {
            if let Some(n) = find_constant_value(c) {
                return Some(n);
            }
        }
    }
    None
}

fn parse_typedef(node: &Json) -> Option<CDecl> {
    let name = node.get("name").and_then(|n| n.as_str())?.to_string();
    let underlying = node
        .get("type")
        .and_then(|t| t.get("qualType"))
        .and_then(|q| q.as_str())?
        .to_string();
    // A self-referential `typedef struct X X;` carries `struct X` as underlying;
    // that is fine — the mapper resolves it against the emitted record set.
    Some(CDecl::Typedef { name, underlying })
}

fn is_true(node: &Json, key: &str) -> bool {
    matches!(node.get(key), Some(Json::Bool(true)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{
      "kind": "TranslationUnitDecl",
      "inner": [
        { "kind": "TypedefDecl", "isImplicit": true, "name": "__int128_t",
          "type": {"qualType": "__int128"} },
        { "kind": "FunctionDecl", "loc": {"file": "/h.h"}, "name": "add",
          "type": {"qualType": "int (int, int)"},
          "inner": [
            {"kind": "ParmVarDecl", "name": "a", "type": {"qualType": "int"}},
            {"kind": "ParmVarDecl", "name": "b", "type": {"qualType": "int"}}
          ] },
        { "kind": "RecordDecl", "loc": {"line": 2}, "tagUsed": "struct",
          "completeDefinition": true, "name": "P",
          "inner": [
            {"kind": "FieldDecl", "name": "x", "type": {"qualType": "int"}},
            {"kind": "FieldDecl", "name": "name", "type": {"qualType": "const char *"}}
          ] },
        { "kind": "EnumDecl", "loc": {"line": 3}, "name": "E",
          "inner": [
            {"kind": "EnumConstantDecl", "name": "A"},
            {"kind": "EnumConstantDecl", "name": "B",
             "inner": [{"kind": "ConstantExpr", "value": "5"}]},
            {"kind": "EnumConstantDecl", "name": "C"}
          ] }
      ]
    }"#;

    #[test]
    fn parses_the_main_file_decls_and_skips_builtins() {
        let u = parse_ast(SAMPLE, "/h.h").unwrap();
        assert_eq!(u.decls.len(), 3, "builtin typedef skipped; 3 real decls");
        assert_eq!(
            u.decls[0],
            CDecl::Func {
                name: "add".into(),
                params: vec![("a".into(), "int".into()), ("b".into(), "int".into())],
                ret: "int".into(),
                variadic: false,
            }
        );
        match &u.decls[1] {
            CDecl::Record { name, fields } => {
                assert_eq!(name, "P");
                assert_eq!(fields.len(), 2);
                assert_eq!(fields[1].name, "name");
                assert_eq!(fields[1].qual, "const char *");
            }
            other => panic!("expected record, got {other:?}"),
        }
        match &u.decls[2] {
            CDecl::Enum { name, consts } => {
                assert_eq!(name, "E");
                // A=0 (implicit), B=5 (explicit), C=6 (running from 5+1).
                assert_eq!(consts, &[("A".into(), 0), ("B".into(), 5), ("C".into(), 6)]);
            }
            other => panic!("expected enum, got {other:?}"),
        }
    }

    #[test]
    fn variadic_and_unnamed_params() {
        let json = r#"{"kind":"TranslationUnitDecl","inner":[
          {"kind":"FunctionDecl","loc":{"file":"/h.h"},"name":"printk",
           "type":{"qualType":"int (const char *, ...)"},
           "inner":[{"kind":"ParmVarDecl","type":{"qualType":"const char *"}}]}
        ]}"#;
        let u = parse_ast(json, "/h.h").unwrap();
        match &u.decls[0] {
            CDecl::Func {
                params, variadic, ..
            } => {
                assert!(variadic);
                assert_eq!(params[0].0, "arg0", "unnamed param gets a synthesized name");
            }
            _ => panic!(),
        }
    }

    #[test]
    fn extracts_bitfield_widths() {
        let json = r#"{"kind":"TranslationUnitDecl","inner":[
          {"kind":"RecordDecl","loc":{"file":"/h.h"},"tagUsed":"struct",
           "completeDefinition":true,"name":"BF","inner":[
             {"kind":"FieldDecl","name":"lo","type":{"qualType":"unsigned int"},
              "isBitfield":true,
              "inner":[{"kind":"ConstantExpr","value":"3",
                        "inner":[{"kind":"IntegerLiteral","value":"3"}]}]},
             {"kind":"FieldDecl","name":"hi","type":{"qualType":"unsigned int"},
              "isBitfield":true,
              "inner":[{"kind":"ConstantExpr","value":"5"}]}
           ]}
        ]}"#;
        let u = parse_ast(json, "/h.h").unwrap();
        match &u.decls[0] {
            CDecl::Record { name, fields } => {
                assert_eq!(name, "BF");
                assert_eq!(fields[0].bits, Some(3));
                assert_eq!(fields[1].bits, Some(5));
            }
            other => panic!("expected record, got {other:?}"),
        }
    }

    #[test]
    fn anonymous_nested_aggregate_is_synthesized_as_its_own_record() {
        // `struct Outer { int tag; struct { int x; int y; } inner; }`.
        let json = r#"{"kind":"TranslationUnitDecl","inner":[
          {"kind":"RecordDecl","loc":{"file":"/h.h"},"tagUsed":"struct",
           "completeDefinition":true,"name":"Outer","inner":[
             {"kind":"FieldDecl","name":"tag","type":{"qualType":"int"}},
             {"kind":"RecordDecl","tagUsed":"struct","completeDefinition":true,
              "inner":[
                {"kind":"FieldDecl","name":"x","type":{"qualType":"int"}},
                {"kind":"FieldDecl","name":"y","type":{"qualType":"int"}}
              ]},
             {"kind":"FieldDecl","name":"inner",
              "type":{"qualType":"struct (unnamed struct at h.h:1:1)"}}
           ]}
        ]}"#;
        let u = parse_ast(json, "/h.h").unwrap();
        // Nested-first ordering: the synthesized record, then the outer.
        assert_eq!(u.decls.len(), 2);
        match &u.decls[0] {
            CDecl::Record { name, fields } => {
                assert_eq!(name, "Outer_inner");
                assert_eq!(fields.len(), 2);
            }
            other => panic!("expected synthesized record, got {other:?}"),
        }
        match &u.decls[1] {
            CDecl::Record { name, fields } => {
                assert_eq!(name, "Outer");
                let inner = fields.iter().find(|f| f.name == "inner").unwrap();
                assert_eq!(
                    inner.qual, "Outer_inner",
                    "field retyped to the synth record"
                );
            }
            other => panic!("expected outer record, got {other:?}"),
        }
    }

    #[test]
    fn fully_anonymous_member_keeps_unnamed_qual_so_outer_drops() {
        // A member with no name (field-injecting) cannot be represented; its raw
        // `(unnamed …)` qualType stays, which is unmappable downstream.
        let json = r#"{"kind":"TranslationUnitDecl","inner":[
          {"kind":"RecordDecl","loc":{"file":"/h.h"},"tagUsed":"struct",
           "completeDefinition":true,"name":"Inj","inner":[
             {"kind":"RecordDecl","tagUsed":"struct","completeDefinition":true,
              "inner":[{"kind":"FieldDecl","name":"a","type":{"qualType":"int"}}]},
             {"kind":"FieldDecl","name":"",
              "type":{"qualType":"struct (unnamed struct at h.h:1:1)"}}
           ]}
        ]}"#;
        let u = parse_ast(json, "/h.h").unwrap();
        let outer = u.decls.iter().find_map(|d| match d {
            CDecl::Record { name, fields } if name == "Inj" => Some(fields),
            _ => None,
        });
        let fields = outer.expect("Inj present");
        assert!(
            fields[0].qual.contains("(unnamed"),
            "unnamed member stays unmappable"
        );
    }

    #[test]
    fn union_and_forward_decl_are_dropped() {
        let json = r#"{"kind":"TranslationUnitDecl","inner":[
          {"kind":"RecordDecl","loc":{"file":"/h.h"},"tagUsed":"union",
           "completeDefinition":true,"name":"U","inner":[]},
          {"kind":"RecordDecl","loc":{"line":2},"tagUsed":"struct","name":"Fwd"}
        ]}"#;
        let u = parse_ast(json, "/h.h").unwrap();
        // The forward-decl struct binds nothing; the named union is RECORDED (so
        // the emitter can NOTE it, never a silent drop) but not bound by value.
        assert_eq!(u.decls, vec![CDecl::Union { name: "U".into() }]);
    }
}
