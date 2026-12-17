//! #2518: an unsigned integer is not yet a collection element (the element
//! word reads back as a signed `int64`, a #552 follow-up); sema reports a
//! located ZAP4024 at the annotation, display or constructor, as for a
//! `bigint` element, instead of an unlocated ZAP6001 from lowering. An
//! unsigned *field* of a struct / tuple / `Optional` element is fine.
//! Host-only.

use zapc_sema::check_str;

fn unsigned_errors(body: &str) -> Vec<String> {
    let src = format!("def main():\n{body}\n    print(0)\n");
    let (terrs, perrs, lerrs) = check_str(&src);
    assert!(lerrs.is_empty() && perrs.is_empty(), "{lerrs:?} {perrs:?}");
    terrs
        .into_iter()
        .filter(|e| {
            e.code.to_string() == "ZAP4024"
                && e.message
                    .contains("is not supported as a collection element yet")
        })
        .map(|e| e.message)
        .collect()
}

#[test]
fn unsigned_elements_keys_and_values_are_rejected() {
    for (body, t) in [
        ("    list[uint8] a = []", "uint8"),
        ("    list[uint16] a = []", "uint16"),
        ("    list[uint32] a = []", "uint32"),
        ("    list[uint64] a = []", "uint64"),
        ("    list[usize] a = []", "usize"),
        ("    dict[str, uint64] b = {}", "uint64"),
        ("    dict[uint8, str] b = {}", "uint8"),
        ("    auto c = heap[uint8]()", "uint8"),
        ("    auto c = set[uint16]()", "uint16"),
        ("    auto c = oset[uint8]()", "uint8"),
        ("    auto c = deque[uint8]()", "uint8"),
        ("    auto c = channel[uint32](1)", "uint32"),
        ("    auto c = dict[str, uint32]()", "uint32"),
        ("    list[list[uint8]] n = []", "uint8"),
        ("    uint8 u = 1\n    auto l = [u]", "uint8"),
    ] {
        let e = unsigned_errors(body);
        assert!(e.iter().any(|m| m.starts_with(t)), "{body}: {e:?}");
    }
}

#[test]
fn unsigned_fields_of_an_element_are_fine() {
    for body in [
        "    list[(uint8, int64)] a = []",
        "    list[Optional[uint8]] a = []",
        "    list[int64] a = []",
        "    uint64 x = 1\n    print(x)",
    ] {
        assert!(
            unsigned_errors(body).is_empty(),
            "{body}: {:?}",
            unsigned_errors(body)
        );
    }
}

#[test]
fn a_comptime_for_body_is_exempt() {
    // A `comptime for` over reflected fields holds branches that only
    // instantiate for a matching field type (the bundled `serde` decodes a
    // `list[uint64]` field this way), so the element checks skip its body.
    let src = "struct S:\n    int64 a\n\ndef f(S s):\n    comptime for f in reflect.type_info(S).fields:\n        \
               list[uint64] xs = []\n        auto h = heap[list[int64]]()\n        set[list[int64]] k = set[list[int64]]()\n\n\
               def main():\n    print(0)\n";
    let (module, perrs, lerrs) = zapc_syntax::parser::parse_str(src);
    assert!(lerrs.is_empty() && perrs.is_empty(), "{lerrs:?} {perrs:?}");
    let (errs, _) = zapc_sema::analyze(&module);
    assert!(
        !errs.iter().any(|e| e.code.to_string() == "ZAP4024"),
        "{errs:?}"
    );
}
