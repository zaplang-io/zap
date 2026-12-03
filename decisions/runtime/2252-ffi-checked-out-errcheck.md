---
title: errcheck= predicate for ffi.checked_out (over the out-param code) — FFI-5 follow-up
status: Proposed
issue: 2252
pr:
date: 2026-12-03
domain: runtime
supersedes:
superseded-by:
---

# `errcheck=` for `ffi.checked_out` — the predicate is over the out-param code

**Status:** Proposed

Follow-up deferred from #2244 (the out-param convention `ffi.checked_out`, FFI-5,
`docs/design/c-ffi.md` §8). #2244 shipped `strerror=` on `ffi.checked_out` (it only
decodes an already-failing code) but deliberately deferred `errcheck=`, because
reusing #2241's `errcheck=` here is a genuinely different contract that needed its
own decision.

## The semantic question

#2241's `ffi.checked(call, errcheck=pred)` runs `pred` over the **return value** of
the wrapped call — coherent, because there the return value *is* the failure
signal. On `ffi.checked_out`, the failure signal is the **out-parameter status
code** read back from caller memory, while the return value carries data. So an
`errcheck=` on `ffi.checked_out` could mean a predicate over the out-param code (the
natural analogue, a different parameter source than #2241) or over the return value
(matching #2241's signature literally, but almost never what a caller wants).

## Decision

`errcheck=` on `ffi.checked_out` is a predicate **over the out-param status code**
(option 1) — `def bad(int32 code) -> bool`, where `int32` is the type of the
`ffi.out(var)` status variable. It **replaces** the `ok=` comparison and is
therefore **mutually exclusive with `ok=`** (ZAP5154, the analogue of
`ffi.checked`'s `errcheck=`-vs-`fails=` rule). It **composes** with the message
conventions: `errno=true` / `strerror=fn` still shape the raised message from the
code (which is read regardless), since `errcheck=` only supplies the failure
*test*. The predicate stays a bare top-level `def` (non-capturing, ZAP5153), as in
#2241.

```zap
def failed(int32 code) -> bool:
    return code != 0 and code != 11   # EAGAIN is not a failure here

status: int32 = 0
data = ffi.checked_out(parse(src, ffi.out(status)), code=status, errcheck=failed)
```

### Parameter-source divergence (called out deliberately)

The same keyword `errcheck=` now takes a predicate over **different values** across
the two intrinsics: the **return value** on `ffi.checked`, the **out-param code** on
`ffi.checked_out`. This is intentional — on each intrinsic the predicate is over
*that intrinsic's failure signal* — and is documented in `docs/design/c-ffi.md` §8
and in the diagnostic wording so the two are not conflated. Option 2 (a predicate
over the return value on `checked_out`) was rejected: the return value there is
data, not the error signal, so it is almost never the intended test.

## Mechanics (preserves every FFI-5 invariant)

The out-param status lives in caller-owned memory that `exitsyscall` never
clobbers, so — exactly as the shipped `ok=` path — it is read back **after**
`exitsyscall` and the failure test runs there, on the ACTIVE mutator. With
`errcheck=`, the `code != ok` compare is replaced by a `throwing_call` to the
predicate `def` on the loaded code (the predicate is user Zap code that may itself
raise, so it is an invoke). No errno is read (out-param convention). The raised
message is unchanged (bare `error code N`, or `errno=`/`strerror=` as given).

## Diagnostics

- ZAP5153 — an invalid `errcheck=` predicate (not a bare top-level `def`, an
  `extern "c"` fn, wrong arity, a parameter that does not accept the out-param code
  type, or a non-`bool` return). Shared with `ffi.checked`'s `errcheck=`; the
  message names the intrinsic and that the parameter receives "the out-param status
  code".
- ZAP5154 — `errcheck=` combined with `ok=` (the complete-predicate-vs-built-in-test
  exclusion), reused from `ffi.checked`'s `errcheck=`-vs-`fails=` rule.

## Scope

Structural `ffi`-facet intrinsic (parsed and validated in `crates/sema` + lowered
in `crates/ir`), not a seam-signatured stdlib function, so no `seam_sigs.rs` change
(consistent with how #2241 added `errcheck=` to `ffi.checked`). Host-testable: sema
(ZAP5153/5154 + happy paths), IR lowering shape (predicate runs after `exitsyscall`,
is an invoke in a `try`, reads no errno), and two cases in the `ffi_errno` end-to-end
golden (`out_errcheck_fail` / `out_errcheck_success`). The C FFI surface stays
**Experimental**.
