---
title: zlib Python-parity — bytes results, zlib.error, wbits/combine surface, streaming objects
status: Accepted
issue: 2100
pr:
date: 2026-12-04
domain: stdlib
supersedes:
superseded-by:
---

# zlib Python-parity (epic #2100)

**Status:** Accepted

## Decision

The `zlib` module is brought to CPython 3.15 parity, closing epic #2100 and its
four sub-issues in one change. This supersedes the parts of D-0060 that deferred
streaming, raw/auto-detect window handling, preset dictionaries and the wider
checksum surface; `str` input remains accepted (the one intentional D-0060
divergence from CPython, which raises `TypeError`).

- **#2101 — results are `bytes`.** `zlib.compress`/`decompress` (and the shared
  `gzip.compress`/`decompress`) now lower their buffer results to `Ty::Bytes`,
  not the `str`-path `Ty::Ptr`. Length is counted in bytes, indexing yields
  `int`, slicing yields `bytes`, `== b"…"` / `<` compare, and `.hex()` /
  `.decode()` are available — matching the #644/#647 crypto fix. The runtime ABI
  is unchanged.

- **#2102 — `zlib.error`.** A catchable exception, spelled `zlib.error`
  (CPython's own name), flat `⊂ Exception` (`ZAP_EXC_ZLIB_ERROR = 31`). Every
  compression fault — corrupt/truncated/needs-dictionary stream, bad level or
  window — raises it with a message carrying zlib's return code and `strm.msg`;
  a zlib `Z_MEM_ERROR` or a failed scratch allocation raises `MemoryError`
  instead. `except zlib.error` and `except Exception` both catch it. The faults
  are raised from the C runtime (`zap_z_fault` / `zap_z_rc_fault`), and
  compress/decompress/streaming calls lower through a `throwing_call` so an
  enclosing `try` in the same function catches them.

- **#2103 — `wbits` / `bufsize` / checksum `value` / combine / constants.**
  `compress(data, level=-1, wbits=MAX_WBITS)`,
  `decompress(data, wbits=MAX_WBITS, bufsize=DEF_BUF_SIZE)`,
  `crc32(data, value=0)`, `adler32(data, value=1)`,
  `crc32_combine(crc1, crc2, len2)`, `adler32_combine(adler1, adler2, len2)`, and
  the module constants (`MAX_WBITS`, `DEF_MEM_LEVEL`, `DEF_BUF_SIZE`, `DEFLATED`,
  the `Z_*` level/strategy/flush constants, `ZLIB_VERSION`,
  `ZLIB_RUNTIME_VERSION`). `wbits` selects raw DEFLATE (negative), the gzip
  wrapper (25..31) and, on decompress, header-window (0) and auto-detect
  (40..47). The integer constants lower to compile-time immediates (fixed zlib
  API values); the two version strings are build/run-time dependent and lower to
  a runtime read.

- **#2104 — `compressobj` / `decompressobj`.** Stateful streaming objects
  returned by the two constructors, with CPython's full surface:
  `compress(data)`, `flush(mode=Z_FINISH)`, `copy()`, and
  `decompress(data, max_length=0)`, `flush(length=DEF_BUF_SIZE)`, `copy()`, plus
  the attributes `unused_data`, `unconsumed_tail`, `eof`; `memLevel`, `strategy`
  and preset dictionaries are supported. `compressobj` raises `OverflowError`
  when `method`, `memLevel`, or `strategy` exceeds the native integer range.
  Zlib validates representable values against its supported options (#2421).
  The Zap types are `Compress` /
  `Decompress` (CPython's own `type().__name__`), prelude reference structs over
  an opaque, GC-finalized native `z_stream` handle; the handle runs
  `deflateEnd` / `inflateEnd` and frees its scratch when the collector proves it
  unreachable, so no explicit close or `with` is required. Compressing after a
  `flush(Z_FINISH)` raises `zlib.error`. Streaming many pieces lifts the
  whole-payload ~4 GiB ceiling (each individual feed is still bounded by zlib's
  32-bit `avail_in`).

### Signatures (seam registry)

Every new argument is keyword-capable (D-0213): rows in
`crates/syntax/src/seam_sigs.rs` with `seam_kwargs` tests. Interior optionals
(`compress.level`, `decompress.wbits`, the `compressobj` options before `zdict`)
carry `SeamDefault::Int` so a keyword skipping them binds. In CPython
`compress`/`decompress`/`crc32`/`adler32`/the `*_combine` helpers take their
arguments positional-only and `data` positional-only; Zap keeps the whole
stdlib surface uniformly keyword-capable instead, as it already did for
`compress(data=…)`.

## Rationale

- **Spelling `zlib.error`, not a bare `ZlibError`.** The #1582 `RegexError`
  precedent chose a bare `…Error` name over Python's `re.error`. Here the
  issue's acceptance is explicit (`except zlib.error`) and the house rule is to
  match the Python library's surface, so the dotted CPython spelling wins. It is
  registered as a module-qualified built-in exception name in sema
  (`is_exception_type`) and lowering (`exception_type_id_name => 31`); because
  the faults originate in the C runtime, user-code `raise zlib.error(...)` is not
  part of this surface (raising a module-qualified name from Zap source is a
  separate, unrequested capability).
- **GC finalization over `with`.** CPython's objects release their `z_stream`
  on garbage collection, not on a context-manager exit. The TLS-context native
  handle pattern (an `ATOMIC` GC object plus `zap_gc_register_finalizer`) gives
  exactly that lifetime with no new IR instruction and no `inst_dest` change.
- **Integer constants as immediates.** `MAX_WBITS`, `Z_FINISH`, … are fixed
  parts of the zlib API contract, identical across builds, so compile-time
  immediates are correct and cheapest; only the version strings vary by build.
- **gzip compatibility.** The later [gzip parity decision](2091-gzip-parity.md)
  adds gzip's own keyword signature, timestamp and file APIs. The one-shot
  entry points and checksums accept bytes-like buffers and split large inputs
  into chunks before passing them to zlib.

## Consequences

- A program that only calls `zlib.compress`/`crc32` is byte-for-byte unchanged
  (no prelude injection, same runtime ABI except the widened argument lists).
- `ZAP_EXC_ZLIB_ERROR = 31` is now a reserved built-in exception id, mirrored in
  `zaprt.c`, sema and lowering.
- A future zlib-ng swap (#948) can add `ZLIBNG_VERSION` alongside the version
  constants without further seam changes.

<!-- Supersedes the streaming / wbits / >4 GiB deferrals in the original
     zlib/gzip decision (D-0060). -->
