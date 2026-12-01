//! `@derive(Json)` encode of a nested derived member must not depend on that
//! member's `to_json` method being anchored (#2233).
//!
//! The encode element codec (`crates/syntax/src/json_derive.zap`
//! `__json_enc_elem[E]`) used to recurse into a nested derived struct/enum via
//! the instance method `x.to_json()`. That resolves only when `E`'s
//! `__JsonDeriveEncode` method is already instantiated by some reachable
//! `.to_json()` call. But a derived struct's OWN generated `to_json` is lowered
//! whenever the struct is a reachable top-level item — even if nothing calls it —
//! and lowering that body monomorphizes `__json_enc_elem[<field type>]`. When a
//! field was another derived struct/enum whose method was unanchored, the arm's
//! `x.to_json()` failed method resolution with a spanless
//! `error[ZAP6001]: no method 'to_json' on that value`. Decode never had this
//! problem — it recurses through the free generator `__derive_json_from[E]`.
//!
//! The derive now recurses through the free generator `__derive_json_to[E]`
//! (byte-identical to the method, symmetric with decode), so a nested derived
//! member encodes with no method-anchoring dependency.
//!
//! The aws-codegen whole-SDK gate compiles each client IN PLACE as the root
//! module (`zap zenv create` + `zap ir src/<svc>.zap`), which lowers every
//! derived `to_json`, used or not — so `glacier` and `logs` (which carry a nested
//! derived member they never serialize directly) tripped it. These cases
//! reproduce that shape self-contained: each is compiled by `zap ir` AS THE ROOT
//! MODULE (exactly the gate's invocation), and each leaves the outer `to_json`
//! deliberately UNCALLED so the method-anchoring path is the one under test.
//! Host-only (no LLVM); the byte-identical wire output of the used path is pinned
//! by `tests/golden/json.zap`.

use std::io::Write;
use std::path::PathBuf;
use std::process::Command;

fn zap() -> Command {
    Command::new(env!("CARGO_BIN_EXE_zap"))
}

