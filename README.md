# Zap

A statically typed, ahead-of-time compiled language with **Python-like
readability** and **native performance** — aimed at Python developers who need
speed. Python feel, Go-style toolchain and concurrency, with a compile-time
metaprogramming system for keeping business logic free of boilerplate.

> Status: **active pre-1.0 development.** The compiler and toolchain already
> cover a broad language surface, including native code generation and project
> tooling. The exact contract varies by feature: see the [stability policy](docs/STABILITY.md)
> for Stable, Experimental, and Internal tiers, and the [specification](SPEC.md)
> for language behavior.

## Documents

- [`docs/REPO_ARCHITECTURE.md`](docs/REPO_ARCHITECTURE.md) — "where to find what": the compiler pipeline, crate map, runtime/GC, stdlib, tooling, and tests.
- [`SPEC.md`](SPEC.md) — the language specification (the source of truth).
- [`decisions/`](decisions/) — the going-forward decision log: one ADR file per decision, keyed to its issue/PR number (a browsable index is generated on demand by `scripts/gen-decisions-index.sh`; see [`decisions/README.md`](decisions/README.md)).
- [`DECISIONS.md`](DECISIONS.md) — the frozen historical decision log (`D-0001…D-0243`); new decisions live in [`decisions/`](decisions/).
- [`docs/STABILITY.md`](docs/STABILITY.md) — versioning & stability policy (the 1.0 contract).
- [`CHANGELOG.md`](CHANGELOG.md) — notable changes, per [Keep a Changelog](https://keepachangelog.com/) (pre-1.0 / editorial 0.x); PRs add fragments under [`changelog.d/`](changelog.d/).
- [`docs/RELEASING.md`](docs/RELEASING.md) — the release process: tag convention and how the version bumps.
- [`docs/OFFICIAL_PACKAGE_GUIDELINES.md`](docs/OFFICIAL_PACKAGE_GUIDELINES.md) — best practices for the official non-core packages (`jwt`, `jsonschema`, `redis`, `templates`, …).
- [`ROADMAP.md`](ROADMAP.md) — the original phased build plan; use the issue tracker and stability policy for current project status.
- [`OPEN-QUESTIONS.md`](OPEN-QUESTIONS.md) — the tracked backlog.
- [`docs/GRAMMAR.ebnf`](docs/GRAMMAR.ebnf) — the grammar.
- [`docs/COMPTIME.md`](docs/COMPTIME.md) — compile-time reflection and `comptime`: `reflect.type_info`, `comptime for`, `@derivable`/`@derive`, and the pure/sandboxed subset (the machinery behind `@derive(Json)` and `serde`).
- [`design/`](design/) — per-feature design docs.
- [`CONTRIBUTING.md`](CONTRIBUTING.md) · [`CODE_OF_CONDUCT.md`](CODE_OF_CONDUCT.md) · [`SECURITY.md`](SECURITY.md) — contributing, conduct, and vulnerability reporting.

Zap's `fft` module provides NumPy-style complex, real, and Hermitian Fourier
transforms over numeric arrays with PocketFFT, along with frequency bins and
frequency shifts. Axis selection, crop and zero padding, and normalization
are described in [the numeric array specification](SPEC.md#15-numeric-arrays-d-0011).

Zap's shared-state primitives live in `sync`. For example, `with mutex:`
acquires a `sync.Mutex()` and releases it on exit. The bundled `queue` module
provides typed blocking FIFO, LIFO and priority queues. Blocking waits can
be cancelled by an enclosing `scope`.
[Sync and queue API](decisions/stdlib/2060-sync-parity.md).

## Repository layout

```
Cargo.toml              Rust workspace
crates/
  syntax/               lexer, parser, AST, source spans
  sema/                 semantic analysis and built-in module contracts
  ir/                   typed intermediate representation and lowering
  codegen/              LLVM backend and native runtime
  driver/                `zap` CLI, project workflows, and test harnesses
  fmt/, doc/, pkg/, ...  formatter, API docs, package tooling, and support crates
docs/                    language tooling and platform documentation
design/                  feature and runtime designs
decisions/               decision log — one ADR file per decision, by domain
changelog.d/             release changelog fragments (one file per PR)
tests/
  golden/               language and runtime regression programs
  conformance/           executable checks for documented language claims
  diff/                  CPython differential tests for the shared subset
```

The compiler pipeline is:
lex → parse → semantic analysis → typed IR → lowering → LLVM codegen → native binary.

## Building

Requires a Rust toolchain (1.74+). If you don't have one:

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

Then, from the repo root:

```bash
cargo build
cargo test
```

The default workspace build and test run cover the host-side compiler and
tooling crates. **Codegen needs LLVM** and is excluded from the default build
(it is gated behind the driver's `llvm` feature), so `cargo build` and the
default `cargo test` do not require LLVM.

## Compiling and running Zap programs (codegen)

Codegen lowers typed IR to native code via **LLVM** (D-0042). The backend
requires LLVM 18. The provided dev container (`.devcontainer/Dockerfile`) pins
that toolchain, and the `Makefile` wraps its common workflows:

```bash
make docker-build                         # build the LLVM 18 dev image (once)
make docker-test                          # full suite incl. LLVM codegen
make docker-run FILE=tests/golden/fib.zap # compile + run a program  -> 55
```

To **use** the toolchain (rather than hack on it) without building from source,
pull the prebuilt image `ghcr.io/zaplang-io/zap` — handy as a CI `container:`
for Zap package repos. See [`docs/DOCKER.md`](docs/DOCKER.md).

## Build performance and workflow: cached and memory-bounded (tickets #128, #123)

A full LLVM codegen build is heavy — the link step is the RAM peak, and running
several at once can swap a laptop to death. The build setup is tuned so a single
run has a predictable ceiling and concurrent runs from different worktrees are
safe. **The iteration workflow:**

```bash
make check          # host type-check of the LLVM-free crates — the quickest loop
make docker-check   # full-workspace type-check incl. codegen (no link) in the container
make docker-test    # FINAL GATE: full suite under both collectors — run before you push
```

Iterate with `cargo check` (`make check`, and `make docker-check` for
codegen-touching changes); it type-checks without codegen or linking, so it is
dramatically faster than a full build. Run the full `make docker-test` only as
the last step before pushing.

What makes it fast and bounded:

- **Resource cap (#128).** Each `docker-test` run is capped (`--memory`,
  `--cpus`) with container swap disabled, and parallel `rustc` is capped
  (`CARGO_BUILD_JOBS`), so one run's peak is predictable and an over-budget
  build fails fast instead of swapping the host. Tune per machine:

  ```bash
  ZAP_DOCKER_MEMORY=8g ZAP_DOCKER_CPUS=6 ZAP_BUILD_JOBS=6 make docker-test
  ```

  Two concurrent runs need the Docker VM to hold ~2× `ZAP_DOCKER_MEMORY` plus
  headroom — raise Docker Desktop's memory allotment, or lower the cap.
- **Isolated target per worktree (#123).** Each git worktree gets its own named
  cargo target volume (`zap-target-<worktree-hash>`), so concurrent runs from
  different worktrees can't reuse each other's stale artifacts (the
  shared-`zap-target` footgun that produced spurious failures in the stdlib
  wave). The same worktree reuses its volume across runs for a warm cache.
  `make clean-docker-target` drops just this worktree's volume.
- **Shared compiler cache (#128).** `sccache` is wired as `RUSTC_WRAPPER` over a
  shared `zap-sccache` volume, so a sibling worktree or a later run reuses
  compiled artifacts. Distinct from the target above: **the target is isolated,
  the cache is shared.** Check it is working with `make docker-sccache-stats`.
- **mold linker (#128).** Rust's own link step uses `mold` (via
  `-fuse-ld=mold`), a faster, lower-RAM linker than GNU ld. On this workspace
  (few deps, small binaries) it is mainly a link-*time* win — the compile peak
  is dominated by parallel `rustc`, so `CARGO_BUILD_JOBS` + the hard cap are the
  real memory levers. Mirrored in the `full` CI job.

Build times and test counts change with the workspace and host. The Makefile
keeps the target isolated per worktree, shares compiled artifacts through
`sccache`, and caps Docker resources. Use `make check` and `make docker-check`
while iterating, then run `make docker-test` for the full gate.

## The `zap` CLI (D-0053)

`zap` is the one user-facing tool; it drives the internal `zapc` compiler.

```
zap run [file] [-- args...]  compile + run a file or project and forward arguments
zap build [file]      build a native binary (default: target/<name>)
zap ir [file]         dump ZIR (diagnostic)
zap expand [file]     show decorator/@derive-generated code (D-0036)
zap fmt [paths]       rewrite source in the canonical style (D-0037)
zap doc <file>        render API docs — HTML site, Markdown, or JSON model
zap test [--doc]      run the @test suite, or docstring examples with --doc (#234)
zap new <name>        scaffold a new project (writes zap.toml)
zap init              scaffold zap.toml in the current directory
zap add/remove        manage manifest dependencies
zap zenv              manage the project environment
zap publish/login     publish a package or manage registry credentials (experimental)
zap search/info       discover packages in a registry (experimental)
zap mcp               serve language reference and code tools over stdio
zap lsp               start the language server over stdio
zap repl              start the interactive JIT session
zap playground        start the local web playground (#238)
zap inspect           inspect a running process and its runtime
zap explain <code>    explain a ZAP diagnostic code
zap version           print the toolchain version
zap help              print usage
```

Arguments after `--` are available through `sys.argv`. Under `zap run`,
the first entry is the source path. See the [system module notes](docs/PYTHON_DIFFERENCES.md#process-arguments-sysargv-1893)
for compiler metadata, standard streams, and exit behavior.

`argparse.ArgumentParser` supports typed values, aliases, exclusive groups,
and subcommands. Call `parse_args()` to read the process arguments or pass
a list to parse a different command line. Catch `argparse.ArgumentError`
to handle invalid input. Help and version actions set flags in the returned
namespace so the caller can decide what to print.
[ArgumentParser behavior and compatibility](decisions/stdlib/1907-argparse-parity.md)

`zap fmt --check` checks formatting without changing files. On x86_64,
`zap build`/`zap run` compile the bundled C runtime at `-O2` by default (the
optimized "release" build); `--debug` compiles it at `-O0` instead for a faster
build while you iterate — the same debug/release intuition as `cargo`, with
identical program behaviour, trading run speed for build time (#867, D-0157).
`zap run`,
`zap build`, `zap test`, `zap repl`, and `zap playground` require the LLVM
codegen feature; front-end and project commands can be built without LLVM.
Stability varies by surface: package publishing/discovery, the playground, and
several standard-library modules are Experimental. The hosted HTTPS publish API
is not enabled; local and `file://` indexes are supported. See
[`docs/STABILITY.md`](docs/STABILITY.md) for the current tiers.

`zap doc <file>` renders one module's public API (functions, types with their
fields and methods, enums, interfaces, and constants, with signatures and
docstrings). `--format html` (the default) writes a self-contained static site
to `--out` (default `doc/`); `--format md` emits Markdown; `--format json`
prints the serializable doc model (issue #232). `--private` includes
`_`-prefixed declarations (D-0028).

`zap test --doc [path]` runs **doctests** (issue #234, D-0074): a fenced
```` ```zap ```` block in any docstring is a runnable example, executed through
the REPL engine (identical semantics to compiled code) and checked against its
`#`-comment directives — `# => <line>` for expected stdout, `# raises: <substr>`
for a runtime exception, `# error: ZAPnnnn` for an expected compile error (no
directive = must run clean). Examples are self-contained (run in a fresh
session); doctests reuse the `zap test` report and exit non-zero on any failure.

`zap playground` (issue #238, D-0075) starts a local web UI — an editor and a
**Run** button — that compiles and runs a snippet server-side through the same
REPL `Session` engine and shows its stdout, auto-printed value, and `ZAPnnnn`
diagnostics. Because WASM is post-1.0, snippets cannot run in the browser, so the
server executes untrusted native code: **each request runs in its own short-lived
worker process** under resource limits (CPU, memory, file size, no core) with the
parent enforcing a per-snippet time budget, an output cap, and a concurrency cap.
A crashing snippet kills only its worker; the server stays up, and no two requests
share state. It binds `127.0.0.1` by default and is codegen-gated like `zap run`;
true filesystem/network denial (an OS sandbox) is deployment hardening required
before any public exposure. Share links are stateless (the snippet is encoded in
the URL fragment). See `design/0026-playground.md`.

`zap run`/`zap build` need codegen, so they run under the LLVM path:

```bash
make docker-run FILE=tests/golden/hello.zap   # uses the internal `zapc`
# inside the container: cargo run -p zapc --features llvm --bin zap -- run <file>
```

## Language and toolchain status

Zap has an end-to-end native compiler and an actively developed toolchain. The
implemented language includes typed declarations and inference, functions and
closures, control flow and pattern matching, structs and enums, exceptions,
generators, collections, modules, and structured concurrency. The repository
also includes an LLVM runtime, standard-library modules, package management,
tests and doctests, formatting, API documentation, an LSP server, an MCP server,
and a REPL. This list describes available implementation areas, not a promise
that every feature is complete on every target. The authoritative per-feature
status is in [`docs/STABILITY.md`](docs/STABILITY.md); documented behavior is in
[`SPEC.md`](SPEC.md).

Generic structs and enums specialize method bodies on demand. A concrete type
can be used even when one of its unused methods needs an operation its type
argument does not support. See [generics](SPEC.md#47-generics-d-0017).

The `json` module decodes UTF-8 input into `JsonValue`, with exact
integers, optional exact decimals, and positioned `JSONDecodeError`
diagnostics. Use `json.dumps(value, indent=2, sort_keys=True)` for DOM or
native Zap values, `json.load` and `json.dump` for files, readers,
writers and `io.StringIO` buffers (`json.load` also reads `io.BytesIO`), and
`json.raw_decode` for an in-memory prefix.
See the [JSON API](design/0010-json.md#2-dynamic-dom--jsonvalue) and
[Python differences](docs/PYTHON_DIFFERENCES.md#json-values-1812).

The `yaml` module reads YAML 1.2 core values into `JsonValue` and raises
`yaml.YAMLError` with the original line and column on invalid input. Use
`yaml.safe_load` for one document, `yaml.safe_load_all` for a stream, and
`yaml.safe_dump(data, sort_keys=True)` for deterministic output. The same API
supports files and in-memory streams. See the
[YAML API and supported syntax](decisions/stdlib/2119-yaml-parity.md).

The `bisect` module searches sorted sequences with `bisect_left` and
`bisect_right` and inserts into mutable sequences with `insort_left` and
`insort_right`. The aliases `bisect` and `insort` use the right edge.
All six accept `lo`, `hi`, and a keyword-only `key=` projection.
See the [bisect signatures and sequence rules](decisions/stdlib/1867-bisect-parity.md).


`open()` follows CPython's `open(file, mode, buffering, encoding, errors,
newline, closefd)`, including exclusive creation (`"x"`), wrapping an integer
descriptor, and `seek` / `tell` / `truncate` / `seekable` with
`io.SEEK_SET` / `SEEK_CUR` / `SEEK_END`. Writing to a closed pipe raises
`BrokenPipeError`, buffered `io.writer` data is written at exit, and
`with fs.open_reader(path) as r:` closes the file. See
[open() modes](decisions/lang/1793-open-modes-signature.md) and
[broken pipes and output order](decisions/stdlib/1801-broken-pipe-and-output-order.md).
`io.StringIO` and `io.BytesIO` provide in-memory streams. Functions can
accept any stream through the `TextWriter`, `TextReader`, `BinaryWriter` and
`BinaryReader` interfaces, and `print(file=...)` accepts any `TextWriter`
(`sys.stderr()`, a `File`, a `StringIO`, or your own type). See
[stream interfaces](decisions/stdlib/1811-stream-interfaces.md).

The experimental `threading` module helps migrate Python code that needs
dedicated OS threads. It includes `Thread`, locks, events, conditions,
semaphores, barriers, timers, and typed `threading.local[T]()`. Capture worker
arguments with `threading.Thread(target=lambda: worker(7))`.
See [threading compatibility](decisions/stdlib/2037-threading-parity.md).

Native handles are opaque types, not `bytes`: an http response is an
`http.Response`, a server request an `http.Request`, a streaming reply an
`http.ResponseWriter`, and the handles inside `zlib.Compress`, `GzipFile`,
`process.Popen`, `threading.Thread` and `http.Client` cannot be forged or read
as data. Module internals (`zlib._…`, `http._pool_…`) are not callable from user
code. See [opaque native handles](decisions/stdlib/2483-opaque-native-handles.md).

`process` follows CPython's `subprocess`. `process.run` returns a
`CompletedProcess` (`args`, `returncode`, `stdout`, `stderr`,
`check_returncode()`) whose output is `bytes`, or `str` with `text=True`;
`capture_output=True`, `process.PIPE` / `STDOUT` / `DEVNULL` or a descriptor
place each stream. Failures raise `process.CalledProcessError` /
`process.TimeoutExpired` with the return code, command and captured output; a
given `env` replaces the environment. `process.Popen` has `communicate()`,
`wait(timeout=)`, `send_signal()`, line reads and `with`, and `call`,
`check_call`, `check_output`, `getoutput` and `getstatusoutput` are provided,
with `shlex.quote` / `split` / `join` for POSIX shell commands. On Windows,
`Popen` and the run family use overlapped pipes and IOCP, including cancellable
coroutine waits. POSIX children see only fds 0, 1 and 2 (plus `pass_fds`) and
start with default signal handling. See
[process runtime behaviour](decisions/stdlib/2058-process-runtime-correctness.md)
and [the process API surface](decisions/stdlib/2058-process-api-surface.md).

### Exact decimal arithmetic

Use the immutable `Decimal` type for exact base-10 amounts and calculations.
Decimal supports signed zero, infinities, and quiet and signaling NaN.

```zap
import decimal

def main():
    auto subtotal = decimal.Decimal("19.995")
    auto total = (subtotal + 2).quantize(exp=decimal.Decimal("0.01"))
    print(total)  # 22.00
```

Integers of every width mix exactly with Decimal values. Division uses a
per-call precision and rounding mode. See the
[Decimal API and limits](decisions/stdlib/1849-decimal-parity.md).
Numeric formatting such as `f"{total:,.2f}"` rounds the exact decimal digits.
Rounded operations return subnormals or signed zero on underflow. Fixed-point
formatting caps exponent-driven padding at 10,000 places.

### Exact rational arithmetic

Use `Fraction` when a result should stay an exact ratio, for example when
adding thirds. Fractions work as dictionary keys and can be sorted without
converting to float.

```zap
import fractions

def main():
    auto third = fractions.Fraction(1, 3)
    print(sum([third, third, third]))  # 1
    print(format(third, ".2f"))        # 0.33
```

Use `Fraction.from_float(f=…)` to preserve a binary float's exact value. See
[Fraction construction and arithmetic](decisions/stdlib/1838-fractions-parity.md).

### Descriptive statistics

`statistics` accepts homogeneous numeric iterables for means, spread,
quantiles, covariance, correlation, and linear regression. Use
`statistics.mean(data=range(1, 6))` or
`statistics.pvariance([1, 2, 3], mu=0)`. Mode and the low and high medians
return the original element type, including strings. `Fraction` and `Decimal`
data keep their type through the arithmetic and selection reductions (exact for
`Fraction`, active-context for `Decimal`). The module also offers
`median_grouped`, weighted `fmean` / `harmonic_mean`, ranked `correlation`, a
named `linear_regression` result (`.slope` / `.intercept`, still unpackable),
the `NormalDist` distribution object, and kernel density estimation
(`kde` / `kde_random`). Invalid data raises `statistics.StatisticsError`, which
inherits from `ValueError`.
See the [statistics decision](decisions/stdlib/1824-statistics-parity.md).

### Priority queues

Use `heap[T]` for a min-heap, or pass `cmp="max"` for a max-heap. Tuples order
lexicographically, so a queue can carry a priority and a payload together.
Iteration, `list(h)`, and display show a snapshot in priority order.

```zap
def main():
    auto jobs = heap[(int64, str)]([(2, "backup"), (1, "deploy")])
    print(jobs.pop())  # (1, 'deploy')

    print(heap.nlargest(2, ["a", "long", "mid"], key=len))
    for value in heap.merge([1, 4], [2, 3]):
        print(value)
```

`heap.nlargest` and `heap.nsmallest` take any iterable. `heap.merge` lazily
merges already sorted inputs and accepts `key=` and `reverse=`.
See the [heap parity decision](decisions/stdlib/1873-heap-parity.md).

### Collections

```zap
import collections

def main():
    collections.Counter[str] counts = collections.Counter(["red", "blue", "red"])
    counts["blue"] += 1
    auto work = collections.deque(["first", "second"], maxlen=4)
    work.appendleft("urgent")
    print(work.popleft(), counts["blue"])
```

`collections.defaultdict` groups or tallies values with a typed factory.
`collections.OrderedDict` preserves key order and can move or pop either
endpoint. `collections.ChainMap` layers live dictionaries. The
[collections decision](decisions/stdlib/1753-collections-parity.md) describes
the APIs and compatibility choices.

### Logging

Configure the root once, then log under an explicit component name.

```zap
def main():
    logging.basicConfig(level=logging.INFO)
    auto log = logging.getLogger("app.db")
    log.info("connected to %s", "primary")
```

The default root format includes the logger name. Attach stream, file,
rotating, null, or callback handlers to a logger for separate outputs and
thresholds. Filters and formatters can use typed Zap callbacks.
See the [logging API and compatibility decisions](decisions/stdlib/1897-logging-parity.md).

### Time and clocks

Use `time.perf_counter()` or `time.perf_counter_ns()` for elapsed time and
`process_time()` or `thread_time()` for CPU time. The `_ns` forms return
integer nanoseconds. A coroutine can resume on a different OS thread, so
`thread_time()` samples on either side of a park may measure different threads.
`time.get_clock_info("monotonic")` reports the implementation and resolution.

```zap
import time

def main():
    auto utc = time.gmtime(0)
    print(time.strftime("%Y-%m-%d %H:%M:%S %Z", utc))
    auto parsed = time.strptime("2024-02-29", "%Y-%m-%d")
    print(parsed.tm_yday)
```

The calendar calls use positional arguments. Omitting the argument to
`gmtime()`, `localtime()`, `asctime()`, or `ctime()` uses the current time.
`time.sleep(0)` yields on a coroutine. Negative lengths and NaN raise
`ValueError`. Infinite lengths and durations outside signed 64-bit
nanoseconds raise `OverflowError`. See the [time module decision](decisions/stdlib/1881-time-parity.md).

### Cryptography

The experimental `crypto.rsa_*` APIs accept ordinary RSA PEM keys and use
PKCS#1 v1.5 padding. Other key families, including RSA-PSS-only keys, are
rejected; see [D-0102](DECISIONS.md#d-0102--crypto-rsa-pkcs1-v15-signing-i628).

The experimental asymmetric-key surface adds validated key metadata/import and
P-256 ECDSA (ES256) and Ed25519 signing: `crypto.key_info(pem)` (returns a
`KeyInfo` with `kind`/`bits`/`curve`/`is_private`), `crypto.rsa_public_key_pem` /
`p256_public_key_pem` / `ed25519_public_key_pem` (import from JWK components),
the matching private-key builders `crypto.rsa_private_key_pem(n, e, d, p, q, dp,
dq, qi)` / `p256_private_key_pem(d)` / `ed25519_private_key_pem(d)` (PKCS#8 PEM
from a private JWK, OpenSSL-validated; #778),
`crypto.p256_sha256_sign`/`verify` and `crypto.ed25519_sign`/`verify`. ES256
signatures are the JOSE fixed-width 64-byte `r||s` form; Ed25519 is pure
Ed25519 over the message. A public key cannot sign, a wrong curve/family/length
is rejected, and verification is a plain boolean. See
[D-0126](DECISIONS.md#d-0126--stdlib-crypto-validated-asymmetric-key-metadataimport--p-256-ecdsa-es256-and-ed25519-signverify-i643).

`crypto.constant_time_eq(a, b)` compares two byte sequences (`str` or `bytes`)
in time independent of their byte *contents* — for equal-length inputs it never
reveals through timing how many leading bytes matched. It is backed by OpenSSL
`CRYPTO_memcmp`. A length difference returns `false` and is observable; no branch
is taken on byte contents. Intended for HMAC/MAC verification; see
[D-0131](DECISIONS.md#d-0131--stdlib-crypto-constant-time-byte-comparison-cryptoconstant_time_eq-i729).

`crypto.pbkdf2_hmac(hash_name, password, salt, iterations, dklen=0)` (PBKDF2-HMAC
password-based key derivation, matching Python `hashlib.pbkdf2_hmac`) and
`crypto.hkdf(hash_name, ikm, length, salt="", info="")` (RFC 5869
extract-and-expand) derive keys over the SHA family (`sha1`/`sha224`/`sha256`/
`sha384`/`sha512`); `password`/`salt`/`ikm`/`info` accept `str` or `bytes`, and
bad arguments (unknown hash, non-positive iterations, negative `dklen`,
out-of-range `length`) raise `ValueError`.
`crypto.scrypt(password, salt, n, r, p, dklen=64)` (scrypt, RFC 7914, matching
Python `hashlib.scrypt`) is the memory-hard password KDF; `n` must be a power of
two greater than 1 and `r`/`p`/`dklen` positive (bad parameters raise
`ValueError`). `crypto.token_urlsafe(nbytes)` returns
a URL-safe random token (base64url, no padding), mirroring Python
`secrets.token_urlsafe`.
AEAD symmetric encryption is available as `crypto.aes256gcm_encrypt`/`_decrypt`
and `crypto.chacha20poly1305_encrypt`/`_decrypt` (`(key, nonce, data, aad="")`,
mirroring Python's `cryptography` `AESGCM`/`ChaCha20Poly1305`): a 32-byte key and
12-byte nonce, with the 16-byte tag appended (`ciphertext || tag`). Decrypt
verifies the tag and raises `ValueError` on any tamper — it never returns
unauthenticated plaintext; the caller must not reuse a `(key, nonce)` pair (use
`crypto.random_bytes(12)`). `crypto.sha384`/`crypto.sha224` complete the SHA-2
family (one-shot and streaming), alongside the existing `sha256`/`sha512`/`sha1`/
`md5`. See
[D-0132](DECISIONS.md#d-0132--stdlib-crypto-key-derivation-pbkdf2hkdf-url-safe-tokens-and-the-rest-of-sha-2-i762i765).

The experimental `crypto` families (#766–#771) add: streaming HMAC
(`crypto.hmac_new`/`hmac_update`/`hmac_hexdigest`/`hmac_digest`);
`crypto.randbelow(n)` (unbiased `[0, n)`, like `secrets.randbelow`) and
`crypto.choice(seq)` (element-generic uniform pick from a `list[T]`, like
`secrets.choice`; empty list raises `ValueError`); the OpenSSL-
backed `crypto.sha3_256`/`sha3_512`/`blake2b`/`blake2s` (one-shot); RSA-PSS
(`crypto.rsa_pss_sha256`/`384`/`512_sign`/`_verify`) and PKCS#1 v1.5 RS384/RS512
(`crypto.rsa_sha384`/`512_sign`/`_verify`); the JOSE ECDSA curves P-384/ES384 and
P-521/ES512 (`crypto.p384_sha384_*`, `crypto.p521_sha512_*`, with
`crypto.p384_public_key_pem`/`p521_public_key_pem`); and the general encoders
`crypto.hex`/`unhex` and `crypto.b64url_encode`/`b64url_decode`. See
[D-0133](DECISIONS.md#d-0133--stdlib-crypto-streaming-hmac-randbelow-sha-3blake2-rsa-pss--rs384512-ecdsa-p-384p-521-and-hexbase64url-helpers-i766i771).

`crypto` one-shot digests return lowercase hex and accept `str` (UTF-8),
`bytes`, `bytearray`, and `bytesview`. The SHA-3 family includes
`sha3_224`, `sha3_256`, `sha3_384`, and `sha3_512`. The SHAKE functions
`shake_128(data, length)` and `shake_256(data, length)` take the output length
in bytes. Zap caps each SHAKE request at 16 MiB of digest output to bound
one-shot allocations. Larger requests raise `OverflowError`.

```zap
import crypto

def main():
    auto h = crypto.sha256_new(data=b"ab")
    auto prefix = h.copy()
    h.update(data=b"c")
    print(h.hexdigest())
    print(prefix.digest().hex())
    print(h.name, h.digest_size, h.block_size)
```

Choose MD5, SHA-1, or SHA-224/256/384/512 at runtime with
`crypto.new(name, data=b"")` or hash a binary file in chunks with
`crypto.file_digest(path, digest)`. The `crypto.algorithms_guaranteed` and
`crypto.algorithms_available` sets list those six names.

`crypto.sha3_256_new`, `sha3_512_new`, `blake2b_new`, and `blake2s_new` accept
optional initial `data` and open a streaming digest in a `with` statement.
Finalization leaves the context usable. Use a nested `with` to open an
independent copy.

```zap
with crypto.sha3_256_new(data=b"ab") as h:
    with h.copy() as prefix:
        h.update(data=b"c")
        print(h.hexdigest(), prefix.digest().hex())
```

The free functions `crypto.update`, `crypto.digest`, and `crypto.hexdigest`
accept both kinds of streaming hash object. Raw digest results are
`bytes`, as are the results of `crypto.hmac_sha256_raw` and
`crypto.random_bytes`.
[Digest parity decision](decisions/stdlib/1933-hash-parity.md).

Use `signal.notify(Signal.SIGINT)` to receive a typed signal on a coalescing
channel, and `signal.stop(ch)` to release the subscription. Applications can
also register handlers or cancel a scope in response to a signal. POSIX
provides alarm and interval timers. [Signal reference](decisions/stdlib/2083-signal-parity.md).

The `random` module supports reproducible simulation, weighted sampling,
integer and byte draws, and scalar distributions. Use `random.Random(seed=42)`
for an independent stream and `random.SystemRandom()` for OS-backed draws.

```zap
import random

def main():
    auto rng = random.Random(seed=42)
    auto state = rng.getstate()
    auto draws = rng.choices(["red", "blue"], weights=[1, 3], k=4)
    rng.setstate(state=state)
    assert rng.choices(["red", "blue"], weights=[1, 3], k=4) == draws
```

`random.choice`, `sample`, and `choices` take indexed sequences with one
element type. Examples include homogeneous tuples, strings, byte buffers,
and ranges. `getrandbits(k)`
returns a `bigint`. `random.default_rng(seed)` is the separate
NumPy-compatible generator for scalar and array draws.
[Random parity decision](decisions/stdlib/1814-random-parity.md).

The `base64` module offers Python-named codecs for Base64, Base16, Base32,
Base32hex, Ascii85, Git Base85, and Z85. The Python-named encoders return
`bytes`. Use `base64.b64decode(s, validate=True)` to check standard Base64 and
`base64.urlsafe_decode(data)` for URL-safe input with optional padding.
Malformed codec input raises `ValueError`.

```zap
def main():
    bytes encoded = base64.b64encode(b"hello")
    assert base64.b64decode(encoded, validate=True) == b"hello"
```

See the [codec specification](SPEC.md#18-standard-library--runtime-d-0056-d-0057-d-0058) and
[Base-N decision](decisions/stdlib/1923-base64-parity.md).

For grouped lowercase hex, use `hex.encode(data, sep=":", bytes_per_sep=2)`.
`hex.encode` and `hex.decode` accept strings, bytes, bytearrays, and byte views.
`crypto.hex` and `crypto.unhex` expose the same codecs. Call `.hex()` on a
`bytes`, `bytearray`, or `bytesview`. Use `bytes.fromhex("61 62")` or
`bytearray.fromhex("61 62")` to decode hex with whitespace between byte pairs.

Use `gzip.compress(data, compresslevel=6, mtime=0)` for a reproducible header
or `gzip.decompress(data)` to read concatenated members. For large files, use
`with gzip.open(path, "rb") as f:` and `f.read(n)` to bound reads, or select
`"rt"` to read UTF-8 text. See the [gzip API and stream protocol](decisions/stdlib/2091-gzip-parity.md).

Both RSA sign APIs return binary `bytes`, supporting indexing, slicing,
concatenation, and equality on inferred signature variables.

Verifier configuration failures emit fixed DEBUG messages through `logging`;
its default WARNING threshold suppresses them. Ordinary signature mismatches
remain quiet.

The experimental low-level-performance escape hatch (#139 Tier 2, D-0199) adds
the architecture-specific intrinsics modules `arch.x86_64` / `arch.aarch64`:
`import arch.x86_64 as x86` exposes `x86.crc32c_u8/u16/u32/u64(crc, v)` (hardware
CRC32C, Castagnoli — *not* the ISO/zlib CRC32 of `zlib.crc32`), `x86.popcount_u32/u64(v)`,
and `x86.prefetch(buf[, locality])`, each lowering to the matching CPU
instruction. These live off the default surface and are memory-safe (no `unsafe`
needed). Honouring the "no silent fallback" rule, `import arch.x86_64` is a
compile error on a non-x86 build (and `arch.aarch64` off aarch64), so a portable
program guards the import with `when target.arch == .x86_64: … elif
target.arch == .aarch64: … else: …`. For the common case the portable wrapper
`hash.crc32c(data)` computes the same CRC32C checksum on any target with no
`arch.*` import. It accepts `str`, `bytes`, `bytearray`, and `bytesview`. See
[D-0199](DECISIONS.md#d-0199--archx86_64--archaarch64-curated-intrinsics-module--hashcrc32c-isa-acceleration-epic-139--962).

The matching user-facing dispatch surface (#963, D-0200) lets a power user write
their own feature-gated code: `@target_feature("avx2")` compiles a free function
with a CPU feature enabled (it is **unsafe to call directly** — a SIGILL risk —
so a direct call is allowed only inside an `unsafe:` block, a new compound
statement, typically after an `arch.cpu_has("avx2")` guard); `arch.cpu_has(name)`
is a portable Zap-level CPU-feature query over the `cpu_features` detector. For
automatic, *safe* dispatch across CPUs prefer `@multiversion(...)` (its clones
are resolved once at load and never called unguarded). The `unsafe:` block does
not widen memory safety — the `arch.*` intrinsics above are memory-safe and need
no `unsafe` — it exists to gate the SIGILL-risking target-feature calls. See
[D-0200](DECISIONS.md#d-0200--user-facing-target_feature--archcpu_has--the-unsafe-block-isa-acceleration-epic-139--963).

### Environment and filesystem

Use `os.getenv("HOME")` for an `Optional[str]` or `os.getenv("HOME", ".")`
for a string with a fallback. `os.putenv` and `os.unsetenv` update the
environment inherited by children. `os.environ()` returns a snapshot.

`os.listdir()` and `os.scandir()` default to the working directory. `os.replace`
replaces an existing compatible destination, and `os.makedirs` and `os.walk`
accept Python-shaped options. See the [directory API decision](decisions/stdlib/1779-os-directory-surface.md)
and [Python compatibility notes](docs/PYTHON_DIFFERENCES.md#os-environment-and-filesystem-1776).

### XML

`xml.fromstring` parses XML content with located `xml.ParseError` diagnostics.
The module supports mixed content, namespace-aware ElementPath, deterministic
serialization, document wrappers, customizable parser targets, canonical output,
and multiencoding pull streams. [XML usage guide](docs/XML.md)

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or <http://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or <http://opensource.org/licenses/MIT>)

at your option.

### Contribution

See [`CONTRIBUTING.md`](CONTRIBUTING.md) for how to build, test, and send a change.

Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in the work by you, as defined in the Apache-2.0 license, shall be
dual licensed as above, without any additional terms or conditions.
