//! Non-Linux stub for the sandbox substrate (#2323). FFI-7a-1 ships Linux-only;
//! a macOS `sandbox_init` backend is deferred (there are no macOS CI runners, and
//! the playground deploys on Linux). On these hosts the sandbox is unavailable,
//! so callers take the degraded path: refuse to run untrusted code unless an
//! explicit, per-dependency opt-in (the #2325 trust model) says otherwise.

use super::{Availability, Enforced, Policy, SandboxError};

pub(super) fn available() -> Availability {
    Availability {
        seccomp: false,
        landlock: false,
    }
}

pub(super) fn apply(_policy: &Policy) -> Result<Enforced, SandboxError> {
    Err(SandboxError::Unsupported)
}
