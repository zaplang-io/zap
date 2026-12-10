---
title: net.udp_bind no longer forces SO_REUSEADDR; net.listen sets it POSIX-only
status: Locked
issue: 1983
pr:
date: 2026-12-10
domain: stdlib
supersedes:
superseded-by:
---

# `SO_REUSEADDR` on bind

**Status:** Locked

## Context

`zap_udp_bind` set `SO_REUSEADDR = 1` unconditionally right before `bind`
(zaplang-io/zap#1983), which **overwrote** a caller's `set_reuseaddr(sock,
False)`. On Linux two UDP sockets that both have `SO_REUSEADDR` may bind the same
address, and a datagram is then delivered to only one of them — so a second
process or a leftover instance can silently take traffic. `net.listen` likewise
forced it; on Windows `SO_REUSEADDR` lets another socket bind over a **live**
listener (a hijack), which is why CPython's `socket.create_server` sets it only
on POSIX.

## Decision

- **`udp_bind` no longer sets `SO_REUSEADDR`.** It leaves the option as the
  caller set it (off by default, like Python's `bind`). A duplicate bind raises
  `OSError` (`EADDRINUSE`) by default; a caller that wants the shared-bind
  behaviour opts in with `set_reuseaddr(sock, True)` before `udp_bind`.
- **`net.listen` sets `SO_REUSEADDR` on POSIX only** (`#ifndef _WIN32`), matching
  `socket.create_server` and avoiding the Windows live-listener hijack.

This amends decisions/stdlib/991-udp-sockets.md, which recorded that `udp_bind`
set the option to mirror `net.listen`.
