---
title: FFI-0 scheduler P-handoff — dynamic Ms + monitor-retake so a blocking C call never strands a P
status: Accepted
issue: 540
pr:
date: 2026-11-30
domain: runtime
supersedes:
superseded-by:
---

# FFI-0: scheduler P-handoff (dynamic Ms + monitor-retake)

**Status:** Accepted

Gating prerequisite of the C-FFI epic (#539, D-0012; `docs/design/c-ffi.md` §7,
§15). This ADR covers the **runtime scheduler primitive only**. It adds no
user-visible FFI surface, no `extern`/`link` syntax, and does **not** change the
GC contract for C-escaping pointers (that is FFI-3/FFI-4 pinning). STABILITY.md's
Experimental flip happens with the first user-visible FFI surface PR, not here.

## Context

Zap's scheduler (ticket #47, `crates/codegen/src/zaprt.c`) is M:N work-stealing:
`G` = coroutine (green stack as a GC object + saved `zap_ctx_t`), `P` = processor
with a mutex LIFO deque, `M` = GC-registered worker OS thread. Today **M:P is
statically 1:1 and pinned**: `zap_sched_init_once` creates `g_nm = zap_maxprocs()`
Ms and `g_nm` Ps and sets `g_ms[i].p = &g_ps[i]` once, forever. There is **no
free-P list, no idle-M pool, no `newm`**. A `G` runs on its M's green stack; the
M's scheduler loop (`sched_ctx`) is frozen inside `switch_to_g`'s `zap_ctx_swap`
until the coroutine parks, yields or dies.

A synchronous C call runs on the coroutine's green stack **on that OS thread**.
While it blocks in the kernel, the whole M is stuck — its scheduler loop cannot
run. Other idle Ms can still *steal* runnable Gs from the blocked P's deque, so
light blocking degrades gracefully. But with `g_nm` Ms fixed, **≥ `g_nm`
concurrent blocking calls strand every M**: no M is left running
`sched_find_runnable`, runnable coroutines starve, and if a C-blocked coroutine
is (transitively) awaited by a coroutine that can no longer be scheduled, the
program **deadlocks**. This latent starvation already affects blocking file I/O
(`os_fs`) and blocking `net_http`, not only FFI.

The GC-safe half of the boundary already exists and is battle-tested:
`zap_enter_blocking` / `zap_leave_blocking` (`runtime/gc.inc.c`) flush the
coroutine's shadow-stack head into its `G` (so the precise collector still finds
its roots via `g_all`), mark the mutator `ZAP_MUT_BLOCKED`, and broadcast so a
waiting collector proceeds; `zap_collect_now` waits only for `ZAP_MUT_ACTIVE`
mutators. Under Boehm these are `((void)0)` (signal-based STW suspends blocked
threads directly). **P-handoff is a scheduler concern orthogonal to the GC
backend; it must work under both collectors and is layered _on top of_ the
existing GC-safe bracket, which stays Immix-only.**

This is exactly Go's `entersyscall` / `exitsyscall` + `handoffp` + sysmon-retake.

## Decision

Land the **P-handoff primitive** `zap_entersyscall()` / `zap_exitsyscall()`,
layered on the existing `zap_enter_blocking` / `zap_leave_blocking`, with three
locked design forks:

### Fork 1 — FULL DYNAMIC Ms (Go-style), not a bounded spare pool

**Ps stay a fixed set** of `g_nm` processors (`g_ps[0..g_nm)`, the GOMAXPROCS
cap — unchanged). **Ms become dynamic.** The hard-coded `g_ms[0..g_nm)` iteration
is replaced by an **M registry** everywhere the full set of worker Ms is walked:

