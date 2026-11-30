---
title: Call arguments evaluate left-to-right as written, then bind to parameters
status: Locked
issue: 1922
pr:
date: 2026-11-30
domain: lang
supersedes:
superseded-by:
---

# Call arguments evaluate in written (source) order

**Status:** Locked

## Decision

A call's argument expressions are evaluated **once each, left to right in the
order they are written at the call site**, regardless of which parameter each
argument binds to. The resulting values are only then placed into their
parameter slots. This matches CPython's documented evaluation order and is
independent of keyword binding, spreading, or collector packing.

An omitted parameter's **default** (D-0038) is evaluated per call **after** every
explicit argument, in parameter order. The value-struct copy-on-pass (D-0051) is
taken at the point the argument is evaluated — i.e. at its written position, so a
later-written argument that reassigns the same binding cannot change the copy a
value-struct argument already captured.

The guarantee holds for every call form: free functions, struct/enum methods,
generic functions, interface-bounded (`T: I`) method calls, `*`/`**` spreads, the
`**`-collector, and built-in (seam) module calls. When more than one argument can
raise, the **first-written** argument's exception is the one that propagates.

```zap
def h(int64 x, int64 y):
    print(f"x={x} y={y}")

list[int64] xs = [1, 2]
h(y=xs.pop(), x=xs.pop())   # pops in written order -> x=1 y=2 (as in CPython)
```

## Rationale

Zap aims to be "Python-readable": over the shared subset it intends CPython's
exact runtime semantics, and argument evaluation order is observable through side
effects (I/O, mutation, which exception is raised). The previous lowering
evaluated the assembled call in **parameter** order — `plan_call_args` returns
slots in declaration order and both call-site lowerings walked that plan
evaluating as they went; the `*`/`**` assembled path evaluated spreads during
argument classification (before earlier positionals); and the seam calling
convention reordered the argument AST into positional order before the per-method
lowering read it positionally. All three diverged from CPython for any call whose
written order differs from parameter order.

Evaluating in written order and reordering the already-computed **values**
(rather than reordering the expressions) is the only option that preserves
Python semantics without changing the calling convention. Keeping defaults
*after* the explicit arguments (rather than interleaved by parameter position)
mirrors the natural reading — every argument the caller wrote runs first — and is
the simplest rule to specify and test.

## Consequences

- Lowering evaluates explicit arguments in source order into SSA values, which
  stay rooted for the precise GC while later (possibly allocating) arguments are
  evaluated, then places them in parameter order. The calling convention is
  unchanged — only evaluation timing moves.
- The seam (built-in module) path materializes a reordered call's arguments into
  entry-block temporaries in written order first, so the positional per-method
  lowerings observe side-effect-free references. Seam parameters are
  primitives/strings/collections, never user value structs, so no copy-on-pass
  timing is involved there.
- Struct/enum constructors, enum-variant constructors, and generator calls were
  already evaluated in source order and are unchanged. Interface-method calls and
  calls through a function value emit source order but do not bind keywords by
  name — a separate concern, out of scope here.
- Recorded in `SPEC.md` (argument evaluation order); exercised by the
  `tests/golden/arg_eval_order_*` fixtures (one per call form, plus exception
  order, GC-rooting, and value-struct copy timing) and the
  `tests/diff/arg_eval_order_kwargs` CPython-differential case.
