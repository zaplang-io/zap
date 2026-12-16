# setup-windows-toolchain

Installs the pinned MSYS2 / MinGW-w64 UCRT64 toolchain for every Windows CI job
in `.github/workflows/ci.yml` (`windows-ctxswitch`, `windows-a3`,
`windows-netpoller`, `windows-runtime`). Introduced by zaplang-io/zap#2497.

## Why the pin exists

The Windows jobs used to run `pacman -S` with no versions, so each run installed
whatever the msys2 mirror held that day. On 2026-12-16 msys2 republished
`mingw-w64-ucrt-x86_64-gc` as `8.2.12-2` without the `GC_pthread_create` /
`GC_pthread_detach` / `GC_pthread_join` exports that `zaprt.c` needs
(`GC_THREADS` + `GC_WIN32_PTHREADS`). The A4 runtime link broke and the merge
queue stopped. Within the same hour `gmp`, `mpfr` and `zlib` also moved. A CI
toolchain that changes under an unchanged commit is not reproducible.

Now every Windows job installs the exact package files in
[`msys2-ucrt64.lock`](msys2-ucrt64.lock):

- The lock is the **full dependency closure** of the direct packages in
  [`packages.txt`](packages.txt): gcc, binutils, crt/headers, winpthreads,
  libgcc/libstdc++, gmp/mpfr/mpc/isl, zlib/zstd, libatomic_ops, and so on.
- Each file is downloaded from `repo.msys2.org` (with `mirror.msys2.org` as a
  fallback) and checked against its sha256 before anything is installed.
- The files are installed with `pacman -U` under a pacman config that has **no
  repositories**. If a dependency is missing from the lock, the job fails. It
  can't fall back to the mirror's latest version.
- After the install the action checks that the UCRT64 prefix holds exactly the
  locked name-version pairs, nothing more and nothing less, and runs
  `pacman -Dk`.
- The downloaded files are cached under a key derived from the lock's hash. An
  unchanged lock doesn't touch the mirror at all, which also mitigates the
  I#2305 mirror flakes. `msys2/setup-msys2` is pinned to a commit and still runs
  with `release: false`, so it reuses the runner image's MSYS2 base.

What is not pinned: the MSYS2 *base* system (bash, coreutils, pacman) comes
from the `windows-latest` runner image, as it did before. It only runs the
scripts. Nothing from it is compiled or linked into what the jobs test.

## Why there is no prebuilt Windows image

The Linux jobs run in a prebuilt GHCR image (`CI_DOCKER_IMAGES/Dockerfile`).
GitHub-hosted runners support `container:` on Linux only, so Windows can't do
the same. A self-hosted Windows runner with a baked toolchain is the heavier
alternative. The lock gives the same reproducibility on hosted runners.

## How to bump the toolchain deliberately

1. Edit `packages.txt` if the set of *direct* packages changes. To change
   versions only, leave it as is.
2. Run the **Windows toolchain lock** workflow
   (`.github/workflows/windows-toolchain-lock.yml`) from the Actions tab
   (`workflow_dispatch`). It resolves the closure against the current msys2
   repository, downloads it with pacman's signature verification, and
   publishes the new `msys2-ucrt64.lock` as an artifact, with a diff in the run
   summary.
3. Review the diff. Look closely at gcc and gc, the packages the runtime
   depends on. Commit the new lock in its own PR.
4. Run the Windows matrix on that PR before merging. The Windows jobs run only
   in the merge queue and on push to `main`. Queue the PR, or push the branch
   with a temporary trigger, and make sure all four Windows jobs pass.
5. Merge. Never hand-edit a hash, and never add an unpinned `pacman -S` or an
   `install:` list to a Windows job.

To add a package for a new job, add it to `packages.txt` and regenerate the
lock the same way. Every Windows job installs the same closure, so the jobs
can't drift apart.