- **M registry** `g_allm`: a lock-protected (`g_allm_mu`) singly-linked list
  through a new `M *allm_next`, holding **every** worker M — the initial `g_nm`,
  plus every `newm`-created rescue M. (Dedicated LockOSThread Ms are **not**
  linked in; they are excluded from handoff/retake — Fork 4.) The initial `g_nm`
  Ms keep their storage in the `g_ms[]` array (so `profile.inc.c`'s `m - g_ms`
  index math for the initial workers is unchanged, and its existing
  `m < g_ms || m >= g_ms + g_nm` range check already excludes out-of-array Ms,
  exactly as it does dedicated Ms today — **no profiler change needed**);
  `newm` heap-allocates each additional M and links it into `g_allm`.
- **Idle-M pool** `g_midle`: a lock-protected LIFO of Ms that currently own **no
  P**, each parked on its own `M.run_mu`/`M.run_cv`, waiting for `startm` to hand
  it a P (`M.nextp`) or for shutdown.
- **`newm(p)`**: allocate an M, link it into `g_allm`, set `m->nextp = p`, and
  `zap_gc_pthread_create` a `worker_main` thread (so bdwgc accounts for it and it
  participates in the cooperative STW). Created joinable; joined at shutdown via
  the `g_allm` walk.
- **`startm(p)`**: pop an idle M from `g_midle` and wake it with `nextp = p`, else
  `newm(p)`.

The **preemption monitor** `zap_monitor_main` now iterates `g_allm` instead of
`g_ms[0..g_nm)`, and its per-M "last schedtick" cache moves from an index-keyed
`last[g_nm]` array onto a new `M.mon_last` field (a growing M set has no fixed
index). **Join-all / shutdown** iterates `g_allm` to join every worker M. **Root
marking is unchanged** — the precise collector already discovers roots through
the mutator registry (`zap_mutators`, populated by `zap_mutator_register` on
*every* Zap-running thread regardless of `g_ms`) and `g_all` (every live G), never
through `g_ms`; a dynamically created M registers as a mutator like any worker.

### Fork 2 — monitor-retake handoff (not eager)

`zap_entersyscall` does **not** hand the P off synchronously. It marks the P
`P_SYSCALL`, records a monotonic timestamp, and returns so the C call proceeds on
the same thread — keeping the primitive cheap (no stack switch, no thread wake on
the common fast call). The monitor gains a **retake pass**: a P that has sat in
`P_SYSCALL` past a threshold is retaken and handed to an idle/new M (`startm`),
but only when there is work to serve (its local deque or the global runq is
non-empty) — otherwise the P is parked on the **idle-P list** `g_pidle` with no M.

`zap_exitsyscall` reacquires a P through a three-rung ladder:
1. **(a)** CAS the old P back from `P_SYSCALL` → `P_RUNNING` — the monitor has not
   retaken it (the overwhelmingly common quick-call case); reattach and return to
   the coroutine body on the same M. No stack switch.
2. **(b)** else grab a P from the idle-P list `g_pidle` (`P_IDLE` → `P_RUNNING`);
   reattach and return.
3. **(c)** else `sched_enqueue(g)` the coroutine onto the **global** runq, put
   this M on the idle-M list, and swap back to this M's scheduler context. The
   coroutine resumes later on whatever P-owning M next pops it — a normal
   park/resume, so the stale-TLS contract applies (resume via `g->run_m`).

### Fork 3 — scope: primitive + self-contained stress harness only

This PR lands the primitive and a stress harness. It does **not** convert the
existing `zap_enter_blocking` callers (`os_fs` / `net_http` / `threading` / `time`)
to `entersyscall`-with-handoff — that upgrade (which also fixes today's latent
file-I/O starvation and changes the perf profile of hot syscalls) is a separate,
separately-benchmarkable follow-up PR so FFI-0 stays reviewable. Wiring the
primitive to real `extern` C calls is FFI-3. The harness drives the primitive
through a runtime test hook, `runtime._syscall_sleep_ns(ns)` (a
`nanosleep` bracketed in `entersyscall`/`exitsyscall`; underscore-prefixed
internal, mirroring `threading._pin`), which is the FFI-0 primitive's only
caller in this PR.

### Fork 4 — LockOSThread dedicated Ms are excluded

