---
title: a Python-parity `secrets` module (tokens, randbits, bigint randbelow, non-list choice)
status: Accepted
issue: 1948
pr:
date: 2026-12-13
domain: stdlib
supersedes:
superseded-by:
---

# `secrets` module (epic #1940, PR 2)

Python's `secrets` surface, as a new compiler-known module over the OS CSPRNG
(the source `crypto.random_bytes` already uses):

```
secrets.token_bytes(nbytes=None) -> bytes
secrets.token_hex(nbytes=None) -> str
secrets.token_urlsafe(nbytes=None) -> str          # each default 32 bytes
secrets.randbits(k) -> int                          # a k-bit non-negative int
secrets.randbelow(exclusive_upper_bound) -> int     # unbiased [0, n)
secrets.choice(seq) -> element                      # list/str/tuple/range/bytes
secrets.DEFAULT_ENTROPY                             # 32
```

## Decisions

### A new `secrets` module with Python names (not aliases in `crypto`)

Mirrors Python exactly, so ported code reads unchanged. `token_bytes`/`token_hex`/
`token_urlsafe` default to 32 bytes via `DEFAULT_ENTROPY = 32`. The existing
`crypto.random_bytes` / `crypto.token_hex` / `crypto.token_urlsafe` / `crypto.randbelow`
/ `crypto.choice` are unchanged.

### `randbits` and `randbelow` return `bigint`

So a bit count or bound far above `2**64` is exact (`secrets.randbelow(10**30)`,
`secrets.randbits(256)`), matching Python's unbounded `int`. `randbits(k)` draws
from the CSPRNG exactly as `random.getrandbits` does from the Mersenne-Twister
RNG; `randbelow` uses the Python `_randbelow` rejection loop over `randbits`.
`k < 0` / `n <= 0` raise `ValueError`.

### `choice` accepts any indexed sequence; empty → `IndexError`

`secrets.choice` draws from a `list`, `str`, `tuple`, `range`, or `bytes` (the
same sequence set `random.choice` accepts), yielding the element type. An empty
sequence raises `IndexError`, matching Python's `secrets.choice`. This supersedes
D-0133's provisional `ValueError` **for `secrets.choice`**; the pre-existing
`crypto.choice(list)` keeps raising `ValueError` (D-0133) — it is the lower-level
list-only primitive, not the Python `secrets` surface.

### `SystemRandom` is out of scope

`secrets.SystemRandom` (a CSPRNG-backed `random.Random` instance) needs the
class/instance machinery the `random` module uses; it is deferred, not part of
this ticket.

## Tests

`tests/golden/crypto_pr2_secrets.zap` (default sizes, structural range/length/
membership over many draws, empty-choice `IndexError`, negative-argument
`ValueError`); kwarg binding and result types in
`crates/sema/tests/seam_kwargs.rs` / `crates/sema/tests/crypto_pr2_handles.rs`.
