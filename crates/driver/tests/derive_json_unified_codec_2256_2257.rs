//! `@derive(Json)` single, type-driven codec (#2256 / #2257).
//!
//! The derive now routes every field type through ONE recursive codec
//! (`__json_enc` / `__json_dec` in `crates/syntax/src/json_derive.zap`) instead of
//! three parallel dispatchers each with its own hardcoded type set. `Optional` is
//! transparent — it unwraps and recurses on the payload — so every type the codec
//! supports is supported under `Optional` / `list` / `dict` with no separate
//! allowlist to keep in sync. Two gaps that fell out of that unification:
//!
//!   * #2256 (SILENT, 38 live AWS sites): a `DateTime` under a collection
//!     (`list[DateTime]`, `dict[str, DateTime]`, `Optional[list[DateTime]]`) used to
//!     fall to the element codec's `else` and (de)serialize as a 9-field object
//!     `{"year":..,...}`, not the epoch number a direct `DateTime` field emits. It
//!     now goes through the codec's `DateTime` arm (epoch default — there is no
//!     per-field `@json(timestamp=…)` attribute under a collection), identical to a
//!     bare `DateTime` field.
//!   * #2257 (LATENT, 0 live uses, LOUD): narrow / unsigned integers
//!     (`int8/16/32`, `uint8/16/32/64`) and `float32` under `Optional` used to hit
//!     `ZAP6001 reflect.construct … #1454`; they now (de)serialize as JSON numbers.
//!
//! `set[...]` and `tuple[...]` have no JSON mapping and stay hard rejects (set is
//! not reflectable — a clean `ZAP7003`; a tuple field fails to compile, a core
//! tuple-type-arg monomorphization limit, not a silent mis-encode). A nested
//! `Optional[Optional[T]]` stays the clean, self-describing reject.
//!
//! The end-to-end byte-identical round-trip of the accepted shapes is pinned by the
//! `tests/golden/json.zap` merged fixture (cases `json_derive_datetime_in_collection`
//! and `json_derive_narrow_numbers`) under the CI LLVM-18 matrix. Host-only here
//! (no LLVM): `zap ir` runs the full front-end — `@derive(Json)` injection (#1596),
//! comptime derive expansion, and sema method resolution — then lowering, and stops
//! before codegen, so a `ZAP7003`/`ZAP6001` reject or a mis-synthesized method
//! surfaces exactly as it does in the gate.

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
        "derive_json_unified-{tag}-{}-{:?}",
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
/// ("cannot derive"), no `ZAP6001` `reflect.construct` failure, and no
/// mis-synthesized Optional-only / interface method on a non-Optional receiver
/// (#2233).
fn derive_compiles_clean(tag: &str, src: &str) {
    let (ok, log) = front_end(tag, src);
    assert!(
        !log.contains("ZAP7003"),
        "[{tag}] `@derive(Json)` should accept this shape (no ZAP7003):\n{log}"
    );
    assert!(
        !log.contains("ZAP6001"),
        "[{tag}] `@derive(Json)` should accept this shape (no ZAP6001 \
         reflect.construct / method-resolution failure):\n{log}"
    );
    for needle in ["unwrap_or", "is_some", "to_json"] {
        assert!(
            !(log.contains("ZAP6001") && log.contains(needle)),
            "[{tag}] derive expansion synthesized a `{needle}` call on a \
             non-Optional receiver (#2233):\n{log}"
        );
    }
    assert!(
        ok,
        "[{tag}] `zap ir` should type-check this `@derive(Json)` shape:\n{log}"
    );
}

/// The derive refuses `src` (the front-end fails). `needle`, when `Some`, must
/// appear in the diagnostics (a clean, self-describing reject); when `None` the
/// reject need only be a hard compile failure (never a silent success).
fn derive_rejects(tag: &str, src: &str, needle: Option<&str>) {
    let (ok, log) = front_end(tag, src);
    assert!(
        !ok,
        "[{tag}] `zap ir` must reject this `@derive(Json)` shape, but it \
         succeeded (a silent mis-derive is the real hazard):\n{log}"
    );
    if let Some(n) = needle {
        assert!(
            log.contains(n),
            "[{tag}] expected the reject diagnostic to contain `{n}`:\n{log}"
        );
    }
}

// --- #2256: DateTime under a collection -------------------------------------

/// A `DateTime` directly, and under `list` / `dict` / `Optional[list]`, in one
/// struct. All must derive both directions through the one codec; the collection
/// DateTimes use the epoch default (no field attribute is reachable under a
/// collection), identical to the bare `DateTime` field. The byte-identical epoch
/// form is pinned by the `json_derive_datetime_in_collection` golden.
#[test]
fn datetime_in_collection_derives() {
    derive_compiles_clean(
        "dt_in_coll",
        "@derive(Json)\n\
         struct Rec:\n\
         \x20   DateTime at\n\
         \x20   list[DateTime] history\n\
         \x20   dict[str, DateTime] marks\n\
         \x20   Optional[list[DateTime]] maybe\n\
         \n\
         def main():\n\
         \x20   auto dt = datetime.from_timestamp(1700000000)\n\
         \x20   auto r = Rec(at=dt, history=[dt], marks={\"m\": dt}, maybe=Optional.Some([dt]))\n\
         \x20   print(r.to_json())\n\
         \x20   auto back = Rec.from_json(r.to_json())\n\
         \x20   print(datetime.to_timestamp(back.history[0]))\n\
         \x20   print(datetime.to_timestamp(back.marks[\"m\"]))\n",
    );
}

