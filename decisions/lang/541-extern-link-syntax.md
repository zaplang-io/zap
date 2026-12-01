---
title: C FFI extern/link surface syntax (FFI-1)
status: Proposed
issue: 541
pr:
date: 2026-12-01
domain: lang
supersedes:
superseded-by:
---

# C FFI `extern`/`link` surface syntax (FFI-1)

**Status:** Proposed

FFI-1 of the C-FFI epic #539 (design `docs/design/c-ffi.md` §3). Adds the
**surface syntax** for declaring foreign C functions and their linkage, and
nothing else.

## Decision

Add two item-level blocks to the grammar (`docs/GRAMMAR.ebnf`, SPEC §13.1):

- `extern "<abi>":` — an indentation block of **bodyless** `def` declarations
  (type-first, D-0003), e.g. `def PQfinish(cptr[PGconn] conn) -> void`. The ABI
  string names the calling convention; FFI-1 accepts only `"c"` (any other ABI
  string, or a missing/non-string ABI, is `ZAP2022`, reserving future ABIs). An
  extern `def` carries no body — a trailing `:` block is `ZAP2023`.
- `link:` — an indentation block of linkage directives, each `system "name"`,
  `static "name"`, or `source "path"`. An unknown directive keyword or a
  non-string argument is `ZAP2024`.

An empty `extern`/`link` block is `ZAP2025`. New AST: `Item::Extern(ExternBlock)`
with `ExternFn` members (reusing `Param`/`Type`), and `Item::Link(LinkBlock)`
with `LinkItem { LinkKind, value }`.

This is **syntax only**. The blocks parse and are carried in the AST, but have
**no semantic effect** in FFI-1: cfg-resolution, module linking, sema, and
lowering accept and otherwise ignore them (an extern C name is never
module-mangled; the signature types and link directives are not interpreted),
and the formatter round-trips them. The type/ABI mapping and `@repr(c)` are
FFI-2 (#542); the codegen boundary + GC contract are FFI-3 (#543). The FFI type
vocabulary (`cstr`, `cptr[T]`, `cvoid`, `void`, `c_*`) appears in a signature as
an ordinary type expression with no special meaning here, and `@repr(c)` parses
through the existing decorator machinery with no validation.

## Rationale

- **Contextual keywords, not reserved words.** `extern`, `link`, and the
  directive words `system`/`static`/`source` are **soft (contextual) keywords**
  (epic #1413): recognized only in their block slot and ordinary identifiers
  everywhere else. Unlike the Tier-1/Tier-2 soft keywords, these words were
  **never** in the reserved-word table (`Keyword::from_ident`), so no lexer
  demotion was needed — recognition is pure parser lookahead in
  `parse_top_level`, gated on an unambiguous marker: `extern` on an ABI string
  (or a bare `:`) then `:`, `link` on an immediate `:`. `extern "<str>":`,
  `extern:` and `link:` are never a valid identifier use, so recognition steals
  no existing meaning — the change is **strictly widening** (`extern = v`,
  `link(x)`, `str system`, `f(source=1)` all keep their identifier meaning). The
  directive words are contextual only inside a `link` block.
- **Reuse the existing signature grammar.** An extern `def` is exactly the
  bodyless shape of an interface `method_sig` (`"def" IDENT "(" [ param_list ]
  ")" [ "->" type ]`), so it reuses `parse_params`/`parse_type` and the
  formatter's `emit_signature` unchanged — type-first params and `-> T` returns
  come for free, and there is one fewer bespoke grammar to maintain.
- **Keep FFI-1 inert.** Parsing-only, with the blocks dropped at lowering, means
  a program that contains them compiles, links and runs today (proved by a
  golden) while the real semantics land incrementally in FFI-2/FFI-3 — the clean
  layering the epic is sequenced around. Accepting-and-ignoring (rather than
  rejecting as a tracked gap) lets the surface stabilize and be tested before
  any semantics exist.
- **Spec conformance.** Conforms to `def`, type-first declarations (D-0003) and
  indentation blocks (D-0002); `docs/GRAMMAR.ebnf` and SPEC §13.1 are updated in
  lockstep (per the grammar-coverage gate #469, which required a `Compiles`
  entry for each new production).

## Consequences

- The C-FFI surface is now **Experimental** per STABILITY.md §1.5/§4 (SPEC
  Appendix B). The `extern "<abi>"` form reserves non-`"c"` ABIs for later.
- New diagnostics `ZAP2022`–`ZAP2025` (syntax category) are now part of the
  surface. New AST nodes `ExternBlock`/`ExternFn`/`LinkBlock`/`LinkItem`/
  `LinkKind` are carried through every `Item` match (cfg, modlink, sema,
  lowering, analysis, mcp graph, fmt, repl) as inert no-ops.
- FFI-2 (#542) attaches the type/ABI mapping and `@repr(c)` meaning on top of
  this surface; FFI-3 (#543) lowers an `extern` call to the boundary transition.
  Both build on these nodes rather than changing the surface.

See also epic #539, the design `docs/design/c-ffi.md`, the soft-keyword epic
[lang/1405-soft-contextual-keywords](1405-soft-contextual-keywords.md), and the
`docs/GRAMMAR.ebnf` C-FFI productions.