/// Write `src` to a fresh scratch file and run `zap ir` on it — the front-end +
/// lowering pipeline, compiling the file AS THE ROOT MODULE (the gate's method).
fn front_end(tag: &str, src: &str) -> (bool, String) {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "derive_json_encode_2233-{tag}-{}-{:?}",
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

/// `src` compiles as a root module with no derive-synthesized `to_json`
/// resolution failure. In particular the encode element codec never fails to
/// resolve `.to_json()` on a nested derived member (#2233).
fn derive_root_compiles_clean(tag: &str, src: &str) {
    let (ok, log) = front_end(tag, src);
    assert!(
        !(log.contains("ZAP6001") && log.contains("to_json")),
        "[{tag}] encode element codec failed to resolve `to_json` on a nested \
         derived member (#2233 regression):\n{log}"
    );
    assert!(
        !log.contains("ZAP6001"),
        "[{tag}] unexpected ZAP6001 compiling the derive as root:\n{log}"
    );
    assert!(
        ok,
        "[{tag}] `zap ir` should type-check + lower this `@derive(Json)` module \
         as root:\n{log}"
    );
}

/// The minimal trigger: a derived struct (`Owner`) whose `to_json` is lowered as
/// a root item but never called, carrying a nested derived struct (`Grantee`)
/// that itself carries a derived enum (`Type`). Encoding `Grantee` recurses into
/// `Type` through the element codec, whose method call used to go unresolved.
#[test]
fn nested_enum_two_levels_unused_to_json() {
    derive_root_compiles_clean(
        "nested_enum_2lvl",
        "@derive(Json)\n\
         enum Type:\n\
         \x20   CanonicalUser\n\
         \x20   Unknown(str value)\n\
         \n\
         @derive(Json)\n\
         struct Grantee:\n\
         \x20   Type Type\n\
         \n\
         @derive(Json)\n\
         struct Owner:\n\
         \x20   Grantee grantee\n\
         \n\
         def main():\n\
         \x20   print(\"ok\")\n",
    );
}

/// The nested derived member reached only through `Optional[list[...]]` — the
/// glacier `S3Location.AccessControlList : Optional[list[Grant]]` shape.
#[test]
fn optional_list_of_struct_with_enum_unused() {
    derive_root_compiles_clean(
        "opt_list_struct_enum",
        "@derive(Json)\n\
         @json(open)\n\
         enum Type:\n\
         \x20   CanonicalUser\n\
         \x20   Unknown(str value)\n\
         \n\
         @derive(Json)\n\
         struct Grantee:\n\
         \x20   Type Type\n\
         \x20   Optional[str] DisplayName\n\
         \n\
         @derive(Json)\n\
         struct S3Location:\n\
         \x20   Optional[list[Grantee]] grants\n\
         \n\
         def main():\n\
         \x20   print(\"ok\")\n",
    );
}

/// The full glacier-style chain: JobParameters -> OutputLocation -> S3Location ->
/// list[Grant] -> Grantee -> Type(enum), with the kind of free `<shape>_to_json`
/// helpers the generator emits. Reproduces glacier/logs self-contained.
#[test]
fn glacier_style_nested_chain() {
    derive_root_compiles_clean(
        "glacier_chain",
        "@derive(Json)\n\
         @json(open)\n\
         enum Type:\n\
         \x20   CanonicalUser\n\
         \x20   Group\n\
         \x20   Unknown(str value)\n\
         \n\
         @derive(Json)\n\
         struct Grantee:\n\
         \x20   Type Type\n\
         \x20   Optional[str] DisplayName\n\
         \n\
         @derive(Json)\n\
         struct Grant:\n\
         \x20   Optional[Grantee] Grantee\n\
         \n\
         @derive(Json)\n\
         struct S3Location:\n\
         \x20   Optional[list[Grant]] AccessControlList\n\
         \n\
         @derive(Json)\n\
         struct OutputLocation:\n\
         \x20   Optional[S3Location] S3\n\
         \n\
         @derive(Json)\n\
         struct JobParameters:\n\
         \x20   Optional[OutputLocation] OutputLocation\n\
         \n\
         def output_location_to_json(OutputLocation v) -> str:\n\
         \x20   list[str] parts = []\n\
         \x20   if v.S3.is_some():\n\
         \x20       auto s3 = v.S3.unwrap()\n\
         \x20       parts.append(s3.to_json())\n\
         \x20   return \"{\" + \",\".join(parts) + \"}\"\n\
         \n\
         def main():\n\
         \x20   print(\"ok\")\n",
    );
}

/// Positive control: the SAME nesting where the top `to_json` IS called (and a
/// full encode/decode round-trip runs). This path compiled even before the fix
/// (the method gets anchored by the direct call); it must keep compiling,
/// proving the free-generator recursion is a drop-in for the used path too. (The
/// enum field is named `kind`, not `Type`, only to avoid the unrelated
/// field-name-equals-type-name constructor collision; the unused cases above
/// keep the literal `Type Type` glacier spelling since they never construct it.)
#[test]
fn nested_enum_used_round_trip_still_compiles() {
    derive_root_compiles_clean(
        "nested_enum_used",
        "@derive(Json)\n\
         @json(open)\n\
         enum Kind:\n\
         \x20   CanonicalUser\n\
         \x20   Unknown(str value)\n\
         \n\
         @derive(Json)\n\
         struct Grantee:\n\
         \x20   Kind kind\n\
         \x20   Optional[str] DisplayName\n\
         \n\
         @derive(Json)\n\
         struct Owner:\n\
         \x20   Grantee grantee\n\
         \x20   Optional[list[Grantee]] others\n\
         \n\
         def main():\n\
         \x20   auto o = Owner(Grantee(Kind.CanonicalUser, Optional.Some(\"a\")), Optional.None)\n\
         \x20   print(o.to_json())\n\
         \x20   auto r = Owner.from_json(o.to_json())\n\
         \x20   print(r.grantee.DisplayName.unwrap_or(\"none\"))\n",
    );
}