A dedicated M (`dedicated_worker_main`, `d->p == NULL`, not in `g_allm`) runs a
single pinned coroutine and is pinned by design. A pinned coroutine's blocking C
call takes the GC-safe bracket **but does not hand off** (`zap_entersyscall`
short-circuits when `g->locked_m != NULL` — no P to hand off, and the coroutine
must resume on its own M). It is already excluded from fairness preemption; this
ADR keeps it out of the retake scan (the scan walks `g_ps`, and a dedicated M
owns no P) and out of `g_allm`.

## Data model

```
P.status : atomic int  ∈ { P_RUNNING, P_SYSCALL, P_IDLE }   // state machine
P.syscall_since : atomic uint64                              // CLOCK_MONOTONIC ns, set at entersyscall
P.pidle_next : P*                                            // idle-P list link (g_pidle)

M.allm_next : M*            // registry link (g_allm) — worker Ms only
M.oldp : P*                // the P owned before entersyscall, for fast reacquire
M.nextp : P*               // P handed to this M by startm (idle-M wake handshake)
M.in_syscall : atomic int  // 1 while blocked in a handed-off-eligible C call (monitor skips preemption)
M.mon_last : uint64        // monitor's last-seen schedtick for this M (replaces last[g_nm])
M.run_cv                   // idle-no-P park wake (waits on the shared g_sched_mu)
M.idle_next : M*           // g_midle link
M.heap_m : int             // 1 if newm-allocated (free on exit); 0 if in g_ms[]

g_allm / g_allm_mu                       // registry of worker Ms
g_sched_mu                               // one mutex: both idle lists + every M's run_cv
g_midle / g_nmidle                       // idle-no-P M LIFO (under g_sched_mu)
g_pidle / g_npidle                       // idle-P LIFO (under g_sched_mu)
```

`g_ps[0..g_nm)` and `g_nm` are unchanged (fixed P set). The initial `g_ms[]`
array is unchanged as storage for the first `g_nm` Ms; every M (initial + rescue)
is additionally linked into `g_allm`.

## Mechanism

```
zap_entersyscall():
    g = cur_m->current                 // on the green stack, this OS thread
    if g->locked_m: zap_enter_blocking(); return     // Fork 4: pinned, no handoff
    if !ffi_handoff_enabled(): zap_enter_blocking(); return  // ZAP_FFI_HANDOFF=0 test toggle
    m = g->run_m                        // this thread; never a cached cur_m across the block
    p = m->p
    m->oldp = p
    atomic store p->syscall_since = mono_now()
    atomic store m->in_syscall = 1
    atomic store p->status = P_SYSCALL
    m->p = NULL                         // M no longer "running" a P (written by owner, before blocking)
    zap_enter_blocking()                // GC-safe; collector no longer waits on this thread
    // ... C call runs on this thread ...

zap_exitsyscall():
    if g->locked_m: zap_leave_blocking(); return     // Fork 4 mirror
    if !<entered handoff path>: zap_leave_blocking(); return
    m = cur_m                           // same OS thread returned from the kernel
    atomic store m->in_syscall = 0
    p = m->oldp
    // (a) fast reacquire
    if CAS(p->status, P_SYSCALL, P_RUNNING):
        m->p = p; m->oldp = NULL
        zap_leave_blocking()            // wait out any in-flight GC before Zap resumes
        return                          // continue coroutine on this M
    // (b) idle P
    p2 = pidle_get()
    if p2:
        atomic store p2->status = P_RUNNING
        m->p = p2; m->oldp = NULL
        zap_leave_blocking(); return
    // (c) give up: park G, stop this M
    zap_leave_blocking()
    m->oldp = NULL
    stopm_handoff(g)   // sched_enqueue(g) to GLOBAL; swap back to m->sched_ctx; worker loop parks on g_midle

zap_monitor_main()  // added retake pass, each tick, over the fixed P set:
    for p in g_ps[0..g_nm):
        if atomic_load(p->status) != P_SYSCALL: continue
        if mono_now() - atomic_load(p->syscall_since) < RETAKE_NS: continue
        if !CAS(p->status, P_SYSCALL, P_IDLE): continue   // exitsyscall beat us (rung a)
        handoffp(p)
    // preemption pass: iterate g_allm; skip m->in_syscall; use m->mon_last

handoffp(p):            // p is P_IDLE, owned by nobody
    if p_has_local_work(p) || global_runq_nonempty():
        atomic store p->status = P_RUNNING
        startm(p)       // wake an idle M or newm; it runs worker_main on p
    else:
        pidle_put(p)    // leave P_IDLE on g_pidle; its queue is still drained by stealing
```