/// `list[DateTime]` on its own (the dominant live AWS shape: 28 `list[DateTime]`
/// fields across clients like cloudtrail / redshift / quicksight), round-tripped.
#[test]
fn list_datetime_derives() {
    derive_compiles_clean(
        "list_dt",
        "@derive(Json)\n\
         struct Trail:\n\
         \x20   str name\n\
         \x20   list[DateTime] events\n\
         \n\
         def main():\n\
         \x20   auto dt = datetime.from_timestamp(1700000000)\n\
         \x20   auto t = Trail(name=\"t\", events=[dt, dt])\n\
         \x20   auto r = Trail.from_json(t.to_json())\n\
         \x20   print(len(r.events))\n",
    );
}

// --- #2257: narrow / unsigned ints and float32 ------------------------------

/// Narrow / unsigned integers and `float32` under `Optional` — the shapes that
/// used to hit `ZAP6001 reflect.construct … #1454`. A non-Optional `int32` sibling
/// exercises the same widths directly. All (de)serialize as JSON numbers.
#[test]
fn narrow_and_unsigned_numbers_under_optional_derive() {
    derive_compiles_clean(
        "narrow_opt",
        "@derive(Json)\n\
         struct N:\n\
         \x20   Optional[int32] a\n\
         \x20   Optional[int16] b\n\
         \x20   Optional[int8] c\n\
         \x20   Optional[uint64] d\n\
         \x20   Optional[uint32] e\n\
         \x20   Optional[uint16] f\n\
         \x20   Optional[uint8] g\n\
         \x20   Optional[float32] h\n\
         \x20   int32 width\n\
         \n\
         def main():\n\
         \x20   auto n = N(a=Optional.Some(int32(1)), b=Optional.Some(int16(2)), c=Optional.Some(int8(3)), d=Optional.Some(uint64(4)), e=Optional.Some(uint32(5)), f=Optional.Some(uint16(6)), g=Optional.Some(uint8(7)), h=Optional.Some(float32(1.5)), width=int32(-3))\n\
         \x20   auto r = N.from_json(n.to_json())\n\
         \x20   print(r.width)\n",
    );
}

/// A narrow signed int (`int32`) under `list` also derives through the one codec.
/// (Collections of `float32` / unsigned ints are gated by separate, pre-existing
/// core collection-element limits — `ZAP4027` / `ZAP6001` — independent of the
/// derive; `float32` and the unsigned widths are proven under `Optional` above,
/// where the codec reaches them without a collection element type.)
#[test]
fn narrow_int_in_list_derives() {
    derive_compiles_clean(
        "narrow_coll",
        "@derive(Json)\n\
         struct M:\n\
         \x20   list[int32] xs\n\
         \n\
         def main():\n\
         \x20   auto m = M(xs=[int32(1), int32(2)])\n\
         \x20   auto r = M.from_json(m.to_json())\n\
         \x20   print(len(r.xs))\n",
    );
}

// --- rejects (no JSON mapping) ----------------------------------------------

/// A `set[...]` field stays a clean `ZAP7003` reject: `reflect.type_info` has no
/// `set` shape, so the codec cannot introspect it. (Supporting `set` as a JSON
/// array would need a core reflect `TypeShape::Set` — a separate change.)
#[test]
fn set_field_is_rejected() {
    derive_rejects(
        "set_field",
        "@derive(Json)\n\
         struct S:\n\
         \x20   set[int64] tags\n\
         \n\
         def main():\n\
         \x20   print(0)\n",
        Some("ZAP7003"),
    );
}

/// A `tuple[...]` field is a hard reject (no canonical JSON mapping). It currently
/// surfaces as a compile type error rather than a one-line message — a tuple type
/// argument does not monomorphize into the generic codec — but it never compiles
/// to a silent mis-encode, which is the property this pins.
#[test]
fn tuple_field_is_rejected() {
    derive_rejects(
        "tuple_field",
        "@derive(Json)\n\
         struct T:\n\
         \x20   str name\n\
         \x20   tuple[int64, str] pair\n\
         \n\
         def main():\n\
         \x20   print(0)\n",
        None,
    );
}

/// A nested `Optional[Optional[T]]` payload stays the deliberate, self-describing
/// `ZAP7003` reject (absent / null / `Some(None)` collapse — no unambiguous JSON
/// encoding). Unchanged by the unification; pinned here alongside the new rejects.
#[test]
fn nested_optional_optional_is_rejected() {
    derive_rejects(
        "nested_opt",
        "@derive(Json)\n\
         struct N:\n\
         \x20   Optional[Optional[int64]] x\n\
         \n\
         def main():\n\
         \x20   print(0)\n",
        Some("nested Optional[Optional[T]]"),
    );
}
