---
title: Expose native process and compiler metadata on sys
status: Locked
issue: 1895
date: 2026-12-13
domain: stdlib
---

# Expose native process and compiler metadata on sys

`maxsize`, `maxunicode`, and `byteorder` describe the compiled target.
`version` describes the Zap compiler that emitted the program. The companion
`version_info` has the five positional fields of the Python value and uses
the ordinary Zap tuple type.

`executable` reads the OS image path and raises `OSError` on failure.
Linux reads `/proc/self/exe`, Darwin resolves the dyld executable path,
and Windows obtains the wide path from the process module. The image may
be a temporary executable under `zap run`. The REPL uses the host Zap
process image.
