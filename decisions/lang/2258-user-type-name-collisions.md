---
title: "A user type named after a built-in alias or prelude type wins over it"
status: Accepted
issue: 2258
pr:
date: 2026-12-02
domain: lang
supersedes:
superseded-by:
---

# A user type named `Type` / `Namespace` (etc.) resolves to the user's type (#2258)

**Status:** Accepted. Fixes the 13 generated AWS SDK clients
(`zaplang-io/aws-codegen`) that red-gated with spanless `@derive(Json)` **encode**
`ZAP6001` once #2255 cleared the `ZAP7003` decode bucket (gate at 422/435). The
symptoms (`no method 'to_json'`, `str has no method 'is_some'`, `no field '_vals'`)
all turned out to be **name collisions between a user-declared type and a
built-in/prelude type of the same name** — not a `@derive(Json)` defect. Sibling of
#2233/#2254/#2255 only in that the decode failures had masked them.

## Root cause

Two independent collisions, both surfacing only on the gate's **in-place-ROOT**
compile (`zap zenv create` + `zap ir src/<svc>.zap`). A trivial-consumer `import`
dead-code-eliminates the unreached offending code and hides them — which is why
they were invisible to anchoring unit tests and to a consumer smoke-import.

### 1. `Type` → the `type()` handle (10 clients + appsync)

The bare type name `Type` resolved **unconditionally** to the `type()` runtime
**handle** (`Ty::TypeHandle` / the `$type` reference struct, #1730) in all three
resolvers — `resolve_type` and `resolve_type_scoped` (`crates/sema`) and the IR
`resolve_ty` (`crates/ir`). A generated client commonly declares
`@json(open) enum Type` (an AWS `Type` shape). Its derived `to_json` / `from_json`
methods were registered as `Type__to_json` / `…`, but a `Type`-typed receiver
lowered as `$type`, so `value.to_json()` mangled to **`$type__to_json`** (absent)
→ spanless `no method 'to_json'`. appsync's `str has no method 'is_some'` was the
same collision on a different member.

### 2. `Namespace` → the prelude argparse struct (redshift_serverless,
servicediscovery)

The whole prelude is injected whenever a program references any prelude surface
(these clients use `DateTime`), and the prelude carries argparse's `Namespace`
(fields `_vals` / `_present` / `_help` / `_lists`) and `ArgumentParser` (whose
methods read those fields). `with_prelude` already drops a prelude type the user
redefined (#689), so the user's `struct Namespace` dropped the prelude one — but
the **kept** `ArgumentParser` still referenced `Namespace`'s internal fields,
bound to the user's unrelated type → spanless `no field '_vals'`.

## Decision

**A user-declared type wins over a built-in alias or prelude type of the same
name.**

- **`Type`** (and only the *bare*, un-parameterized form; `Type[T]` stays the
  #1527 type value): resolve to the user's struct/enum when one is declared,
  otherwise the `type()` handle. Applied in all three resolvers so sema and IR
  agree: `crates/sema/src/lib.rs` (`resolve_type`, `resolve_type_scoped`) guards
  the handle arm with `!structs.contains_key("Type") && !enums.contains_key("Type")`
  and resolves a declared `Type` nominally; `crates/ir/src/lower.rs` `resolve_ty`
  guards with `!env.enums.contains_key("Type") && !env.ids.contains_key("Type")`
  and lets a bare declared `Type` fall through to the generic user-type arm (which
  handles tier-1 enum / tier-3 enum / struct uniformly). The `type()` handle,
  `Type[T]`, and a generic parameter named `Type` are unchanged.
- **Prelude types** (`Namespace`, and any other): extend the #689 shadow-drop in
  `with_prelude` to the **transitive closure** — a prelude type the user redefined
  is dropped, and so is every prelude item that (transitively) references a
  dropped name, including a kept struct whose methods read the shadowed type's
  fields (the argparse `ArgumentParser` → `Namespace` dependency) and any helper
  that then calls *it*. The seed is the user-shadowed prelude names; an empty seed
  (no collision — every other program) closes immediately, so injection stays
  byte-for-byte unchanged.

## Why this is the right layer

`@derive(Json)` is correct; it generated `Type__to_json` and only misdispatched
because the *type* `Type` resolved to the handle. The fix is in name resolution /
prelude injection, where the collision actually lives. A generated-code rename
(aws-codegen avoiding `Type`/`Namespace`) would paper over a real language bug:
reusing a non-keyword type name is legal and must resolve to the user's type.

## Scope / non-goals

- `Type[T]` (#1527) and the `type()` handle are untouched when the user declares
  no `Type`. A program that declares `Type` **and** also wants the handle by that
  spelling must use `type(x)` (the function), which is unaffected.
- A program that both shadows a prelude type (e.g. `Namespace`) and genuinely uses
  the dropped cluster (argparse) will not find it — an inherent, self-inflicted
  conflict, not a regression (argparse with no `Namespace` collision is unchanged,
  pinned by the existing `argparse_*` goldens).
- Other built-in aliases were checked: a user `struct Any` already resolves
  correctly (no collision), so only `Type` needed the resolver guard.

## Testing

- Host (`crates/driver/tests/user_type_name_collisions_2258.rs`, no LLVM): a
  `@json(open) enum Type` and a `struct Type` whose `to_json` is dispatched from an
  unanchored function; a `Type`-typed `@derive(Json)` field; the `type()` handle
  still resolving with no user `Type`; a user `struct Namespace` coexisting with a
  prelude (`DateTime`) program; and argparse unaffected without a collision.
- Verified against the real gate clients compiled in place as ROOT: **all 13**
  previously-failing clients (accessanalyzer, bedrock_data_automation, cloudtrail,
  customer_profiles, dataexchange, iottwinmaker, kendra, pinpoint, schemas,
  transcribe, redshift_serverless, servicediscovery, appsync) now compile clean;
  the `argparse_*` goldens and the `type_handle_1730` / `reflect_type_info` /
  `type_map` sema suites stay green.
- The end-to-end round-trip of a `@json(open) enum Type` is pinned by
  `tests/golden/json.zap` under the CI LLVM matrix.
