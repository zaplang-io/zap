//! `@derive(Json)` (de)serialize of an `Optional[DateTime]` field (#2228,
//! follow-up to #1696 / #2230).
//!
//! #2230 taught the Optional-payload decode branch the shared element codec
//! (scalars, `bytes` base64, `list`, `dict`, nested derived struct, open enum),
//! but deliberately left two shapes as a `ZAP7003` reject:
//!   1. `Optional[DateTime]` — its wire form (epoch seconds vs ISO-8601) is
//!      chosen per field by a `@json(timestamp=...)` attribute the element codec
//!      (which sees only the element TYPE) cannot read.
//!   2. `Optional[Optional[T]]` — a nested Optional has no element form and no
//!      unambiguous JSON encoding (absent / null / `Some(None)` collapse).
//!
//! `Optional[DateTime]` was the dominant residual AWS-SDK blocker: the
//! aws-codegen whole-SDK compile gate reported ~276 clients still failing
//! `ZAP7003 unsupported Optional payload`, and **323 of 410** generated clients
//! carry at least one `Optional[DateTime]` field (nested `Optional[Optional[T]]`
//! occurs in **zero**). This suite pins that `Optional[DateTime]` — epoch and
//! iso8601 — now derives both directions, that mixing it with the #2230 shapes
//! does not regress them, and that the nested-Optional reject stays a clean
//! `ZAP7003` with its documented message (it is intentionally unsupported).
//!
//! The end-to-end JSON round-trip of these shapes (byte-identical encode,
//! present / absent / null decode, both wire forms) is pinned by the
//! `tests/golden/json.zap` merged fixture (case `json_derive_optional_datetime`).
//!
//! Host-only (no LLVM): `zap ir` runs the full driver front-end — including the
//! `@derive(Json)` prelude injection (#1596), comptime derive expansion and sema
//! method resolution — then lowering, and stops before codegen. A `ZAP7003`
//! comptime reject from the derive, or a mis-synthesized method, surfaces here
//! exactly as it does in the gate.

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
        "derive_json_2228-{tag}-{}-{:?}",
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

/// The derive accepts `src`: the front-end succeeds with no `ZAP7003`
/// ("cannot derive") and no mis-synthesized Optional-only / interface method
/// (`unwrap_or` / `is_some` / `to_json`) on a non-Optional receiver.
fn derive_compiles_clean(tag: &str, src: &str) {
    let (ok, log) = front_end(tag, src);

    assert!(
        !log.contains("ZAP7003"),
        "[{tag}] `@derive(Json)` should no longer refuse this shape (ZAP7003):\n{log}"
    );
    for needle in ["unwrap_or", "is_some", "to_json"] {
        assert!(
            !(log.contains("ZAP6001") && log.contains(needle)),
            "[{tag}] derive expansion synthesized a `{needle}` call on a \
             non-Optional receiver:\n{log}"
        );
    }
    assert!(
        ok,
        "[{tag}] `zap ir` should type-check this `@derive(Json)` shape:\n{log}"
    );
}

/// The derive refuses `src` with a `ZAP7003` whose generator message contains
/// `needle`. The reject must be a clean comptime error, not a crash.
fn derive_rejects_with(tag: &str, src: &str, needle: &str) {
    let (ok, log) = front_end(tag, src);
    assert!(
        !ok,
        "[{tag}] `zap ir` should reject this `@derive(Json)` shape, but it succeeded:\n{log}"
    );
    assert!(
        log.contains("ZAP7003"),
        "[{tag}] expected a ZAP7003 derive refusal:\n{log}"
    );
    assert!(
        log.contains(needle),
        "[{tag}] expected the generator message to contain `{needle}`:\n{log}"
    );
}

/// `Optional[DateTime]` with the default (epoch) wire form derives both
/// directions. The decode path reads the field by name and wraps the decoded
/// `DateTime` in `Some`; an absent key or JSON null stays `None`.
#[test]
fn optional_datetime_epoch_default() {
    derive_compiles_clean(
        "opt_dt_epoch",
        "@derive(Json)\n\
         struct S:\n\
         \x20   str name\n\
         \x20   Optional[DateTime] created\n\
         \n\
         def main():\n\
         \x20   auto dt = datetime.from_timestamp(1700000000)\n\
         \x20   auto s = S(\"x\", Optional.Some(dt))\n\
         \x20   print(s.to_json())\n\
         \x20   auto r = S.from_json(\"{\\\"name\\\":\\\"y\\\",\\\"created\\\":1700000000}\")\n\
         \x20   if r.created.is_some():\n\
         \x20       print(datetime.to_timestamp(r.created.unwrap()))\n\
         \x20   auto e = S.from_json(\"{\\\"name\\\":\\\"z\\\"}\")\n\
         \x20   if e.created.is_none():\n\
         \x20       print(\"none\")\n",
    );
}

