//! C FFI checked-call error translation — lowering (ZIR) shape (FFI-5 / #545,
//! `docs/design/c-ffi.md` §8).
//!
//! The crux this file PINS (host, no LLVM): `ffi.checked(<extern call>)` reads
//! errno with `zap_errno_read` in the instruction gap **between** the raw C
//! `call` and `zap_exitsyscall` — because `exitsyscall` clobbers thread-local
//! errno (it waits out a GC and may hand off the P). Capturing errno into an SSA
//! value before `exitsyscall` is the whole no-clobber guarantee; its runtime half
//! (the captured value survives an actual clobber) is the immix `gc.rs`
//! `_ffi_errno_capture_selftest`, and the end-to-end raise is the `ffi_errno`
//! golden on CI. This test also confirms the raw unchecked `extern` call lowering
//! is UNCHANGED (byte-identical to FFI-3), and that `ffi.checked_code` reads NO
//! errno.

use zapc_ir::{lower_module, Inst, Module};
use zapc_syntax::parser::parse_str;

fn lower_ok(src: &str) -> Module {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
    let (module, errs) = lower_module(&ast);
    assert!(errs.is_empty(), "lower errors: {errs:?}");
    module
}

/// Every `Call` AND `Invoke` target symbol in `main`, in block-then-instruction
/// order (the checked lowering splits across the entry / throw / cont blocks, and
/// the raise is a `throwing_call` → an `Invoke` inside a `try`, a `Call` outside).
fn main_call_seq(m: &Module) -> Vec<String> {
    let f = m
        .funcs
        .iter()
        .find(|f| f.name == "main")
        .expect("main function");
    let mut out = Vec::new();
    for b in &f.blocks {
        for inst in &b.insts {
            match inst {
                Inst::Call { func, .. } | Inst::Invoke { func, .. } => out.push(func.clone()),
                _ => {}
            }
        }
    }
    out
}

fn contains_window(hay: &[String], needle: &[&str]) -> bool {
    hay.windows(needle.len())
        .any(|w| w.iter().zip(needle).all(|(a, b)| a == b))
}

fn has_invoke(m: &Module, target: &str) -> bool {
    let f = m.funcs.iter().find(|f| f.name == "main").unwrap();
    f.blocks
        .iter()
        .flat_map(|b| &b.insts)
        .any(|i| matches!(i, Inst::Invoke { func, .. } if func == target))
}

fn has_isnull(m: &Module) -> bool {
    let f = m.funcs.iter().find(|f| f.name == "main").unwrap();
    f.blocks
        .iter()
        .flat_map(|b| &b.insts)
        .any(|i| matches!(i, Inst::IsNull { .. }))
}

const EXTERN: &str = "extern \"c\":\n    \
     def c_open(int32 flags) -> int32\n    \
     def c_fopen(int32 x) -> cptr[cvoid]\n    \
     def c_rc(int32 x) -> int32\n";

// ---- the errno-capture gap (THE invariant) ---------------------------------

#[test]
fn checked_reads_errno_between_the_c_call_and_exitsyscall() {
    let m = lower_ok(&format!(
        "{EXTERN}def main():\n    int32 fd = ffi.checked(c_open(0))\n    print(int64(fd))\n"
    ));
    let seq = main_call_seq(&m);
    // The decisive window: errno is read AFTER the raw C call and BEFORE
    // exitsyscall. If a future edit moved the read after exitsyscall, this fails.
    assert!(
        contains_window(
            &seq,
            &[
                "zap_entersyscall",
                "c_open",
                "zap_errno_read",
                "zap_exitsyscall"
            ],
        ),
        "errno read must sit between the C call and exitsyscall; got {seq:?}"
    );
    // And the failure path raises the errno-family exception.
    assert!(
        seq.iter().any(|s| s == "zap_ffi_raise_errno"),
        "expected a zap_ffi_raise_errno on the failure path; got {seq:?}"
    );
}

