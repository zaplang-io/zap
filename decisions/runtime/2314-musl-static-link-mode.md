---
title: musl / fully-static link mode
status: Proposed
issue: 2314
pr:
date: 2026-12-04
domain: runtime
supersedes:
superseded-by:
---

# musl / fully-static link mode (#2314)

**Status:** Proposed — design for a build/toolchain mode that is **not yet built**.
It is the hard prerequisite for FFI-11b (#2282, the global `malloc` redirect) and an
Accelerant listed in `docs/design/c-ffi.md` §15. This ADR exists so the model and the
work split can be signed off (maintainer review) before the toolchain work is funded;
the companion ADR `decisions/runtime/2282-arena-malloc-redirect.md` specifies the
redirect that this mode unblocks.

## Context

Zap compiles whole-program AOT to a native binary linked against the host libc and a
set of external C libraries: the Boehm GC (`-lgc`, the `gc-boehm` collector build),
PCRE2 (`-lpcre2-8`, `regex`), zlib (`-lz`, `zlib`/`gzip`), and OpenSSL (`-lssl
-lcrypto`, `net`/TLS), plus `-lm`/`-lpthread`/`-ldl` (see the link line in
`crates/codegen/src/lib.rs` and the JIT line in `crates/codegen/src/jit.rs`).

The only static link mode that exists today is **`--portable`** (I#287, `ZAP_PORTABLE=1`),
which adds `-static -DZAP_NO_CPYTHON -ldl` on the **glibc** Ubuntu-24.04 toolchain. It
removes glibc's *version floor* (the binary runs on AL2023) but it is **still glibc**.

**Why glibc-static does not satisfy #2282 (Appendix-A hazard 4).** A global `malloc`
redirect works by **symbol interposition** — the program defines `malloc`/`free`/
`realloc` and expects every allocation (including libc's own and the loader's) to bind
to those definitions. Under glibc this fails: glibc's internal call sites bind their
own `malloc` directly (not through the PLT), and a fully-static glibc link resolves
them at link time, so the interposed symbols are never consulted on those paths. musl
is interposition-friendly (this is exactly how Boehm's `--enable-redirect-malloc` is
documented to need musl or a cooperating libc). Hence a redirect is **musl-only**, and
a musl link mode must exist first.

No musl handling exists in the tree: `grep -rn musl crates/ scripts/ .github/` returns
only incidental comments; the GC-verification boxes and the CI toolchain image ship
gcc 13.3 / clang-18 against **glibc** only. So this is net-new toolchain + build work,
not a flag tweak.

## Decision

Add an opt-in **`--static-musl` build profile** (`ZAP_STATIC_MUSL=1` env alias, the
same pattern as `ZAP_PORTABLE`) that produces a **fully-static binary linked against
musl libc**, with musl builds of the runtime's external C dependencies. CPython interop
is **off** under musl (reusing the shipped `ZAP_NO_CPYTHON` path, exactly as
`--portable` does — static libpython is infeasible in a self-contained musl deploy
binary). The default (glibc-dynamic) build and the `--portable` (glibc-static) build
are **unchanged**; the new profile is purely additive.

The work decomposes into four tracked sub-issues under epic #2314:

1. **Toolchain + CI image (#2315).** A musl toolchain (`x86_64-linux-musl-gcc` /
   `aarch64-linux-musl-gcc`, or clang + a musl sysroot) on the `picolearn-nonprod`
   EC2 boxes (`zap-ci-x86-test`, `zap-ci-arm-debug`) and in the CI toolchain image.
   Native-per-arch (x86 on the x86 box, arm on the arm box) is preferred over
   cross-compilation to keep the sysroot story simple. The toolchain is selected
   through the existing `ZAP_CC`/`ZAP_LTO_CC` indirection — no new codegen knob for
   the *driver*.

2. **musl-static dependency archives (#2316).** `libgc.a` (thread-aware Boehm),
   `libpcre2-8.a`, `libz.a`, `libssl.a`, `libcrypto.a`, for `x86_64-linux-musl` and
   `aarch64-linux-musl`, materialized on the FFI-7 `static` archive-link path. zlib /
   PCRE2 / Boehm build cleanly from source under musl in minutes; **OpenSSL is the
   known-hard one** (perl `Configure linux-{x86_64,aarch64}` with the musl toolchain,
   `no-shared`, hand-asm) — if a clean musl OpenSSL is infeasible in the available
   boxes, that is the epic's **report-and-stop** signal, raised on #2314, not a reason
   to ship a half-built mode.

3. **`--static-musl` profile in codegen (#2317).** A new link profile in
   `build_executable` (and the JIT line) beyond `--portable`: select the musl
   driver/sysroot, point `-l{crypto,ssl,z,pcre2-8,gc}` at the musl archives, `-static`,
   drop CPython, and add `-ffunction-sections -fdata-sections -Wl,--gc-sections` to
   bound size (the FFI-7 static-link findings measured plain static at 5.4× without
   section-GC). The profile joins the runtime-object cache key tuple
   (source/collector/portable/clang/triple) so cached objects are not shared across
   libc. It is a **build flag**, so there is **no `seam_sigs.rs` change** (no new
   stdlib function), and it threads through `crates/driver` exactly as `--portable`
   does.

4. **CI musl-static matrix leg (#2318).** gc-immix + gc-boehm + ASan, x86_64 +
   aarch64, asserting the binaries are `ldd`-static and the arena/FFI + a
   representative stdlib-C-backend subset pass on both collectors. Scoped to keep CI
   minutes bounded; breadth is the maintainer's call at review.

## Acceptance (testable)

- `zap build --static-musl hello.zap` → `ldd ./hello` prints "not a dynamic
  executable"; the binary runs unchanged on a bare musl host (Alpine) and on a glibc
  host.
- `zlib.compress`/`decompress`, a PCRE2 `regex` match, an OpenSSL TLS-client
  handshake, and `datetime` tz all work in a `--static-musl` binary.
- Both collectors pass the full matrix on x86_64 and aarch64 in the musl leg.
- The default and `--portable` builds are byte-for-byte unaffected (host `cargo test`
  green; the profile is additive and cache-keyed separately).

## Hazard / risk notes

- **OpenSSL-under-musl feasibility** is the single biggest risk (see #2316). This ADR
  does not pre-commit to a solution; it commits to a report-and-stop if it cannot be
  built cleanly, rather than vendoring a fragile fork.
- **NSS/DNS:** a fully-static glibc binary cannot `dlopen` NSS plugins; musl's resolver
  is built-in and static-friendly, which is an *advantage* of musl static over the
  glibc `--portable` caveat — `getaddrinfo` works in a static musl binary.
- **Binary size:** bounded by `--gc-sections` (sub 3); still larger than dynamic by the
  embedded libc, as documented for any static mode.
- **CPython off:** `import python` degrades to the shipped catchable runtime error
  (same as `--portable` / Windows v1), documented.

## Alternatives considered

- **Reuse `--portable` (glibc-static) for #2282** — rejected: it is glibc, which
  defeats interposition (hazard 4, above). This is the core reason the mode must exist.
- **Zig `cc` as the musl toolchain** — a viable implementation option for #2315
  (ships a musl sysroot for both arches), noted for that sub-issue; not decided here.
- **Dynamic musl (not fully static)** — would still link a musl `ld.so`; the redirect
  and the self-contained-binary goal both want fully static, so the mode is static.
- **Build the redirect on glibc with `LD_PRELOAD`** — rejected: a self-contained AOT
  binary (D-0021) does not ship a preload shim, and it would not cover static call
  sites; interposition at link time under musl is the principled form.

## References

- `docs/design/c-ffi.md` §9 option 3, §10 (Build & linking), §15 (Accelerants),
  Appendix A (hazard 4); companion ADR `decisions/runtime/2282-arena-malloc-redirect.md`.
- I#287 (glibc-static `--portable`; `crates/codegen/src/lib.rs` `build_executable`);
  FFI-7 `decisions/runtime/547-*` (static archive-link path); the FFI-7 static-link
  empirical findings (section-GC size, OpenSSL-under-musl caveat).
- #2281 / PR #2313 (`decisions/runtime/2281-arena-conservative-scan.md`) — the
  conservatively-scanned arena the redirect pairs with.
