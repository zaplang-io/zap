---
title: JSON output formatting
status: Accepted
issue: 1808
pr: 2501
date: 2026-12-16
domain: stdlib
---

# JSON output formatting

`json.dumps(v, *, indent=None, separators=None, sort_keys=False, ensure_ascii=False)`
keeps the existing compact UTF-8 default. The separators pair is (item,
key). Without a pair, compact output uses comma and colon. Indented
output uses comma and colon plus space. An integer indentation repeats
spaces (zero and negative integers still add newlines). A string supplies
the indentation unit. Empty arrays and objects stay on one line.

Sorting orders original keys by Unicode code point before escaping.
`ensure_ascii=True` escapes non-ASCII characters and DEL, using surrogate
pairs for supplementary characters. Like Python, explicitly supplied
indentation and separator strings are emitted as supplied. To get valid
JSON, use whitespace for indentation and JSON punctuation for separators.
