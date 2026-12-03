---
title: Directory traversal skips links by default and detects cycles
status: Locked
issue: 1788
pr:
date: 2026-12-03
domain: stdlib
supersedes:
superseded-by:
---

# Directory traversal skips links by default and detects cycles

fs.walk(root, topdown=True, followlinks=False) lists symlinked directories in
dirs and skips their subtrees by default. The same applies to directory
reparse points such as Windows junctions. With followlinks=True, an alias to
another directory can be visited. A link back to a directory on the current
ancestor chain is never traversed. Paths preserve the supplied root spelling
and append child components with a single join separator.

topdown=False emits each directory after its children. The eager snapshot
lists siblings in lexical order. Editing a dirs list cannot prune the
already-captured result. Both fs.walk and os.walk skip unreadable descendants.
fs.walk raises for a bad root. os.walk returns an empty list. Both APIs omit
the onerror callback.

Recursive ** globs skip directory links. fs.copytree follows directory links
as copies of their targets and raises an OSError on an ancestor cycle.
On Windows fs.rmtree removes directory reparse points without traversing
their targets.
