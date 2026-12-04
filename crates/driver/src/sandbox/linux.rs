//! Linux backend for the sandbox substrate (#2323): seccomp-bpf (exec + network
//! denial) + Landlock (filesystem confinement). Both are unprivileged and need
//! no namespaces — a deny-all policy only has to *forbid* capabilities, not build
//! a remapped view. See the module docs in `mod.rs`.

use std::collections::BTreeMap;
use std::convert::TryInto;

use landlock::{
    Access, AccessFs, PathBeneath, PathFd, Ruleset, RulesetAttr, RulesetCreatedAttr, RulesetStatus,
    ABI,
};
use seccompiler::{apply_filter, BpfProgram, SeccompAction, SeccompFilter, SeccompRule};

use super::{Availability, Enforced, Policy, SandboxError};

/// The lowest Landlock ABI: it already covers every filesystem access right we
/// restrict (read / write / execute / make-*). Pinning the floor keeps the
/// policy identical across kernels; best-effort (the crate default) silently
/// upgrades handling where a newer ABI is present and degrades where Landlock is
/// absent.
const LANDLOCK_ABI: ABI = ABI::V1;

pub(super) fn available() -> Availability {
    Availability {
        // seccomp-bpf (`CONFIG_SECCOMP_FILTER`) is present on every kernel the
        // toolchain runs on; a missing filter surfaces as an `apply` error.
        seccomp: true,
        landlock: landlock_available(),
    }
}

/// Is the Landlock LSM present and active? The kernel lists active LSMs in
/// `/sys/kernel/security/lsm`; Landlock must be among them to be enforceable.
fn landlock_available() -> bool {
    std::fs::read_to_string("/sys/kernel/security/lsm")
        .map(|s| s.split(',').any(|m| m.trim() == "landlock"))
        .unwrap_or(false)
}

pub(super) fn apply(policy: &Policy) -> Result<Enforced, SandboxError> {
    // Filesystem first (set up what the process may touch), then lock the
    // syscall surface. Both set `no_new_privs`; order is otherwise immaterial.
    let landlock = apply_landlock(policy)?;
    apply_seccomp()?;
    Ok(Enforced {
        seccomp: true,
        landlock,
    })
}

/// Install the Landlock ruleset: read-only on each existing `read_paths` entry,
/// read-write on `write_dir`, nothing else. Returns whether the kernel fully
/// enforced it (`false` ⇒ Landlock absent and the policy degraded best-effort;
/// the caller must have gated on [`super::available`] if it needs fs confinement).
fn apply_landlock(policy: &Policy) -> Result<bool, SandboxError> {
    let err = |e: landlock::RulesetError| SandboxError::Landlock(e.to_string());

    // Handle (i.e. be prepared to deny) every filesystem access right; rules
    // below then re-grant the narrow subset the policy allows.
    let mut ruleset = Ruleset::default()
        .handle_access(AccessFs::from_all(LANDLOCK_ABI))
        .map_err(err)?
        .create()
        .map_err(err)?;

    // Read-only access to each declared input path (skip any that do not exist:
    // a path with no fd cannot seed a rule, and callers pass real directories).
    for path in &policy.read_paths {
        if let Ok(fd) = PathFd::new(path) {
            ruleset = ruleset
                .add_rule(PathBeneath::new(fd, AccessFs::from_read(LANDLOCK_ABI)))
                .map_err(err)?;
        }
    }

    // The one writable directory: full access within it (execute inside it is
    // moot — seccomp denies `execve` process-wide regardless).
    let write_fd = PathFd::new(&policy.write_dir).map_err(|e| {
        SandboxError::Landlock(format!(
            "write_dir {:?} cannot be opened: {e}",
            policy.write_dir
        ))
    })?;
    ruleset = ruleset
        .add_rule(PathBeneath::new(write_fd, AccessFs::from_all(LANDLOCK_ABI)))
        .map_err(err)?;

    let status = ruleset.restrict_self().map_err(err)?;
    Ok(matches!(status.ruleset, RulesetStatus::FullyEnforced))
}

/// Install a seccomp-bpf filter that denies the exec and network syscall
/// families (plus cross-process tampering) and allows everything else. A
/// default-allow deny-list, so the engine's own threading/allocation/IO keep
/// working; a denied call returns `EACCES` rather than killing the process, so
/// the failure is observable (and, for the real worker, a clean error). A
/// default-deny allow-list is a hardening follow-up for the #255 server path.
fn apply_seccomp() -> Result<(), SandboxError> {
    // Denied unconditionally (empty rule vec = match the syscall regardless of
    // args). `execve`/`execveat` ⇒ no exec (the RCE vector); `socket`/`connect`
    // ⇒ no network (deny creation of any socket, belt-and-suspenders on connect);
    // `ptrace`/`process_vm_*` ⇒ no reading/writing another process's memory.
    // `fork`/`clone` are intentionally NOT denied: without `execve` a child can
    // only re-run the already-confined image, and the engine needs threads.
    // `libc::SYS_*` is `c_long` (= i64 on the 64-bit Linux targets we support),
    // which is exactly the seccompiler rule-map key type.
    let denied: [i64; 7] = [
        libc::SYS_execve,
        libc::SYS_execveat,
        libc::SYS_socket,
        libc::SYS_connect,
        libc::SYS_ptrace,
        libc::SYS_process_vm_readv,
        libc::SYS_process_vm_writev,
    ];
    let rules: BTreeMap<i64, Vec<SeccompRule>> =
        denied.iter().map(|s| (*s, Vec::new())).collect();

    let arch = std::env::consts::ARCH
        .try_into()
        .map_err(|e| SandboxError::Seccomp(format!("unsupported arch: {e:?}")))?;

    let filter = SeccompFilter::new(
        rules,
        SeccompAction::Allow, // mismatch: allow all other syscalls
        SeccompAction::Errno(libc::EACCES as u32), // match: fail denied syscalls with EACCES
        arch,
    )
    .map_err(|e| SandboxError::Seccomp(e.to_string()))?;

    let program: BpfProgram = filter
        .try_into()
        .map_err(|e| SandboxError::Seccomp(format!("{e}")))?;

    // Installs the filter and sets `PR_SET_NO_NEW_PRIVS`. Irreversible.
    apply_filter(&program).map_err(|e| SandboxError::Seccomp(e.to_string()))
}