**Unified idle model (release-to-`g_pidle`).** There is now a *single* idle
state. `sched_find_runnable` no longer parks internally; when it finds no
runnable G (local deque, global runq and every steal victim all empty) it returns
NULL. `worker_main` then, under `g_sched_mu` (and after `zap_enter_blocking`, so
the park is GC-safe): re-checks for any work (closing the find→park race),
releases its P to the idle-P list (`m->p` → `g_pidle`, `P_RUNNING` → `P_IDLE`),
puts itself on `g_midle`, and waits on its own `run_cv` until `startm`/`wakep`
hands it a P via `m->nextp` or shutdown fires. On wake it adopts `nextp` as
`m->p` and loops. The initial `g_nm` workers start with `m->p` set and run
immediately; every idle M — initial or rescue — converges on this one park.

`sched_enqueue` makes a G runnable, so it is the single wake point:
`wakep()` — under `g_sched_mu`, if both an idle P (`g_pidle`) and an idle M
(`g_midle`) exist, pair them (`P_IDLE` → `P_RUNNING`, set `nextp`, signal
`run_cv`). Because a released P always has an **empty** deque (release happens
only when `sched_find_runnable` found nothing) and `pidle_put` + `mput` happen
**together under `g_sched_mu`**, `wakep` observes an idle (P, M) pair atomically
or not at all: no lost wakeup, so no timed re-poll is needed. Every path that
makes a coroutine runnable already funnels through `sched_enqueue`
(`p_push`/`global_push` have no other callers; `coready`, scope join, netpoller
readiness and `spawn` all call it), so `wakep` covers them all. This replaces the
old "park on `g_idle_cv` holding the P, 1 ms re-poll" behavior; `g_idle_cv` is
retired from the worker path.

This makes rung (b) of `exitsyscall` non-vacuous (a returning syscall M reclaims
a genuinely idle P) and the `MAXPROCS=1` case reliably live: the single P is
released to `g_pidle` whenever idle and reacquired by whichever M next has work,
and a retaken P under a blocking call is handed to a `newm` rescue M.

## Lock ordering (one hierarchy, obeyed everywhere)

New locks on top of the existing `p->mu`, `g_global_mu`, `zap_stw_mu`,
`zap_heap_mu`. A single strict acquire order prevents the cycle that is the most
likely way this deadlocks:

```
g_allm_mu  >  g_sched_mu  >  g_global_mu / p->mu
```

- `g_sched_mu` is **one** mutex guarding **both** idle lists (`g_pidle`,
  `g_midle`) and their counts, and is the wait-mutex for every M's `run_cv`.
  Collapsing the two idle lists under one lock removes an ordering edge and makes
  the `pidle_put`+`mput` release atomic (the no-lost-wakeup property above).
- **Never** hold `g_allm_mu` or `g_sched_mu` across `zap_stw_mu` / `zap_heap_mu`
  — i.e. `zap_enter_blocking` / `zap_leave_blocking` / any allocation is called
  with no scheduler lock held, mirroring how `zap_collect_now` /
  `zap_mutator_register` already avoid holding `zap_stw_mu` across `zap_heap_mu`.
  The `g_midle` park therefore brackets `zap_enter_blocking` **before** taking
  `g_sched_mu` and `zap_leave_blocking` **after** releasing it (so the parked M is
  `BLOCKED` and a collection never waits on it — the same discipline as the
  existing scheduler-idle park).
