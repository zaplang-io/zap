---
title: Program functions get internal linkage (no libc capture or interposition)
status: Proposed
issue: 2454
pr:
date: 2026-12-15
domain: runtime
supersedes:
superseded-by:
---

# Program functions get internal linkage (#2454)

**Status:** Proposed

## Context

The AOT backend emitted every Zap function under its Zap name with LLVM's default
**external** linkage. A Zap name is an arbitrary identifier, so a user (or prelude)
`def open(...)`, `def read(...)`, `def write(...)`, `@multiversion def getenv(...)`
became the executable's global `open`/`read`/`write`/`getenv` symbol, which:

1. **Captured the C runtime's own libc calls at static-link time.** `zaprt.c` (and
   any vendored C object) is linked into the same image and calls `open`/`read`/
   `write`/`socket`/`getenv`/`strlen` directly; the linker bound those references
   to the Zap definitions.
2. **Interposed libc for shared libraries.** A defined global in an executable
   takes precedence over the same-named libc symbol for calls made from `.so`s;
   `-rdynamic` (the default AOT link, for profiler symbolication) exports every
   one of them. OpenSSL's `SSL_CTX_new` → `OPENSSL_init_crypto` → `open()` landed in
   a prelude `open` and aborted ("open: embedded NUL character"; found on PR #2446,
   whose own trigger was removed by making `open` a built-in).

The REPL JIT already gave every non-entry function internal linkage (I#252), for a
different reason (duplicate definitions across MCJIT modules).

## Decision

Every program function **except `main`** — user and prelude `def`s, methods,
`$fnval`/`$cfn` thunks, `@multiversion` clones **and the dispatcher that carries the
public name** — is emitted with **internal linkage**, in AOT and JIT alike (the JIT
additionally keeps `__repl_entry_N` external, as before).

Every program function is also marked **`nobuiltin`**. LLVM recognizes C library
functions by *name + prototype* regardless of linkage and rewrites calls to them
(LibCallSimplifier, MemoryBuiltins, …). A Zap `def strlen(str s) -> int64` lowers to
`i64(ptr)` — exactly C `strlen` — and on the box `-O2` constant-folded
`strlen("four")` to `1` (C `strlen` over the ZapStr object's bytes) once the
linkage crash was gone. `nobuiltin` on the callee makes every direct call non-builtin
(`CallBase::isNoBuiltin` consults the called function) without inhibiting inlining
(checked with `opt-18 -O2`: the body still inlines and folds to the Zap answer).

So the profiler (#78) and fatal-signal backtrace (#77) — which symbolicate through
glibc `backtrace_symbols`, i.e. `.dynsym` only — keep printing Zap names, an AOT
**Linux** build also emits, per program function, an **external alias**
`__zap.fn.<zap-name>` (`PROGRAM_SYMBOL_ALIAS_PREFIX`). A `.` cannot appear in a C
identifier, so the alias can never collide with or be interposed for any C symbol.
The profiler's folded-stack writer strips the prefix (`ZAP_PROF_SYM_PREFIX` in
`runtime/profile.inc.c`). No alias off Linux (the symbolication path is glibc) or in
the JIT.

## Audit: what needs a Zap function by name

None besides `main`:

- **FFI (epic #539).** C reaches Zap only through a `cfn` code address (the `$cfn`
  trampoline or per-site closure thunk, FFI-6/6a) — address-taken, not named. There
  is no by-name export of a Zap `def` to C, no `dlsym` of a Zap symbol anywhere in
  the runtime, and no shared-library output mode.
- **Callbacks / function values** (`FuncAddr`, `$fnval`) — addresses, unaffected.
- **`@multiversion` (#944)** — the dispatcher and resolver reference the clones
  directly in-module; the LTO `target-features` strip keys on the `$mv$` *name*,
  which is unchanged.
- **GC root scanning** (shadow stack / conservative) is address-based.
- **Module linking** — the import graph is lowered into ONE ZIR/LLVM module, so a
  cross-module Zap call is intra-module.
- **LTO (D-0149)** — `llvm-link` renames a conflicting *local* symbol, so a program
  `open` no longer merges with the runtime's `open` declaration.
- **`build.zap` / JIT** — already internal (I#252).

## Rationale

- **Hidden visibility (the issue's first suggestion) — rejected.** It only removes
  the symbol from `.dynsym` (fixes 2) — a hidden definition still satisfies the
  runtime's `read`/`write` references inside the same link (1).
- **Mangle every program symbol (e.g. `zap$read`) — rejected.** Same effect, but
  every name-keyed consumer (multiversion `$mv$` strip, IR tests, profiles, gdb) would
  change, for no gain over internal linkage + alias.
- **Internal linkage without aliases — rejected.** It would silently regress the
  default build's profiler/backtrace symbol names to `module(+0x…)`.
- **`"no-builtins"` on every program function (clang's `-fno-builtin`) — rejected.**
  It would also stop LLVM from optimizing the *runtime's* genuine `memcpy`/`memset`
  calls emitted inside program code; `nobuiltin` on the callee is targeted.
- **A deny-list of libc names — rejected.** Unbounded (every `.so` the program links
  brings its own namespace) and still wrong for unlisted names.

## Consequences

- Any Zap name is safe, including every libc/POSIX entry point; there is no
  diagnostic because there is nothing to diagnose.
- Function symbol names were never a stability promise (STABILITY §1.5); the change
  is invisible to Zap code. `.symtab` keeps the bare names as LOCAL symbols and
  `.dynsym` carries the `__zap.fn.` aliases instead. Tools that pick one symbol per
  address and prefer globals (`objdump -d` labels, gdb without debug info) show
  `__zap.fn.<name>`; the folded CPU profile strips the prefix. Box-verified on
  x86_64/LLVM 18: the #2454 golden segfaults (rc 139) before the fix with
  `open`/`read`/`write`/`getenv`/… as global `T` symbols, and passes after it
  (default, `ZAP_LTO=1` and `--portable` links) with them as local `t`.
- Internal linkage lets the optimizer drop an unreferenced private function, but on
  Linux the alias keeps every function alive exactly as external linkage did, so
  code size and codegen are unchanged there.
- Reproducer and walled garden: `tests/golden/aot_libc_symbol_names.zap` (static
  capture of open/read/write/socket/getenv/strlen, OpenSSL's dynamic `open`, function
  values, an FFI `cfn` callback and a `@multiversion` dispatcher, all under libc
  names) and the `*_2454` LLVM-IR tests in `crates/codegen/src/tests_codegen_ir.rs`.
