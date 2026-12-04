//! The build-time / untrusted-code **sandbox substrate** (FFI-7a-1, #2323;
//! shared with the playground OS-sandbox hardening #255; RFC #2321).
//!
//! # What this is
//!
//! A **deny-all-capability** confinement a process applies to *itself*, once,
//! right before it runs untrusted code: no process `exec`, no network, and no
//! filesystem access outside a declared read-set + one writable directory.
//! Everything not explicitly permitted is denied.
//!
//! It is the capability layer the playground's process model
//! (`crate::playground`) explicitly defers to "an OS sandbox": the playground
//! already gives worker-process-per-unit + `RLIMIT_*` + wall-clock +
//! process-group kill, which bound *resources* and contain crashes but do not
//! deny *capabilities*. This module adds the capability denial, as a reusable
//! substrate two callers parameterize with one [`Policy`]:
//!
//! * the **build worker** (#2324, compute-only `build.zap`) — read-set = the
//!   package tree + dependency sources, write-dir = the declared build-output
//!   dir; and
//! * the **playground worker** (#255) — an empty read-set + a tmpfs scratch.
//!
//! # Why compute-only makes this small
//!
//! Because `build.zap` is compute-only (RFC #2321, Q3-FORBID) — it never spawns
//! the toolchain; the compiler runs `pkg-config`/`cc` *outside* the sandbox and
//! hands validated results back in — the sandbox needs **no** toolchain-exec
//! allow-list. It can deny the whole `execve` family outright, which is the
//! simplest, least-bypassable policy there is.
//!
//! # Mechanism (Linux v1)
//!
//! Deny-all needs no namespaces and no cgroup (those build a *remapped view* or
//! bound resources; we only *forbid* capabilities):
//!
//! * **seccomp-bpf** (`seccompiler`) denies the `execve`/`execveat` (no exec)
//!   and `socket`/`connect` (no network) families, plus `ptrace`/`process_vm_*`
//!   (no tampering with other processes). A default-**allow** deny-list: it does
//!   not break the engine's own threads/allocation/IO. (A default-deny
//!   allow-list is a hardening follow-up for the #255 server deployment.)
//! * **Landlock** (`landlock`) confines the filesystem to the declared
//!   `read_paths` (read-only) and `write_dir` (read-write + create), best-effort
//!   so an older kernel degrades rather than erroring; the pre-spawn
//!   [`available`] check is what decides whether to run at all (§ degraded).
//! * memory/cpu stay on the existing `RLIMIT_*` backstop in the worker; cgroup
//!   v2 is a server-deployment nicety deferred to #255.
//!
//! Inherited file descriptors (stdio, and — for #2324 — the one broker pipe to
//! the out-of-sandbox compiler) keep working: the sandbox denies *acquiring* new
//! capabilities, not using fds the parent already handed down.
//!
//! # Degraded host
//!
//! Where the primitives are absent (non-Linux until a macOS backend lands —
//! #2323 ships Linux-only; or a kernel without Landlock), [`available`] reports
//! it and the caller **refuses to run untrusted code** rather than running it
//! unconfined. Running a dependency's build script unconfined is opt-in only,
//! decided by the #2325 trust model — never silently here.

use std::path::PathBuf;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use linux as backend;

#[cfg(not(target_os = "linux"))]
mod other;
#[cfg(not(target_os = "linux"))]
use other as backend;

pub mod selftest;

/// A deny-all-capability policy to apply to the current process before it runs
/// untrusted code. Everything not listed is denied: all `exec`, all network, and
/// every filesystem path outside `read_paths` / `write_dir`.
#[derive(Clone, Debug, Default)]
pub struct Policy {
    /// Absolute paths the process may **read** (and their subtrees). Empty for
    /// the playground; the package tree + dependency sources for the build
    /// worker. A path that does not exist is skipped (it cannot be opened to
    /// build a rule), so callers pass real directories.
    pub read_paths: Vec<PathBuf>,
    /// The single directory the process may **create and write** files in (and
    /// read back). A fresh tmpfs scratch for the playground; the declared
    /// build-output dir for the build worker. Must exist when [`apply`] runs.
    pub write_dir: PathBuf,
}

/// Which confinement primitives this host can enforce, probed before spawning a
/// worker. The build worker requires [`Availability::full`]; a host without it
/// is refused (see the module's "Degraded host" note).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Availability {
    /// seccomp-bpf syscall filtering (exec + network denial). Effectively always
    /// present on a Linux kernel the toolchain runs on; always false elsewhere.
    pub seccomp: bool,
    /// The Landlock LSM (filesystem confinement). Needs kernel ≥ 5.13 with
    /// Landlock enabled; absent on many older/hardened kernels and all non-Linux.
    pub landlock: bool,
}

impl Availability {
    /// True iff both the syscall and filesystem primitives can be enforced — the
    /// bar the build worker requires before it will run a `build.zap`.
    pub fn full(self) -> bool {
        self.seccomp && self.landlock
    }
}

/// What [`apply`] actually enforced, so a caller/test can tell whether the
/// filesystem layer took effect on this kernel (seccomp is mandatory — a failure
/// to install it is an `Err`, never a `false` here).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Enforced {
    /// The seccomp filter was installed (always true on success).
    pub seccomp: bool,
    /// The Landlock ruleset was fully enforced. `false` means the kernel lacks
    /// Landlock and the filesystem layer silently degraded (best-effort) — the
    /// caller must have gated on [`available`] if it needs fs confinement.
    pub landlock: bool,
}

/// Why a sandbox could not be established.
#[derive(Debug)]
pub enum SandboxError {
    /// No sandbox backend on this host (non-Linux until a macOS backend lands).
    Unsupported,
    /// The seccomp filter could not be built or installed (mandatory layer).
    Seccomp(String),
    /// A genuine Landlock API/ruleset error (distinct from "kernel lacks
    /// Landlock", which degrades to `Enforced { landlock: false }`).
    Landlock(String),
}

impl std::fmt::Display for SandboxError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SandboxError::Unsupported => write!(
                f,
                "no build-time sandbox on this platform (FFI-7a-1 ships Linux-only; \
                 running untrusted build scripts here needs an explicit opt-in)"
            ),
            SandboxError::Seccomp(e) => write!(f, "seccomp sandbox setup failed: {e}"),
            SandboxError::Landlock(e) => write!(f, "landlock sandbox setup failed: {e}"),
        }
    }
}

impl std::error::Error for SandboxError {}

/// Probe which confinement primitives this host can enforce. Call in the parent
/// **before** spawning a worker, so a degraded host is a clean refusal rather
/// than a mid-run failure.
pub fn available() -> Availability {
    backend::available()
}

/// Apply [`Policy`] to the **current process**, irreversibly. Call exactly once,
/// after any engine/runtime initialization that needs unrestricted syscalls, and
/// immediately before running untrusted code.
///
/// On success the process can no longer `exec`, open a network socket, or touch
/// the filesystem outside `policy.read_paths` / `policy.write_dir`. On `Err` the
/// caller **must abort the worker** — never fall through to running untrusted
/// code unconfined.
pub fn apply(policy: &Policy) -> Result<Enforced, SandboxError> {
    backend::apply(policy)
}
