---
title: zap bindgen breadth — function pointers, aggregates, macros, varargs, system headers (FFI-10a..e)
status: Proposed
issue: 2273
pr:
date: 2026-12-03
domain: tooling
supersedes:
superseded-by:
---

# `zap bindgen` breadth — FFI-10a..e

**Status:** Proposed

The five breadth follow-ups of FFI-10 (`zap bindgen`, #550,
`decisions/tooling/550-ffi10-bindgen.md`), epic #539: FFI-10a function pointers →
`cfn` (#2273), FFI-10b unions / anonymous aggregates / bitfields (#2274), FFI-10c
string / float / function-like macros (#2275), FFI-10d variadic C functions
(#2276), FFI-10e robustness on real system headers (#2277). They extend the
`crates/bindgen` generator only (plus one small, sound sema addition for 10a); the
C FFI surface stays **Experimental**. Every unsupported construct still degrades
to a skip-with-`# NOTE:` comment — never an unsound binding.

## Decisions

### FFI-10a (#2273) — function pointers → `cfn`

A C function-pointer type `R (*)(A, B)` maps to `cfn[(mapA, mapB) -> mapR]` when
the return and every parameter map, in **every** position (extern parameter,
return, and `@repr(c)` field), recursing through the §4 map. A function pointer
that is **variadic** (`R (*)(A, ...)`), a **pointer-to-array** (`T (*)[N]`, no
parameter list), or has **any unmappable** parameter/return falls back to the
pointer-width opaque `cptr[cvoid]` — sound, the slot stays pointer-correct, only
the signature is lost. A lone `void` parameter list is C for "no parameters"
(`cfn[() -> R]`).

**One sound sema addition:** a `cfn` is now a legal `@repr(c)` **field**
(`non_c_abi_field_reason` → `Ty::CFn(_) => None`). A C function pointer is a bare
code address — exactly pointer-width and holding no GC reference — so a `cfn` field
keeps a `@repr(c)` aggregate a collector leaf with the correct C layout (a C
`void (*)(void)` struct member is a pointer slot). The field's own callback
signature is still required to be C-ABI (`check_cfn_inner_abi`, ZAP5161), exactly
as in an extern signature. This is the only non-generator change and it completes
10a for the common "C struct with a callback slot" (allocator-hook tables, vtables).

### FFI-10b (#2274) — unions, anonymous aggregates, bitfields

- **Bitfields (the I#173 subset).** A C struct that is **all** bitfields, each with
  a bitfield-eligible fixed-width base (`char`→`int8`/`uint8`, `short`→`int16`/…,
  `int`→`int32`/`uint32`, `long`→`int64`/`uint64`, `_Bool`→`bool`, an `enum`→its
  `int32` storage; by signedness, under LP64), whose widths sum to ≤ 64 bits, is
  emitted as a `@repr(c) value struct` with `TYPE name: width` fields (I#173 /
  D-0068). Bitfield bases must be the **fixed-width** spellings, never the `c_*`
  aliases, because `bitfield_field_type` in sema accepts only those. A struct that
  **mixes** bitfield and full-width fields, has an **unnamed** (padding) bitfield,
  an ineligible base, or **over-packs** one 64-bit word is outside the subset and
  is dropped whole with a `# NOTE:`.
- **Anonymous nested aggregates.** `struct Outer { … struct { … } inner; }` emits
  the anonymous member as its own `@repr(c) struct Outer_inner` (a synthesized
  name `<outer>_<field>`), typing the field to it (nested-record-first for
  readability). A named inline nested record is likewise lifted under its own
  name. A **fully anonymous** member (no field name, field-injecting) or an
  anonymous **union** member keeps its raw `(unnamed …)` qualType, which is
  unmappable → the outer struct is dropped whole.
- **Unions — not bound by value (decision).** Zap has no union type, and a
  `@repr(c)` field cannot be a by-value fixed-size byte blob (no array-typed C-ABI
  field), so there is **no sound by-value representation** of a C union. A C union
  is therefore **not bound by value**; a named union is recorded and the emitter
  writes a `# NOTE:` for it (never a silent drop). A union used **behind a pointer**
  is unaffected — `union X *` already maps to the opaque handle `cptr[X]`. This is
  a deliberate generator-level decision, not a core language request: a Zap union
  type is out of scope for the FFI generator and nothing here is worked around.

### FFI-10c (#2275) — macros

Object-like `#define`s whose body is a single **string** literal emit
`const str NAME = "…"` (the literal is re-emitted verbatim; C and Zap share the
`\n`/`\t`/`\\`/`\"` escape basics, and a prefixed/concatenated/non-single literal
is rejected). A single **float** literal emits `const float64 NAME = <lit>` (the
source spelling with any `f`/`l` suffix stripped — Zap's `FLOAT` grammar accepts
the same `3.14`/`.5`/`1e10`/`1.5e-3` forms; hex floats are out of scope). Integer
object-like macros are unchanged (`const c_int`). **Function-like** macros and
multi-token / expression bodies remain out of scope (dropped) — evaluating them
would require a C expression evaluator, deliberately not added.

### FFI-10d (#2276) — variadic C functions: not bindable (decision)

A variadic C function (`int printf(const char *, ...)`) is **not bound**, by
design. The C varargs calling convention has no safe Zap `extern` form (Zap's
`extern` expresses no variadic tail), and binding only the fixed parameters as a
non-variadic function would be **ABI-unsound** — a variadic C function must be
called through a variadic call site on several targets. The generator keeps
skipping it with a `# NOTE:` that states this is by design (not a pending
follow-up). Should a core variadic-`extern` facility ever land, this can be
revisited; it is **not** worked around in the generator.

### FFI-10e (#2277) — robustness on real system headers

- **Transitive dependency closure.** The whole translation unit is parsed; main-
  header declarations are the roots (subject to `--only`/`--allowlist-file`), and a
  record/enum/typedef a bound root references but that lives in an **included**
  header is pulled in as a transitive dependency (closed over by name). The
  main-file filter is otherwise preserved: an included declaration that no root
  references is **not** emitted. Resolution is name-based (a root's type spellings
  are tokenized and matched against the known included-decl names), so it is robust
  to clang-JSON spelling detail; a name that resolves to nothing is simply a
  forward-declared opaque handle (`cptr[Name]`), which is already sound.
- **`--allowlist-file FILE`.** A file of name globs (one per line, `#` comments),
  unioned with `--only`, so a large surface is selected from a checked-in list
  rather than a long command-line string.
- **Parser engine (re-confirming decision A).** The clang-subprocess + in-house
  JSON engine is **retained**. libclang (decision A option i) would earn its keep
  only at very large, macro-heavy surfaces (tighter typing, a preprocessing record
  for function-like macros); it is **not adopted now** — it adds a native-link
  dependency for a stretch tool, and the subprocess engine handles transitive
  includes and the curated breadth above. Revisit only if a future need (e.g.
  binding a full `<openssl/ssl.h>`) makes the JSON-scraping cost dominate.

## Scope / alternatives considered

- **cfn as `@repr(c)` field (10a):** considered keeping fn-ptr fields as
  `cptr[cvoid]` (no sema change). Rejected — a faithful `cfn` field is sound and is
  the point of 10a for fields; the sema addition is minimal and guarded.
- **Union byte-blob (10b):** considered an opaque `uint8[N]`-sized `@repr(c)`
  field. Rejected — `@repr(c)` has no array-typed C-ABI field, and a single-int
  blob would misrepresent alignment. Behind-pointer handles already cover the safe
  case.
- **Variadic fixed-arity binding (10d):** rejected as ABI-unsound (above).

## Consequences

Generator-only plus one guarded sema arm. Host-testable throughout (clang-JSON
fixtures → byte-golden + emitted-module sema-check + fmt idempotence); one LLVM-18
end-to-end golden proves a transitive-include + bindgen-emitted `cfn` parameter
**called** by vendored C. No new runtime symbol, no `.inc.c`, no `seam_sigs.rs`
change. Diagnostics unchanged (ZAP5170-5172). The surface stays Experimental and
generated `-sys` output stays explicitly unsafe.
