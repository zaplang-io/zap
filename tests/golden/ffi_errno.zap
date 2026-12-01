# Golden fixture: FFI-5 C errors -> typed exceptions (#545, epic #539) plus the
# FFI-5 follow-ups (#2241): the `errcheck=` failure predicate and the `strerror=`
# domain-message hook.
#
# A merged positive fixture (#2206): one program, one compile/link/run, each case
# prints a `== case: <stem> ==` banner (stems sorted). Every case is deterministic
# under BOTH collectors (gc-immix + gc-boehm) and both targets — the errno values
# (ENOENT=2, EACCES=13), the returned codes, and their exception mapping do not
# depend on the collector, and the cases print a stable classification token or a
# fixed message, never a wall-clock or a heap-byte count.
#
# `ffi.checked` / `ffi.checked_code` (docs/design/c-ffi.md §8) are the opt-in safe
# wrappers: they translate a C failure signal into a Zap typed exception, reading
# errno at the boundary (captured BEFORE `exitsyscall` clobbers it). The raw
# `extern "c"` call stays unchecked. `zap_ffitest_errno_call` / `_null_call` /
# `_code_call` / `_pred_call` / `_strerror` are test-only C shims compiled into
# the runtime (zaprt.c).
#
# - capture_selftest : the captured errno survives the clobber `exitsyscall` can
#                      inflict after the capture point (the no-clobber invariant).
# - code_fail        : `ffi.checked_code(call, ok=0)` raises OSError on a nonzero
#                      returned code (no errno read).
# - code_ok          : a code equal to `ok` does not raise; the raw value flows.
# - errcheck_fail    : `ffi.checked(call, errcheck=pred)` raises when the user
#                      predicate says so (here on return==7), using the
#                      gap-captured errno (EACCES -> OSError) for the message.
# - errcheck_success : the predicate fully REPLACES the built-in sentinel — a
#                      return of -1 (the default failure sentinel) does NOT raise
#                      because the predicate reports success; the raw -1 flows.
# - errno_eacces     : return -1 + errno=EACCES -> OSError (NOT FileNotFoundError).
# - errno_enoent     : return -1 + errno=ENOENT -> FileNotFoundError.
# - errno_success    : return != sentinel does not raise, even though the shim set
#                      errno on the success path (errno is not consulted on success).
# - null_fail        : return NULL + errno=ENOENT -> FileNotFoundError.
# - strerror_fail    : `ffi.checked_code(call, ok=0, strerror=fn)` raises OSError
#                      whose message carries the library's own domain text (the
#                      `strerror`-style mapper's return), not the bare code.

extern "c":
    def zap_ffitest_errno_call(int32 e) -> int32
    def zap_ffitest_null_call(int32 e) -> cptr[cvoid]
    def zap_ffitest_code_call(int32 rc) -> int32
    def zap_ffitest_pred_call(int32 v, int32 e) -> int32
    def zap_ffitest_strerror(int32 code) -> cstr

# The user failure predicate for `errcheck=` (a non-capturing top-level def).
def is_seven(int32 r) -> bool:
    return r == 7

def main():
    print("== case: capture_selftest ==")
    print(runtime._ffi_errno_capture_selftest())

    print("== case: code_fail ==")
    try:
        int32 c1 = ffi.checked_code(zap_ffitest_code_call(5), ok=0)
        print("no raise")
    except OSError:
        print("OSError")

    print("== case: code_ok ==")
    int32 c2 = ffi.checked_code(zap_ffitest_code_call(0), ok=0)
    print(int64(c2))

    print("== case: errcheck_fail ==")
    try:
        # return==7 so the predicate fires; errno=EACCES captured in the gap.
        int32 e1 = ffi.checked(zap_ffitest_pred_call(7, 13), errcheck=is_seven)
        print("no raise")
    except FileNotFoundError:
        print("FileNotFoundError")
    except OSError:
        print("OSError")

    print("== case: errcheck_success ==")
    # return==-1 (the DEFAULT failure sentinel) but the predicate says success,
    # so no raise — proving errcheck fully replaces the built-in sentinel.
    int32 e2 = ffi.checked(zap_ffitest_pred_call(-1, 2), errcheck=is_seven)
    print(int64(e2))

    print("== case: errno_eacces ==")
    try:
        int32 r1 = ffi.checked(zap_ffitest_errno_call(13))
        print("no raise")
    except FileNotFoundError:
        print("FileNotFoundError")
    except OSError:
        print("OSError")

    print("== case: errno_enoent ==")
    try:
        int32 r2 = ffi.checked(zap_ffitest_errno_call(2))
        print("no raise")
    except FileNotFoundError:
        print("FileNotFoundError")
    except OSError:
        print("OSError")

    print("== case: errno_success ==")
    int32 r3 = ffi.checked(zap_ffitest_errno_call(0))
    print(int64(r3))

    print("== case: null_fail ==")
    try:
        cptr[cvoid] p = ffi.checked(zap_ffitest_null_call(2))
        print("no raise")
    except FileNotFoundError:
        print("FileNotFoundError")
    except OSError:
        print("OSError")

    print("== case: strerror_fail ==")
    try:
        int32 s1 = ffi.checked_code(
            zap_ffitest_code_call(5),
            ok=0,
            strerror=zap_ffitest_strerror,
        )
        print("no raise")
    except OSError as e:
        print(e)
