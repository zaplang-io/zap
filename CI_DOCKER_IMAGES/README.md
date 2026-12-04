# CI toolchain base image

**Image:** `ghcr.io/zaplang-io/zap-ci` · **Issue:** [#854](https://github.com/zaplang-io/zap/issues/854) (folds in [#296](https://github.com/zaplang-io/zap/issues/296); multi-arch per [#2306](https://github.com/zaplang-io/zap/issues/2306)) · **Platform:** Linux **multi-arch** (`linux/amd64` + `linux/arm64`)

The build environment Zap's Linux CI runs **inside**. It bakes the full LLVM 18
+ Rust + C-dependency toolchain so the Linux CI legs no longer install LLVM and
the C headers from third-party mirrors (apt.llvm.org and friends) on every job.
It is published as a single multi-arch manifest, so the amd64 legs
(`full`/`ffi-asan`) and the aarch64 `arm64` leg all pull one `:latest` tag and
Docker selects the right arch.

## Why

Those per-job installs are slow (minutes × the matrix fan-out) and are the
**dominant source of CI hangs**: a job stalls mid-download of LLVM and the whole
run wedges until it times out. Baking the toolchain into an image on the org
GHCR means the only network step the leg does is the image pull from GitHub's
own registry/CDN — fast, same trust domain, resumable — instead of a hangy
mirror fetch on the critical path.

## What's baked

| Component | Detail |
| --- | --- |
| **LLVM 18** | `llvm-18`, `llvm-18-dev`, `libpolly-18-dev`, `clang-18`, `lld-18`, `libclang-18-dev` — LLVM **18.1.3** (the 18.1 series Ubuntu 24.04 LTS ships). `LLVM_SYS_180_PREFIX` / `LLVM_SYS_181_PREFIX` are set to `/usr/lib/llvm-18` in the image env. |
| **Rust** | `1.99.1` (pinned to `rust-toolchain.toml`) with `clippy` + `rustfmt`. |
| **C deps (dev + runtime)** | OpenSSL (`libssl-dev`), PCRE2 (`libpcre2-dev`), zlib (`zlib1g-dev`), libstdc++ (via `build-essential`), plus `libgc-dev`, `python3-dev`, `libzstd-dev`, `libffi-dev`, `libedit-dev`, `libxml2-dev`, `libncurses-dev`, `pkg-config`. |
| **Numeric accelerator** | OpenBLAS + LAPACK/LAPACKE (`libopenblas-dev`, `liblapacke-dev`) — the array perf epic's cblas/lapacke provider on Linux (#912/#914; Apple Accelerate on macOS). Lets the accelerator path build and link in CI. |
| **Linkers / build perf** | `mold` (Rust's own link step, `-fuse-ld=mold`), `lld-18`, `sccache`. |
| **Tooling** | `git`, **Node 20 LTS** (folds in #296), `curl`, `ca-certificates`. |

The package list is kept **identical to `.devcontainer/Dockerfile`** (the source
of truth) and the `full` job's former inline install in `.github/workflows/ci.yml`,
plus `lld-18` and Node. CI builds in the same environment developers build in.

### No LLVM version skew

Everything LLVM installs in **one apt transaction**, so `clang-18`, `lld-18`,
`llvm-link`, `opt` and `libLLVM-18` are all the same point release — there is no
skew against inkwell's `llvm18-0`, which the LTO link path (`llvm-link` +
`opt -O2` + `clang-18`, I#841/D-0150) depends on. The Dockerfile ends the LLVM
layer with `test "$(llvm-config --version | cut -d. -f1-2)" = "18.1"`, so if
noble ever moves off the 18.1 series the image build fails loudly rather than
shipping a silent bump. The base layer is pinned by digest for reproducibility.

## How it's built and published

`.github/workflows/ci-image.yml` is **path-scoped**: it triggers **only when
`CI_DOCKER_IMAGES/**` (or the workflow itself) changes**, so it never burns
action minutes on unrelated PRs.

| Event | Behaviour |
| --- | --- |
| **PR** touching `CI_DOCKER_IMAGES/**` | Build the image and smoke-test it — **no push** (validate the Dockerfile only). |
| **Push to `main`** | Build, smoke-test, and push a multi-arch `:latest` **and** `:sha-<short>` manifest (amd64 + arm64) to `ghcr.io/zaplang-io/zap-ci`. |

Both arches are built (amd64 natively, arm64 under QEMU emulation via
`docker/setup-qemu-action`) and each is smoke-tested: the test runs the built
image and checks the toolchain reports itself (`rustc`, `cargo clippy`,
`clang-18`, `llvm-config`, `mold`, `sccache`, `node`, `git`, and that
`LLVM_SYS_180_PREFIX` points at a real LLVM 18). The arm64 emulated build is
slow the first time and then layer-cached; if it becomes painful it can be split
to a native `ubuntu-24.04-arm` build leg + a manifest merge.

> **Local Docker is intentionally not used** — this project's dev environment
> cannot build Docker images locally, so the Dockerfile is authored and
> validated entirely in CI. CI is the sole gate.

## How CI consumes it

The Linux `full` / `ffi-asan` legs (amd64) and the `arm64` leg (aarch64) in
`.github/workflows/ci.yml` run as `container: ghcr.io/zaplang-io/zap-ci:latest`
and **drop** their per-job LLVM + C-dep install and `rustup` install — Docker
pulls the arch-matching manifest from the multi-arch `:latest`. Zap CI always
pulls **`:latest`**; the `:sha-<short>` tag exists only if we later want to pin a
leg to an exact image for reproducibility.

> **Rollout (bootstrap order).** A `container:` job can only pull an image that
> already exists in the registry, but this image is published *on merge to
> `main`*. So an image change and a `container:`-flip cannot land in one green
> PR: the flip's CI would try to pull an image (or an arch manifest) that does
> not exist yet. The same split used for the amd64 `full` flip (#854) applies to
> the arm64 flip (#2306): the multi-arch image change lands first, then the
> `ci.yml` `arm64` `container:` flip is a fast-follow that goes green once the
> multi-arch `:latest` is live and readable by Actions (the consuming job
> authenticates to GHCR with the repo `GITHUB_TOKEN` + `packages: read`).

### Tags

- **`:latest`** — moves with `main`; what CI pulls.
- **`:sha-<short>`** — immutable provenance tag for each `main` build.

### Scope / not converted

- **`host` (no-LLVM leg)** stays on the bare runner: it exists to prove the
  default members build and test **without** LLVM, and it installs no LLVM / C
  deps, so it is not a hang source.
- **`arm64` (aarch64)** now runs inside this image too (the arm64 manifest of
  the multi-arch `:latest`, #2306) and no longer apt-installs the toolchain.
- **macOS / Windows** legs keep their own toolchain setup — a Linux container
  cannot serve them (out of scope, tracked separately). Windows no longer hits
  the MSYS2 mirror per run either: its `setup-msys2` steps cache the MinGW
  packages in the GitHub Actions cache (#2305).

## Updating the image

1. Edit `CI_DOCKER_IMAGES/Dockerfile` (keep the apt list and Rust pin in sync
   with `.devcontainer/Dockerfile`).
2. Open a PR — the path-scoped workflow builds and smoke-tests it (no push).
3. On merge to `main`, `:latest` and a new `:sha-<short>` are published; the
   next CI run on `main` pulls the updated `:latest`.

See also [`docs/DOCKER.md`](../docs/DOCKER.md) for the separate slim **runtime**
image (`ghcr.io/zaplang-io/zap`).
