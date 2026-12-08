---
title: Handler adapter binds typed list parameters for nargs destinations
status: Locked
issue: 2279
pr:
date: 2026-12-08
domain: lang
supersedes:
superseded-by:
---

# Handler adapter binds typed list parameters for nargs destinations

**Status:** Locked

## Decision

The argparse-backed handler adapter (#1544, #1621) binds `list[str]`,
`list[int64]`, and `list[float64]` handler parameters to the list-valued
destinations the object parser collects through `nargs`. The argparse
`Namespace` already exposes three list getters — `get_list` (`list[str]`),
`get_int_list` (`list[int64]`), `get_float_list` (`list[float64]`) — so a list
parameter reads its element-typed getter by the parameter's normalized
destination name, with **no conversion wrapper** (the getter already returns the
final element type, exactly like the non-numeric scalar getters `get_char` /
`get_bytes`):

| parameter type        | adapter reads              |
|-----------------------|----------------------------|
| `list[str]`           | `ns.get_list("p")`         |
| `list[int64]`/`[int]`/`[i64]`     | `ns.get_int_list("p")`   |
| `list[float64]`/`[float]`/`[f64]` | `ns.get_float_list("p")` |

The monomorphic handler ABI is unchanged: the adapter still has the single
`fn(Namespace) -> R` (or `fn(Context, Namespace) -> R`, #1621) seam shape, and a
list parameter is just one more argument read from the namespace in signature
order. So a list binds alongside scalars, as the first parameter (where the
optional context seam's context argument is then unused, because a bindable list
is an argv value, not the context), and after an explicit leading context.

## Scope

`list[str]`/`list[int64]`/`list[float64]` only — the element types with a
`Namespace` list getter. Every other `list[...]` element — `list[bool]`, a
narrow-int list such as `list[int32]` (there is no element-wise list getter that
converts, and `get_int_list` yields `int64` only), a struct list, or a nested
`list[list[...]]` — has no getter and stays a precise decoration-site `ZAP5048`,
the same fail-closed path an unsupported scalar takes. This issue adds **no new
parser methods** and **no `Namespace` change**: the getters already exist
(#1713 G2).

## Rationale

- **Reuse the existing getters.** The list getters already convert element-wise
  (`get_int_list` / `get_float_list` build the typed list from the raw string
  list), so no new runtime surface and no `Namespace` change are needed — the
  mirror of #1625's "reuse the existing conversions" for scalars.
- **Additive.** `namespace_getter_for` previously rejected *every* nonempty
  type-argument list; it now recognizes exactly the three bindable `list[T]`
  shapes and leaves all other generic types rejected, so no previously-accepted
  parameter changes meaning.
- **No ABI change.** The uniform single-`Namespace`-arg adapter seam is
  preserved; a list is read like any other namespace value, so the #1544 scalar
  path and the #1621 context seam are unchanged.

## Consequences

- `crates/driver/src/decorator_desugar.rs`: `namespace_getter_for` grows a
  `list[T]` arm (before the "no type arguments" rejection) that maps the three
  bindable element types to their list getter with no conversion wrapper; all
  other `list[...]` fall through to `None` and the existing `ZAP5048`
  decoration-site diagnostic, whose message now lists the supported list types.
  `infer_handler_context` (#1647) consequently never treats a bindable list as a
  leading context, which is the intended "list-first binds from the namespace"
  behaviour.
- First consumer: the official CLI framework's trailing `list[T]` positional
  (zaplang-io/cli), which needs strings and integers first.

<!-- Related: #1544 (the adapter this extends), #1621 (the context seam),
#1625 (the scalar-widening sibling), #1713 (the list getters), zaplang-io/cli. -->
