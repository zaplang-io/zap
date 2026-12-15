# Zap C FFI — design (D-0012)

Authoritative design for Zap's **C foreign-function interface**: calling existing
C libraries from Zap, and the ABI/GC/build contract that makes it sound under the
default **precise, moving Immix** collector.

**Decision key:** this is the design backing **D-0012** ("Interop: Python-first,
C later"). D-0012 currently records C FFI as *deferred*. Accepting this design
flips C FFI from deferred to **Experimental** (per `STABILITY.md` §1.5 / §4); the
DECISIONS entry and status change land in the first implementing PR, not here.

**Status:** Proposed (pending review).

Each top-level section (§3–§14) is sized to become one ticket; §15 is the epic +
sub-issue breakdown.

---

## 0. Problem & scope

Zap wants a large ecosystem of official non-core packages (`zaplang-io/zap#333`):
database drivers (`postgres`, `mysql`, `mongodb`, `redis`…), messaging
(`kafka`, `nats`, `rabbitmq`…), `grpc`, `kubernetes`, cloud SDKs, and more. For
most of these, a mature, battle-tested **C library already exists** (libpq,
hiredis, librdkafka, OpenSSL, libxml2, SQLite, …). Re-implementing each wire
protocol in pure Zap is the difference between an **L/XL** ticket and an **S/M**
one, and it forfeits decades of hardening.

A C FFI is the lever: bind the C library once, wrap it idiomatically, ship the
package. This document specifies how that binding works **without breaking the
garbage collector or the scheduler**, which is the entire difficulty.

### Goals

- Call C functions from Zap with near-zero per-call overhead (direct `call`, no
  marshalling interpreter).
- A **sound** contract for passing Zap-managed memory to C under precise, moving
  Immix — no use-after-free, no premature collection, no stale pointers.
- Reuse existing C libraries statically-linked into Zap's self-contained binary.
- A two-layer package convention (`-sys` raw bindings + safe wrapper) that scales
  across the `#333` ecosystem.

### Non-goals (for this design)

- Exposing Zap *as* a C library for other languages to consume (reverse FFI) —
  separate future work.
- C++ interop (name mangling, exceptions, vtables) — out of scope; wrap a C shim.
- A stable Zap↔Zap binary ABI — explicitly rejected by D-0021 / `STABILITY.md`
  §1.5; unchanged here.
- Automatic header → binding generation (`bindgen`-style) — desirable, tracked as
  a later tooling ticket (§15), not required for v1.

---

## 1. Why Zap does **not** copy Python's C-extension model

Python's C extensions (`PyObject*`, refcounts, `PyInit_*`, runtime-loaded `.so`
plugins) exist because CPython is an **interpreter** that dynamically loads
native plugins and hands them interpreter-internal objects. All of that is
interpreter-ABI glue.

Zap compiles **whole-program, ahead-of-time** via LLVM (D-0009, D-0021). The
natural model is therefore **plain C FFI resolved at link time** — the Rust
`extern "C"` / Go cgo / Zig model — not a plugin ABI. Two consequences:

