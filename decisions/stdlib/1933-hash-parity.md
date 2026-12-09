---
title: Hash objects and digest parity
status: Accepted
issue: 1933
pr:
date: 2026-12-08
domain: stdlib
supersedes: D-0056, D-0133, and D-0199 (digest and checksum contracts)
superseded-by:
---

# Hash objects and digest parity

The experimental `crypto` module provides digest algorithms. Its one-shot calls
return lowercase hex strings. The `hash` module provides the portable CRC32C
checksum. Both accept `str` (UTF-8), `bytes`, `bytearray`, and `bytesview` for
digest data. A view supplies its selected byte range. An update consumes the
bytes before it returns, so later mutation of a bytearray has no effect.

## Streaming objects

`md5_new`, `sha1_new`, `sha224_new`, `sha256_new`, `sha384_new`, and
`sha512_new` return opaque hash objects and accept optional initial `data`.
Use `auto` to bind the object. Its methods are `update(data)`, `digest()`
(raw bytes), `hexdigest()` (lowercase text), and `copy()`. The read-only
properties are `name`, `digest_size`, and `block_size`. Finalization leaves
the original state usable. A copy can be updated independently of its source.

The free functions `update(h, data)`, `digest(h)`, and `hexdigest(h)` accept
the same hash objects. HMAC has its own opaque context type. The compiler checks
the argument's context family, and the C runtime checks the allocation's family
and size before accessing the state. This supersedes the original bytes-handle
surface from D-0056.

Keeping object construction under `_new` preserves the one-shot return type.
Zap omits Python's `usedforsecurity` setting because these streaming algorithms
use Zap's portable digest implementations and have no per-call backend policy
setting. The digest parameters accept keywords. The scope-bound streaming
constructors for SHA3-256/512 and BLAKE2b/s are specified in
[the #795 decision](795-scoped-digests.md).

## One-shot SHA-3 and SHAKE

`sha3_224(data)` and `sha3_384(data)` complete the fixed-size SHA-3 family.
`shake_128(data, length)` and `shake_256(data, length)` use OpenSSL's
extendable-output finalizer. The requested length is in bytes and the result
has twice as many hex characters. Zero returns empty text. A negative length
raises `ValueError`, lengths above 16 MiB raise `OverflowError`, and failure to
allocate the temporary digest buffer raises `MemoryError`.

## Named and file digests

`crypto.new(name, data=b"")` uses the six streaming algorithms above. Their
names match ASCII case-insensitively. An unsupported name raises `ValueError`.
`crypto.algorithms_available` and `crypto.algorithms_guaranteed` each return
a fresh `set[str]` of canonical lowercase names. Both report the same portable
constructor set. They grow when more algorithms are available through
`crypto.new`.

`crypto.file_digest(path, digest)` accepts a filesystem path and a streaming
algorithm name. It opens the path in binary mode, updates in bounded chunks,
and closes the file before returning the hash object. This uses Zap's
path-based `fs` conventions. File errors use the same catchable exceptions
as `fs.read_bytes`.
