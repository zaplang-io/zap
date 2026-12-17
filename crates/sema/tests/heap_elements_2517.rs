//! #2517: a `heap[T]` element must be orderable (the #2490 rule); anything
//! else is a located ZAP4024 in sema rather than an unlocated ZAP6001 from
//! lowering. An unsigned element has its own error (#2518). Host-only.

use zapc_sema::check_str;

fn heap_errors(body: &str) -> Vec<String> {
    let src = format!(
        "@derive(Ord)\nvalue struct P:\n    int64 x\n\nenum E:\n    A\n\ndef main():\n{body}\n    print(0)\n"
    );
    let (terrs, perrs, lerrs) = check_str(&src);
    assert!(lerrs.is_empty() && perrs.is_empty(), "{lerrs:?} {perrs:?}");
    terrs
        .into_iter()
        .filter(|e| {
            e.code.to_string() == "ZAP4024"
                && e.message.contains("a heap element must be orderable")
        })
        .map(|e| e.message)
        .collect()
}

#[test]
fn unorderable_or_unstorable_elements_are_rejected() {
    for (body, name) in [
        ("    auto h = heap[list[int64]]()", "heap[list[int64]]"),
        (
            "    auto h = heap[dict[str, int64]]()",
            "heap[dict[str, int64]]",
        ),
        (
            "    auto h = heap[Optional[int64]]()",
            "heap[Optional[int64]]",
        ),
        ("    auto h = heap[complex]()", "heap[complex]"),
        (
            "    auto h = heap[(int64, list[int64])]()",
            "heap[(int64, list[int64])]",
        ),
        (
            "    heap[list[int64]] h = heap[list[int64]]()",
            "heap[list[int64]]",
        ),
    ] {
        let e = heap_errors(body);
        assert!(e.iter().any(|m| m.contains(name)), "{body}: {e:?}");
    }
}

#[test]
fn orderable_elements_are_accepted() {
    for body in [
        "    auto h = heap[int64]()",
        "    auto h = heap[float64]()",
        "    auto h = heap[str]()",
        "    auto h = heap[bytes]()",
        "    auto h = heap[char]()",
        "    auto h = heap[bool]()",
        "    auto h = heap[E]()",
        "    auto h = heap[P]()",
        "    auto h = heap[(int64, str)]()",
    ] {
        assert!(
            heap_errors(body).is_empty(),
            "{body}: {:?}",
            heap_errors(body)
        );
    }
}