1. **Static linking makes *consuming* C easy, not hard.** The C library is
   archived into the binary; calls resolve to direct symbols. The toolchain
   already does exactly this for `zaprt` (the C runtime) and for the CPython
   embedding (`ZAP_HAVE_CPYTHON`, D-0012 / I#27). FFI generalizes an existing
   capability.
2. The hard part is **not** the call. It is the **GC and scheduler contract** at
   the boundary, which §2 and §7 specify.

---

## 2. The GC contract (the hard core)

> This section is the load-bearing one. Everything else is mechanism around it.

Zap's **default** collector since **I#116** is **precise Immix** with
**opportunistic moving evacuation** (I#120). **Boehm** remains a selectable
alternate backend, untouched by the Immix work. The two have *opposite* FFI
properties, and the contract below is written to the **stricter** one (precise +
moving) so that correct code is automatically correct under Boehm too — never the
reverse.

### 2.1 What precise + moving means for a pointer handed to C

- **Precise.** The collector finds roots *only* through the per-coroutine
  **shadow stack**: codegen gives every pointer-typed SSA value a `gcframe` slot
  and stores it at its def site (I#167); the marker traces object fields via
  per-type layout descriptors. **C memory has no descriptors and no shadow
  slots.** Therefore a Zap pointer that lives *only* inside a C struct or C-held
  location is **invisible** to the collector → it will be freed at the next GC.
  (Boehm, being conservative, would have scanned C memory and kept it alive. The
  default collector will not.)

- **Moving.** Evacuation (I#120) relocates live objects out of sparse blocks and
  **rewrites the shadow slots**; compiled code observes the new address via
  **load-at-use** (reload the slot at every use after a safepoint). A raw address
  handed to C is **not** a shadow slot, so after an evacuation it is **stale** →
  dangling. Today only `zap_desc_atomic` leaf buffers are in the movable
  whitelist, but PRECISE user structs are an anticipated future movable class —
  **FFI code must not assume "my object won't move."**

### 2.2 The three rules for passing Zap memory to C

**Rule 1 — PIN anything whose address escapes into C.**
A pinned object is excluded from evacuation. The evacuator **already has this**:
its "mark-in-place-first" set pins the `G` object, green stacks, `Scope`,
`ZapChan` and their raw buffers (precisely because they are "held by raw C
pointers … that are NOT GC slots and would dangle"), the reflection/signal
tables, LOS, and **any object with a registered finalizer**. The FFI pin
primitive reuses this path.

**Rule 2 — ROOT anything C retains across a safepoint.**
Because the precise collector won't discover C-held pointers, a Zap pointer that
must stay live while only C holds it is registered in the global root table
(`zap_groots`, already a trace root). Pin (Rule 1) keeps it from moving; root
(Rule 2) keeps it from being collected. Together: the **handle** pattern.

**Rule 3 — the C-call boundary is the precise-scan limit.**
The collector can precisely scan a Zap stack (shadow slots) but **not** a C
frame. Entering C is a **safepoint boundary**: the shadow stack up to the last
Zap frame is the root set; C frames are opaque. Anything C transitively needs
must be reachable from pinned+rooted state, never from a value that exists only
in a C register/frame.

### 2.3 Mutation / write-barrier rule

Immix today is stop-the-world mark-sweep-evacuate, so no write barrier does any
work yet. One barrier hook already exists in the ABI: reassigning a **mutable
module-level pointer global** (D-0112, #663) emits `zap_gc_write_barrier(&slot)`
after the store — a linkable no-op today (the collector re-scans every static
root each cycle), reserved for a future generational/incremental mode that would
not. Load-at-use and any such future barrier assume Zap heap pointer slots are
only written by Zap code. Therefore **C code must not store a Zap pointer into a
Zap object's pointer field or into a Zap static root slot** except through a
runtime helper that performs the (current or future) barrier. C may freely read
Zap data and write into *C* or into Zap **atomic/leaf** buffers (no pointer
slots).

### 2.4 Precedent already in tree

`pyinterop` (I#27) ships the pattern: a `ZapPy` object that escapes into CPython
is pinned (finalizer-registered → mark-in-place) and finalized when collected.
The FFI contract is a generalization of this proven case, not a new GC story.

### 2.5 Collector choice as an explicit FFI lever

Because Boehm is still a supported backend (conservative, non-moving → trivial C
interop, at the cost of Immix throughput/locality), an FFI-heavy program *may*
select `gc-boehm`. The ABI contract is written to precise-moving Immix so the
same source is correct under both. "Which collector for FFI-heavy builds" is a
documented, supported choice, not a forced default.

---

## 3. Surface syntax

> Illustrative; exact spelling is owned by the syntax/grammar ticket and must
> conform to `SPEC.md` (`def`, type-first declarations D-0003, indentation
> blocks D-0002) and update `docs/GRAMMAR.ebnf`.

Raw declarations live in an `extern` block; linkage in a `link` block:

```zap
extern "c":
    def sum_of_squares(int64 n) -> int64
    def PQconnectdb(cstr dsn) -> cptr[PGconn]
    def PQstatus(cptr[PGconn] conn) -> int32
    def PQfinish(cptr[PGconn] conn) -> void

link:
    system "pq"          # -lpq from the system
    # or: static "pq"    # link libpq.a
    # or: source "csrc/shim.c"   # compile + link vendored C
```

`cstr`, `cptr[T]`, `cvoid`, and the `c_*` primitive aliases (§4) are the FFI
type vocabulary. A call into an `extern "c"` function emits the boundary
transition (§2.3, §7) around a direct `call`.

C-compatible aggregates use a decorator (consistent with `@derive`,
`decorators-26`):

```zap
@repr(c)
struct Timespec:
    int64 tv_sec
    int64 tv_nsec
```

---

## 4. Type & ABI mapping

| Zap | C | Notes |
|---|---|---|
| `int8/16/32/64`, `uint*` | `int8_t`…`uint64_t` | fixed-width, explicit |
| `c_int`, `c_long`, `c_size`, `c_char` | `int`, `long`, `size_t`, `char` | platform-width aliases |
| `float32/64` | `float`/`double` | |
| `bool` | `_Bool` | 1 byte |
| `cptr[T]` | `T*` | raw, non-GC pointer |
| `cvoid` / `cptr[cvoid]` | `void` / `void*` | opaque |
| `cstr` | `const char*` | NUL-terminated; see below |
| `@repr(c) struct` | `struct` | C layout: field order, padding, alignment |
| C bitfields | — | reuse C-style bitfields (I#173) |
| `cfn[(A,B) -> R]` | function pointer | `def`/`extern`/`lambda`/local `fn` value (§6, §6a) |

- **`@repr(c)`** guarantees C field order/padding/alignment (vs Zap's own value
  struct layout D-0051/D-0067, which is unspecified). This is the main new
  layout work; it extends value structs (I#75) and C bitfields (I#173).
- **Strings/bytes.** Zap `str`/`bytes` are GC objects with a header; they are
  **not** C strings. Crossing the boundary either (a) borrows a pinned pointer to
  the payload for the duration of a call (atomic buffer, safe to pin), or (b)
  copies into a C buffer. `cstr` marshalling helpers live in the FFI runtime.
- **Arrays/slices.** A numeric `array[T]` crosses as `(ptr, len)`: its element
  buffer is a pointer-free atomic leaf, pinned for the call's duration via
  `with pin` (#2237). `p.ptr` is the first element's base — an opaque `cptr[cvoid]`
  carrier whose C element type is set by the `extern` decl (`cptr[float64]`,
  `cptr[int32]`, …; `bool` → `cptr[uint8]`, `complex128` → `cptr[cvoid]` carrying a
  C99 `double _Complex` / `fftw_complex`) for the supported dtypes
  (`int8/16/32/64`, `uint8/16/32/64`, `float32/64`, `bool`, `complex128`) — and
  `p.len` is the **element count** (all dims, row-major flattened), not a byte
  length. A `complex128` element is two contiguous `f64` lanes `(re, im)`, 16
  bytes, **byte-identical** to C99 `double _Complex` (C99 §6.2.5p13), so it
  marshals like the real dtypes (#2247, verified by the `borrow_complex` golden on
  x86-64 and aarch64; this lifted the earlier #2237 deferral). The borrow is the
  array's own
  buffer (no copy), so C may read AND write it in place; it is sound only for a
  C-contiguous array, so a non-contiguous/strided view (`xs[::2]`, a transpose) is
  rejected at runtime with a catchable `ValueError` (copy it with `array(a)` first
  if needed). A contiguous array of any rank is handed over flattened; exposing
  shape/strides to C is deferred. See §5.1.

---

## 5. Memory ownership & lifetimes

Two heaps coexist: the Zap GC heap and C's `malloc` heap. The boundary rules:

- **Zap → C (short).** For a value passed into a call and not retained past it,
  pin for the call duration:

  ```zap
  with pin(buf) as p:
      c_write(fd, p.ptr, p.len)   # buf cannot move or be freed inside the call
  ```

- **Zap → C (retained).** For a pointer C keeps (callback userdata, a stored
  handle), use a rooted+pinned **handle** (Rules 1+2); release explicitly or when
  the owning wrapper is finalized.

- **C → Zap (C owns).** A C resource (`PGconn*`, `FILE*`) is wrapped in a Zap
  object whose **finalizer** calls the C free function (`PQfinish`, `fclose`).
  This is RAII-via-GC and reuses Immix finalizers (I#92) — the same mechanism
  that already pins the object.

  ```zap
  struct Conn:
      cptr[PGconn] raw
  # finalizer registered at construction -> PQfinish(raw) on collection
  ```

- **Atomic buffers.** Memory handed to C that holds **no** Zap pointers is
  allocated as `zap_desc_atomic` (leaf) so the marker never scans it for
  pointers — cheaper and avoids false retention.

### 5.1 The FFI-4 surface (#544)

The rules above are realized by the user-facing `ffi.*` module and two blessed
with-head intrinsics (shipped in FFI-4; the GC-safety core is FFI-3):

```zap
# Zap -> C (retained): a releasable rooted+pinned handle
auto h = ffi.root(obj)        # Handle: obj stays live AND fixed while C holds it
...                            # C may retain obj across safepoints
h.release()                    # explicit + idempotent; also auto-releases if the
                               # Handle is itself collected (leaks nothing)

# Zap -> C (fresh buffer): a pointer-free atomic leaf, pinned for the block
with leaf(1024) as b:
    c_read(fd, b.ptr, b.len)   # b is never scanned; a pointer C writes in it is
                               # not falsely retained

# Zap -> C (string): copy to a NUL-terminated C string (embedded NUL -> ValueError)
auto cs = ffi.to_cstr(name)
with pin(cs) as p:
    PQconnectdb(p.ptr)         # p.ptr : cptr[cvoid], accepted by a cstr parameter

# Zap -> C (numeric array): borrow the contiguous element buffer in place (#2237)
array[float64] xs = ...
with pin(xs) as p:
    cblas_dscal(p.len, 2.0, p.ptr, 1)  # p.len = element count; p.ptr the element
                                       # base. C writes land in xs (borrow, no copy);
                                       # a strided xs raises a catchable ValueError.

# C -> Zap (string): copy a C const char* into a GC str (NULL -> ValueError)
str msg = ffi.from_cstr(PQerrorMessage(conn))

# C -> Zap (C owns): a C free fn runs once, with the wrapped cptr, on collection
struct Conn:
    cptr[PGconn] raw
# ffi.on_finalize(c, PQfinish, c.raw)  registered at construction (RAII-via-GC)
```

The releasable root table is **dynamically grown** and its handle ids are
**generation-tagged**, so a stale or double release is a safe no-op that never
frees a reused slot's later occupant. `ffi.on_finalize` reuses the I#92 finalizer
exactly (one-shot, post-sweep, backend-uniform) and is the accepted v1 surface; a
`@c_free(fn)` decorator over the same register is a possible future sugar, not v1.

### 5.2 C-buffer lifetime

A `cptr`/`cstr` returned **from** C points into C's heap; Zap never GC-frees it.
Treat it as **borrowed**: copy out what you need (`ffi.from_cstr`) and do not retain
the raw pointer past the C object's lifetime. If C **transfers ownership** of a
resource, wrap it in a Zap struct and register the C free function with
`ffi.on_finalize` so it is released exactly once when the wrapper is collected —
never free it twice, and never hand a still-referenced C pointer to the wrapper.
Conversely, a Zap buffer handed to C is valid only where it is **pinned**: `pin`/
`leaf` keep it fixed and live only for their block, and a rooted `Handle` only
until `release()` (or the handle's own collection). C must not keep a raw Zap
address past that window.

---

## 6. Callbacks (C calling into Zap)

A C function pointer is a bare code address; a Zap function value/closure (I#163)
is a fat record. The primary pattern is a **non-capturing** function passed as
`cfn`, with state carried through C's conventional `void* userdata` (a rooted
handle when it references Zap memory). A **capturing** closure (a `lambda` / local
`fn` value) is also admissible — FFI-6a (#2259), below — by rooting the closure
record and recovering it in a per-site thunk, with the two documented limitations
noted there. A callback is the §2 Zap→C boundary **run in reverse**: the callback
body must re-enter the Zap world — registering its thread with the GC if C spawned
it (§7) — before touching any Zap object.

**FFI-6 (#546) ships the non-capturing surface; FFI-6a (#2259) adds capturing
closures.** Both are **Experimental**.

A `cfn` is the **only** way C reaches Zap code: program functions are emitted with
internal linkage (#2454, `decisions/runtime/2454-program-functions-internal-linkage.md`),
so there is no by-name export of a Zap `def` to C, and a `def` named like a C
symbol (`read`, `open`, `strcmp`, …) neither captures the runtime's libc calls nor
interposes the symbol for linked shared libraries. Passing such a `def` as a `cfn`
works as usual — the trampoline's address is taken, not its name.

```zap
extern "c":
    # A C library that stores a callback + an opaque userdata token.
    def install(cfn[(c_int, int64) -> c_int] cb, int64 userdata) -> cvoid

struct EventCtx:
    int64 events

# (1) a NON-CAPTURING top-level `def` coerces to a `cfn` BY BARE NAME only.
def on_event(c_int code, int64 userdata) -> c_int:
    # (2) recover the rooted Zap object the token names (generation-validated).
    EventCtx ctx = ffi.from_handle(userdata)
    ctx.events = ctx.events + 1
    return 0

def main():
    ctx = EventCtx(0)
    auto h = ffi.root(ctx)           # Handle; its id is the token
    install(on_event, h._id)         # C may now invoke on_event, on any thread
    ...
    h.release()                      # ends the hold; from_handle then raises
```

- **`cfn[(A, B) -> R]`** is a C function-pointer type — a bare C-ABI code address,
  **strictly disjoint** from a Zap `fn(...) -> ...` value (I#163): the two never
  convert in either direction. The callback signature's parameter and return types
  must themselves be C-ABI. `cfn` appears only in an `extern "c"` signature.
- **Coercion** admits a **bare top-level `def`** (non-capturing by construction),
  an **`extern "c"` function's own address**, or — FFI-6a (#2259) — a **`lambda`**
  or a **local `fn(...) -> ...` value** of a matching signature. A bound method, a
  non-function value, or a signature mismatch is still rejected
  (`ZAP5160`/`ZAP5161`). A `def` is handed to C through a synthesized C-ABI
  reverse-boundary trampoline `<f>$cfn`; an `extern` fn through its raw symbol (it
  is already a C function — no trampoline); a closure through a per-site thunk that
  recovers the rooted closure record (FFI-6a, below). `cfn` stays **strictly
  disjoint** from `Ty::Func` throughout — C only ever receives a bare code address,
  never a closure record.
- **Userdata** is a Zap object rooted with `ffi.root(obj)` (§5): its
  generation-tagged handle **id** (`h._id`, an `int64`) is the token handed to C
  (ABI-compatible with a C `void*` on LP64). Inside the callback,
  **`ffi.from_handle(token) -> T`** recovers it; a stale, released, or
  reused-slot id raises a catchable `ValueError` rather than reading a different
  object (the generation tag). The recovered type `T` is fixed by the binding; the
  FFI layer is unsafe (§11), so it is the programmer's assertion.
- **The reverse boundary** is mechanized in `<f>$cfn`: `zap_ffi_cb_enter`
  registers the (possibly C-spawned) thread as a GC mutator and makes it ACTIVE
  **before any Zap heap access** — under Immix it reuses `zap_mutator_register`
  (idempotent) + `zap_leave_blocking`, exactly as the main thread is a
  `cur_m == NULL` registered mutator; under Boehm it `GC_register_my_thread`s a
  thread not created via `GC_pthread_create`. `zap_ffi_cb_leave` marks the thread
  GC-safe on the way back to C, and a pthread-TSD destructor unregisters a foreign
  thread at thread exit. So a callback fired on a thread the runtime has never
  seen is sound under both collectors.
- **An uncaught Zap exception** reaching the callback boundary cannot unwind across
  the C frame. By default the trampoline **aborts** (`zap_ffi_cb_abort`). An author
  who wants the C library to see the failure instead wraps the coercion
  **`ffi.callback(f, on_uncaught=<sentinel>)`** (FFI-6b / #2260): the landing pad
  then catches the exception, marks the thread GC-safe, and returns `<sentinel>` to
  C, and the program continues. The sentinel is type-checked against the `cfn`
  return at the coercion site — an integer literal for an integer return, `0`/NULL
  for a pointer return, omitted for a `void` callback (swallow and return) — and
  must be a compile-time literal (`ZAP5169` otherwise); a bare callback name keeps
  the abort default. The caught exception is dropped silently in v1 (surfacing it is
  a possible future extension). Only the landing-pad tail differs — the
  reverse-boundary GC re-entry above is unchanged.

  ```zap
  extern "c":
      def set_cmp(cfn[(c_int) -> c_int] cb) -> cvoid
  set_cmp(ffi.callback(compare, on_uncaught=-1))   # compare raises → C sees -1, no abort
  ```
- **v1 limitation** (tracked follow-up): a callback runs as a bare registered
  mutator with **no scheduler P** (allocate/compute/raise are fine; it does not
  schedule heavy work).

### 6a. Capturing-closure callbacks (FFI-6a / #2259) — Experimental

A `lambda` or a local `fn(...) -> ...` value with a captured environment also
coerces to a matching `cfn`. A C function pointer has no env slot, so the closure's
per-instance captures are carried across the boundary through an FFI-4 **rooted
handle**:

```zap
extern "c":
    def set_cb(cfn[(int64) -> int64] cb) -> cvoid

def main():
    int64 base = 1000
    set_cb(lambda n: n + base)   # `base` is captured and survives across the boundary
```

Each closure-valued `cfn` argument is a compile-time **coercion site** with its own
machinery:

- a module-global `int64` slot holding the live closure's rooted handle id (an
  ordinary scalar, never a GC root);
- a synthesized per-site thunk `__zap_cfn_site<K>` whose bare C-ABI address is
  handed to C.

At the site, in the GC-ACTIVE caller: `zap_ffi_unroot` the slot's previous handle
(a safe no-op on the initial `0`), `zap_ffi_root` the closure (so its environment
survives a collection — the FFI root table is marked by the collector), store the
new id, and hand C the thunk's address. The thunk is the FFI-6 reverse boundary
with the static callee replaced by the live closure: `zap_ffi_cb_enter` →
`zap_ffi_deref(slot)` → invoke the closure on the exception edge → `zap_ffi_cb_leave`
→ return. An uncaught exception keeps the **FFI-6 abort default** (catch inside the
closure; the `ffi.callback` sentinel is a bare-`def` feature). No new runtime symbol
and no new IR instruction — the mechanism is the shipped FFI-4 root table + FFI-6
reverse boundary + the existing closure-call path.

**Two documented limitations (acceptable for the Experimental acceptance scope —
synchronous and C-spawned-thread callbacks that complete):**

1. **One live closure per coercion site.** Re-coercing the same site (e.g.
   registering closures in a loop) releases the prior handle and keeps only the
   **last**. A register-and-keep-**many** API (an event-loop registry) wants the
   non-capturing `def` + `ffi.root(userdata)` pattern (§6) instead — or a future
   bounded-pool / libffi design.
2. **A bounded inert handle leak.** A site that is never re-coerced leaves its one
   rooted handle live until process exit (at most one per site — bounded, never
   unbounded growth).

---

## 7. Blocking calls & the scheduler

A synchronous C call blocks the OS thread (M) it runs on. Historically Zap was
**M:P 1:1 with no P-handoff** (I#119, "deferred"), so a blocking C call pinned
its M and **stalled that P's coroutines** with no escape — and `≥ MAXPROCS`
concurrent blocking calls could starve or deadlock the whole scheduler.

**P-handoff lands in FFI-0 (I#540, the prerequisite of this epic).** The
scheduler can now hand a `P` off an `M` that is stuck in a blocking call:

- **Entering C** (`zap_entersyscall`) flips the coroutine/thread to an *in-C*
  state so the collector treats its Zap stack as frozen at the boundary (§2.3)
  and STW waits correctly — this reuses the existing GC-safe
  `zap_enter_blocking` bracket — and marks the M's P `_Psyscall` so it is
  eligible for handoff. It does **not** hand off synchronously (cheap fast path).
- **Potentially-blocking** `extern` calls (annotated, or all of them by default
  in v1) are then covered by one of:
  - **(a)** the FFI-0 P-handoff: the preemption monitor retakes a P left in
    `_Psyscall` past a threshold and hands it to an idle/new M (worker Ms are
    dynamic, Go-style), so the scheduler keeps running other coroutines on a
    fresh M; the returning call reacquires a P via a fast-CAS → idle-P →
    re-enqueue ladder (`zap_exitsyscall`). This is the path for **synchronous**
    C libraries (libpq sync, SQLite, compression/crypto leaf calls).
  - **(b)** for libraries exposing a non-blocking fd (libpq async, hiredis),
    wire the fd into the existing **netpoller** (I#80) and never block an M at
    all — the preferred path for the DB/network packages, independent of FFI-0.
- **Exiting C** (`zap_exitsyscall`) rendezvouses at a safepoint (may briefly
  block if a GC is in progress — `zap_leave_blocking`) before resuming Zap
  execution.

FFI-0 ships the scheduler **primitive and a stress harness only**: the existing
`zap_enter_blocking` callers (`os_fs`/`net_http`/`time`/`threading`) keep their
GC-safe-but-no-handoff behavior and are upgraded to the handoff path in a later
PR, and wiring the primitive to real `extern` C calls is FFI-3. The mechanism and
its locked design forks (full dynamic Ms, monitor-retake, scope) are recorded in
`decisions/runtime/540-ffi0-p-handoff.md`. FFI-0 is runtime-only — it adds no
user-visible FFI surface, so the STABILITY.md Experimental flip waits for the
first user-facing FFI PR.

**This was the single biggest runtime dependency and is tracked as the FFI-0
blocker ticket in §15.**

---

## 8. Error handling

C reports failure via return codes / `errno` / out-params. The **safe wrapper**
layer (not the raw `-sys` layer) translates these into Zap's typed exceptions
(exceptions shipped via LLVM unwinder). `errno` is read immediately after the
boundary returns (before any Zap code that could clobber it). No C error code
crosses into user-facing Zap APIs unwrapped.

**FFI-5 (#545) ships this as an opt-in surface, additive over the FFI-3 boundary.**
The raw `extern "c"` call is unchanged (returns the raw code unwrapped); a caller
opts into translation per call site:

```zap
# errno convention: fails on -1 (int) / NULL (pointer) by default
fd   = ffi.checked(open(path, flags))            # -> OSError family on failure
h    = ffi.checked(fopen(path, mode))            # NULL + errno -> OSError family
n    = ffi.checked(some_call(x), fails=0)         # non-standard int sentinel
m    = ffi.checked(other(x), fails_negative=true) # fails when return < 0
# returned error code (the code IS the error; no errno)
rc   = ffi.checked_code(sqlite3_open(path, out), ok=0)
```

- `errno` maps to the existing hierarchy: `ENOENT` → `FileNotFoundError`, every
  other errno → `OSError`; message `"<fn>: <strerror>"`. A returned error code
  (no errno) maps to `OSError` with `"<fn>: error code <rc>"`. (A dedicated
  `FFIError ⊂ OSError` is a tracked follow-up, not minted in v1.)
- **The capture rule is mechanized:** `errno` is thread-local libc state and the
  FFI-0 boundary exit `zap_exitsyscall` clobbers it (it waits out a GC and may
  hand off the P / run the scheduler), so the checked lowering reads `errno` with
  `zap_errno_read` in the instruction gap BETWEEN the raw C `call` and
  `exitsyscall`, capturing it into an SSA value the exit can no longer touch. The
  raise is a throwing call, so it unwinds an enclosing `with pin` / `try`.
- **FFI-5 follow-ups (#2241), opt-in, additive over the above:**
  - `ffi.checked(call, errcheck=pred)` replaces the built-in sentinel with a
    user predicate for conditions outside `fails=`/`fails_negative=`. `pred` is a
    bare reference to a top-level `def` (so it captures nothing) taking the
    wrapped call's return value and returning `bool`. It runs AFTER the boundary
    on the raw return value; the errno is still gap-captured, so the raised
    message carries it. Mutually exclusive with `fails=`/`fails_negative=`.
    ```zap
    def failed(int32 rc) -> bool:
        return rc < 0 or rc == 42
    n = ffi.checked(some_call(x), errcheck=failed)
    ```
  - `ffi.checked_code(call, ok=0, strerror=fn)` renders the raised `OSError`
    message with the library's own domain text. `fn` is a bare `extern "c"`
    `(int) -> cstr` mapper (`gai_strerror`, `sqlite3_errstr`,
    `curl_easy_strerror`, `zError`), called on the cold failure path through the
    normal FFI-0 boundary bracket — it is user-supplied, so it is not assumed to
    be a leaf. Still reuses `OSError` (no new type).
    ```zap
    db = ffi.checked_code(sqlite3_open(path, out), ok=0, strerror=sqlite3_errstr)
    ```
  - `ffi.checked_out(call, code=var, ok=N [, errcheck=pred] [, errno=true]
    [, strerror=fn])` (#2244, #2252) covers a C API that reports failure through an
    **out-parameter** (an `int*` argument the caller passes by address) rather than
    the return value. An `ffi.out(var)` marker in the wrapped call names which
    argument is the out-param; `var` is a bare local of a fixed-width integer type,
    and `code=` names that same variable. The status lives in caller-owned memory
    that `exitsyscall` never clobbers, so — unlike the errno convention — there is
    no gap subtlety: the out-param is read back AFTER the boundary and compared to
    `ok` (default `0`). On mismatch it raises `OSError "<fn>: error code <code>"`;
    `errno=true` maps the out-param code through the errno hierarchy
    (`ENOENT` → `FileNotFoundError`, else `OSError`) and `strerror=fn` renders a
    library-domain message like `ffi.checked_code`'s hook (the two are mutually
    exclusive). `errcheck=pred` (#2252) replaces the `ok=` comparison with a bare
    top-level `def pred(code) -> bool` **over the out-param status code** (mutually
    exclusive with `ok=`, composes with `errno=`/`strerror=` which still shape the
    message). **Note the deliberate parameter-source divergence:** `errcheck=` on
    `ffi.checked` is a predicate over the *return value*, while on
    `ffi.checked_out` it is a predicate over the *out-param code* — on each, the
    predicate is over that intrinsic's own failure signal. The raw return value
    flows out on success. Malformed uses are `ZAP5157` (the `ffi.out` marker),
    `ZAP5158` (the surface), `ZAP5159` (`errno=`/`strerror=` conflict), `ZAP5153`
    (the `errcheck=` predicate), `ZAP5154` (`errcheck=` combined with `ok=`).
    ```zap
    status: int32 = 0
    data = ffi.checked_out(parse(src, ffi.out(status)), code=status, ok=0)
    #   status != 0  ->  OSError "parse: error code <status>"
    ```
- A dedicated `FFIError ⊂ OSError` subtype and a programmatic
  `OSError.errno`/`.code` attribute remain tracked follow-ups (reuse `OSError`
  for now). The surface is **Experimental**.

---

## 9. Allocator strategy

Three options, in order of preference:

1. **Per-library allocator hooks (DEFAULT) — shipped, FFI-8 / #548.** Many
   important C libraries let the caller supply `malloc`/`free`: OpenSSL
   `CRYPTO_set_mem_functions`, SQLite `SQLITE_CONFIG_MALLOC`, zlib `zalloc`/`zfree`,
   libpng, Lua, curl, Python. For these, the `-sys` wrapper registers a shim routing
   that library's allocations to an **accounted, system-`malloc`-backed passthrough**
   — NOT the moving GC (see below) — giving a single per-registration accounting and
   soft-limit choke point. Opt-in, scoped to one library, no global symbol games,
   works under static linking.

   ```zap
   auto a = ffi.allocator()        # an accounted allocator context
   a.set_limit(64 * 1024 * 1024)   # optional soft byte cap; a hook past it returns NULL
   zap_sqlite_install(a.opaque())  # hand the token to the library's own hook API
   ...                             # the library allocates/frees through the hooks
   print(a.live_bytes())           # single accounting choke point, read from Zap
   ```

   The runtime target allocator — `zap_ffi_alloc` / `_free` / `_realloc` / `_calloc`
   / `_usable` over an accounting context — gives C the alignment (`max_align_t`),
   `free`, and content-preserving `realloc` it expects (every allocation carries a
   16-byte size header), tracks live/total bytes + allocation count, and enforces the
   soft limit by returning NULL (never raising across the C boundary). Registration
   is two-tier: **tier 1** declares the runtime canonical shims (`zap_ffi_c_malloc`
   /`_c_free`/`_c_realloc`/`_c_calloc`) as `extern "c"` and passes them by bare name
   to a plain-shape hook API (FFI-6 extern-name → `cfn`, no trampoline); **tier 2** is
   a thin vendored C adapter (FFI-7 `link: source`, including the shipped
   `zap_ffi_alloc.h`) matching a library's own hook ABI (int sizes, an `opaque` arg,
   debug args) and forwarding to the runtime primitives, carrying the context through
   the library's `opaque`/`pAppData` channel. The allocator hooks are always C leaves:
   a Zap `def` is rejected as a hook body because it would re-enter the GC through the
   FFI-6 reverse boundary — unsound in an allocator hook, which a C library may call
   before `zap_gc_init`, while holding its own allocator lock, on an async/signal
   path, or on a thread the collector has never seen (Appendix A hazards 5/6).

   **Why passthrough, not the GC, in v1.** Routing a hook's allocations into the
   precise moving collector is the *segregated C arena* below (option 3 / FFI-11,
   #551, not built): under precise Immix a `zap_gc_alloc_atomic` leaf is moved by the
   evacuator (and the only non-moving mechanism, the FFI-4 pin table, does not scale
   to a library's allocation churn), its payload is under-aligned for C, and entering
   the collector from a hook hits the early/async/reentrancy hazards above. The
   accounted passthrough touches neither the collector nor the scheduler, so it is as
   safe as the `malloc` the library would otherwise have called. The GC-tracked /
   arena-backed allocator target waits on FFI-11.

2. **Split heaps + finalizers (FALLBACK).** For libraries with no allocator hook:
   C uses its own `malloc`; Zap wraps C resources with finalizers (§5). The
   default conservative model.

3. **Segregated C arena (EXPERIMENTAL — shipped, FFI-11 / #551; appendix §A).** A
   **non-moving** region beside the precise Immix heap, into which a trusted leaf
   library's C allocations are routed, so they are GC-region-tracked and bulk-freed
   with a scope. This is the only sound form of "route C memory through the GC"
   under a precise collector, because C memory has no layout descriptor and cannot
   be precisely traced. FFI-11 ships it as a thin **arena-backed C allocator** over
   the already-shipped scope-bound arena (#553, D-0158, `docs/design/arena.md`),
   which is itself non-moving (the evacuator skips arena blocks), `max_align_t`-
   aligned, and bulk-freed at block exit — so **the precise collector model is
   unchanged** and it works under both collectors.

   ```zap
   with arena(cap = 64 * 1024 * 1024) as a:   # the #553 scope-bound non-moving region
       auto ca = a.c_allocator()               # an arena-backed C allocator context
       zap_zlib_install(ca.opaque())           # hand the token to the library's hook API
       ...                                     # the library allocates INTO the arena
       print(ca.reserved_bytes())              # accounting; cap bounds total -> NULL (OOM)
   # arena close -> every library allocation is bulk-freed here, O(regions)
   ```

   The runtime target — `zap_ffi_arena_alloc` / `_free` / `_realloc` / `_calloc` /
   `_usable` over the context (the shipped `zap_ffi_arena.h` header; a tier-2 `-sys`
   adapter forwards to it exactly as FFI-8's tier-2 does) — gives C the 16-alignment
   and content-preserving `realloc`-grow (a fresh arena block + copy) it expects;
   `free` is a no-op (the region is freed as a unit at block exit). The `cap` bounds
   total reservation, returning NULL past it (the library's OOM path; nothing raises
   across the boundary).

   **The leaf/opaque contract (the soundness crux):** the arena is never scanned by
   the collector, so **C must not store the sole surviving reference to a live Zap
   object in arena memory** — to retain a Zap object across a safepoint, C uses the
   FFI-4 handle table (`ffi.root`, §5.1), not this allocator. A `CArena` is an
   `@scoped` value region-bound to its arena and may not escape the block.

   **Eligibility (the gate):** because an arena allocation enters the collector's
   allocation path, this is sound **only** for a library that allocates
   synchronously, on the calling coroutine's own thread, inside the `with arena`
   block. A library that allocates on a background thread, from an async/signal
   path, or before GC init is **ineligible** and must use option 1's system-`malloc`
   passthrough (`ffi.allocator()`) — Appendix-A hazards 5/6 are gated **out** by this
   eligibility rule, not solved. The feature is opt-in and marked Experimental.

   **Conservatively-scanned mode (EXPERIMENTAL — shipped opt-in, FFI-11a / #2281;
   `decisions/runtime/2281-arena-conservative-scan.md`).** The fully-general form —
   so a Zap object reachable *only* through a pointer stored in C-arena memory stays
   live — is a change to the precise collector model and is therefore gated behind an
   explicit opt-in, the startup environment variable `ZAP_FFI_ARENA_SCAN=1`. When
   armed, the precise Immix collector treats `c_allocator()` arena blocks as a
   **non-moving (pinned) conservative root region**: at the start of each mark, every
   pointer-aligned word of used arena memory is resolved — interior pointers included,
   via a per-block object-start bitmap — to the live Zap object it points into and
   **marked in place** (pinned, so the raw C pointer never dangles and is never
   rewritten). It relaxes the leaf/opaque "no sole Zap reference in arena memory"
   contract above into a **trusted-leaf** one: the library may now hold the sole
   reference, provided its stored pointers are plain (not tagged / XOR'd / hidden /
   register-only — those a conservative scan still cannot find) and it allocates under
   the same synchronous, own-thread, in-block eligibility rule. While a scanned arena
   is open, `extern` C calls are made GC-synchronous so the stop-the-world scan always
   reads a quiescent arena (the reentrancy hazard, A-4). **With the variable unset the
   scan's cost and its bounded false-retention risk are never paid: the leaf/opaque
   arena is the default and the heap is byte-identical.** Under the Boehm backend a
   scanned arena is backed by Boehm's own scanned (`GC_MALLOC`) allocator instead of
   the atomic one, so Boehm's existing conservative scan keeps the referenced objects
   live with no new pass and no FFI-boundary change. See §A for the hazard list.

   The **global `malloc` redirect** (musl-only) was evaluated as FFI-11b (#2282,
   closed — not planned) and **will not be built**. It needs symbol interposition,
   which is viable only under a musl / fully-static link mode (`--portable`, #287, is
   **glibc**-static, and glibc defeats interposition — Appendix-A hazard 4); that
   prerequisite is itself not planned. Weighed against the shipped cooperative arena
   and the split-heap + finalizer fallback, the redirect's added value (bulk-free and
   accounting over an *uncooperative* library) is marginal while its hazard surface
   (early/async/foreign-thread `malloc`) is the epic's largest, so it is not worth the
   musl investment. See §16 and §A.

---

## 10. Build & linking

- **Linkage (shipped, FFI-7 / #547).** The `link:` directives (§3) emit real link
  inputs — `system "x"` → `-lx`, `static "x"` → a vendored `libx.a`, `source
  "x.c"` → a compiled vendored object — fed onto the **existing** `zaprt` link
  line (`build_executable`), the same mechanism the stdlib's own optional C
  backends (PCRE2/zlib/OpenSSL/BLAS/FFT) use. Vendored C is compiled with the
  **same toolchain as `zaprt`** (`ZAP_CC` / `ZAP_LTO_CC`), content-cached, as a
  standalone native object. Directives are a **build concern** — they emit no IR;
  they are resolved and validated in the module linker (which knows each
  directive's declaring file), and a `source`/`static` path is rewritten to an
  absolute, in-package path before the back end sees it.
- **Native build step (declarative v1; executable script deferred).** The v1
  "package has C sources / a system-lib dependency; compile/locate, feed the
  linker" step **is the in-source `link:` block itself** — no new `zap.toml`
  section, and no change to the package manager (a dependency's vendored C
  materializes with its source, so `import <lib>_sys` + its `link:` block is all
  the compiler needs). An **executable `build.zap`** package build script — the
  Cargo `build.rs` + `cc`-crate / cgo analogue — is strictly more powerful but is
  **arbitrary code run on the builder's machine for every dependency**; it is the
  **FFI-7a epic (#2264)**, gated on the §13 build-time sandbox (RFC: Discussion
  #2321 — the chosen model is a *compute-only* build script in a deny-all sandbox
  shared with the playground hardening, #255).
- **Build-time sandbox substrate (FFI-7a-1 / #2323).** The deny-all-capability
  confinement that gates the executable `build.zap` has landed as an internal
  substrate (`crate::sandbox`): a process confines itself before running untrusted
  code — no `exec`, no network, no filesystem outside a declared read-set + one
  write dir — Linux-only (seccomp-bpf + Landlock, unprivileged), refusing on a
  host that cannot enforce it. It is dormant: no user-facing surface until the
  executable `build.zap` (#2324) is wired onto it, which stays gated along with the
  trust model for running a dependency's script (#2325).
- **Declarative probe vocabulary (FFI-7a-0 / #2322).** The `link:` block takes two
  **compiler-executed** pkg-config probes — `pkg_config "<mod>"` (the compiler runs
  `pkg-config --cflags --libs <mod>`, feeds the validated `--cflags` to vendored-C
  compiles and the `--libs` to the link) and `cflags_from_pkg_config "<mod>"` (the
  `--cflags` only) — and a one-line **target guard** `when target.os == .<os>:` /
  `when target.arch == .<arch>:` on any directive (reusing the D-0079 conditional-
  compilation predicate surface, os/arch only), active only on a matching host.
  This covers the common `build.rs`/`cc`-crate cases (system-lib discovery +
  per-target flags/sources) with **no code execution by the dependency**: the
  *compiler* runs the fixed probe and validates every emitted flag to the bounded
  `-I`/`-D`/`-L`/`-l` set, so a `.pc` file can neither splice an arbitrary linker
  argument (`-Wl,…`, `-framework`, a bare path, a `@response` file) nor run code.
  Guard selection is evaluated against the host (codegen is host-triple-only).
- **Executable `build.zap` (FFI-7a-2 / #2324).** A package may declare
  `build = "<script>.zap"` to run an executable build script that *computes* its
  native link inputs (the `build.rs`/`cc`-crate/cgo analogue), closing the gap the
  declarative `link:` block cannot (branch on a probe, generate + compile C). The
  script imports the bundled `buildkit` stdlib module and defines
  `def build(buildkit.BuildCtx ctx):`, declaring inputs on the context
  (`link_system`, `link_archive`, `compile_source`, `add_cflag`,
  `generated_source`, `probe_pkg_config`). It is **compute-only** and runs
  **confined**: the compiler module-links + JIT-compiles the script unconfined,
  then applies the #2323 sandbox (read: package tree + probe dir; write: one output
  dir) and calls it. The context's calls emit a validated `@@ZAPBUILD@@` line
  protocol the compiler parses out-of-sandbox and folds into the same
  probe/compile/link path as the static `link:` block, with the same bounds (§13);
  pkg-config is run by the compiler and fed back over a filesystem channel to a
  fixpoint loop (cap 8 passes). **First-party only:** a materialized dependency
  that declares `build` fails the build, citing the #2325 trust model — running a
  dependency's script unvetted is exactly the deferred risk. Linux-only (inherits
  the #2323 sandbox); a macOS backend is deferred.
- **Security (§13).** A `source`/`static` path may not be absolute and may not
  escape the declaring package's own source directory (`..`), a
  `system`/`static`/probe library name must be a bare token, and a probe's emitted
  flags are validated to the bounded `-I`/`-D`/`-L`/`-l` set — so a dependency's
  `link:` block can neither reach an arbitrary file on the builder nor splice an
  extra linker/pkg-config/shell argument. Diagnostics ZAP5163–ZAP5166; a probe
  that pkg-config cannot resolve, or that emits an out-of-set flag, is a build
  error naming the module. The probe runs the `pkg-config` tool (build-only),
  which is itself a build-time dependency like `clang` for `zap bindgen`.
- **Static vs dynamic.** Static link (vendored source or `.a`) preserves Zap's
  self-contained binary (D-0021). Fully-static + some system libs (glibc) is
  hostile; the documented escape hatches are **musl** static builds (the #287
  musl/fully-static link mode — a separate track that reuses FFI-7's vendored-C
  compile and archive-link path) or vendoring the C source. System `.so` linking
  is supported but trades away full staticness. v1 `static` links a vendored
  archive; system forced-static (`-Wl,-Bstatic`) is a tracked follow-up.
- **`-sys` + safe convention.** Each C-backed package in `#333` is two layers:
  `<lib>-sys` (raw `extern` + `link:` + vendored C, explicitly **unsafe**, §11)
  and `<lib>` (idiomatic, safe wrapper depending on `<lib>-sys`). Maps directly
  onto the created repos (`postgres`, `redis`, `grpc`, …).
- **Reach.** Honored by the AOT path (`zap build` / `zap run`). The REPL
  (`zap repl`) does not yet honor `link:` (its runtime dylib is built once per
  session with no module context) — a tracked follow-up.

---

## 11. Safety & the unsafe boundary

- `extern` declarations and `cptr` dereferences are **unsafe**: the compiler
  cannot verify the C signature matches the library, nor that pin/root rules are
  honored. The `-sys` layer is explicitly unsafe; the safe wrapper upholds the
  invariants and exposes only safe Zap types.
- The pin/root/handle rules (§2.2) are a **programmer contract** in v1. A future
  ticket may add static lint ("pointer escapes to C without `pin`") — desirable,
  not required for v1.
- No `cptr` may be dereferenced from safe Zap code.

---

## 12. Stability

Per `STABILITY.md` §1.5 / §4, the C FFI surface ships **Experimental** when it
lands and is governed by the stability policy from then on. The `zaprt`/GC/ABI
internals it rests on remain **Internal** and may change between compiler
versions; FFI bindings are recompiled with the program (whole-program model), so
there is no cross-version binary-ABI promise for Zap itself — only the **C** side
follows the platform C ABI. The experimental arena-backed C allocator (§9 option
3 / FFI-11) is the most guarded part of the surface: opt-in (`a.c_allocator()`),
for trusted leaf libraries under the eligibility rule above, with the leaf/opaque
"no sole Zap reference in arena memory" contract — its shape may change. Its
conservatively-scanned form (FFI-11a / #2281) ships as an explicit opt-in
(`ZAP_FFI_ARENA_SCAN=1`), also Experimental and trusted-leaf; the
global-`malloc`-redirect form is not yet built.

---

## 13. Security considerations

- FFI is an unsafe, memory-unsafe boundary by nature; a buggy or hostile C
  library can corrupt the Zap heap. Official `-sys` packages vendor pinned,
  audited C sources and record provenance.
- The package-manager native build step runs a C compiler on dependency source —
  it must run under the same supply-chain controls as the registry (I#236 index
  checks) and should be sandboxed.
- The global-`malloc`-redirect appendix (§A) is gated and off by default for the
  reasons in its hazard list.

---

## 14. Testing strategy

The five requirements below are normative. The "**As shipped**" notes record how
FFI-9 (#549) satisfies each across the merged FFI-0..FFI-8 + FFI-6b stack; see
`decisions/runtime/549-ffi9-test-matrix.md` for the full audit.

- **Golden tests green under BOTH collectors** (gc-immix and gc-boehm),
  deterministic output, **no exact heap-byte assertions** (GC byte counts are
  non-deterministic across triggers).
  *As shipped:* every FFI golden — `tests/golden/ffi_*.zap` and the
  `tests/golden_projects/ffi_{alloc,link}_*` projects — runs under both collectors
  via the `full` and `arm64` CI jobs' `gc: [gc-immix, gc-boehm]` matrix. The
  immix-only runtime self-tests in `crates/driver/tests/gc.rs` are deliberately
  single-collector because they assert *prompt precise reclamation* (which Boehm's
  conservative scan cannot guarantee); the both-collector behavioural coverage of
  those same seams is the goldens. **On heap bytes:** the `ffi_alloc_*` fixtures
  print `live_bytes()`/`total_bytes()`, but those are the FFI allocator-hook's own
  **request accounting** (the C library's deterministic malloc/free pattern routed
  through the accounted passthrough), **not** GC heap bytes — deterministic by
  construction, so they are not the kind of non-deterministic GC byte count this
  rule forbids.
- **Move-stress with C escapes:** allocate, hand pinned pointers to a C shim,
  force evacuation, assert the C shim still sees valid data and the program
  result is unchanged (models `immix_evac_pinned`).
  *As shipped:* `tests/golden/ffi_boundary.zap` → the `move_stress` case.
- **Leak/UAF:** run the FFI goldens under ASan/Valgrind in CI.
  *As shipped:* the `ffi-asan` CI job (introduced in FFI-9) builds the runtime
  with `-fsanitize=address` via `ZAP_CC_EXTRA` and runs the FFI golden subset
  (`ZAP_GOLDEN_ONLY=ffi_`) under gc-immix — the precise moving collector, where
  pin/root UAF risk lives — with LeakSanitizer on. No Valgrind lane: ASan covers
  the leak/UAF intent at far lower cost on the LLVM-built runtime. Before FFI-9
  no sanitizer lane existed, so the pre-FFI-9 FFI ADRs' "+ ASan on CI" wording was
  aspirational for the ASan dimension; it is enforceable from FFI-9 onward.
- **Boundary/GC:** a C callback that triggers a Zap allocation + GC while C holds
  a rooted handle; assert no premature collection.
  *As shipped:* `tests/golden/ffi_cb.zap` → the `root_gc` case (the callback
  churns to force a collection, then recovers the `ffi.root` handle intact).
- Per the local-Docker constraint, CI is the sole gate for the full
  multi-collector matrix (and for the ASan lane).

---

## 15. Phasing — epic & sub-issues

Proposed epic: **"C FFI (D-0012)"**. Sub-issues, ordered by dependency:

1. **FFI-0 · P-handoff prerequisite** (runtime) — scheduler P-handoff so a
   blocking C call doesn't stall a P (§7). *Blocks the blocking-call story; the
   netpoller path (§7b) can land independently for async-fd libraries.*
2. **FFI-1 · `extern`/`link` syntax + grammar** (§3) — parser, `GRAMMAR.ebnf`,
   SPEC.
3. **FFI-2 · Type & ABI mapping + `@repr(c)`** (§4) — C layout for structs,
   `c_*` primitives, building on value structs (I#75) / bitfields (I#173).
4. **FFI-3 · Codegen boundary + GC contract** (§2) — boundary safepoint, in-C
   state transition, the pin primitive (reuse evacuator mark-in-place) and the
   `zap_groots` handle API.
5. **FFI-4 · Memory & lifetimes** (§5) — `pin`/handle API, finalizer-backed C
   resource wrappers, atomic buffers, `cstr`/slice marshalling.
6. **FFI-5 · Errors** (§8) — errno/return-code → typed exceptions in wrappers.
7. **FFI-6 · Callbacks** (§6) — non-capturing `cfn` + userdata.
8. **FFI-7 · Package-manager native build step** (§10) — compile/link vendored C
   or system libs; `-sys` convention.
9. **FFI-8 · Allocator hooks** (§9) — per-library hook helpers. *Shipped (#548):
   accounted system-`malloc` passthrough + the two-tier registration convention;
   the GC-tracked / arena-backed allocator target waits on FFI-11.*
10. **FFI-9 · Testing matrix** (§14) — both-collector goldens, ASan, move-stress.
11. **FFI-10 · header→binding generator** (`bindgen`-style tooling). *Shipped
    (#550): `zap bindgen <header>` emits a raw, unsafe `-sys` module — an
    `extern "c":` block + `@repr(c)` structs + `const` enum/`#define` values + a
    `link:` block — from a C header, canonicalized through `zap fmt`. A
    **text-to-text** generator over the already-shipped FFI surface (so it needs
    no reflection: the D-0036 remainder is an authoring accelerant, not a
    dependency). The header is parsed by driving `clang` as a **subprocess**
    (`-ast-dump=json` + `-dM -E`), read with the in-house `zapc_json` — zero new
    dependency, no libclang; `clang` is a generate-time requirement only. v1 is a
    curated subset (functions, simple structs, typedefs, int enums/`#define`s)
    under the LP64 model; an unsupported construct degrades to a skip-with-`#
    NOTE:` comment, never an unsound binding. **Breadth shipped (FFI-10a..e,
    #2273-#2277):** function pointers → `cfn` (in parameters, returns, and
    `@repr(c)` fields); all-bitfield structs → `@repr(c) value struct` (the I#173
    subset) and anonymous nested aggregates → synthesized `@repr(c)` records;
    string/float object-like `#define`s → `const str`/`const float64`; transitive
    record/enum/typedef dependencies pulled from included headers, with an
    `--allowlist-file` for large surfaces. By design, **unions are not bound by
    value** (no Zap union type — a union is noted and usable only behind a
    pointer) and **variadic C functions are not bound** (no safe variadic-`extern`
    form); each is skipped with an explanatory `# NOTE:`. Function-like macros and
    real system-header libclang ingestion remain out of scope.*
12. **FFI-11 · (experimental) segregated C arena** (§9 option 3, §A) — *shipped
    (#551). `a.c_allocator()` on a `with arena(...)` handle returns a `CArena` whose
    `.opaque()` token routes a trusted leaf library's allocations into the #553
    arena's non-moving, bulk-freed region, with zero precise-collector change and on
    both collectors. The fully-general conservatively-scanned arena ships as an
    opt-in follow-up (FFI-11a / #2281, `ZAP_FFI_ARENA_SCAN=1`); only the global
    `malloc` redirect (musl-only) remains a tracked #539 follow-up. With this the epic
    is complete.*

**First C-backed package to validate the stack end-to-end:** a thin `redis` over
**hiredis** (async-fd → netpoller path, modest surface), then `postgres` over
**libpq**.

### Prerequisites & accelerants (sequence first)

Several existing deferred/open decisions materially change FFI's cost or
soundness and should be sequenced ahead of the FFI tickets.

**Prerequisites** (FFI is weaker or dishonest without them):

- **Scheduler P-handoff** (deferred — I#119: "M:P 1:1 … no P-handoff"). Without
  it a blocking C call stalls its P's coroutines; the async-fd→netpoller path
  (§7b) is the only way around it. *Gates FFI-0 for synchronous C libraries.*
- **Unsigned integers** (D-0019, deferred — OPEN-QUESTIONS: "likely reintroduced
  only for C interop"). C APIs are saturated with `uint8/uint16/uint32/size_t`;
  without real unsigned types §4's mapping and `@repr(c)` are casts-and-prayers.
  *Do before FFI-2 / FFI-4.*

**Accelerants** (FFI ships faster / safer / more static):

- **musl / fully-static link mode** (considered — #2314, closed; **not planned**).
  Would need a musl toolchain and musl builds of OpenSSL/zlib/PCRE2/Boehm-GC across
  x86_64 + aarch64, plus a `--static-musl` codegen profile and a CI matrix leg —
  a multi-part toolchain track distinct from #287's `--portable` (which is
  **glibc**-static). Its two draws were clean self-contained static `-sys` binaries
  and making the Appendix-A `malloc`-interposition viable (glibc defeats it,
  hazard 4). With the interposition / redirect itself not planned (§16, §A), the
  remaining draw does not justify the toolchain cost; revisit only if a concrete
  need (e.g. a fully-static deploy target `--portable` cannot serve) arises.
- **Arena / region allocation** (deferred — its own gate, "revisit **after**
  precise GC lands," is now satisfied by I#116/I#120). A `scope:`-bound,
  non-moving, escape-checked region is the principled primitive for pinning
  buffers across a C section (§5) and for the segregated C arena (§9.3 /
  Appendix A). *Feeds FFI-4 and FFI-11.*
- **Richer reflection + field/parameter decorators + macro API** (the D-0036
  remainder; D-0087/D-0089 already landed). Makes `@repr(c)` a natural field
  decorator and enables the header→binding generator (FFI-10). *Pairs with
  FFI-2 / FFI-10.*

Explicitly **not** prerequisites: the `set` type and `**kwargs` — no FFI bearing.

### Ecosystem payoff

With FFI in place, many `#333` tickets drop from **L/XL → S/M** (bind + wrap
instead of reimplement the wire protocol): `postgres`, `mysql`, `redis`,
`mongodb`, `cassandra`, `kafka`, `grpc`, `elasticsearch`, and others. This is the
strategic reason to build FFI before most of the `#333` package work.

---

## 16. Alternatives considered

- **Python-extension-style plugin ABI** — rejected (§1); Zap is AOT, not an
  interpreter.
- **`ctypes`-only / pure-Zap `dlopen` wrappers** — kept as a *possible* ergonomic
  layer but insufficient as the base: it forfeits static linking and type
  checking, and still needs the GC contract for retained pointers.
- **Global `malloc`→GC redirect as default** — rejected (§A); unsound/brittle
  under a precise collector and under static linking.
- **Global `malloc`→arena redirect as an opt-in feature (FFI-11b)** — evaluated
  (#2282, closed) and **not planned**. It would route an *unmodified* C library's
  `malloc`/`free` into a `with arena(...)` region by interposing the process
  allocator (as Boehm's `--enable-redirect-malloc` does), and would pair with the
  conservatively-scanned arena (§9, #2281). Declined on cost/benefit: it works only
  under a musl / fully-static link mode (glibc defeats interposition, §A hazard 4),
  which is a multi-part toolchain track of its own (also not planned); it reopens the
  early/async/foreign-thread hazards (§A 5/6) that the shipped forms gate out; and
  its gain over the shipped options for an uncooperative library — bulk-free and
  accounting, on top of what the split-heap + finalizer fallback already gives — is
  marginal. The mechanism is essentially a Boehm-lineage trick; precise/moving-GC
  peers (Go cgo, OCaml, Java Panama, .NET) all decline it in favour of a scope-bound
  native arena + root handles + finalizers, which Zap already ships (§5, §9).
- **Default to Boehm for all FFI** — rejected as a *default* (throughput/locality
  cost on all programs) but retained as a per-program lever (§2.5).

---

## 17. Open questions

- Should **all** `extern` calls default to the boundary-transition cost, or only
  those annotated `blocking`? (Perf vs safety; leaning "all in v1, annotate to
  opt *out* of handoff for known-fast calls.")
- Granularity of `pin`: per-object (current evacuator model) vs per-call-arg
  automatic pinning inserted by codegen.
- Do we expose `cfn` trampolines for capturing closures in v1 or defer? (RESOLVED,
  FFI-6a / #2259: shipped via a per-coercion-site rooted-slot thunk, with two
  documented Experimental limits — one live closure per site, a bounded one-per-site
  handle leak; see §6a. Register-and-keep-many remains deferred to a future
  pool / userdata-surface / libffi design.)
- Minimum viable set of `c_*` platform aliases for the target matrix
  (Linux/macOS/Windows × x86_64/aarch64).

---

## Appendix A — Experimental: segregated C arena / global `malloc` redirect

The idea: route C allocations into the GC so the collector tracks them. Feasible
(Boehm ships `--enable-redirect-malloc`), but as a **global default under precise
Immix it is unsound/brittle**:

1. **Precise tracing can't read C memory** — redirected allocations have no
   layout descriptor, so the marker can't trace pointers inside them; they must
   be conservatively scanned and pinned — which a precise collector is not built
   to do.
2. **Conservative scanning of hostile C → UAF/false-retention** — hidden/tagged/
   XOR'd pointers, pointers only in kernel buffers, etc.
3. **Atomic-vs-pointerful is unknowable** without type info — scan everything
   (false retention) or scan nothing (miss live pointers).
4. **Static linking defeats interposition** — glibc calls its own `malloc`
   directly; musl is friendlier.
5. **Early/async `malloc`** — libc/loader call `malloc` before `GC_INIT`; the
   signal-preemption (I#78) and signal-diag (I#77) paths need async-signal-safety
   that `GC_malloc` lacks.
6. **Reentrancy** — a collection fired mid-C-call (holding a non-GC-aware lock)
   risks deadlock.

**Sound form:** a **segregated, non-moving C arena** — effectively a Boehm-style
region bolted beside Immix, which the evacuator's existing "raw-C-held,
mark-in-place" carve-out already resembles. Gated, for trusted leaf libraries. Not
the default; the bootstrap recursion (GC growing its own heap) is handled exactly
as Boehm does — the GC takes OS memory via `mmap`/`sbrk`, never the public
`malloc`, so redirecting public `malloc` does not recurse.

**Shipped (FFI-11 / #551).** The non-moving region beside precise Immix that this
needs is already the scope-bound **arena** (#553, D-0158, `docs/design/arena.md`):
arena blocks are non-moving (the evacuator skips them), `max_align_t`-aligned, and
bulk-freed at block exit. FFI-11 layers an **arena-backed C allocator** on it —
`a.c_allocator()` → a `CArena` whose `.opaque()` token a trusted leaf library's
allocator-registration API receives (§9 option 3) — so the sound form ships with
**zero precise-collector change**, on both collectors. Two hazards above are
handled by *design choices* rather than solved; the default leaf/opaque arena ships
them that way, the opt-in scanned arena below handles two more, and only the global
`malloc` redirect stays deferred (#539):

- The default arena is **leaf / opaque — never scanned** (hazards 1/2/3 avoided): C
  must not keep the sole reference to a live Zap object in arena memory (it uses the
  FFI-4 `ffi.root` handle table instead).
- **Shipped opt-in: the conservatively-scanned arena (FFI-11a / #2281,
  `decisions/runtime/2281-arena-conservative-scan.md`).** Gated behind
  `ZAP_FFI_ARENA_SCAN=1`, the precise Immix collector treats `c_allocator()` arena
  blocks as a **non-moving conservative root region**, so a Zap object reachable only
  through a pointer in C-arena memory survives and is pinned — relaxing the leaf/opaque
  contract into a trusted-leaf one. This IS a precise-collector change (a new STW
  scan pass run first in the mark, before any evacuation), so it is opt-in and the
  heap is byte-identical with the variable unset. The reopened hazards are bounded,
  not waved away:
  - *Hazard 1 (no C-memory layout):* a per-block **object-start bitmap** is the sound
    oracle. Every word of used arena memory is treated as a possibly-interior pointer
    and resolved to the live object start it addresses; a word that resolves to no
    live object start is ignored, so a non-pointer bit pattern can cause at most
    **bounded false retention**, never a mark of a non-object (which would corrupt the
    heap). Targets are marked **in place** (pinned), so the raw C pointer never dangles
    and is never rewritten.
  - *Hazard 2 (false retention):* bounded — one extra word of liveness per genuine
    arena-resident pointer, plus the rare non-pointer-word coincidence above, all
    reclaimed at arena close. Never unsound.
  - *Hazard 3 (atomic-vs-pointerful unknowable):* the trusted-leaf contract requires
    stored pointers to be **plain** — tagged / XOR'd / hidden / register-only pointers
    are outside the contract (a conservative scan cannot find them), exactly as for a
    Boehm heap.
  - *Hazard 4 reentrancy (A-6):* while a scanned arena is open, `extern` C calls are
    made **GC-synchronous** (the thread stays ACTIVE across the call instead of handing
    off its P), so a collection never fires mid-C-call and the STW scan always reads a
    quiescent arena. Immix-only; the Boehm build needs none of this (next bullet).
  - *Boehm:* a scanned arena is backed by Boehm's own **scanned (`GC_MALLOC`)**
    allocator rather than the atomic one, so Boehm's existing conservative scan of the
    arena keeps the referenced objects live — no new pass, no FFI-boundary change.
- The eligibility rule (allocate synchronously, on the calling coroutine's own
  thread, inside the `with arena` block) gates **out** hazards 5/6 (early/async and
  reentrancy) rather than solving them, for both the leaf and the scanned mode. The
  **global `malloc` redirect** (FFI-11b, #2282, closed) that would reopen them was
  evaluated and is **not planned** (§16). It would interpose the process allocator so
  an *unmodified* C library routes into the arena (as Boehm's
  `--enable-redirect-malloc` does), pairing with the scanned arena above (#2281) to
  retain Zap objects through descriptor-less redirected allocations. It is declined on
  cost/benefit: it works only under a musl / fully-static link mode (glibc defeats
  interposition — hazard 4; `--portable`/#287 is glibc-static), which is itself a
  multi-part toolchain track and not planned; it reopens hazards 5/6 for *all* of a
  library's allocations; and its gain over the shipped cooperative arena and the
  split-heap + finalizer fallback — bulk-free and accounting over an uncooperative
  library — is marginal. Hazard 5 in particular (early / async `malloc` before GC
  init, on signal paths, on never-seen threads) could only be *refused*, never made
  sound. So this remains the one Appendix-A form Zap does not pursue.

---

## References

- **Decisions:** D-0012 (interop), D-0009 (Rust+LLVM, Boehm-first), D-0021
  (whole-program AOT), D-0013 (`spawn`), D-0051/D-0067 (value structs).
- **Issues/PRs:** I#116 (default→Immix), I#120 (evacuation), I#119 (per-P bump /
  no P-handoff), I#167 (def-site rooting), I#92 (Immix finalizers), I#80
  (netpoller), I#27 (CPython interop), I#173 (C bitfields), I#75 (value structs),
  I#77/I#78 (signals), I#236 (registry index checks).
- **Docs:** `STABILITY.md` §1.5/§4, `docs/GRAMMAR.ebnf`, `DECISIONS.md`.
