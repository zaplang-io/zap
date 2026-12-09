---
title: http.Client pool is shutdown-safe, leak-free, single-deadline, and does not resend non-idempotent requests
status: Locked
issue: 1975
pr:
date: 2026-12-09
domain: stdlib
supersedes:
superseded-by:
---

# `http.Client` connection-pool safety

**Status:** Locked

## Context

The keep-alive client pool had four defects (zaplang-io/zap#1975):

1. **Use-after-free.** `shutdown()` freed the pool but the client kept the live
   handle, so a second `shutdown()`, a request after `shutdown()`, or a
   `shutdown()` through a client copy that shares the handle dereferenced freed
   memory (AddressSanitizer heap-use-after-free).
2. **Leaked sockets.** `zap_http_read_one` raised on the timeout, truncated-body,
   malformed-chunk, incomplete-response and read-error paths **without closing the
   connection** first; because the raise unwinds past the pool caller (a
   `longjmp`), the socket descriptor leaked. Twenty failed requests left twenty
   descriptors open.
3. **Per-hop timeout.** The absolute deadline was recomputed inside the redirect
   loop, so each hop got the full `timeout`; N redirects took up to N×timeout,
   contradicting D-0229 (one deadline across connect + reads + all hops).
4. **Resent POST.** A stale pooled connection (EOF before any response byte) was
   re-sent on a fresh dial for *every* method, so a POST the server had processed
   before dropping the connection could run twice.

## Decision

1. **Idempotent `shutdown()` with no UAF.** `shutdown()` drains and closes the
   idle connections and marks the pool `closed`, but deliberately does **not**
   free the pool struct or destroy its mutex. A second `shutdown()` is a clean
   no-op; a request after `shutdown()` (including through a copy sharing the
   handle) is rejected with a catchable error, checked before any dial. The pool
   struct is a tiny per-client leak (clients are few) — the price of making the
   shared integer handle safe to use after close.
2. **Raising reads close the connection.** `zap_http_read_one` now routes every
   error path through a single `fail:` epilogue that frees its buffers and closes
   the connection before raising, so no descriptor leaks on any failure. (This
   also fixes a latent use-after-`realloc`: the final header copy now reads the
   header bytes by offset, not a pointer cached before the body read.)
3. **One deadline across all hops.** The absolute deadline is computed once,
   before the redirect loop, bounding the whole operation (D-0229).
4. **No silent resend of a non-idempotent request.** A stale pooled connection is
   transparently retried only for idempotent methods (GET/HEAD/PUT/DELETE/
   OPTIONS/TRACE). A POST/PATCH on a stale pooled connection raises instead, so
   the caller decides whether a retry is safe (as `requests`/`urllib3` do).
   Idempotency is judged per hop, since a redirect may downgrade the method.

## Verification

The fragment compiles clean (`-fsyntax-only`, `-Wall -Wextra`) in its real TU.
Golden cases `http_client_double_shutdown`, `http_client_use_after_shutdown` and
`http_client_shutdown_through_copy` reproduce the use-after-free scenarios and
assert the clean no-op / catchable-reject behaviour (the memory-safety core, run
under CI's ASan/UBSan leg). The socket-leak fix (2) is exercised by every
error-path golden now routing through the connection-closing epilogue; the
single-deadline (3) and no-resend (4) changes are correctness/behaviour fixes
that are not deterministically golden-testable (they depend on redirect timing
and on observing a would-be second send), so they are verified by construction
and review.
