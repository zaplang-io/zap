---
title: Object identity — id(x) under a moving collector
status: Accepted
issue: 2192
pr:
date: 2026-11-30
domain: lang
supersedes:
superseded-by:
---

# Object identity — `id(x)` under a moving collector

**Status:** Accepted — the last unshipped member of the #1383 introspection
family (`decisions/lang/1383-static-introspection.md`), and a GC-subsystem
decision taken with the collector owner. `id(x)` returns a unique integer
identity for a heap/reference object, stable for the object's lifetime, with
the equivalence `a is b  <=>  id(a) == id(b)`.

## Context

A naive `id` returns the object's address. Zap's default collector is a
precise, **moving** Immix (ticket #120): it relocates live objects, so an
address is not stable and cannot be the identity — two reads of `id(x)` straddling
a collection could differ, and a reused address could alias a new object. The
non-moving Boehm backend has stable addresses, but returning a raw address there
too would make `id`'s observable values backend-dependent (address-shaped on
Boehm, hash-shaped on Immix), breaking program portability across GC choices.

## Decision

A **lazy identity hash**, assigned on the first `id(x)` for an object and stored
out of line, keyed by the object's current address.

### Storage — one header bit, an out-of-line token

The 16-byte object header's descriptor word (`payload[-2]`) is an 8-byte-aligned
descriptor pointer OR'd with flags in its low three bits: bit 0 = mark,
bit 1 = forward (`ZAP_DESC` recovers the pointer with `& ~7`). **Bit 2 is the
one remaining free bit**, and it becomes the lazily-set "this object has an
identity hash" witness (`ZAP_IDHASH_BIT`, `crates/codegen/src/runtime/gc.inc.c`).
It is clear on a fresh allocation (the allocator writes the raw descriptor into
the whole word), set on the first `id(x)`, and never cleared for the object's
lifetime (mark/forward touch only bits 0/1; an evacuation `memcpy`s the whole
header, so a moved object keeps the flag).

Growing the header to 24 bytes to inline a token would add 8 bytes to **every**
heap object; the one free bit plus an out-of-line side table costs the common
object (never queried by `id`) exactly that one already-free bit, and a
side-table slot only for objects actually passed to `id`.

The token lives in a side table — an open-addressing map from the object's
current payload address to its token — guarded by one mutex (`zap_id_mu`).

### The token is a hash, drawn for uniqueness

The token is a HASH, not a monotonic counter: a counter leaks allocation order
and the live-object count. It is drawn from an address-independent xorshift64\*
PRNG stream, so it does not depend on (and survives) the object's location.

A hash can collide, but the equivalence `a is b <=> id(a) == id(b)` requires the
token be **unique among simultaneously-live objects**. So the first assignment
draws a token, checks it against the tokens currently live in the table, and
**redraws on the (astronomically rare) collision** before committing. This keeps
"it is a hash" (no order/count leak) and guarantees the uniqueness the `is`
equivalence rests on. A dead object's lingering token is only ever treated as
still-taken until the sweep purges it — conservative, never wrong.

### Lazy, race-free first assignment

The whole first-assignment — test the flag, draw a unique token, insert it, set
the bit — runs under `zap_id_mu`, so concurrent `id(x)` on the same object from
several threads is race-free: the first caller commits the token and sets the
bit; the rest observe the bit (or simply find the entry) and read the committed
token. The critical section performs no Zap allocation and polls no safepoint,
so a mutator never parks while holding `zap_id_mu`; the collector therefore never
blocks on it at stop-the-world, and the only lock order is `heap_mu -> id_mu`
(never the reverse) — no deadlock. (This mutex serialization is the chosen form
of the "CAS to claim the bit" sketch: obvious correctness over a hand-rolled
lock-free protocol, matching the `--race` engine's philosophy.)

### Relocation & reclamation

- **Move.** The evacuator's per-move point (`zap_evac_copy`, beside the
  `--race` `zap_race_on_move` hook) calls `zap_id_on_move`, which re-keys the
  entry from the old to the new address — but only when the flag bit is set, so a
  plain move pays a single bit test. The token is address-independent and
  unchanged. In v1 the evacuator relocates only atomic leaf buffers and
  one-object strings; a `str` is an id-able type, so an id'd string exercises
  this path, while id-able container/struct headers are marked in place and never
  reach it (the forwarding protocol is general, so widening the movable set later
  needs no new identity machinery).
- **Reclamation.** The stop-the-world sweep (`zap_id_sweep`) runs after the final
  mark drain (so the mark bit reflects the true live set, including objects kept
  alive this cycle by the finalizer queue) and before the survivor mark bits are
  cleared; it drops the entry of every object that did not survive. A moved
  survivor has already been re-keyed to its new, marked address; a dead object's
  memory is still mapped (the block sweep runs afterward), so reading its clear
  mark bit is safe.

