//! A user type may be named after a built-in alias or a prelude type without its
//! methods silently binding to the built-in (#2258).
//!
//! Two name collisions red-gated 13 generated AWS clients once #2255 cleared the
//! decode bucket — all surfaced as spanless `ZAP6001` from an in-place-ROOT
//! compile (a trivial-consumer `import` prunes the offending unreached code and
//! hides them):
//!
//!   1. A user type named **`Type`** (common: a `@json(open) enum Type`) resolved
//!      to the built-in `type()` **handle** (`$type`, #1730) in both sema type
//!      resolution and IR lowering, so a `Type`-typed value's method dispatch
//!      mangled to `$type__m` and missed the real `Type__m`
//!      (`no method 'to_json'` / `str has no method 'is_some'`).
//!   2. A user **`struct Namespace`** collided with the prelude argparse
//!      `Namespace`: the whole prelude is injected whenever a program references
//!      any prelude surface (e.g. `DateTime`), and the kept argparse
//!      `ArgumentParser` reads `Namespace`'s internal `_vals`/`_present`/`_help`/
//!      `_lists` fields — bound to the user's unrelated `Namespace` at lowering
//!      (`no field '_vals'`). The fix drops a shadowed prelude type AND every
//!      prelude item that transitively depends on it (here the argparse cluster),
//!      so a program that reuses the name compiles.
//!
//! Host-only (no LLVM): `zap ir` runs the full front-end + lowering, where these
//! collisions surfaced. The `@json(open) enum Type` round-trip is additionally
//! pinned end-to-end by the `tests/golden/json.zap` fixture under the CI LLVM
//! matrix.

use std::io::Write;
use std::path::PathBuf;
use std::process::Command;

fn zap() -> Command {
    Command::new(env!("CARGO_BIN_EXE_zap"))
}

fn front_end(tag: &str, src: &str) -> (bool, String) {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "collide-{tag}-{}-{:?}",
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

fn compiles_clean(tag: &str, src: &str) {
    let (ok, log) = front_end(tag, src);
    assert!(
        !log.contains("ZAP6001"),
        "[{tag}] a user type named after a built-in/prelude type must not \
         misresolve (ZAP6001):\n{log}"
    );
    assert!(ok, "[{tag}] `zap ir` should accept this program:\n{log}");
}

/// A `@json(open) enum Type` whose derived `to_json` is called (via the method
/// form) from an unreached-from-`main` function — the exact in-place-ROOT shape of
/// schemas / accessanalyzer. Before the fix the receiver resolved to the `$type`
/// handle and the call mangled to `$type__to_json`.
#[test]
fn open_enum_named_type_derives_and_dispatches() {
    compiles_clean(
        "enum_type",
        "@derive(Json)\n\
         @json(open)\n\
         enum Type:\n\
         \x20   OpenApi3\n\
         \x20   Unknown(str value)\n\
         \n\
         def encode(Type t) -> str:\n\
         \x20   return t.to_json()\n\
         \n\
         def main():\n\
         \x20   print(0)\n",
    );
}

/// The same collision for a `struct Type` (the handle alias shadowed any user
/// `Type`, struct or enum).
#[test]
fn struct_named_type_dispatches() {
    compiles_clean(
        "struct_type",
        "@derive(Json)\n\
         struct Type:\n\
         \x20   Optional[str] name\n\
         \n\
         def encode(Type t) -> str:\n\
         \x20   return t.to_json()\n\
         \n\
         def main():\n\
         \x20   print(0)\n",
    );
}

/// A `Type`-typed field inside a `@derive(Json)` struct, mixed with a collection —
/// the AWS shape (`schemas` `input.Type`). Decodes/encodes through the user enum.
#[test]
fn type_named_enum_as_struct_field() {
    compiles_clean(
        "type_field",
        "@derive(Json)\n\
         @json(open)\n\
         enum Type:\n\
         \x20   A\n\
         \x20   Unknown(str value)\n\
         \n\
         @derive(Json)\n\
         struct Rec:\n\
         \x20   Type kind\n\
         \x20   Optional[Type] maybe\n\
         \n\
         def main():\n\
         \x20   auto r = Rec.from_json(\"{\\\"kind\\\":\\\"A\\\"}\")\n\
         \x20   print(r.kind.to_json())\n",
    );
}

/// The `type()` handle still works when the program does NOT declare its own
/// `Type` — the built-in alias is unchanged for everyone else.
#[test]
fn type_handle_still_resolves_without_user_type() {
    compiles_clean(
        "handle",
        "def describe(Type h) -> str:\n\
         \x20   return h.name\n\
         \n\
         def main():\n\
         \x20   auto t = type(5)\n\
         \x20   print(t.name)\n\
         \x20   print(describe(type(\"x\")))\n",
    );
}

/// A user `struct Namespace` coexists with a program that pulls in the prelude
/// (via `DateTime`): the prelude argparse `Namespace`/`ArgumentParser` cluster is
/// dropped rather than binding its `_vals`/`_present` field reads to the user type.
#[test]
fn user_struct_namespace_with_prelude() {
    compiles_clean(
        "ns",
        "@derive(Json)\n\
         struct Namespace:\n\
         \x20   str name\n\
         \x20   Optional[str] arn\n\
         \n\
         @derive(Json)\n\
         struct Rec:\n\
         \x20   DateTime at\n\
         \x20   Optional[Namespace] ns\n\
         \n\
         def main():\n\
         \x20   auto dt = datetime.from_timestamp(1700000000)\n\
         \x20   auto r = Rec(at=dt, ns=Optional.Some(Namespace(name=\"n\", arn=Optional.None)))\n\
         \x20   print(r.to_json())\n",
    );
}

/// argparse itself still works when the program does NOT shadow `Namespace` — the
/// cluster is dropped only when a collision forces it (empty shadow set → no-op).
#[test]
fn argparse_unaffected_without_collision() {
    compiles_clean(
        "argparse_ok",
        "def main():\n\
         \x20   argparse.add_flag(\"verbose\")\n\
         \x20   argparse.parse([\"prog\", \"--verbose\"])\n\
         \x20   if argparse.get_flag(\"verbose\"):\n\
         \x20       print(\"on\")\n",
    );
}
