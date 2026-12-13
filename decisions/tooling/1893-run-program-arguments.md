---
title: Forward arguments through zap run
status: Locked
issue: 1893
date: 2026-12-13
domain: tooling
---

# Forward arguments through zap run

The first `--` ends compilation options for `zap run`. Everything after it
belongs to the program. An explicit source keeps the provided path as
`argv[0]`. A project launch uses `src/main.zap`. A standalone executable keeps
the argument zero passed by its launcher.

The driver preserves native argument strings at launch. The runtime converts
the Windows Unicode command line to UTF-8 and replaces invalid UTF-8 on POSIX
with U+FFFD so argv values satisfy Zap's string model. Python uses
surrogateescape on POSIX.
