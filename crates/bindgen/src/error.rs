//! The generator's hard-error type, carrying a stable `ZAPnnnn` code.
//!
//! These are *tool* errors (missing header, clang not found, clang could not
//! parse) — not source-compilation diagnostics, so they are reported straight
//! to the user with their code rather than through the span-based `Diag`
//! machinery. The codes are still registered in `zapc_diag` so `zap explain
//! ZAP5170` works. Unsupported *constructs* are never errors — they become
//! skip-with-`# NOTE:` comments in the output.

use zapc_diag::ErrorCode;

/// What went wrong, mapped to its stable code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fail {
    /// ZAP5170 — the header file does not exist or cannot be read.
    HeaderNotFound,
    /// ZAP5171 — `clang` could not be launched.
    ClangSpawn,
    /// ZAP5172 — `clang` ran but failed to parse the header.
    ClangParse,
}

impl Fail {
    pub fn code(self) -> ErrorCode {
        match self {
            Fail::HeaderNotFound => ErrorCode::ZAP5170,
            Fail::ClangSpawn => ErrorCode::ZAP5171,
            Fail::ClangParse => ErrorCode::ZAP5172,
        }
    }
}

/// A fatal generator error.
#[derive(Clone, Debug)]
pub struct BindgenError {
    pub fail: Fail,
    pub message: String,
}

impl BindgenError {
    pub fn new(fail: Fail, message: impl Into<String>) -> BindgenError {
        BindgenError {
            fail,
            message: message.into(),
        }
    }
    pub fn code(&self) -> ErrorCode {
        self.fail.code()
    }
}

impl std::fmt::Display for BindgenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "error[{}]: {}", self.fail.code(), self.message)
    }
}

impl std::error::Error for BindgenError {}