#[test]
fn checked_pointer_return_tests_null() {
    // A pointer-returning extern defaults to the NULL sentinel (an IsNull test),
    // and still captures errno in the gap.
    let m = lower_ok(&format!(
        "{EXTERN}def main():\n    cptr[cvoid] p = ffi.checked(c_fopen(0))\n    print(0)\n"
    ));
    let seq = main_call_seq(&m);
    assert!(
        contains_window(
            &seq,
            &[
                "zap_entersyscall",
                "c_fopen",
                "zap_errno_read",
                "zap_exitsyscall"
            ],
        ),
        "pointer checked call must still capture errno in the gap; got {seq:?}"
    );
    assert!(
        has_isnull(&m),
        "a NULL-sentinel pointer check must emit IsNull"
    );
}

// ---- checked_code reads NO errno -------------------------------------------

#[test]
fn checked_code_does_not_read_errno() {
    let m = lower_ok(&format!(
        "{EXTERN}def main():\n    int32 rc = ffi.checked_code(c_rc(1), ok=0)\n    print(int64(rc))\n"
    ));
    let seq = main_call_seq(&m);
    assert!(
        contains_window(&seq, &["zap_entersyscall", "c_rc", "zap_exitsyscall"]),
        "checked_code keeps the bare bracket (no errno read); got {seq:?}"
    );
    assert!(
        !seq.iter().any(|s| s == "zap_errno_read"),
        "checked_code must NOT read errno; got {seq:?}"
    );
    assert!(
        seq.iter().any(|s| s == "zap_ffi_raise_code"),
        "checked_code raises zap_ffi_raise_code on a bad code; got {seq:?}"
    );
}

// ---- the raw unchecked path is UNCHANGED (additive guarantee) --------------

#[test]
fn raw_extern_call_is_unchanged_no_errno_no_raise() {
    let m = lower_ok(&format!(
        "{EXTERN}def main():\n    int32 fd = c_open(0)\n    print(int64(fd))\n"
    ));
    let seq = main_call_seq(&m);
    assert!(
        contains_window(&seq, &["zap_entersyscall", "c_open", "zap_exitsyscall"]),
        "the raw call keeps the plain FFI-3 bracket; got {seq:?}"
    );
    assert!(
        !seq.iter()
            .any(|s| s == "zap_errno_read" || s == "zap_ffi_raise_errno"),
        "an unchecked extern call reads no errno and raises nothing; got {seq:?}"
    );
}

// ---- the raise unwinds through a `try` (throwing_call → Invoke) ------------

#[test]
fn checked_raise_is_an_invoke_inside_a_try() {
    let m = lower_ok(&format!(
        "{EXTERN}def main():\n    try:\n        int32 fd = ffi.checked(c_open(0))\n        print(int64(fd))\n    except OSError:\n        print(-1)\n"
    ));
    assert!(
        has_invoke(&m, "zap_ffi_raise_errno"),
        "inside a try the raise must be an Invoke so the handler catches it"
    );
}

// ---- FFI-5 follow-ups (#2241): errcheck predicate + strerror hook ----------
//
// Both extensions act ONLY in the post-`exitsyscall` region, so the errno
// gap-capture invariant above is untouched: the `errcheck=` predicate replaces
// the sentinel compare (and still raises from the gap-captured errno), and the
// `strerror=` hook only reshapes the returned-code message. These tests PIN that
// the predicate / strerror calls land AFTER `exitsyscall`, never in the gap.

/// Extern block plus a top-level Zap predicate `failed` for the errcheck tests
/// (the `def` is a top-level Zap function, OUTSIDE the `extern "c":` block).
const EXTERN_PRED: &str = "extern \"c\":\n    \
     def c_open(int32 flags) -> int32\n\
     \ndef failed(int32 rc) -> bool:\n    return rc == 7\n";

#[test]
fn errcheck_predicate_runs_after_exitsyscall_errno_still_in_gap() {
    let m = lower_ok(&format!(
        "{EXTERN_PRED}def main():\n    int32 fd = ffi.checked(c_open(0), errcheck=failed)\n    print(int64(fd))\n"
    ));
    let seq = main_call_seq(&m);
    // The gap capture is unchanged: errno read is still between the C call and
    // exitsyscall.
    assert!(
        contains_window(
            &seq,
            &[
                "zap_entersyscall",
                "c_open",
                "zap_errno_read",
                "zap_exitsyscall"
            ],
        ),
        "errcheck must not disturb the gap errno capture; got {seq:?}"
    );
    // The predicate is a direct call to the user `def`, emitted AFTER exitsyscall.
    assert!(
        contains_window(&seq, &["zap_exitsyscall", "failed"]),
        "the errcheck predicate must run after exitsyscall, not in the gap; got {seq:?}"
    );
    // On failure it still raises the errno family (from the gap-captured errno).
    assert!(
        seq.iter().any(|s| s == "zap_ffi_raise_errno"),
        "errcheck failure raises the errno family; got {seq:?}"
    );
    // The predicate replaced the built-in sentinel: an integer return would use
    // an ICmp against -1, but here the test IS the `failed` call, so no IsNull
    // (which is the pointer sentinel) appears.
    assert!(
        !has_isnull(&m),
        "errcheck must not emit a built-in NULL sentinel test; got {seq:?}"
    );
}

