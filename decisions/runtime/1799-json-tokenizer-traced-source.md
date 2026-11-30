---
title: The JSON tokenizer cursor holds its source in a GC-traced slot
status: Locked
issue: 1799
pr:
date: 2026-11-30
domain: runtime
supersedes:
superseded-by:
---

# The JSON tokenizer cursor holds its source in a GC-traced slot

**Status:** Locked

## Decision

The JSON pull tokenizer's cursor (`ZapJsonLex`, `crates/codegen/src/runtime/json.inc.c`)
is now a **precisely-traced GC object** (`zap_desc_jsonlex`, `ZAP_TD_PRECISE`
with one pointer field, `src`, at offset 0) allocated with `zap_obj`, instead of
a pointer-free `zap_buf` leaf. It keeps the source `ZapStr*` in that traced
slot — never a raw interior `const char *` — and re-derives the byte buffer
(`((ZapStr *)src)->data`) on every lex step. The current `STR` token is recorded
as a byte **offset** (`soff`) into the source, not a raw pointer. So the
collector keeps the source reachable for the cursor's whole lifetime and rewrites
`src` whenever a moving collection relocates the string; no interior pointer into
a movable object is ever retained across a safepoint.

The underscore-prefixed internal seam primitives the prelude drives
(`json._lex_*`, `json._escape`, `json._i64_str`, `json._f64_str`, `json._obj_keys`,
`json._join`) are **not callable from user code**: the sema `json` facet accepts
an underscore method only inside a compiler-internal (prelude-origin) function or
method body (a new `Checker::in_internal_fn` flag seeded from
`prelude_internal_names`), and otherwise falls through to the uniform
`ZAP3003 module 'json' has no function '…'` error. The public surface
(`json.loads` / `json.dumps` / `json.scan`, and `yaml.load` / `yaml.dump`, which
share the tokenizer) is unchanged.

## Rationale

The old cursor was allocated with `zap_buf` (a `zap_desc_atomic` leaf, never
pointer-scanned) and cached `lx->data = z->data`, an interior pointer into the
source string, plus a raw `sdata` pointer for the current string token. A comment
asserted "the caller keeps the source live across the parse", but under the
default precise, moving Immix collector that assumption is unsound in two ways
(#1799):

- A `json.scan(...)` returns a `JsonScanner` whose only field is the cursor.
  Nothing else references the source once it goes out of scope, so an atomic
  (unscanned) cursor did not keep it alive — the source could be reclaimed while
  the scanner was still being iterated.
- Even a source that stays rooted is **movable** (`zap_evac_mark` evacuates
  `zap_desc_strobj`). A relocation updates the root slot but not the cursor's raw
  `data`/`sdata`, so the next lex step read freed or relocated bytes — a direct
  violation of the "no raw C pointer to a moved object across a safepoint"
  evacuation invariant.

Because the cursor outlives the single C call that fills it (compiled Zap code —
the prelude DOM builders and `JsonScanner.__next__` — runs and polls safepoints
between `_lex_new`/`_lex_next`/`_lex_str`), the source must be owned by the
cursor through the GC, not borrowed. A `ZAP_TD_PRECISE` header with one traced
pointer field is the existing, general mechanism for exactly this (as used by
`ZapException`, the context-variable nodes, etc.); it needs no new GC machinery.
The header itself is marked in place (never in the evacuation move set), so a
`JsonScanner` handle held by user code stays stable while only the source string
moves. Within `zap_json_lex_new` the allocation cannot trigger a moving
collection (runtime C never polls a safepoint mid-operation), so storing
`lx->src = s` after `zap_obj` is sound.

Options considered for exposure control:

- **Leave the seam callable** (status quo). Rejected: the primitives take raw,
  unchecked cursor/handle/list values and several do not even check arity, so a
  user could hand the C tokenizer a `bytes` literal or integer as a "cursor" and
  make it read memory it does not own — the same class of fault as #1799, now
  reachable deliberately.
- **Gate by a reserved name prefix / argument typing.** Rejected: name prefixes
  are forgeable and argument typing cannot express "only the compiler's own code
  may call this". Prelude-origin membership (the user cannot inject items into
  `PRELUDE_SRC`) is a sound, forgery-resistant proxy for "ships inside the
  compiler", and the bundled/library codecs reach JSON only through the public
  `json.loads`/`json.dumps` surface, so none names the seam directly.

## Consequences

- The fix is runtime-behavioural and is proven on the full LLVM CI matrix by the
  `json_scan_gc_temp_source_1799`, `json_scan_gc_struct_list_1799`,
  `json_loads_gc_escaped_1799`, and `yaml_load_gc_1799` goldens (a scanner from a
  temporary source; a scanner stored in a struct / list across collections; a
  large escaped-string-heavy `loads` under allocation pressure; and `yaml.load`,
  which shares the tokenizer). A host `zap ir` only proves lowering; the GC
  soundness is observable only in a moving-collector run.
- `json._*` becomes a compile error for user code (ZAP3003). This is a surface
  tightening, but the primitives were never public API and no first-party code
  outside the prelude names them.
- `Checker::in_internal_fn` is a reusable hook: another internal module seam that
  should be prelude-only can gate on it the same way.
- **Not fixed here:** `crates/codegen/src/runtime/xml.inc.c` has the identical
  retained-interior-pointer pattern (`ZapXmlLex` is a `zap_buf` leaf caching
  `data`/`nm`/`vl` raw pointers into the source) and is reported separately. The
  `csv` seam has no persistent cursor (its `zap_buf` use is per-call output
  scratch) and is unaffected.
