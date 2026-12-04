# buildkit — the compute-only build-script contract for an executable package
# (FFI-7a-2, zaplang-io/zap#2324; RFC Discussion #2321).
#
# A package whose manifest carries `build = "<script>.zap"` has that script run
# by the compiler before the package is linked. The script's one entry point is
# a top-level `build` function taking a `buildkit.BuildCtx` (type-first, as all
# Zap parameters are):
#
#     import buildkit
#     def build(buildkit.BuildCtx ctx):
#         ctx.link_system("z")
#
# The module is `buildkit`, not `build`, so the entry function may keep the
# natural name `build` (a module and a value cannot share a name — ZAP3015).
#
# The script is **compute-only** (RFC #2321, Q3-FORBID): it never spawns the
# toolchain and never performs ambient I/O. It only *declares* native link
# inputs — system libraries, prebuilt archives, C sources to compile, generated
# C, extra cflags — and may *probe* `pkg-config`. The compiler runs the script
# confined by the build-time sandbox (#2323: no exec, no network, filesystem
# limited to the package tree + one output dir), runs `pkg-config`/`cc` itself
# *outside* the sandbox, and folds the declared inputs into the link
# (reusing the FFI-7a-0 link vocabulary, #2322).
#
# Mechanism: each mutating `BuildCtx` method emits one sentinel-tagged line on
# stdout that the compiler's build worker parses back out-of-sandbox — there are
# no runtime intrinsics and no live IPC. `probe_pkg_config` additionally reads a
# per-probe result file the compiler drops into `probe_dir` between fixpoint
# passes, so a data-dependent script (one that branches on a library's presence
# or flags) converges over a bounded number of re-runs; a script that only
# *declares* probes settles in a single pass.
#
# This module ships bundled with the compiler (D-0081 extension, as `serde`):
# it is resolved by `import buildkit` as a built-in pure-Zap stdlib module — no
# `zap add`.

import fs
import os

# The result of a `pkg-config` probe, handed back to the build script.
#
# On the pass that first requests a probe, `found` is False and the flag lists
# are empty — the request has only been recorded. On the following pass (after
# the compiler has run `pkg-config` out-of-sandbox and written the result into
# `probe_dir`), `found` is True and the lists carry the reported flags. The
# probed library's linker inputs are folded into the link regardless of whether
# the script inspects this result; `found`/`cflags`/`libs` exist so a script can
# additionally branch on the outcome.
struct ProbeResult:
    # True once the probe has been run and its result filled in.
    bool found = False
    # Compile/preprocess flags the probe reported (`-I…`, `-D…`).
    list[str] cflags = []
    # Linker inputs the probe reported (`-l…`, `-L…`).
    list[str] libs = []

# The build context passed to `build(ctx)`.
#
# The three `target_*`/`profile` fields and `pkg_dir` are read-only inputs a
# script may branch on; `out_dir` and `probe_dir` are the sandbox's one writable
# directory and the probe-result drop directory. Every mutating method is a pure
# *declaration* — it emits a sentinel-tagged line the compiler parses; it does
# not itself invoke any tool.
struct BuildCtx:
    # Target triple parts, e.g. "linux" / "x86_64".
    str target_os
    str target_arch
    # Build profile, e.g. "debug" / "release".
    str profile
    # The package source directory (a sandbox read-path).
    str pkg_dir
    # The one writable output directory (the sandbox write-dir); generated C
    # lands here.
    str out_dir
    # Where the compiler drops `<name>.cflags` / `<name>.libs` probe results
    # between fixpoint passes (a sandbox read-path).
    str probe_dir

    # Link a system library by name: `-l<name>` (e.g. "z", "m", "pthread").
    def link_system(self, str name):
        print("@@ZAPBUILD@@", "SYSTEM", name)

    # Link a prebuilt static or shared archive by path.
    def link_archive(self, str path):
        print("@@ZAPBUILD@@", "ARCHIVE", path)

    # Compile a C source shipped in the package tree and link it in.
    def compile_source(self, str path):
        print("@@ZAPBUILD@@", "SOURCE", path)

    # Add one compile/preprocess flag for the package's C compiles.
    def add_cflag(self, str flag):
        print("@@ZAPBUILD@@", "CFLAG", flag)

    # Write a generated C source into the output dir, then compile + link it.
    # `rel_path` is resolved against `out_dir` (the one writable directory).
    def generated_source(self, str rel_path, str content):
        auto dst = os.path_join(self.out_dir, rel_path)
        fs.write_file(dst, content)
        print("@@ZAPBUILD@@", "GENSOURCE", rel_path)

    # Probe `pkg-config` for `name`. Records the request (so the compiler runs
    # the probe out-of-sandbox and folds the library's linker inputs into the
    # link) and returns the result. Empty/`found == False` on the first pass;
    # populated on the next. A script that does not inspect the result still
    # gets the library linked.
    def probe_pkg_config(self, str name) -> ProbeResult:
        print("@@ZAPBUILD@@", "PROBE", name)
        auto cflags_path = os.path_join(self.probe_dir, name + ".cflags")
        auto r = ProbeResult()
        if fs.exists(cflags_path):
            r.found = True
            r.cflags = fs.lines(cflags_path)
            auto libs_path = os.path_join(self.probe_dir, name + ".libs")
            if fs.exists(libs_path):
                r.libs = fs.lines(libs_path)
        return r