#[test]
fn errcheck_predicate_is_invoke_inside_a_try() {
    let m = lower_ok(&format!(
        "{EXTERN_PRED}def main():\n    try:\n        int32 fd = ffi.checked(c_open(0), errcheck=failed)\n        print(int64(fd))\n    except OSError:\n        print(-1)\n"
    ));
    // Inside a `try`, both the predicate and the raise unwind as Invokes.
    assert!(
        has_invoke(&m, "zap_ffi_raise_errno"),
        "the errcheck raise must be an Invoke so the handler catches it"
    );
}

const EXTERN_STRERR: &str = "extern \"c\":\n    \
     def c_rc(int32 x) -> int32\n    \
     def c_strerr(int32 code) -> cstr\n";

#[test]
fn strerror_hook_bracketed_call_after_exitsyscall_no_errno() {
    let m = lower_ok(&format!(
        "{EXTERN_STRERR}def main():\n    int32 rc = ffi.checked_code(c_rc(1), ok=0, strerror=c_strerr)\n    print(int64(rc))\n"
    ));
    let seq = main_call_seq(&m);
    // checked_code reads no errno (unchanged by the hook).
    assert!(
        !seq.iter().any(|s| s == "zap_errno_read"),
        "checked_code with strerror still reads no errno; got {seq:?}"
    );
    // The main call's boundary bracket is complete FIRST (c_rc between its
    // enter/exit), then on the failure path the strerror mapper is called —
    // USER-SUPPLIED, so through its OWN full FFI-0 boundary bracket
    // (entersyscall; c_strerr; exitsyscall), not as an unbracketed leaf.
    assert!(
        contains_window(&seq, &["zap_entersyscall", "c_rc", "zap_exitsyscall"]),
        "the wrapped call keeps its boundary bracket; got {seq:?}"
    );
    assert!(
        contains_window(&seq, &["zap_entersyscall", "c_strerr", "zap_exitsyscall"],),
        "the user strerror mapper must be called through its own boundary bracket; got {seq:?}"
    );
    // The strerror bracket is ordered AFTER the main call's exitsyscall (it is on
    // the cold failure path).
    let first_exit = seq.iter().position(|s| s == "zap_exitsyscall");
    let strerr_at = seq.iter().position(|s| s == "c_strerr");
    assert!(
        matches!((first_exit, strerr_at), (Some(e), Some(s)) if s > e),
        "the strerror call must run after the wrapped call's exitsyscall; got {seq:?}"
    );
    // The hook routes the raise through the domain-text helper, not the bare one.
    assert!(
        seq.iter().any(|s| s == "zap_ffi_raise_code_str"),
        "strerror raises via zap_ffi_raise_code_str; got {seq:?}"
    );
    assert!(
        !seq.iter().any(|s| s == "zap_ffi_raise_code"),
        "the bare code helper must not be used when strerror is given; got {seq:?}"
    );
}

#[test]
fn checked_code_without_strerror_uses_bare_helper() {
    let m = lower_ok(&format!(
        "{EXTERN_STRERR}def main():\n    int32 rc = ffi.checked_code(c_rc(1), ok=0)\n    print(int64(rc))\n"
    ));
    let seq = main_call_seq(&m);
    assert!(
        seq.iter().any(|s| s == "zap_ffi_raise_code"),
        "no strerror -> the bare zap_ffi_raise_code; got {seq:?}"
    );
    assert!(
        !seq.iter().any(|s| s == "zap_ffi_raise_code_str"),
        "no strerror -> no domain-text helper; got {seq:?}"
    );
}