- `newm` does **not** hold `g_sched_mu` (or `g_midle`) across
  `zap_gc_pthread_create`, and links the new M into `g_allm` (under `g_allm_mu`)
  **only after** the create succeeds. `startm` releases `g_sched_mu` before
  calling `newm`, so `g_sched_mu` > `g_allm_mu` never occurs.

## Invariants (preserved, with the reasoning)

- **Per-P bump allocator (#119) — corrected.** The Immix bump buffer
  (`ZapMutator.block` / `.overflow`) lives in the per-thread mutator node keyed by
  the `zap_self` thread-local — **per-OS-thread = per-M, never in the P**. The
  "per-P == per-mutator" phrasing in the #119 note was an artifact of 1:1 pinning.
  A P migrating between Ms under handoff does **not** move allocation state: each M
  keeps bumping from its own buffer whichever P it currently owns. This ADR
  updates that comment in `gc.inc.c` and documents the invariant in code at the
  handoff site. Nothing in the allocator fast path changes.
- **Moving GC boundary stays crisp.** FFI-0 does **not** make a Zap pointer handed
  to C safe across evacuation — that is FFI-3/FFI-4 pinning. FFI-0 guarantees only
  that the scheduler keeps running and the blocked thread is GC-safe. The C call
  has fully returned before `exitsyscall`'s slow-path swap, so its results are
  ordinary Zap values on the green stack and migrate with the coroutine like any
  park.
- **Stale-TLS (I#869/I#891).** `exitsyscall` rung (c) resumes the coroutine on a
  possibly different M. `entersyscall`/`exitsyscall` read the M via `g->run_m` /
  `cur_m` recomputed through the `noinline` accessor, never a `cur_m` address
  cached across the blocking call.
- **GC roots during the block.** `zap_enter_blocking` flushes
  `zap_shadow_head → m->current->shadow_head` before the block; `m->current`
  still points at the blocked G, so the collector finds its roots via `g_all`
  while the mutator is `BLOCKED`. Concurrent rescue-M mutators are the normal
  multi-mutator case `zap_collect_now` already handles.
- **P conservation / bounded Ms.** There are always exactly `g_nm` Ps. Each P is
  `P_RUNNING` (one owning M), `P_SYSCALL` (owned by a blocked M via `oldp`), or
  `P_IDLE` (on `g_pidle`, no M). Ownership moves only by atomic CAS, so a P is
  never run by two Ms. The worker-thread count peaks at `g_nm + max concurrent
  blocked syscalls` and is bounded thereafter by reuse (`newm` fires only when
  `g_midle` is empty; returned syscall Ms replenish `g_midle`) — Go's behavior.
- **LockOSThread (Fork 4)** and the netpoller/signal/monitor helper threads are
  untouched: none is in `g_allm`, none owns a P, none is retaken.
- **`m->p` NULL-tolerance.** `entersyscall` sets `m->p = NULL`. Audited: the only
  cross-thread reader of an M's `->p` is `sched_enqueue`, already guarded by
  `cur_m && cur_m->p` (falls back to `global_push`); `sched_find_runnable`
  dereferences `m->p` but runs only on an M that owns a P (the `worker_main`
  invariant: `m->p != NULL` before the find loop). `profile.inc.c` indexes by
  `m - g_ms`, never `m->p`. No other site dereferences a syscalling M's `m->p`.

## Shutdown / join

`zap_rt_join_all` already waits on `g_live == 0` and `g_ded_live == 0`, then sets
`g_shutdown` and broadcasts `g_idle_cv`. Added: after the broadcast, also wake
every `g_midle` M (broadcast their `run_cv`), then join **every M in `g_allm`**
(initial + rescue) instead of `g_ms[0..g_nm)`. A rescue M mid-syscall at shutdown
cannot exist (shutdown happens only after `g_live` hits 0, i.e. no coroutine is
running, so no `entersyscall` is in flight); a rescue M parked on `g_midle` wakes
on the broadcast, sees `g_shutdown`, and returns. The registry walk under
`g_allm_mu` never observes a half-constructed M (`newm` links the node only after
`pthread_create` succeeds).

## Test knobs

- `ZAP_FFI_HANDOFF=0` disables the monitor retake path (entersyscall still takes
  the GC-safe bracket). A stress golden with `> g_nm` coroutines in simultaneous
  blocking calls **hangs** with it off and **completes** with it on — the proof
  that handoff, not stealing, is what carries the acute case.
- `ZAP_FFI_RETAKE_US` tunes the retake threshold (default ~20µs, clamped to a sane
  range), so a test forces frequent retake without wall-clock flakiness.

## Test plan (CI is the sole gate — local Docker/LLVM down)

Both-collector (gc-immix + gc-boehm), deterministic output, **no heap-byte
asserts**, modelled on `tests/golden/scheduler_stress.zap` /
`immix_per_p_alloc_stress.zap`:

1. **Starvation/liveness** — `> g_nm` coroutines each in a simulated blocking
   call while CPU coroutines must still progress and complete; hangs with
   `ZAP_FFI_HANDOFF=0`.
2. **GC-during-syscall** — many coroutines in `entersyscall` while another churns
   allocations + `gc.collect()`; stable result, no premature collection.
3. **Handoff/reacquire churn** — rapid short calls (fast rung-a) interleaved with
   long ones (monitor-retake), summing an order-independent total over a channel.
4. **`MAXPROCS=1`** — the acute single-P case: progress is possible only via
   handoff to a rescue M.
5. **LockOSThread + blocking call** — a pinned coroutine blocks in a simulated
   call; it resumes on its dedicated M and no retake touched it (Fork 4).
6. **Shutdown race** — program exit with Ms recently through the syscall path;
   join must not deadlock or walk a freed M.

Host `cargo test` covers only ir/sema and does **not** build or run this
scheduler/GC C. Validation requires the on-hardware LLVM-18 CI both-collector
build (and ASan on the stress goldens — the ASan CI lane was added later in
FFI-9, #549).

## Consequences

- `≥ g_nm` concurrent synchronous blocking calls no longer starve or deadlock the
  scheduler: the monitor retakes each stranded P and a rescue M keeps the
  scheduler running. This is the soundness prerequisite for synchronous C
  libraries (libpq sync, SQLite, compression/crypto leaf calls) under #539; the
  async-fd→netpoller path (§7b) remains independent and already avoids blocking an
  M.
- Worker-thread count becomes dynamic (peaks at concurrent blocked calls, reused
  thereafter), matching Go. No change to the GOMAXPROCS parallelism cap (`g_nm`
  Ps).
- No user-visible surface change, no new ZIR `Inst`, no new `.inc.c` fragment
  (edits land in existing `zaprt.c` / `gc.inc.c`). The only new symbols are the
  internal `zap_entersyscall`/`zap_exitsyscall` and the test hook
  `zap_runtime_syscall_sleep_ns`.
- The existing `zap_enter_blocking` callers keep today's behavior (GC-safe, no
  handoff) until the FFI-3 follow-up upgrades them — today's latent `os_fs`
  starvation is documented but deliberately not fixed in this PR.
- Hot-path cost of the primitive is a handful of atomics on entry and a CAS on
  exit; the common quick-call exit takes rung (a) with no stack switch and no
  thread wake.

<!-- FFI-0 is sub-issue 1 of the C-FFI epic #539 (D-0012); normative design in
docs/design/c-ffi.md §7 (blocking calls) / §15 (phasing). Scheduler in
crates/codegen/src/zaprt.c (G/P/M, switch_to_g, sched_*, zap_monitor_main,
dedicated_worker_main, zap_sched_init_once, zap_rt_join_all); GC-safe bracket in
crates/codegen/src/runtime/gc.inc.c (zap_enter_blocking / zap_leave_blocking /
zap_collect_now / ZapMutator #119 buffer). Builds on the preemption monitor /
LockOSThread work (#172) and the stale-TLS contract (#869/#891, D-0160). Locked
forks: FULL dynamic Ms, monitor-retake, primitive+harness-only scope. -->
