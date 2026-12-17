---
title: zlib, gzip, process, http and threading handles are distinct opaque types; module internals are prelude-only
status: Locked
issue: 2483
pr:
date: 2026-12-16
domain: stdlib
supersedes:
superseded-by:
---

# Opaque native handles and prelude-only internals

**Status:** Locked

## Context

#1805 made the `io` / `sys` handles distinct opaque types and their `_*` internals
prelude-only. The same hole remained in other modules (zaplang-io/zap#2483):

- a native handle typed `bytes` (the zlib `z_stream`, the gzip codec, the thread
  record, the http response / request / streaming writer) or a bare `int64`
  holding a `malloc` address (the `process.Popen` record, the `http.Client`
  connection pool), and
- `module._name` internals callable from user code.

So a forged value type-checked and reached C code that casts it to the module's
own struct:

```zap
auto a = zlib._compressobj_compress(b"abc", b"x")   # 3 bytes read as a z_stream
auto c = gzip._codec_read(b"abc", 4)                # 3 bytes read as the codec
auto s = http.status(b"not a response")             # any bytes was a response
auto p = process._popen_poll(b"abc")                # read as a Popen record
auto q = Popen(_h=12345)                            # an arbitrary address
```

## Decision

1. **One sema-only type for the remaining native handles:**
   `Ty::NativeHandle(NativeHandleKind)` in `zapc_sema_types`, the `NetHandle` /
   `TlsHandle` / `IoHandle` pattern. The kinds and their spellings:

   | spelling | handle |
   |---|---|
   | `zlib.CompressHandle` | the deflate stream in the prelude `Compress` |
   | `zlib.DecompressHandle` | the inflate stream in the prelude `Decompress` |
   | `gzip.Codec` | the codec in the prelude `GzipFile` |
   | `threading.ThreadHandle` | the thread record in the prelude `Thread` |
   | `http.Response` | a client response (`http.get` … `stream`, `request_from`, `http.Client` methods) |
   | `http.Request` | a server request (`read_request`, `read_request_stream`) |
   | `http.ResponseWriter` | a streaming server response (`begin_response`) |
   | `http.Pool` | the connection pool in the prelude `http.Client` |
   | `process.PopenHandle` | the child-process record in the prelude `Popen` |

   One variant with a kind (rather than one `Ty` variant per module) keeps the
   type-level rules in one place. A handle is assignable only to its own kind or
   an erased `Unknown` slot; it is never `bytes`, `int64` or another kind. It
   cannot be indexed, sliced, measured with `len`, printed, rendered with
   `str` / f-strings, concatenated, iterated or used in arithmetic. It has
   identity (`is`). It never bridges into monomorphization. The IR is unchanged:
   the GC-managed kinds lower to `Ty::Bytes` and `http.Pool` /
   `process.PopenHandle` to `Ty::I64` (`NativeHandleKind::is_int_word`), the
   words the lowering facets already emit, so a written annotation resolves in
   the IR `resolve_ty` to the same type as the inferred form.

2. **http follows the direction recorded in
   [1990-http-argument-types.md](1990-http-argument-types.md):** responses,
   requests and writers are distinct opaque nominal types, constructed only by
   the `http` functions. Each accessor takes exactly its kind (`status` /
   `body` / `header…` / `headers` / `final_url` / `redirects` / `body_reader`
   take an `http.Response`; `method` / `path` / `req_*` / `keep_alive` take an
   `http.Request`; `write_chunk` / `end_response` take an
   `http.ResponseWriter`). A connection argument (`read_request`, `respond`,
   `begin_response`, `send_error`, `peer_address`, `read_request_stream`) is a
   `net.Socket` or `tls.Conn` and no longer `bytes`. The handles stay
   free-function handles without methods; whether they gain Python-style
   methods (`resp.status`, `resp.read()`) is a separate, later surface decision.

3. **`_*` internals are prelude-only** in the `zlib`, `gzip`, `process`, `http`,
   `threading`, `sync`, `datetime`, `time`, `url`, `fs`, `yaml` and `ffi` sema
   facets: outside a compiler-internal (prelude-origin) body a `module._name`
   call reports `ZAP3003` "module 'x' has no function '_name'", the json / xml /
   uuid / io convention. Inside the prelude the internals also check their
   handle argument's kind.

4. **Names that stay callable from user code**, by design:

   - `os._exit` is CPython's public API, not an internal.
   - `runtime._ffi_*_selftest` and `runtime._syscall_sleep_ns` are test hooks:
     goldens (`ffi_errno`, `ffi_mem`, `ffi0_phandoff_*`) and `crates/driver/tests/gc.rs`
     call them from user code.
   - `tls._test_server` / `tls._test_mtls_server` are test hooks the `tls` and
     `tls_scope_read_cancel` goldens call.
   - `fs._path_parts` / `fs._purepath_norm` are called by the bundled pure-Zap
     `pathlib` module, which is checked as ordinary user code. They are pure
     `str` -> `list[str]` / `str` functions with no handle.

## Consequences

- Programs that annotated an http handle as `bytes`, or passed `bytes` as an
  http connection, no longer compile; annotate `http.Response` / `http.Request`
  / `http.ResponseWriter` (or use `auto`). `http` is Experimental, so this is
  not a stability break.
- A prelude struct cannot be built or patched around a forged handle:
  `Compress(_h=b"x")`, `Popen(_h=1)`, `p._h = 1` and `th._handle = b""` are
  type errors.

## Verification

`crates/sema/tests/native_handles_2483.rs` (host `cargo test`) enumerates every
kind against every data operation and every cross-kind / data assignment, every
gated internal (from a function, a struct method and with no arguments), the
documented exceptions, every http accessor against every wrong argument shape,
and the public surfaces built on the handles. `zap ir` over all
`tests/golden/*.zap` reports no change from main.
