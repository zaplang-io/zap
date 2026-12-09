---
title: Scope-bound SHA-3 and BLAKE2 digests
status: Locked
issue: 795
pr: 2360
date: 2026-12-09
domain: stdlib
supersedes: D-0133 (SHA-3/BLAKE2 streaming deferral), 1933 (streaming constructor scope)
superseded-by:
---

# Scope-bound SHA-3 and BLAKE2 digests

`crypto.sha3_256_new(data=b"")`, `sha3_512_new`, `blake2b_new` and
`blake2s_new` open an OpenSSL digest in the head of a `with` statement.
The bound object supports `update(data)`, `digest()`, `hexdigest()`,
`copy()`, `name`, `digest_size`, and `block_size`. It accepts the same
digest inputs and free-function equivalents as a portable hash object.
BLAKE2b and BLAKE2s produce 64 and 32 bytes respectively.

Reading a digest finalizes a temporary copy of the EVP context. Reading
twice gives the same result, and updates can continue after a read. A user
copy opens its own scope, for example `with h.copy() as fork:`. The two
contexts can be updated independently.

The foreign state belongs to the opening coroutine and is freed at scope
exit, including a return, loop exit, or exception. Using a closed context
or accessing one from another coroutine raises `ValueError`. Generators
cannot open these contexts because a suspended generator can be abandoned.
The GC manages only an atomic wrapper and has no digest finalizer.

The algorithm sets advertise the portable digests accepted by
`crypto.new` and `crypto.file_digest`. Keyed or variable-length BLAKE2,
additional streaming SHA-3 sizes, and streaming SHAKE are separate work.
