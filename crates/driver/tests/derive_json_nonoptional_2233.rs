//! `@derive(Json)` expansion must never apply an `Optional`-only method
//! (`unwrap_or` / `is_some` / `unwrap`) or an interface method (`to_json`) to a
//! value whose static type is non-`Optional` (#2233).
//!
//! The aws-codegen whole-SDK compile gate reported six generated clients failing
//! with spanless `ZAP6001`s — `str`/`list` "has no method `unwrap_or`", "no method
//! `is_some`", "no method `to_json`" — where the offending call is synthesized by
//! the derive expansion, not written in the source. That is a distinct symptom
//! from #2228 (there the derive *refuses* with `ZAP7003`; here it would *proceed*
//! and emit type-incorrect code).
//!
//! On the current library derive (`crates/syntax/src/json_derive.zap`) the
//! `is_some()` / `unwrap()` calls are confined to the `optional` field branch, and
//! `to_json()` is reached only for a nested derived member, so no such mis-applied
//! method can be synthesized — this suite is the walled garden that keeps it that
//! way. Each case is a shape pulled from the six faulting clients (`str`, `list`,
//! `dict`, nested derived struct, open enum, and `Optional[list]`/`Optional[dict]`
//! payloads) plus the three verbatim `@derive(Json)` structs of
//! `aws-codegen`'s `personalize_runtime` (the issue's static clincher).
//!
//! Host-only (no LLVM): `zap ir` runs the full driver front-end — including the
//! `@derive(Json)` prelude injection (#1596), comptime expansion and sema method
//! resolution — then lowering, and stops before codegen. A synthesized
//! `.unwrap_or` on a non-`Optional` receiver surfaces as a `ZAP6001` here, exactly
//! as it did in the gate; the end-to-end JSON round-trip behavior of these shapes
//! is pinned separately by the `tests/golden/json.zap` merged fixture.

use std::io::Write;
use std::path::PathBuf;
use std::process::Command;

fn zap() -> Command {
    Command::new(env!("CARGO_BIN_EXE_zap"))
}

/// Write `src` to a fresh, unique scratch file and run `zap ir` on it (front-end
/// + lowering, no LLVM). Returns the captured (success, combined stderr+stdout).
fn front_end(tag: &str, src: &str) -> (bool, String) {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "derive_json_2233-{tag}-{}-{:?}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join(format!("{tag}.zap"));
    std::fs::File::create(&file)
        .unwrap()
        .write_all(src.as_bytes())
        .unwrap();

    let out = zap().arg("ir").arg(&file).output().unwrap();
    let mut combined = String::from_utf8_lossy(&out.stderr).into_owned();
    combined.push_str(&String::from_utf8_lossy(&out.stdout));
    (out.status.success(), combined)
}

/// The derive accepts `src` and its expansion type-checks: the front-end
/// succeeds, and in particular never synthesizes an `Optional`-only method
/// (`unwrap_or` / `is_some`) or `to_json` on a non-`Optional` receiver (#2233).
fn derive_compiles_clean(tag: &str, src: &str) {
    let (ok, log) = front_end(tag, src);

    // The exact regression: a spanless ZAP6001 for an Optional-only / interface
    // method applied by the expansion to the wrong receiver.
    for needle in ["unwrap_or", "is_some", "to_json"] {
        assert!(
            !(log.contains("ZAP6001") && log.contains(needle)),
            "[{tag}] derive expansion synthesized a `{needle}` call on a \
             non-Optional receiver (#2233 regression):\n{log}"
        );
    }
    assert!(
        !log.contains("ZAP6001"),
        "[{tag}] unexpected ZAP6001 from `@derive(Json)` expansion:\n{log}"
    );
    assert!(
        ok,
        "[{tag}] `zap ir` should type-check this `@derive(Json)` shape:\n{log}"
    );
}

/// The issue's suspected minimal shape: a REQUIRED scalar next to an `Optional`
/// scalar. Decode of the required `name` must not route through the Optional
/// branch (`.unwrap_or` / `.is_some`) — it is already a `str`.
#[test]
fn required_scalar_beside_optional_scalar() {
    derive_compiles_clean(
        "required_scalar",
        "@derive(Json)\n\
         struct S:\n\
         \x20   str name\n\
         \x20   Optional[str] note\n\
         \n\
         def main():\n\
         \x20   auto s = S(\"x\", Optional.Some(\"n\"))\n\
         \x20   print(s.to_json())\n\
         \x20   auto r = S.from_json(\"{\\\"name\\\":\\\"y\\\"}\")\n\
         \x20   print(r.name)\n",
    );
}

/// `application_insights` / `interconnect`: `str has no method 'unwrap_or'`. A
/// plain required `str` member must encode/decode as a scalar, never `.unwrap_or`.
#[test]
fn required_str_member_is_not_unwrapped() {
    derive_compiles_clean(
        "required_str",
        "@derive(Json)\n\
         struct Msg:\n\
         \x20   str body\n\
         \x20   int64 code\n\
         \n\
         def main():\n\
         \x20   print(Msg(\"hi\", 200).to_json())\n\
         \x20   print(Msg.from_json(\"{\\\"body\\\":\\\"hi\\\",\\\"code\\\":200}\").body)\n",
    );
}