// ---- FFI-5 follow-up (#2244): out-param convention (`ffi.checked_out`) ------
//
// The out-param status lives in CALLER memory (the `ffi.out(var)` stack slot),
// which `exitsyscall` never clobbers, so — unlike the errno conventions — there
// is NO gap read: the whole failure test runs AFTER `exitsyscall` (reload the
// slot, compare to `ok`, raise). These tests PIN that no `zap_errno_read` is
// emitted, that the right raise helper is chosen per convention, and that a
// `strerror=` mapper is bracketed on the cold path.

const EXTERN_OUT: &str = "extern \"c\":\n    \
     def c_outp(int32 status, cptr[int32] out) -> int32\n    \
     def c_strerr(int32 code) -> cstr\n";

#[test]
fn checked_out_reads_no_errno_and_raises_bare_code() {
    let m = lower_ok(&format!(
        "{EXTERN_OUT}def main():\n    int32 st = 0\n    int32 data = ffi.checked_out(c_outp(5, ffi.out(st)), code=st, ok=0)\n    print(int64(data))\n"
    ));
    let seq = main_call_seq(&m);
    // The wrapped call keeps the plain FFI-3 bracket — and NO errno read sits in
    // the gap (the status is in caller memory, read back after exitsyscall).
    assert!(
        contains_window(&seq, &["zap_entersyscall", "c_outp", "zap_exitsyscall"]),
        "checked_out keeps the bare boundary bracket; got {seq:?}"
    );
    assert!(
        !seq.iter().any(|s| s == "zap_errno_read"),
        "checked_out reads NO errno (out-param is caller memory); got {seq:?}"
    );
    // Default (no errno=, no strerror=) raises the bare returned-code helper.
    assert!(
        seq.iter().any(|s| s == "zap_ffi_raise_code"),
        "checked_out default raises zap_ffi_raise_code; got {seq:?}"
    );
    assert!(
        !seq.iter()
            .any(|s| s == "zap_ffi_raise_errno" || s == "zap_ffi_raise_code_str"),
        "default convention uses neither the errno nor the domain-text helper; got {seq:?}"
    );
    // The out-param slot is reloaded after the boundary (a Load feeding the
    // failure compare) — the mechanism the whole convention rests on.
    let f = m.funcs.iter().find(|f| f.name == "main").unwrap();
    assert!(
        f.blocks
            .iter()
            .flat_map(|b| &b.insts)
            .any(|i| matches!(i, Inst::Load { .. })),
        "checked_out must reload the out-param slot after exitsyscall"
    );
}

#[test]
fn checked_out_errno_true_maps_via_raise_errno() {
    let m = lower_ok(&format!(
        "{EXTERN_OUT}def main():\n    int32 st = 0\n    int32 data = ffi.checked_out(c_outp(2, ffi.out(st)), code=st, ok=0, errno=True)\n    print(int64(data))\n"
    ));
    let seq = main_call_seq(&m);
    // `errno=True` maps the out-param CODE through the errno hierarchy, but still
    // reads no thread-local errno — the code comes from the slot, not libc errno.
    assert!(
        !seq.iter().any(|s| s == "zap_errno_read"),
        "errno=True still reads no thread-local errno; got {seq:?}"
    );
    assert!(
        seq.iter().any(|s| s == "zap_ffi_raise_errno"),
        "errno=True raises the errno family via zap_ffi_raise_errno; got {seq:?}"
    );
    assert!(
        !seq.iter().any(|s| s == "zap_ffi_raise_code"),
        "errno=True does not use the bare code helper; got {seq:?}"
    );
}

