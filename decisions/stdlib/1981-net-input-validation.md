---
title: net validates ports, host NUL bytes, receive sizes and buffer sizes
status: Locked
issue: 1981
pr:
date: 2026-12-10
domain: stdlib
supersedes:
superseded-by:
---

# `net` input validation

**Status:** Locked

## Context

Several `net` inputs were accepted unchecked and silently corrupted
(zaplang-io/zap#1981):

- **Port range.** Only the numeric bounded connect validated the port. `listen`,
  `connect`, `udp_bind`, `udp_connect` and `sendto` formatted it into a service
  string; glibc's `getaddrinfo` parses with `strtoul`+`htons` with no range
  check, so an out-of-range port wraps modulo 65536 on Linux (65616 → 80,
  65536 → 0) and is rejected on macOS — platform-divergent, silent.
- **Embedded NUL.** The host was used as a C string, so everything after the
  first NUL was dropped — defeating suffix allow-lists
  (`host.endswith(".allowed")` passing while the real target differs).
- **Negative size.** `recv` / `recvfrom` / `recvfrom_unix` clamped `n < 0` to 0,
  which reads as a clean end-of-stream.
- **Buffer size.** `set_recv_buffer` / `set_send_buffer` cast `int64` to C `int`,
  so `4294967296` became `0`.

## Decision

All raise a catchable `ValueError` (the input-validation error the rest of `net`
uses; Python raises `OverflowError` / `TypeError` / `ValueError` in these cases):

- **Port** must be in `0..=65535`, validated in the shared TCP and UDP resolvers
  (`zap_net_resolve_flags`, `zap_udp_resolve`), so `listen` / `connect` /
  `udp_bind` / `udp_connect` / `sendto` are all covered. `0` is accepted (an
  ephemeral bind); the numeric bounded connect still enforces `1..=65535`.
- **Embedded NUL** in any host / name argument is rejected
  (`zap_net_reject_embedded_nul`) in the resolvers and the resolver helpers.
- **Negative receive size** is rejected (`zap_net_check_recv_size`) in `recv` /
  `recvfrom` / `recvfrom_unix`.
- **Buffer size** must be in `0..=INT_MAX` (`zap_net_check_buffer_size`).