/// `personalize_runtime`: `list has no method 'unwrap_or'`. A non-`Optional`
/// `list` member recurses through the element codec, never `.unwrap_or`.
#[test]
fn required_list_member_is_not_unwrapped() {
    derive_compiles_clean(
        "required_list",
        "@derive(Json)\n\
         struct L:\n\
         \x20   str id\n\
         \x20   list[str] tags\n\
         \n\
         def main():\n\
         \x20   print(L(\"x\", [\"a\", \"b\"]).to_json())\n\
         \x20   print(L.from_json(\"{\\\"id\\\":\\\"y\\\",\\\"tags\\\":[\\\"c\\\"]}\").id)\n",
    );
}

/// A non-`Optional` `dict` member — the map counterpart of the `list` case.
#[test]
fn required_dict_member_is_not_unwrapped() {
    derive_compiles_clean(
        "required_dict",
        "@derive(Json)\n\
         struct D:\n\
         \x20   str id\n\
         \x20   dict[str, int64] counts\n\
         \n\
         def main():\n\
         \x20   print(D(\"x\", {\"n\": 1}).to_json())\n\
         \x20   print(D.from_json(\"{\\\"id\\\":\\\"y\\\",\\\"counts\\\":{\\\"m\\\":2}}\").id)\n",
    );
}

/// `partnercentral_revenue_measurement`: `no method 'is_some'`. An `Optional`
/// payload that is itself a `list` / `dict` (the #1696 / #2228 fix area, and the
/// most likely source of the stale image's `list.unwrap_or`) must decode through
/// the shared element codec without `.is_some`/`.unwrap_or` on the inner value.
#[test]
fn optional_collection_payloads() {
    derive_compiles_clean(
        "optional_collections",
        "@derive(Json)\n\
         struct Resp:\n\
         \x20   Optional[list[str]] actionList\n\
         \x20   Optional[dict[str, str]] metadata\n\
         \n\
         def main():\n\
         \x20   auto r = Resp.from_json(\"{\\\"actionList\\\":[\\\"a\\\"]}\")\n\
         \x20   print(r.actionList.unwrap_or([]))\n",
    );
}

/// `glacier` / `logs`: `no method 'to_json'`. A nested *derived* struct member is
/// the one receiver that legitimately carries `to_json`; a non-derived scalar
/// sibling in the same struct must not be routed to `to_json`.
#[test]
fn nested_derived_struct_member() {
    derive_compiles_clean(
        "nested_struct",
        "@derive(Json)\n\
         struct Inner:\n\
         \x20   str kind\n\
         \x20   Optional[int64] count\n\
         \n\
         @derive(Json)\n\
         struct Outer:\n\
         \x20   str id\n\
         \x20   Inner inner\n\
         \x20   list[Inner] items\n\
         \x20   Optional[Inner] maybe\n\
         \n\
         def main():\n\
         \x20   auto o = Outer(\"x\", Inner(\"k\", Optional.Some(1)), [Inner(\"a\", Optional.None)], Optional.None)\n\
         \x20   print(o.to_json())\n\
         \x20   print(Outer.from_json(o.to_json()).id)\n",
    );
}

/// An AWS open string enum (`@json(open)`) as a non-`Optional` struct member:
/// the enum encode/decode path must not borrow the Optional-field machinery.
#[test]
fn open_enum_member() {
    derive_compiles_clean(
        "open_enum",
        "@derive(Json)\n\
         @json(open)\n\
         enum Status:\n\
         \x20   Active\n\
         \x20   Inactive\n\
         \x20   Unknown(str value)\n\
         \n\
         @derive(Json)\n\
         struct Rec:\n\
         \x20   str id\n\
         \x20   Status status\n\
         \n\
         def main():\n\
         \x20   print(Rec(\"x\", Status.Active).to_json())\n\
         \x20   print(Rec.from_json(\"{\\\"id\\\":\\\"y\\\",\\\"status\\\":\\\"Live\\\"}\").id)\n",
    );
}

/// The issue's static clincher, verbatim: the three `@derive(Json)` structs of
/// `aws-codegen`'s `personalize_runtime` client (all `Optional`-scalar members).
/// None has a `list` field, so the gate's `list has no method 'unwrap_or'` could
/// only have come from the expansion — and must not, here.
#[test]
fn personalize_runtime_verbatim_structs() {
    derive_compiles_clean(
        "personalize_runtime",
        "@derive(Json)\n\
         struct InvalidInputException:\n\
         \x20   Optional[str] message\n\
         \n\
         @derive(Json)\n\
         struct PredictedAction:\n\
         \x20   Optional[str] actionId\n\
         \x20   Optional[float64] score\n\
         \n\
         @derive(Json)\n\
         struct ResourceNotFoundException:\n\
         \x20   Optional[str] message\n\
         \n\
         def main():\n\
         \x20   auto p = PredictedAction(Optional.Some(\"a\"), Optional.Some(1.0))\n\
         \x20   print(p.to_json())\n\
         \x20   auto r = PredictedAction.from_json(\"{\\\"actionId\\\":\\\"a\\\",\\\"score\\\":2.0}\")\n\
         \x20   auto e = InvalidInputException.from_json(\"{\\\"message\\\":\\\"boom\\\"}\")\n\
         \x20   auto n = ResourceNotFoundException.from_json(\"{}\")\n\
         \x20   print(r.actionId.unwrap_or(\"none\"))\n",
    );
}