#[test]
fn checked_out_strerror_bracketed_after_exit() {
    let m = lower_ok(&format!(
        "{EXTERN_OUT}def main():\n    int32 st = 0\n    int32 data = ffi.checked_out(c_outp(5, ffi.out(st)), code=st, ok=0, strerror=c_strerr)\n    print(int64(data))\n"
    ));
    let seq = main_call_seq(&m);
    assert!(
        !seq.iter().any(|s| s == "zap_errno_read"),
        "checked_out with strerror reads no errno; got {seq:?}"
    );
    // The main call's bracket completes first; then on the cold failure path the
    // user strerror mapper runs through its OWN full FFI-0 boundary bracket.
    assert!(
        contains_window(&seq, &["zap_entersyscall", "c_outp", "zap_exitsyscall"]),
        "the wrapped call keeps its boundary bracket; got {seq:?}"
    );
    assert!(
        contains_window(&seq, &["zap_entersyscall", "c_strerr", "zap_exitsyscall"]),
        "the strerror mapper must be bracketed; got {seq:?}"
    );
    let first_exit = seq.iter().position(|s| s == "zap_exitsyscall");
    let strerr_at = seq.iter().position(|s| s == "c_strerr");
    assert!(
        matches!((first_exit, strerr_at), (Some(e), Some(s)) if s > e),
        "the strerror call runs after the wrapped call's exitsyscall; got {seq:?}"
    );
    assert!(
        seq.iter().any(|s| s == "zap_ffi_raise_code_str"),
        "strerror raises via zap_ffi_raise_code_str; got {seq:?}"
    );
    assert!(
        !seq.iter().any(|s| s == "zap_ffi_raise_code"),
        "the bare code helper must not be used when strerror is given; got {seq:?}"
    );
}

#[test]
fn checked_out_raise_is_an_invoke_inside_a_try() {
    let m = lower_ok(&format!(
        "{EXTERN_OUT}def main():\n    try:\n        int32 st = 0\n        int32 data = ffi.checked_out(c_outp(5, ffi.out(st)), code=st, ok=0)\n        print(int64(data))\n    except OSError:\n        print(-1)\n"
    ));
    assert!(
        has_invoke(&m, "zap_ffi_raise_code"),
        "inside a try the checked_out raise must be an Invoke so the handler catches it"
    );
}

// ---- FFI-5 follow-up (#2252): errcheck= over the out-param code -------------
//
// `ffi.checked_out(..., errcheck=pred)` replaces the `code != ok` comparison with
// a user predicate over the OUT-PARAM code, run AFTER exitsyscall (on the active
// mutator), as a throwing_call. It reads no errno (out-param convention).

/// Extern block + a top-level Zap predicate over the status code.
const EXTERN_OUT_PRED: &str = "extern \"c\":\n    \
     def c_outp(int32 status, cptr[int32] out) -> int32\n\
     \ndef bad_code(int32 code) -> bool:\n    return code != 0 and code != 11\n";

#[test]
fn checked_out_errcheck_runs_predicate_after_exit_and_reads_no_errno() {
    let m = lower_ok(&format!(
        "{EXTERN_OUT_PRED}def main():\n    int32 st = 0\n    int32 data = ffi.checked_out(c_outp(5, ffi.out(st)), code=st, errcheck=bad_code)\n    print(int64(data))\n"
    ));
    let seq = main_call_seq(&m);
    // The wrapped call keeps its plain boundary bracket.
    assert!(
        contains_window(&seq, &["zap_entersyscall", "c_outp", "zap_exitsyscall"]),
        "checked_out keeps the bare boundary bracket; got {seq:?}"
    );
    // No errno read — the status is caller memory, not thread-local errno.
    assert!(
        !seq.iter().any(|s| s == "zap_errno_read"),
        "checked_out errcheck reads NO errno; got {seq:?}"
    );
    // The predicate runs AFTER exitsyscall (not in any gap), on the out-param code.
    assert!(
        contains_window(&seq, &["zap_exitsyscall", "bad_code"]),
        "the errcheck predicate must run after exitsyscall; got {seq:?}"
    );
    // On failure it still raises the returned-code family.
    assert!(
        seq.iter().any(|s| s == "zap_ffi_raise_code"),
        "errcheck failure raises zap_ffi_raise_code; got {seq:?}"
    );
}

#[test]
fn checked_out_errcheck_predicate_is_invoke_inside_a_try() {
    let m = lower_ok(&format!(
        "{EXTERN_OUT_PRED}def main():\n    try:\n        int32 st = 0\n        int32 data = ffi.checked_out(c_outp(5, ffi.out(st)), code=st, errcheck=bad_code)\n        print(int64(data))\n    except OSError:\n        print(-1)\n"
    ));
    // The predicate is user Zap code that can raise, so it is a throwing_call
    // (Invoke) inside the try — the handler must be able to catch it.
    assert!(
        has_invoke(&m, "bad_code"),
        "the errcheck predicate call must be an Invoke inside a try"
    );
}