**Pinning is explicitly NOT the mechanism.** `id`'d objects are not pinned —
that would defeat Immix compaction. (The one address-keyed, pinned precedent —
`pyobj`, which carries an address-keyed finalizer — is deliberately not
extended.)

### Receiver matrix — a superset of the `is` domain

`id`'s domain is a **superset** of the `is` operator's identity domain
(`is_identity_ty`, `crates/sema/src/lib.rs`). It admits everything `is` admits,
so wherever `a is b` type-checks, `id(a)` / `id(b)` do too and the guarantee is
always expressible; and it admits the extra heap reference objects `is` currently
treats as value-like, where the biconditional is simply vacuous (never
incoherent).

| Receiver | `id(x)` | note |
| --- | --- | --- |
| `list` / `dict` / `set` / `heap` / `deque` / `oset` / `atomicarray` / `chan` | OK | in the `is` domain |
| `Optional[T]` / `ContextVar` / `CtxToken` / crypto ctx | OK | in the `is` domain |
| reference `struct` | OK | in the `is` domain (non-`value` struct) |
| `str` / `bytes` / `bytearray` / `tuple[T]` | OK | heap object; `is` treats as value-like (vacuous) |
| data-carrying (tier-3) `enum` | OK | boxes to a heap object |
| bare scalar (`int*`/`float*`/`bool`/`char`/…) | error | value, no heap identity |
| `value struct` | error | inline value |
| by-value `tuple` `(a, b)` | error | inline value |
| `strview` / `bytesview` | error | borrowed (ptr, len) pair |
| `Any` | error | tagged (desc, data) pair |
| interface value | error | fat pointer, not an object |
| tier-1 (scalar-tag) `enum` | error | scalar discriminant |
| function value (`fn(...)->...`) | error | code pointer, not an object |
| `Unknown` / `Py` | OK (silent) | dynamic — no cascade; runtime falls back to the stable address |

A rejected value type is `ZAP4024`, naming the reference-vs-value distinction.
The result type is always `int64` (Python returns an `int`; `int64` holds the
token). `id` never raises; `zap_object_id` is total (null -> 0; a non-GC pointer
reached through a dynamic receiver -> its stable address folded to a positive
`int64`).

`id` is a **soft** builtin: `id` is a very common identity-function name, so a
user-defined `id` (`def id[T](T x) -> T`, or a non-generic one) shadows the
builtin at both sema and lowering — the call resolves to the user function.
This preserves the pre-#2192 freedom to define `id`, and is why the builtin arm
is guarded on "no user `id` in scope" rather than claiming the name
unconditionally the way `type` / `dir` / `callable` do.

### Boehm (non-moving) parity

The Boehm build keeps the SAME lazy-hash semantics (not a raw address), so `id`'s
observable behaviour is identical across backends. It is simpler: a Boehm object
carries no Zap header, so table **presence** is the witness (no header bit), and
addresses never change (no migration). The token draw and collision-redraw are
identical. The entries are not purged there (the conservative collector runs no
Zap sweep hook); this is a bounded growth over the set of distinct addresses ever
passed to `id` (freed addresses are reused, and a reused address re-serves its
entry to the new sole-live occupant — still unique among live objects), accepted
for the non-default backend and recorded as a follow-up.

### Coexistence with `#1730` / `Any`

Type identity (`type()` / `Any`) uses the descriptor pointer (the word-0 high
bits) plus the descriptor's `type_id`; the identity bit is bit 2, independent of
both, so it does not perturb `type()` / `Any`.

## Consequences

- `id(x)` ships for the whole heap/reference receiver matrix above, with the
  locked `a is b <=> id(a) == id(b)` equivalence and lifetime stability, on both
  GC backends.
- Every heap object costs one already-free header bit; only an `id`'d object
  costs a side-table slot.
- Runtime behaviour (stability across forced collections, `is` agreement,
  distinctness, uniqueness at scale) is covered by the `id_*_2192` golden
  programs; the receiver matrix (the value-type rejection) is a host sema test,
  `crates/sema/tests/id_receiver_2192.rs`.
- The migration hook is general; widening the movable set (currently only atomic
  buffers and one-object strings move) needs no new identity machinery.

## Follow-ups

- Boehm does not purge dead identity-table entries (bounded growth); a Boehm
  finalizer-driven purge is a possible refinement.

<!-- Related: the moving Immix collector (ticket #120); the object header macros
in crates/codegen/src/runtime/gc.inc.c; the `is` identity operator (#611, D18);
`type()` / `Any` descriptors (#1730, decisions/lang/1724-any-type.md). -->
