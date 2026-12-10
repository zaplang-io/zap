---
title: grow the builtin exception hierarchy with the CPython connection-error subtree + gaierror, carrying errno
status: Locked
issue: 2394
pr:
date: 2026-12-10
domain: lang
supersedes: 1980
superseded-by:
---

# Connection-error subtree + `gaierror` + `errno`

**Status:** Locked

## Context

#1980 made every `net` I/O failure catchable as `OSError` (with `TimeoutError ⊂
OSError`, #1992) and **deferred** the finer-grained connection-error subtree that
CPython exposes, because adding it grows the *builtin exception hierarchy* — a
shared runtime table + a sema registry that every `OSError` / `TimeoutError`
raiser (process, os, fs, io, crypto, net, http) draws on — rather than a
`net`-local change. Per the golden rule the maintainer decided the shape.

## Decision (maintainer ruling: "do it the way the Python library does")

Grow the hierarchy to mirror CPython's `socket`/`OSError` model exactly. New
builtin exception type ids (appended to the enum in `crates/codegen/src/zaprt.c`,
which previously ended at `HTTPError = 33`):

| id | name                     | parent          | errno trigger                 |
|----|--------------------------|-----------------|-------------------------------|
| 34 | `ConnectionError`        | `OSError` (19)  | (abstract base)               |
| 35 | `BrokenPipeError`        | `ConnectionError` | `EPIPE` / `ESHUTDOWN`       |
| 36 | `ConnectionAbortedError` | `ConnectionError` | `ECONNABORTED`              |
| 37 | `ConnectionRefusedError` | `ConnectionError` | `ECONNREFUSED`              |
| 38 | `ConnectionResetError`   | `ConnectionError` | `ECONNRESET`                |
| 39 | `gaierror`               | `OSError` (19)  | `getaddrinfo`/`getnameinfo` fail |

`TimeoutError` stays ⊂ `OSError` (unchanged). `except OSError` and `except
Exception` keep catching every one; `except ConnectionError` catches the whole
connection subtree; each leaf is selectable on its own. `errno` is carried on the
raised exception (CPython's `e.errno`): the `ZapException` already has `os_errno`
+ `os_strerror` slots (from the `os`/`fs` errno work), so `e.errno` / `e.strerror`
are the same `Optional[int]` / `Optional[str]` accessors — now also enabled for
the new subclasses.

## The shared table (every name↔id site)

Changing the builtin hierarchy touches one logical table spread across layers;
all were updated together and the full matrix re-verified (the #2383-class risk):

1. `crates/codegen/src/zaprt.c` — the id enum + `zap_exception_parent` arms
   (34/39 → OSError; 35–38 → ConnectionError).
2. `crates/ir/src/lower.rs` `exception_type_id_name` — name → id for `except`/
   `raise`.
3. `crates/sema/src/lib.rs` — the `BUILTINS` list, `is_exception_type` (nameable),
   and `is_os_error_type` (so `except ConnectionRefusedError as e:` exposes
   `e.errno`).
4. `crates/ir/src/lower/stmts.rs` — the OS-error id range (now `34..=39`) that
   declares the `$os_error$` binding marker enabling `e.errno`/`strerror`/`filename`.
5. `crates/codegen/src/runtime/str.inc.c` — the Python-interop name → id map.
6. `crates/codegen/src/runtime/logging.inc.c` — the id → name array (formatting).

## errno routing in `net`

`zap_io_panic(status, msg)` is unchanged (a thin wrapper that raises a plain
`OSError` when no errno was captured — every existing call site keeps its
behavior). A new `zap_io_panic_errno(status, msg, err)` and `zap_net_fail_errno`
map the captured socket errno to the matching leaf (via `zap_net_connection_exc_id`,
which handles both POSIX `E*` and Winsock `WSAE*`), falling back to plain `OSError`
for other errnos. The failing-syscall sites that carry a meaningful connection
errno now thread it: TCP + AF_UNIX `connect` (`ECONNREFUSED`), `recv` / the
buffered reader / `recvfrom` (`ECONNRESET`), `send` (`EPIPE`/`ECONNRESET`, via an
out-param on `zap_sock_send_all_timeout`), and `accept` (`ECONNABORTED`). Resolver
failures (`getaddrinfo`/`getnameinfo` in `resolve_flags`, `lookup_*`, `getaddrinfo`,
`getnameinfo`, reverse lookup) raise `gaierror` via `zap_net_fail_gai`, carrying
the `EAI_*` code and `gai_strerror`. Other errnos still raise a plain `OSError`,
so no site regresses.

## Consequences

- `except ConnectionRefusedError:` (and siblings, and `gaierror`) is no longer a
  `ZAP3001` unknown-exception-type error.
- `except OSError` / `except Exception` behavior is unchanged for all existing
  raisers; the hierarchy only *refines* what used to be a bare `OSError`.
- Supersedes #1980's "flat OSError, subtree deferred" decision.
