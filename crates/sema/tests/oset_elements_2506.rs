//! #2506: `oset[T]` takes any hashable element in sema as in lowering — a
//! float (it was a ZAP4024 "not supported yet"), and a bare `T` member of an
//! `oset[Optional[T]]` (it was a ZAP4024 "element has type int"). A wrong
//! member type is still a located ZAP4024. Host-only.

use zapc_sema::check_str;

fn errors(src: &str) -> Vec<(String, String)> {
    let (terrs, perrs, lerrs) = check_str(src);
    assert!(lerrs.is_empty() && perrs.is_empty(), "{lerrs:?} {perrs:?}");
    terrs
        .into_iter()
        .map(|e| (e.code.to_string(), e.message))
        .collect()
}

#[track_caller]
fn assert_ok(src: &str) {
    let e = errors(src);
    assert!(e.is_empty(), "expected no errors, got {e:?}");
}

#[test]
fn float_elements_are_accepted() {
    assert_ok("def main():\n    oset[float64] f = oset[float64]([1.5])\n    f.add(2.5)\n    print(f.contains(1.5), f.get(0))\n");
}

#[test]
fn optional_elements_take_bare_members_and_none() {
    assert_ok(
        "def main():\n    oset[Optional[int64]] q = oset[Optional[int64]]()\n    q.add(None)\n    \
         q.add(1)\n    print(q.contains(1), q.contains(None), 1 in q, None in q)\n",
    );
}

#[test]
fn struct_and_tuple_elements_are_accepted() {
    assert_ok(
        "@derive(Hash, Eq)\nstruct P:\n    int64 x\n\ndef main():\n    oset[P] o = oset[P]()\n    \
         o.add(P(1))\n    oset[(int64, str)] t = oset[(int64, str)]()\n    t.add((1, \"a\"))\n    \
         P p = o.get(0)\n    (int64, str) u = t.get(0)\n    print(p.x, u[1])\n",
    );
}

#[test]
fn a_wrong_member_type_is_still_rejected() {
    let e = errors("def main():\n    oset[int64] o = oset[int64]()\n    o.add(\"x\")\n");
    assert!(
        e.iter()
            .any(|(c, m)| c == "ZAP4024" && m.contains("oset[int64] element has type str")),
        "{e:?}"
    );
}
