---
title: Check os argument types at the native seam
status: Locked
issue: 1785
pr:
date: 2026-12-03
domain: stdlib
supersedes:
superseded-by:
---

# Check os argument types at the native seam

The semantic checker validates the bound parameters on every os call before
lowering it to the runtime. A bad positional argument produces ZAP4021 and a
bad keyword argument produces ZAP4022, with the expected type and argument
location. Native string parameters require a str. An Optional[str] must be
unwrapped first.

The shared typed argument helper also checks arity. Existing count-only users
can migrate to it independently. Those users include argparse, crypto, datetime,
fs, gc, http, io, linalg, logging, math, net, process, random, runtime, statistics,
sync, sys, threading, time, tls, url, and uuid. Many of them perform their own
checks for individual functions.
