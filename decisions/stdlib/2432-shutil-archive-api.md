---
title: shutil archive API lives in a bundled shutil module (not native fs)
status: Accepted
issue: 2432
pr:
date: 2026-12-14
domain: stdlib
supersedes:
superseded-by:
---

# shutil archive API (archive-formats epic #2442, under #2011)

#2034 deferred the shutil archive functions until tar/zip existed. With
`tarfile` (#2439) and `zipfile` (#2440) in place, this adds the orchestration
layer. Its sketch in #2432 wrote `fs.make_archive`, which forces a home
decision.

## Decision

The archive functions ship in a **bundled pure-Zap `shutil` module**
(`crates/driver/stdlib_zap/shutil.zap`), matching CPython's exact spelling
(`shutil.make_archive`), **not** under `fs`.

- `make_archive(base_name, format, root_dir="", base_dir="") -> str` — create
  `base_name` + the format's extension; returns the path. Formats: `zip`
  (DEFLATE), `tar`, `gztar`. `root_dir` defaults to `"."`, `base_dir` to `"."`
  (the common member prefix).
- `unpack_archive(filename, extract_dir="", format="")` — extract into
  `extract_dir` (default `"."`); `format` defaults to extension detection
  (`.zip`, `.tar`, `.tar.gz`/`.tgz`). Extraction is traversal/symlink-escape
  checked by the container modules.
- `get_archive_formats()` / `get_unpack_formats()` — the available formats as
  `list[(name, description)]`.
- `bztar` / `xztar` are omitted from the registries and raise a catchable
  `ArchiveError` if requested (deferred, #2441). `register_archive_format` /
  `register_unpack_format` (custom registries) are out of scope for this cut.

## Rationale

`fs` is a **native (Rust seam) module**, and a native function cannot call a
bundled pure-Zap module — but the container logic *is* pure Zap. The options
were (a) reimplement tar/zip as runtime C under native `fs`, or (b) expose the
archive functions from a bundled module. (a) is exactly the "build a workaround
in C" the golden rule forbids and would duplicate the container formats; (b) is
clean *and* is CPython's real module name. So (b) wins.

The earlier shutil-derived helpers (`fs.copy` / `fs.move` / `fs.rmtree` /
`fs.which` / `fs.disk_usage`) stay under `fs`, where they already shipped
natively. The resulting split — file ops under `fs`, archive ops under
`shutil` — diverges from CPython (which puts all of them in `shutil`) and from
the #2432 sketch (`fs.make_archive`); this is recorded in PYTHON_DIFFERENCES.

## Consequences

- Import spelling is `import shutil; shutil.make_archive(...)` — Python-faithful.
- A documented split of the shutil surface across `fs` and `shutil`.
- No runtime-C container was introduced to keep the API native; had native
  `fs.make_archive` been required it would have been a core change to report,
  not to work around.

<!-- Related: stdlib/2439-tarfile-bundled-module.md, stdlib/2440-zipfile-bundled-module.md -->
