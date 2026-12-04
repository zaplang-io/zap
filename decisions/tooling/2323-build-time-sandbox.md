---
title: Build-time sandbox substrate — deny-all-capability confinement (FFI-7a-1)
status: Proposed
issue: 2323
pr:
date: 2026-12-04
domain: tooling
supersedes:
superseded-by:
---

# Build-time sandbox substrate — deny-all-capability confinement (FFI-7a-1)

**Status:** Proposed

The second step of the FFI-7a epic (#2264; RFC Discussion #2321), and the hard
prerequisite for the executable `build.zap` (#2324). It adds a reusable
**deny-all-capability** sandbox substrate, `crate::sandbox`, that a process
applies to itself before running untrusted code: no process `exec`, no network,
and no filesystem access outside a declared read-set + one writable directory.
It is the capability layer the playground's process model
(`crate::playground`) explicitly defers to "an OS sandbox", so it is designed as
one substrate shared with the playground OS-sandbox hardening (#255): both
callers parameterize a single `Policy`. This step ships **Linux-only**; there is
no user-facing surface yet (the substrate is dormant until #2324 wires the build
worker onto it).

## Decision

### 1. Deny-all, not mediated — enabled by compute-only `build.zap`

Because `build.zap` is compute-only (RFC #2321, Q3-FORBID) — the script never
spawns the toolchain; the compiler runs `pkg-config`/`cc` *outside* the sandbox
and hands validated results back in — the sandbox needs **no** toolchain-exec
allow-list. It denies the whole `execve` family outright. This removes the one
unsound edge of a build sandbox (a confined `cc` as an arbitrary-code vector) and
makes the substrate identical in mechanism to what #255 needs.

### 2. One `Policy`, two callers

`Policy { read_paths, write_dir }` is the whole surface. The build worker (#2324)
passes its package tree + dependency sources as `read_paths` and the declared
build-output dir as `write_dir`; the playground worker (#255) passes an empty
read-set + a tmpfs scratch. `apply(&Policy)` confines the current process
irreversibly; `available()` reports, before spawning, whether the host can
enforce it.

### 3. Linux mechanism: seccomp + Landlock, no namespaces, no cgroup

A deny-all policy only has to *forbid* capabilities, not build a remapped view,
so v1 needs neither namespaces nor cgroups:

- **seccomp-bpf** (`seccompiler`) — a default-**allow** deny-list that fails
  `execve`/`execveat` (no exec), `socket`/`connect` (no network), and
  `ptrace`/`process_vm_readv`/`process_vm_writev` (no cross-process tampering)
  with `EACCES`. Default-allow keeps the engine's own threads/allocation/IO
  working; `fork`/`clone` are deliberately *not* denied (without `execve` a child
  only re-runs the confined image). A default-deny allow-list is a hardening
  follow-up for the #255 server deployment.
- **Landlock** (`landlock`, best-effort) — read-only on each `read_paths` entry,
  read-write on `write_dir`, nothing else. Best-effort so an older kernel
  degrades rather than erroring; the pre-spawn `available()` check (reads
  `/sys/kernel/security/lsm`) is what decides whether to run at all.
- memory/cpu stay on the existing `RLIMIT_*` backstop; cgroup v2 is a
  server-deployment nicety deferred to #255.

Both are unprivileged (no root, no setuid). Inherited fds (stdio; and, for
#2324, the broker pipe to the out-of-sandbox compiler) keep working: the sandbox
denies *acquiring* capabilities, not using fds the parent already handed down.

### 4. macOS deferred; degraded host refuses

#2323 ships Linux-only — there are no macOS CI runners, and the playground
deploys on Linux. On a non-Linux host (or a Linux kernel without Landlock),
`available()` reports the sandbox unavailable and the caller **refuses to run
untrusted code** rather than running it unconfined. Running a dependency's build
script unconfined is opt-in only, decided by the #2325 trust model — never
silently. A macOS `sandbox_init` backend is a later, separate step; until it
lands, build scripts stay opt-in / off-by-default on macOS (a constraint the
#2325 trust model must honor).

### 5. Dependencies

`seccompiler` 0.5 (rust-vmm; the Firecracker filter compiler) and `landlock` 0.4
(the de-facto binding), both pure-Rust and declared Linux-only
(`[target.'cfg(target_os = "linux")'.dependencies]`), so they never touch the
macOS/Windows builds. `libc` is made non-optional on Linux there (the seccomp
deny-list is keyed on `libc::SYS_*`); it stays optional/codegen-gated elsewhere.
The substrate is **not** codegen-gated — it is pure syscall code with no LLVM
dependency — so its confinement tests run on the always-on `host (no LLVM)` CI
leg (ubuntu), with the zap-ci x86 box as the authoritative full-stack check.

## Consequences

- The capability layer #255 needs now exists; #255 becomes "opt the playground's
  policy in + finalize server-deployment tuning (cgroup delegation, the
  default-deny allow-list)".
- #2324 (executable compute-only `build.zap`) is unblocked on the sandbox; it
  still needs the `BuildCtx` contract + the broker protocol + the #2325 trust
  model before a dependency's script is ever run.
- The final mechanism was, per #255 and the epic, to be chosen after the
  deployment-target decision (post org-move). The build worker's host is the
  developer's own machine, not a server, so the Linux substrate proceeds ahead of
  that server decision; the server-only tuning stays open under #255.
