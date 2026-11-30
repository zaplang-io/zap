---
title: Check-time signature compatibility for function values
status: Accepted
issue: 1383
pr:
date: 2026-11-30
domain: lang
supersedes:
superseded-by:
---

# Check-time signature compatibility for function values

**Status:** Accepted — surfaces first-class function-value signature
mismatches at type-check time, the remaining half of the D-0067 "full
bidirectional checking" follow-up. It builds directly on the `Ty::Func` slice
(decisions/lang/1383-fn-value-typing-callable.md), which gave sema a structural
function-value signature for the first time.

## Context

First-class function values are monomorphic (I#465, D-0067): the `<fn>$fnval`
thunk is emitted to the source function's own signature, while the indirect
call site uses the *expected* `fn(...)->...` type. If the two disagree on
arity, a parameter type, or the return type, the call miscompiles under codegen
(the thunk reads the wrong word kinds / widths).

That soundness hole has always been closed — but only in **AST→ZIR lowering**
(`check_fn_coercion` in `crates/ir/src/lower.rs`), which compares the real
interned ZIR signatures and rejects a mismatch with a precise `ZAP4021` /
`ZAP4001` / `ZAP4003`. Sema had no function-value *type* (a `fn(...)->...`
annotation resolved to the universally-assignable `Unknown`), so a pure
`zap check` / LSP pass — which stops before lowering — reported nothing; the
error appeared only at `zap build` / `zap ir`.

The `Ty::Func` slice changed the premise: sema now carries the structural
`FnSig`, so the same compatibility can be decided at check time, earlier and
with a source span.

## Decision

At sema's value→slot coercion chokepoint (`coercible`), when **both** the source
and the target are a concrete `Ty::Func`, require exact signature compatibility
(`fn_sigs_compatible`) instead of the permissive `assignable` rule that function
values otherwise still enjoy. A failure is reported with the coercion site's
existing code and span — `ZAP4021` for a call argument, `ZAP4001` for a typed
binding or a reassignment, `ZAP4003` for a `return` — and a detail tail
(`conformance_detail`) naming the first disagreement (arity, then the first
differing parameter by position, then the return type), worded to read the same
as the lowering backstop.

Compatibility is **exact (invariant)**, not assignability-based: a function's
ABI is fixed, so `fn(int32) -> R` does *not* satisfy `fn(int64) -> R` even
though `int32` widens to `int64`. It is compared over parameter **types** and
the return type only — parameter names and defaults are not part of a callable's
shape (an annotation builds empty inner parameter names, a named function value
carries real ones, yet the two are the same callable).

### The governing invariant: never over-reject

The sema check may reject only what the lowering backstop would also reject;
when it cannot be sure, it stays permissive and defers to lowering. This holds
because the check fires **only when both sides are a concrete `Ty::Func`**:

- A `lambda` infers to `Unknown` (it adopts the expected signature in lowering),
  so it is never one of the two concrete functions — always compatible.
- A signature-**erased** value (a function value round-tripped through a
  `list`/collection element, a uniform reference word) is `Unknown`/`ptr`, not a
  concrete `Ty::Func`, so re-attaching a call signature at a `fn(...)`-annotated
  binding stays permissive (the legitimate D-0067 round-trip, #1104).
- A component (a parameter type or the return type) that **mentions `Unknown`
  anywhere** is treated as a wildcard. This is the unresolved-generic case: a
  generic seam's factory parameter is `fn() -> T`, which at check time is
  `fn() -> <unknown>` while lowering compares the *monomorphized* `fn() -> int64`.
  Deferring these to the backstop is strictly *more* permissive than lowering,
  never less.

So the check is a **check-time mirror** that catches the fully-concrete subset
early; the lowering backstop is retained as defense in depth for everything it
cannot see (above all the erased round-trip and monomorphized generics), and the
`fnval_coercion` tests continue to pin that backstop independently.

## Rationale

- **Earlier, better-spanned diagnostics at no soundness cost.** The mismatch is
  now a normal check-time type error at the offending expression, not a late
  lowering error, which an LSP / `zap check` surfaces inline. The soundness
  guarantee is unchanged — lowering still owns it.
- **One predicate, exact, name-insensitive.** `fn_sigs_compatible`
  (`crates/sema_types`) is the single source of truth for "are these two
  function shapes the same callable", reused by the diagnostic detail. Comparing
  types (not names) is what lets a named function value bind to an anonymous
  `fn(...)->...`, and mirrors the ZIR interned signature (which has no names).
- **Exact, because the ABI is.** Assignability widening (`int32`→`int64`,
  concrete→interface) is deliberately *not* applied to a function value's
  signature: the thunk is a fixed calling convention, so only an identical shape
  is safe. This is the same rule the backstop enforces.
- **Reuse the coercion chokepoint, add no site-by-site logic.** Routing through
  `coercible` means every present and future value→slot position inherits the
  check and its own code/span for free.

## Consequences

- A concrete function-value signature mismatch is now a check-time error
  (`ZAP4021`/`ZAP4001`/`ZAP4003`) at the argument / binding / reassignment /
  return site, where before it was accepted by sema and caught only at lowering.
- `assignable` is unchanged: function values remain universally assignable at the
  pure type level (the permissive rule other call sites rely on). The tightening
  lives in `coercible`, the value-coercion funnel, and only for the concrete-vs-
  concrete case.
- The `Stmt::Assign` reassignment diagnostic gained the shared
  `conformance_detail` tail (it previously omitted it), so a bad reassignment now
  explains *why*, consistently with the binding / argument / return sites.
- The `fnval_coercion` backstop tests no longer assert sema is silent — they
  assert the lowering backstop still fires independently. Check-time behaviour is
  covered by `crates/sema/tests/fn_sig_compat_1383.rs` (rejection at every site,
  exactness, and the no-over-reject walled garden) and
  `fn_sigs_compatible`'s unit tests.
- **Tuple-destructure of a function value** (`a, b = ...`) — closed by #2193.
  The `LetTuple` / `AssignTuple` sites reached sema via the whole-tuple
  `assignable` path (where `Ty::Func` stays universally assignable), so a
  function value bound through a destructure was signature-checked only at the
  lowering backstop, not at `zap check`. Each destructure slot now funnels
  through `tuple_slot_coercible` (`crates/sema/src/lib.rs`), which lifts in the
  same `(Ty::Func, Ty::Func) → fn_sigs_compatible` interception `coercible`
  applies at the scalar sites — reduced to *exactly* the Func/Func case, so
  every non-function slot keeps plain `assignable` and the other `coercible`-only
  widenings (struct→interface, bare-payload→`Optional`) are **not** newly
  admitted at tuple-element positions. A mismatch is now a check-time `ZAP4001`
  with the slot's source span (its own value-expression span when the RHS is a
  tuple literal), carrying the shared `conformance_detail` tail. The governing
  invariant is preserved: the tightening fires only when both slots are concrete
  functions, so a `lambda`, a signature-erased collection round-trip, a function
  nested inside a collection slot, and an unresolved generic all stay permissive
  and defer to the backstop. Covered by the tuple section of
  `crates/sema/tests/fn_sig_compat_1383.rs` (rejection at both `LetTuple` and
  `AssignTuple`, exactness `int32 ↛ int64`, and the no-over-reject walled
  garden).

<!-- Related: the `Ty::Func` + `callable` slice (decisions/lang/1383-fn-value-typing-callable.md);
I#465 / D-0067 first-class functions and the lowering backstop `check_fn_coercion`;
#1104 (the erased-`ptr` round-trip the check must not over-reject). -->
