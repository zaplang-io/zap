---
title: The xml tokenizer seam primitives are callable only from the prelude
status: Locked
issue: 2166
pr:
date: 2026-12-08
domain: runtime
supersedes:
superseded-by:
---

# The xml tokenizer seam primitives are callable only from the prelude

**Status:** Locked

## Decision

The underscore-prefixed internal seam primitives the `xml` prelude drives
(`xml._lex_new`, `xml._lex_next`, `xml._lex_name`, `xml._lex_value`,
`xml._esc_text`, `xml._esc_attr`, `xml._join`) are **not callable from user
code**. The sema `xml` facet (`crates/sema/src/modules/xml.rs`) accepts an
underscore method only inside a compiler-internal (prelude-origin) function or
method body — the `Checker::in_internal_fn` flag introduced for the json seam
(#1799), seeded from `prelude_internal_names` — and otherwise falls through to
the uniform `ZAP3003 module 'xml' has no function '…'` error, exactly as if the
primitive did not exist (for user code, it does not). The public surface
(`xml.parse` / `xml.dumps` / `xml.element`) is unchanged.

## Rationale

The cursor-seam class of fault has two halves. The **runtime** half — the cursor
caching raw interior pointers into a movable/collectable source across safepoints
— was fixed for `xml` in #2115 (`ZapXmlLex` is now a `ZAP_TD_PRECISE` object
holding its source as a single traced `ZapStr*` and locating every slice by byte
offset; see the #1799 ADR for the full evacuation-invariant argument, which that
change mirrors). The **exposure** half is this decision.

The seam primitives take a raw, unchecked cursor handle and several do not check
arity; the whole point of the traced-cursor fix is that a cursor is only ever
produced by `xml._lex_new` and only ever consumed by the matching `_lex_*` calls
within the prelude's own tree-builder (`__xml_parse` / `__xml_build`) and
serialize walk. Leaving the seam callable from user code would let a program hand
the C tokenizer a `bytes` literal or integer as a "cursor" and make it read
memory it does not own — reintroducing, deliberately, the very class of fault
#2115 closed. The json seam was gated for the identical reason in #1799; the
`xml` facet was simply missed at the time (the #1799 ADR notes the runtime half
of xml "is reported separately", and #2115 landed only the runtime half). This
closes the gap.

Options considered for exposure control were the same as for json (#1799) and are
resolved the same way:

- **Leave the seam callable** (status quo for xml). Rejected: deliberately
  reachable memory-unsafety, as above.
- **Gate by a reserved name prefix / argument typing.** Rejected: name prefixes
  are forgeable and argument typing cannot express "only the compiler's own code
  may call this". Prelude-origin membership (the user cannot inject items into
  `PRELUDE_SRC`) is a sound, forgery-resistant proxy for "ships inside the
  compiler"; the AWS rest-xml / query clients reach XML only through the public
  `xml.parse` / `xml.dumps` surface, so none names the seam directly.

## Consequences

- `xml._*` becomes a compile error for user code (ZAP3003). This is a surface
  tightening, but the primitives were never public API and no first-party code
  outside the prelude names them.
- The gate is a host-only, parse+sema change, pinned by
  `crates/sema/tests/xml_internal_seam_gated_2166.rs` (every primitive is
  unreachable from user code, including from an underscore-named user function;
  the public `xml.parse` / `xml.dumps` / `xml.element` surface and the
  prelude-origin seam drive both still type-check). The runtime GC-safety of the
  traced cursor remains pinned on the full LLVM CI matrix by the
  `xml_cursor_gc_survive` golden (#2115); a host `zap ir` only proves lowering.
- `Checker::in_internal_fn` continues to be the reusable hook for a prelude-only
  module seam: `json` (#1799), `uuid`, and now `xml` gate on it the same way.