/// `Optional[DateTime]` carrying `@json(timestamp="iso8601")` derives both
/// directions, encoding/decoding the ISO-8601 string form rather than epoch.
#[test]
fn optional_datetime_iso8601_attr() {
    derive_compiles_clean(
        "opt_dt_iso",
        "@derive(Json)\n\
         struct S:\n\
         \x20   @json(timestamp=\"iso8601\")\n\
         \x20   Optional[DateTime] seen\n\
         \n\
         def main():\n\
         \x20   auto dt = datetime.from_timestamp(1700000000)\n\
         \x20   auto s = S(Optional.Some(dt))\n\
         \x20   print(s.to_json())\n\
         \x20   auto r = S.from_json(\"{\\\"seen\\\":\\\"2023-11-14T22:13:20\\\"}\")\n\
         \x20   if r.seen.is_some():\n\
         \x20       print(datetime.to_timestamp(r.seen.unwrap()))\n",
    );
}

/// A required (non-Optional) `DateTime` sibling of an `Optional[DateTime]` must
/// keep using the top-level DateTime arm — the Optional-DateTime branch must not
/// disturb it (regression guard for the json_aws_timestamp path).
#[test]
fn required_and_optional_datetime_together() {
    derive_compiles_clean(
        "req_opt_dt",
        "@derive(Json)\n\
         struct S:\n\
         \x20   DateTime at\n\
         \x20   Optional[DateTime] created\n\
         \x20   @json(timestamp=\"iso8601\")\n\
         \x20   Optional[DateTime] seen\n\
         \n\
         def main():\n\
         \x20   auto dt = datetime.from_timestamp(1700000000)\n\
         \x20   auto s = S(dt, Optional.Some(dt), Optional.Some(dt))\n\
         \x20   auto r = S.from_json(s.to_json())\n\
         \x20   print(datetime.to_timestamp(r.at))\n",
    );
}

/// An `Optional[DateTime]` mixed with the #2230 Optional payloads (scalar, list,
/// dict, bytes, nested derived struct, open enum) in one struct — the DateTime
/// branch must coexist with the shared element codec, no shape regressing.
#[test]
fn optional_datetime_mixed_with_2230_shapes() {
    derive_compiles_clean(
        "opt_dt_mixed",
        "@derive(Json)\n\
         @json(open)\n\
         enum Status:\n\
         \x20   Active\n\
         \x20   Unknown(str v)\n\
         \n\
         @derive(Json)\n\
         struct Tag:\n\
         \x20   str k\n\
         \x20   str v\n\
         \n\
         @derive(Json)\n\
         struct Resource:\n\
         \x20   str name\n\
         \x20   Optional[DateTime] created\n\
         \x20   Optional[int64] size\n\
         \x20   Optional[bytes] blob\n\
         \x20   Optional[list[str]] zones\n\
         \x20   Optional[dict[str, str]] meta\n\
         \x20   Optional[Tag] primary\n\
         \x20   Optional[Status] status\n\
         \n\
         def main():\n\
         \x20   auto r = Resource.from_json(\"{\\\"name\\\":\\\"r\\\",\\\"created\\\":1700000000}\")\n\
         \x20   print(r.name)\n\
         \x20   if r.created.is_some():\n\
         \x20       print(datetime.to_timestamp(r.created.unwrap()))\n",
    );
}

/// An AWS-flavored timestamp-heavy struct (the shape that dominates the gate):
/// several `Optional[DateTime]` fields next to required scalars. Pulled from the
/// `acm_pca` / `accessanalyzer` client pattern that red-gated with ZAP7003.
#[test]
fn aws_timestamp_heavy_struct() {
    derive_compiles_clean(
        "aws_ts_heavy",
        "@derive(Json)\n\
         struct CertificateAuthority:\n\
         \x20   Optional[str] arn\n\
         \x20   Optional[DateTime] createdAt\n\
         \x20   Optional[DateTime] lastStateChangeAt\n\
         \x20   Optional[DateTime] notBefore\n\
         \x20   Optional[DateTime] notAfter\n\
         \x20   Optional[int64] serial\n\
         \n\
         def main():\n\
         \x20   auto c = CertificateAuthority.from_json(\"{\\\"arn\\\":\\\"a\\\",\\\"createdAt\\\":1700000000}\")\n\
         \x20   if c.createdAt.is_some():\n\
         \x20       print(datetime.to_timestamp(c.createdAt.unwrap()))\n\
         \x20   if c.notAfter.is_none():\n\
         \x20       print(\"no-expiry\")\n",
    );
}

/// `Optional[Optional[T]]` stays a deliberate `ZAP7003` reject: a nested Optional
/// has no element form and no unambiguous JSON encoding. The message names the
/// shape so the reject is self-documenting. This shape occurs in no generated AWS
/// client; the test pins the reject so a future change makes it a conscious one.
#[test]
fn nested_optional_optional_is_rejected() {
    derive_rejects_with(
        "nested_opt",
        "@derive(Json)\n\
         struct N:\n\
         \x20   Optional[Optional[int64]] x\n\
         \n\
         def main():\n\
         \x20   auto n = N.from_json(\"{}\")\n\
         \x20   if n.x.is_none():\n\
         \x20       print(\"none\")\n",
        "nested Optional[Optional[T]]",
    );
}
