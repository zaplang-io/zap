# Changelog

All notable changes to the **Zap toolchain** (compiler, runtime, bundled
standard library, CLI, and package tooling — one artifact, one version) are
recorded in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and the project versions by [Semantic Versioning 2.0.0](https://semver.org/spec/v2.0.0.html)
as defined in [`docs/STABILITY.md`](docs/STABILITY.md) (D-0070). How entries are
written and how a release is cut is described in
[`docs/RELEASING.md`](docs/RELEASING.md).

> **Pre-1.0.** Zap is in the `0.x` regime: **no compatibility is promised** and
> any release may change anything (STABILITY §2). The `1.0.0` promise and the
> frozen Stable set (D-0076) take effect only when 1.0 is actually cut; the
> version stays editorial until then. No release has been tagged yet, so
> everything built to date sits under **[Unreleased]** and will roll into the
> first tagged version when it is cut (see `docs/RELEASING.md`).

## [Unreleased]

Upcoming changes are also tracked in [changelog fragments](changelog.d/README.md).

The initial pre-1.0 toolchain. Summarised by surface rather than listed
commit-by-commit; the authoritative per-feature record is `DECISIONS.md`
(D-0001…D-0079) and the design docs under `design/`.

Collections compatibility (#1753) adds mapping operations, live ChainMap
views, ordered endpoints, Counter multiset operations, and deque construction
and mutation over list-compatible elements. Generic collection fixes preserve
typed dict item iteration, nested factory values, truthiness and indexed updates.

The `sys` parity updates (#1888) add argument forwarding, process and compiler
attributes, shared buffered input, explicit flushing, and the optional and
text exit forms. Protected coroutine stacks prevent out-of-bounds stack writes.

Fraction compatibility (#1838) adds immutable keys, exact sums and ordering,
checked text parsing, correctly rounded float conversion, expanded exact
constructors, rounding and fixed-point formatting. Zero denominators and
divisors now raise `ZeroDivisionError`. Existing `ValueError` handlers for those
cases need to catch `ZeroDivisionError` or `ArithmeticError`.

The Decimal follow-up adds exact numeric formatting, including grouped fixed
point and percent output (#1860), rounded mathematical methods (#1861),
and quiet and signaling NaN, infinities, and signed zero (#1865).
Rounded Decimal math preserves subnormals and signed zero on underflow, and
fixed-point formatting bounds expansion on both sides of the decimal point.
F-strings can use imported prelude-backed modules directly in replacement
fields (#2445).

The Decimal parity update (#1849) adds exact integer interoperability, checked
exponents and precision, immutable dictionary and set keys, rounding conversions,
and finite arithmetic, representation and sign methods. Bigint parsing rejects
digitless text (#2428), and bigint exponentiation avoids unused squaring (#2429).

The gzip parity updates (#2091) add streamed binary and UTF-8 file access,
borrowed file objects, concatenated members, typed errors, and portable
compression headers. Gzip and zlib accept bytearrays and byte views and process
large one-shot inputs and checksums in chunks.

Sync handles have distinct nominal types and support methods and context
managers. Sync waits cooperate with scope cancellation, and failed Once
initializers can be retried. This release also adds writer-preferring
`sync.RWMutex` and the bundled typed `queue` module (#2060).

The signal parity updates (#2083) preserve the `Signal` type on receive,
restore dispositions when scopes exit, and report handler exceptions. The
module adds process-wide dispositions, notification release, portable signal
introspection, and POSIX interval timers.

The OS parity updates (#1776) add typed native error attributes, environment
mutation, and Python-style directory operations. `os.getenv(key)` now returns
`Optional[str]`. The two-argument string-default form returns `str`.

The Base-N codecs update (#1923) adds Python-named binary encoders and decoders
and raises catchable `ValueError` for malformed Base64 or hex, out-of-range
elements in `bytes([...])`, and invalid UTF-8 in the runtime's direct byte
conversion. The short Zap Base64 decoders continue to accept unpadded input.

The FFT parity update (#2141) adds NumPy-style axis and length controls,
multi-axis real and Hermitian transforms, frequency shifts, and checked
arguments. Inverse-real transforms crop or zero-pad the input spectrum and
reject invalid lengths with a catchable `ValueError`.

The random parity changes are tracked in the [added](changelog.d/1814.added.md)
and [fixed](changelog.d/1814.fixed.md) fragments for #1814.

The time parity update (#1881) adds CPU and performance clocks, target clock
IDs and metadata, and Python-style calendar conversion and formatting. Invalid
sleep lengths and overflowing duration conversions now raise typed errors.

See the [added](changelog.d/1897.added.md) and [fixed](changelog.d/1897.fixed.md) logging fragments for #1897.

### Added

- **`statistics` — descriptive statistics over scalar lists** (#980, D-0243,
  epic #966). The ergonomic scalar-`list` surface Python's `statistics` provides,
  distinct from the #505 numeric-**array** reductions (it builds on plain `list`
  iteration + libm, not on the array machinery). **Means:** `mean` (compensated
  sum), `fmean` (Shewchuk-exact), `geometric_mean`, `harmonic_mean`. **Order
  statistics:** `median`, `median_low`, `median_high`, `mode` (first value with
  the maximal count), `multimode` (all tied values, first-appearance order).
  **Spread:** `variance`/`stdev` (sample, ÷ n−1, optional `xbar`) and
  `pvariance`/`pstdev` (population, ÷ n, optional `mu`). **`quantiles(xs, n=4,
  method='exclusive')`** — both CPython methods (`'exclusive'`/`'inclusive'`),
  returning the n−1 cut points. **Relationships:** `covariance`, `correlation`
  (Pearson), `linear_regression(xs, ys, proportional=False) -> (slope,
  intercept)`. Every function accepts a `list[float64]` **or** a `list[int64]`
  and returns `float` (`multimode`/`quantiles` → `list[float64]`); an int list is
  promoted to `float` at the boundary. Empty / invalid input raises a catchable
  `ValueError` (the StatisticsError-equivalent — Python's `StatisticsError`
  subclasses `ValueError`). Divergences from Python: results are always `float`
  (not `int`/`Fraction`); `harmonic_mean` requires strictly positive data (a
  non-positive value raises, matching `geometric_mean`). The `quantiles` `n=`/
  `method=`, the `variance`/`stdev` `xbar=`, the `pvariance`/`pstdev` `mu=`, and
  the `linear_regression` `proportional=` arguments are recommended keywords.
- **`fs.temp_file` — a named temporary file (`NamedTemporaryFile`)** (#1077,
  D-0242, epic #966). The deferred follow-up from #979, now that #1071 shipped
  the `io` buffered `Writer`. **`fs.temp_file([prefix, suffix, dir, delete]) ->
  TempFile`** creates a uniquely-named temp file (reusing `mkstemp`'s `O_EXCL`
  no-clobber create) under the temp dir and wraps its fd in a `Writer`, so the
  returned prelude `TempFile` has `write` / `flush` / `close_` plus a public
  on-disk `name` and the `with` auto-close form. `delete` defaults to `True`
  (Python's default), so `close_` / the `with`-exit unlink the file — idempotently
  (a repeated close is a harmless no-op). All four arguments are optional
  (recommended as kwargs). Write-oriented in v1: to read the bytes back, keep the
  file (`delete=False`) and reopen `name`, or stream via `fs.open_reader`.
- **`fs` tempfile — `mkstemp`, `gettempdir`, atomic write** (#979, D-0239, epic
  #966). Fills the temp-*file* hole next to the existing `fs.mkdtemp` (temp
  *directory*), matching Python `tempfile` / Go `os.CreateTemp` + `os.TempDir`.
  **`fs.mkstemp([prefix, suffix, dir]) -> (fd, path)`** creates a uniquely-named
  temp file with an `O_EXCL` no-clobber create and returns a **raw read+write
  fd** (drive it with `io.write` / `io.close_fd`) plus its path; `prefix`
  defaults `"tmp"`, `suffix` `""`, and an empty `dir` resolves to the temp dir
  (all three are optional, recommended as kwargs). **`fs.gettempdir() -> str`**
  returns the platform temp directory (`$TMPDIR` else `/tmp`; Windows `$TMP` /
  `$TEMP` else the system default). **`fs.write_atomic(path, data)`** writes to a
  temp file in the *same directory* and `rename`s it into place, so a reader
  never sees a half-written file and a crash leaves the complete old or new file
  — never a truncated one (same-dir temp ⇒ the rename is atomic, not a
  cross-device copy; POSIX `fsync` + replacing `rename`, Windows
  `MoveFileEx(REPLACE_EXISTING)`). Name generation is a portable `O_EXCL` retry
  loop (pid + atomic counter, no coarse-time dependence), so `prefix`/`suffix`
  behave identically on POSIX and Windows. The higher-level **`fs.temp_file`**
  (Python `NamedTemporaryFile`) is **deferred** to a follow-up pending the `io`
  writer / file-object shape (#969); `mkstemp` already exposes the raw fd+path
  and `write_atomic` covers safe writes, so nothing is blocked.
- **`io` gains a buffered writer / file object — `io.writer(fd)`** (#1071,
  D-0240, epic #966). The write twin of the #969 reader. `io.writer(fd)` wraps an
  open, writable fd in the prelude **`Writer`** object: `w.write(data) -> int64`
  (bytes written, 8 KiB-buffered), `w.flush()` drains the buffer, and `w.close_()`
  flushes then closes the underlying fd (idempotent; `close` is a reserved word,
  so the method is `close_`, like `Event.set_`). Supports the context-manager
  form **`with io.writer(fd) as w:`**, which flushes and closes on scope exit —
  including when the body raises. `write`/`flush`/`close_` after close raise a
  catchable `ValueError`; a bad fd raises a catchable `RuntimeError`. The write
  state is an opaque pointer-free `bytes` handle (the #969 / crypto streaming-hash
  pattern); the `Writer` is a thin reference wrapper over it. Distinct from the
  unbuffered `sys.stdout()`/`sys.write` streams (#1035) — compose them with
  `io.writer(sys.stdout_fd())` for a buffered stdout. Unblocks `fs.temp_file`
  (#979).
- **`argparse` — a real `ArgumentParser` object: subcommands, groups, and
  composable parsers** (#997, D-0238, epic #966). Replaces the v1 process-global
  singleton (#101, D-0056) with a parser **value**: `argparse.ArgumentParser(
  prog="", description="")`. Declare arguments with the Python-shaped
  **`add_argument(name, action=, type=, default=, required=, choices=, help=,
  metavar=)`** — `action` (`"store"`/`"store_true"`/`"store_false"`) and `type`
  (`"str"`/`"int"`/`"float"`) are string tags (Zap is statically typed), and a
  leading `-` marks an optional vs a positional. **Subcommands**:
  `add_subparsers(dest=)` → `add_parser(name)` returns a nested `ArgumentParser`
  (git-style dispatch). **Groups**: `add_argument_group(title)` and
  `add_mutually_exclusive_group(required=)` (a conflict raises).
  **`parse_args(argv) -> Namespace`** (argv **without** the program name, like
  Python's `sys.argv[1:]`) returns a result read back through typed getters
  **`get`/`get_str`/`get_int`/`get_float`/`get_flag`/`has`/`help_requested`**,
  keyed by destination name (`--max-count` → `max_count`); a static language has
  no dynamic-attribute `Namespace`. **`format_help()` / `print_help()`** render
  usage + arguments. Parsers are pure Zap (no runtime C) and fully reentrant —
  two parsers never clobber each other, and a parser can be built in a function
  and returned. **Migration:** the flat `argparse.*` functions are kept unchanged
  as a back-compat shim (legacy; superseded by the object). **Divergences from
  Python (D-0238):** parse errors raise a *catchable* error and `-h`/`--help`
  sets `help_requested()` — the object API never calls `exit()` (composable /
  testable); one `name` per argument (short/long aliasing deferred).
- **`process` — subprocess ergonomics: run options, `check_run`, `run_shell`,
  and a streaming `Popen` handle** (#976, D-0237, epic #966). The blocking
  `process.run(argv)` grows Python-`subprocess.run`-shaped keyword options:
  **`env=`** (override/augment the inherited environment; `{}` = inherit),
  **`cwd=`**, **`timeout=`** seconds (on expiry the child is SIGKILLed and
  `TimeoutError` is raised), **`input=`** (bytes/str fed to the child's stdin via
  a temp file — no pipe-buffer deadlock), **`capture_output=`** (default `True`;
  `False` lets the child inherit the parent's stdout/stderr), and
  **`merge_stderr=`** (fold stderr into stdout, `2>&1`). **`process.check_run(…)`**
  takes the same options and raises `RuntimeError` on a non-zero exit (Python
  `check=True`); **`process.run_shell(cmd, …)`** runs a `str` command through the
  system shell (`/bin/sh -c` / `cmd.exe /C`), an explicit opt-in. All capture
  stays on the deadlock-free temp-file model, cross-platform (POSIX + Windows).
  New **`process.Popen(argv, env=, cwd=, merge_stderr=, stdin=, stdout=,
  stderr=)`** is a streaming handle (Python `Popen` / Go `exec.Cmd`): `write` to
  stdin and `close_stdin`, `read_stdout`/`read_stderr` (and `…_all`), `poll` /
  `done` / `wait` / `returncode`, `pid`, `terminate` / `kill`. Non-blocking pipe
  reads/writes **park the calling coroutine on the netpoller** (the worker thread
  is freed, not blocked), so interleaved output larger than a pipe buffer never
  deadlocks. Streaming is **POSIX-only** for now — on Windows `Popen` raises a
  clear "not yet supported" error (anonymous-pipe IOCP integration is a tracked
  follow-up); the blocking `run`/`check_run`/`run_shell` forms are fully
  cross-platform. Divergences from Python (D-0237): `env=` augments rather than
  replaces, `capture_output` defaults to `True`, and a non-zero `check_run` /
  timeout raises `RuntimeError` / `TimeoutError` (Zap has no dedicated
  `CalledProcessError` / `TimeoutExpired`).
- **`heap[T]` ergonomics — heapify, heapreplace/heappushpop, nlargest/nsmallest**
  (#978, D-0236, epic #966). Rounds out the built-in min-heap ([[D-0057]]) with
  the Python-`heapq` surface, keeping Zap's object model. **O(n) heapify** is a
  construction form: `heap[T](xs)` / `heap[T](xs, cmp="max")` builds a heap from
  a `list[T]` in one pass instead of N pushes (the source list is copied, not
  aliased). **`h.replace(x)` (heapreplace)** pops the root then pushes `x`;
  **`h.pushpop(x)` (heappushpop)** pushes `x` then pops — the two differ exactly
  when `x` would become the new root (`replace` can return an item smaller than
  `x` and needs a non-empty heap; `pushpop` returns `x` unchanged when it already
  outranks the root and works on an empty heap). **`heap.nlargest(n, iterable[,
  key])` / `heap.nsmallest(n, iterable[, key])`** return the top-/bottom-`n` as a
  `list[T]` (largest-first / smallest-first); `n` is clamped to `[0, len]` (a
  negative or oversize `n` is not an error, per Python), and the iterable is not
  mutated. The optional **`key=`** is a first-class `fn(T) -> K` selector: the
  elements are ordered by `key(x)` and the elements (not the keys) are returned,
  **stable** on ties (earlier input wins). Without a `key=`, the element type must
  be orderable (integer/bool/char/enum/`str`/`float64`); with one, only the key's
  result type must be. Max-heap ordering stays the existing `cmp="max"` flag — a
  `key=` on the heap *object* (ordering stored struct/ptr elements) remains a
  documented follow-up.
- **User-callable `__hash__()` on intrinsic values + a `hash_combine` builtin**
  (#1064). `str`, `bytes`, `int` (every width), `bool`, `char`, and `float`
  now answer `.__hash__() -> int64`, and `hash_combine(acc, h) -> int64` folds
  one field hash into an accumulator. They lower to the **same** hashing the
  dict/set key path and `@derive(Hash)` use, so a hand-written struct `__hash__`
  composed from `self.<field>.__hash__()` + `hash_combine` agrees with the
  derived version within a run (`a == b ⟹ hash(a) == hash(b)`). Because the
  `str`/`bytes` hash is now **seeded per process** (see _Changed_), a str hash is
  **not stable across processes** — persist a named digest, not a `__hash__()`.
  `bigint`/`complex` are not hashable (not dict keys) and have no `__hash__()`.
- **`math` — everyday scalar functions** (#973, D-0234, epic #966). Fills the
  gaps in the elementary libm set with ~40 functions that show up in ordinary
  code and tests. **Integer math → `int`:** `gcd`/`lcm`/`factorial`/`comb`/`perm`/
  `isqrt` (a `float` argument is a type error; `gcd(0, 0) == 0`,
  `factorial(0) == 1`). **Angles / hyperbolics / accurate variants / special
  functions → `float64`:** `degrees`/`radians`; `sinh`/`cosh`/`tanh`/`asinh`/
  `acosh`/`atanh`; `expm1`/`log1p`/`exp2`/`cbrt`; `gamma`/`lgamma`/`erf`/`erfc`.
  **Classify / compare / compose:** `isfinite` and
  `isclose(a, b, rel_tol=1e-9, abs_tol=0.0)` → `bool`;
  `copysign`/`nextafter`/`remainder`/`ldexp` → `float64`; and the
  tuple-returning `modf(x)` → `(float, float)` / `frexp(x)` → `(float, int)`.
  **List reductions:** `prod`/`sumprod` are element-typed (an `int` list yields
  `int`, a `float64` list `float64`), while `fsum`/`dist` take `float64` list(s)
  and return `float64`; `fsum` uses Shewchuk exact summation (`[0.1]*10` sums to
  exactly `1.0`). Overflowing integer results raise a catchable `ArithmeticError`
  and domain / length-mismatch violations a catchable `ValueError`. `floor`/`ceil`
  keep returning `float64` (use `int(math.floor(x))` for the integer). All are
  keyword-capable; `isclose`'s tolerances are optional keyword arguments.
  **Experimental** (`math`, STABILITY §4).
- **`uuid` module — RFC 4122 / RFC 9562 UUIDs + NanoID** (#975, D-0232/D-0233).
  A prelude `Uuid` value struct (`str(u)` gives the canonical `8-4-4-4-12` form
  via the Display protocol; `u.hex()`/`u.urn()`/`u.to_bytes()`/`u.version()`/
  `u.variant()`; being a value struct it auto-derives structural equality + hash,
  so UUIDs work as `dict`/`set` keys). Generators `uuid.uuid4()` (random),
  `uuid.uuid7()` (time-ordered, RFC 9562), `uuid.uuid1()` (random-node v1),
  `uuid.uuid3(ns, name)` / `uuid.uuid5(ns, name)` (MD5 / SHA-1) over the Appendix C
  `uuid.namespace_dns/url/oid/x500()` constants, `uuid.parse(s)` (canonical /
  `urn:uuid:` / braced / bare-hex, raising `ValueError` on anything else), and
  `uuid.nil()` / `uuid.max()`. Plus **NanoID** `uuid.nanoid()` / `nanoid(size)` /
  `nanoid(alphabet, size)` (ai/nanoid semantics). All randomness comes from the
  OS CSPRNG (the existing `crypto` primitive); MD5/SHA-1 reuse crypto's contexts.
- **HTTP cookie primitives** (#989, D-0231). `http.headers(resp)` enumerates every
  response header as ordered `(name, value)` pairs (duplicates preserved — so
  multiple `Set-Cookie` lines are each visible, which the single-value
  `http.header` could not surface), and `http.parse_set_cookie(value)` parses one
  `Set-Cookie` into a typed `Cookie` struct (name/value/domain/path/expires/
  max_age/secure/http_only/same_site). The session cookie *jar* (persistence +
  domain/path matching + auto-`Cookie`) lives in `zaplang-io/requests`, built on
  these primitives.
- **HTTP keep-alive client + redirect policy** (#990, #1049, D-0230). A reusable
  `http.Client(max_redirects=…, follow=…, timeout=…)` with `.get`/`.post`/
  `.request`/`.shutdown` methods: it pools and reuses keep-alive connections per
  host (over `http://` and `https://`, framing responses by `Content-Length` or
  decoding `chunked`), and follows redirects per its policy — `follow=false`
  returns a 3xx unfollowed, exceeding `max_redirects` raises `ValueError`. The
  bare `http.get`/`post`/`request` stay one-shot (unpooled, follow-by-default).
  `shutdown()` (not `close()`, a reserved word) drains the pool.
- **HTTP client per-request timeouts** (#986, D-0229). `http.get`/`post`/`request`
  take an optional `timeout` keyword — a **total deadline in milliseconds** for
  the whole call (connect + reads + all redirect hops), e.g.
  `http.get(url, timeout=5000)` or `http.post(url, body, headers, timeout=3000)`.
  On expiry a blocked connect or read raises a catchable `TimeoutError` (the same
  error `net` raises); `0`/omitted is unbounded (unchanged), a negative value is a
  `ValueError`. Enabled by a small seam-binder extension — interior-optional
  parameter defaults (`SeamDefault`, D-0204) — so `headers` may be omitted while
  `timeout` is supplied.
- **`datetime`/`time` refinements** (#1055, D-0228). Rounds out the #974 types:
  `time.format(d)` renders a `Duration` in Go `time.Duration` style (`"1m30.5s"`,
  `"250ms"`, `"42ns"`); `time.since(start_ns)` returns elapsed time as a typed
  `Duration`. `Date` / `Time` gain comparison operators (`<`/`==`/…, chronological)
  and `datetime.date_weekday` / `date_isoweekday` / `date_day_of_year`. Sub-minute
  UTC offsets (a historical LMT like `Asia/Kolkata` `+05:21:10` in 1900) now
  render to the second in `%z` / `%Z` / `isoformat` instead of truncating to the
  minute.

- **Reconciled `Duration` type across `datetime` + `time`** (#1047, D-0227).
  Durations were an untyped `int64` in two units — `time` nanoseconds, `datetime`
  whole seconds — with nothing stopping an off-by-10⁹ mix-up. They are now the
  prelude `value struct Duration { int64 nanos }` (Go `time.Duration` style) with
  real `+` / `-` / `*` / comparison operators (D-0047 dunders). `time.seconds` /
  `millis` / `micros` / `nanos` return a `Duration`; `time.to_seconds` /
  `to_millis` / `to_micros` take one; `time.sleep_for(d)` sleeps a `Duration`
  (`sleep` / `sleep_ns` keep their raw-number forms). `datetime.add(dt, delta)`
  now takes a `Duration` and `datetime.diff(a, b)` returns one — a breaking
  change to the former int-seconds API (pre-1.0). `.nanos` reads the raw count.

- **`datetime.replace()` + separate `Date` / `Time` types** (#1046, D-0226).
  `datetime.replace(dt, year=…, month=…, day=…, hour=…, minute=…, second=…)`
  returns a copy of a `DateTime` with the supplied civil fields changed and the
  zone (offset / `is_aware`) preserved — all fields optional keywords, any
  subset. New prelude `Date { year, month, day }` and `Time { hour, minute,
  second }` value structs with `datetime.date(…)` / `time(…)` constructors,
  `datetime.to_date(dt)` / `to_time(dt)`, `datetime.combine(date, time)`, and
  `datetime.date_today()`; `datetime.isoformat(x)` is overloaded to render a
  `DateTime` (RFC-3339), a `Date` (`YYYY-MM-DD`) or a `Time` (`HH:MM:SS`).

- **`datetime` timezone database — bundled IANA, aware `DateTime`** (#1045,
  D-0225). The IANA tz database is now **bundled into the toolchain** (vendored,
  generated transition tables), so zones resolve identically on every target
  with no host `/usr/share/zoneinfo` dependency. `DateTime` gains an `offset`
  (seconds east of UTC) and `is_aware` field: naive values (`from_timestamp` /
  `now` / `parse` / `strptime`) are unchanged, while `datetime.zone(name)` /
  `datetime.fixed_offset(minutes)` build a prelude `TimeZone` and
  `datetime.astimezone(dt, tz)` converts an instant into that zone's wall clock.
  Offsets are looked up **by instant**, so a named zone is correct per-date —
  `Asia/Kolkata` at a 2021 instant is `+05:30`, at a 1900 instant the historical
  `+05:21:10` — and never surfaces its LMT for a modern date (the classic pytz
  footgun). Adds offset-aware `datetime.isoformat` / `datetime.rfc3339` +
  `datetime.rfc3339_parse` (RFC-3339 `±HH:MM` / `Z`) and makes `%z` / `%Z`
  meaningful on an aware value. Attaching a zone to a *naive wall clock* (the
  `fold` disambiguation) is a deliberate follow-up.

- **`fs` directory traversal — `scandir` / `walk` / `copytree`** (#1032, D-0224).
  `fs.scandir(path)` returns a `list[DirEntry]` (one directory level; each entry
  carries `name` + `is_dir`/`is_file`, taken from `readdir`'s `d_type` where
  available, so no per-entry stat). `fs.walk(root)` returns a
  `list[(dirpath, dirs, files)]` for `for (dirpath, dirs, files) in fs.walk(root):`
  (os.walk-shaped, top-down; the whole tree is materialised). `fs.copytree(src,
  dst)` recursively copies a directory, merging into an existing `dst`. Entries
  are returned **sorted by name** (Go `filepath.WalkDir` order), so results are
  deterministic across platforms — a deliberate difference from CPython's
  unordered `os.scandir`/`os.walk`.

- **Native `for line in file`** (#1031, D-0223). A buffered reader now
  participates in the D-0048 iterator protocol through the prelude `LineReader`:
  `for line in fs.open_reader(path):` and `for line in io.lines(reader):` stream
  a file a line at a time (each line keeps its trailing newline; a blank line is
  preserved, only true EOF ends the loop). `LineReader` is a thin wrapper over
  the existing `io.reader` handle — the raw `io.reader`/`io.readline` surface is
  unchanged — so it reuses the same iteration machinery as user iterables, with
  no core type-system change.
- **`http` client follows redirects** (#987, D-0222). `get`/`post`/`request` now
  follow 3xx responses by default — up to a fixed hop cap, resolving each
  `Location` against the current URL (RFC-3986, as `url.join`), with the
  browser/`requests` method rules (303 → GET; 301/302 downgrade only POST → GET;
  307/308 preserve method and body); exceeding the cap raises `ValueError`. Two
  new accessors expose the outcome: `http.final_url(resp)` (the URL the final
  response came from) and `http.redirects(resp)` (`list[str]` of targets
  followed, in order). A configurable cap / opt-out is a deferred follow-up.
- **`datetime` gains date arithmetic, comparisons, and field helpers** (#974,
  D-0221). `datetime.add(dt, seconds)` / `datetime.diff(a, b)` (seconds),
  `datetime.before`/`after`/`equal`, and `datetime.weekday` (Mon=0) /
  `isoweekday` (Mon=1) / `day_of_year` (1..366). Naive UTC-second math over the
  existing `DateTime`; the timezone database is a separate follow-up.
- **`list` gains mutation methods — `extend` / `insert` / `remove` / `count` /
  `clear`** (#977, D-0220), joining `append`/`sort`. `insert(i, x)` saturates the
  index; `remove(x)`/`count(x)` compare by value (`==` semantics: numeric, `str`
  by contents, struct `__eq__`); `remove` of an absent value raises `ValueError`.
- **`os.path` gains tuple-returning decomposition — `path_split` / `path_splitext`**
  (#1030, D-0219). `path_split(p)` → `(head, tail)` and `path_splitext(p)` →
  `(root, ext)`, CPython `os.path` semantics (not the POSIX-command
  `basename`/`dirname` behavior). Reuses the existing D-0049 tuple path.
- **`str` gains `partition` / `rpartition`** (#1029, D-0218) — the last thin-`str`
  deferral. Each splits on the first / last occurrence of the separator into a
  `(head, sep, tail)` tuple (absent separator: `(whole, "", "")` for `partition`,
  `("", "", whole)` for `rpartition`; an empty separator raises `ValueError`).
  The first `str` method to return a tuple — it reuses the existing D-0049 tuple
  path (as `process.run` does), so no new mechanism was needed.
- **`sys` standard streams as objects** (#1035, D-0217). `sys.stdin()` is a
  buffered reader over fd 0 (read with `io.readline`/`readall`/`readn`);
  `sys.stdout()` / `sys.stderr()` are writer handles over fds 1/2; `sys.write(
  stream, data)` writes and returns the byte count. Lets a program pass "the
  input"/"the output" around as a value instead of a raw fd (the `sys.std*_fd()`
  accessors stay).
- **`fs` gains path matching — `fs.glob` / `fs.fnmatch`** (#1033, D-0216).
  `fs.fnmatch(name, pattern)` is a whole-string shell-glob match (`*`/`?`/`[seq]`/
  `[!seq]`); `fs.glob(root, pattern)` returns the paths under `root` matching a
  `/`-split glob, relative to `root` and sorted, with `**` crossing directory
  levels (self-contained recursive walk; skips dotfiles and symlinked dirs like
  CPython).
- **`EOFError` builtin exception** (#1036, D-0215). A direct subclass of
  `Exception` (CPython placement). `input()` now raises `EOFError` at end-of-input
  instead of the stopgap `RuntimeError`, so `except EOFError` (and `except
  Exception`) cleanly handles Ctrl-D / closed stdin.
- **`str` gains `translate` / `format_map` / `expandtabs`** (#1034, D-0214) — the
  remaining thin-`str` methods deferred from #971. `expandtabs([tabsize])` expands
  tabs to the next stop; `translate(dict[str,str])` maps each character (empty
  value deletes); `format_map(dict[str,str])` fills `{name}` fields (`{{`/`}}`
  literal; missing field → catchable `KeyError`; `:`/`!` specs are a v1 follow-up).
- **Line-oriented input** (#969, D-0212). A global `input([prompt]) -> str`
  builtin (writes the prompt, reads one line from stdin, strips the trailing
  newline; raises `RuntimeError` at EOF). A buffered reader for streaming:
  `io.reader(fd)` returns an opaque handle (the crypto streaming-hash pattern),
  with `io.readline` (keeps the `\n`, `""` at EOF), `io.readall`, and
  `io.readn(reader, n)` — a read-ahead `while line != "":` loop consumes input
  bigger than memory. `fs.lines(path) -> list[str]` is the whole-file
  convenience. Native `for line in file`, `sys.stdin`/`stdout`/`stderr` stream
  objects, and a real `EOFError` builtin are documented follow-ups.
- **`os`/`fs` gain the filesystem gaps** (#968, D-0211). Metadata: `fs.stat`
  (the new prelude `Stat` value struct — size/mtime/ctime/mode/is_dir/is_file/
  is_symlink) and `fs.mtime`. Mutation: `fs.rename`, `fs.move` (with a
  cross-device copy+unlink fallback), `fs.copy`, `fs.makedirs` (recursive),
  `fs.rmtree` (recursive). Binary I/O: `fs.read_bytes`/`write_bytes`/`append`.
  Environment: `os.environ()` enumerates all variables. Path helpers:
  `os.path_abspath`/`realpath`/`relpath`/`normpath`/`isabs`/`expanduser` and
  `os.sep()`. Traversal (`walk`/`scandir`), matching (`glob`/`fnmatch`),
  `copytree`, and the tuple-returning `path_split`/`path_splitext` are documented
  follow-ups.
- **`str` gains the thin method set** (#971, D-0210). Pervasive text-munging
  methods, Python/Go-faithful: `split()` with no argument (whitespace) and a
  `maxsplit` limit, `rsplit`, `splitlines`; `count`, `rfind`/`rindex`;
  `removeprefix`/`removesuffix`; `strip`/`lstrip`/`rstrip` with an optional
  char-set argument; the `ljust`/`rjust`/`center`/`zfill` pad family;
  `title`/`capitalize`/`casefold`/`swapcase`; and the `isdigit`/`isalpha`/
  `isalnum`/`isspace`/`islower`/`isupper` predicates. ASCII classification over
  the UTF-8 bytes; offsets/counts are byte-based (as `find`/`index` already are),
  padding widths count codepoints. `partition`/`rpartition`, `translate`,
  `format_map` and `expandtabs` are documented follow-ups.
- **`url` gains URL parse / build / query-reading / reference resolution**
  (#970, D-0209). The `url` module could only percent-encode; it can now take a
  URL apart and put one back together, closely mirroring Python `urllib.parse`:
  `url.split(s)` returns the prelude `UrlParts` value struct
  (`scheme`/`has_authority`/`userinfo`/`host`/`port`/`path`/`query`/`fragment`;
  IPv6 hosts, empty/scheme-relative authorities, `port` `-1` when absent, a bad
  port raises `ValueError`), `url.build(parts)` is its inverse (round-trips a
  normalized URL), `url.parse_query(q)` reads `k=v&k=v` into a
  `dict[str, list[str]]` (`%XX`/`+` decoding, repeated + blank keys, Go-style
  blank-value-keeping) with a scalar `url.parse_query_first(q)`,
  `url.join(base, ref)` resolves a relative reference per RFC-3986 §5, and
  `url.encode_query_multi` is the repeated-key query encoder. This unblocks
  `fastzap` query routing and HTTP-client redirect resolution. The existing
  `quote`/`unquote`/`encode_query`/`canonical_query` surface is unchanged.
- **`deque[T]` / `oset[T]` are real generic collection types** (#983, D-0208).
  The `deque` (double-ended queue, optional `maxlen`) and `oset` (insertion-
  ordered set) collections — previously `int64`-only opaque seam-module handles —
  are re-skinned as first-class built-in generic collections alongside
  `list`/`set`/`heap`, so `deque[str]`, an ordered set of strings, and iteration
  (`for x in d`) now work. `deque[T]` admits any `int64`/`str`/`float64` element;
  `oset[T]` any `Hashable` `int64`/`str`. `bisect` is generalized from
  `list[int64]` to any `Comparable` list (`str`, `float64`, …). The old
  `deque.*` / `oset.*` module-function API is removed (pre-1.0, no alias);
  struct/tuple and float-`oset` elements are a documented follow-up.
- **The `select` statement** (#1002, D-0205). CSP channel multiplexing:
  `select:` waits on several channel `case`s and proceeds with the first ready,
  choosing uniformly at random among ties; an optional `default:` makes it a
  non-blocking poll. Cases are a receive (`case v = <-ch:`), a comma-ok receive
  (`case v, ok = <-ch:`), or a send (`case ch <- v:`); a closed channel is ready
  for receive (`ok == False`). Backed by a Go-style `selectgo` that parks the
  coroutine (freeing its M) when no case is ready. Completes the one
  grammar-ahead-of-parser gap the coverage gate tracked (D-0201).
- **Module-qualified construction of the lock-free `Queue[T]`** (#996, D-0202).
  The natural dotted spelling now works — `concurrent.Queue[int64] q =
  concurrent.Queue[int64]()` (explicit T) and `concurrent.Queue[int64] q =
  concurrent.Queue()` (T inferred from the annotation) — as pure front-end sugar
  for the bare prelude `new_queue[T]()`, which keeps working unchanged. Distinct
  element types still monomorphize distinctly; the monomorphizer continues to key
  only on bare names (D-0078). No new grammar. Siblings `ConcurrentSet[K]` /
  `ConcurrentStack[T]` are a documented follow-up pending a dotted-naming call.
- **`@request_source` — framework-declared request-derived parameter injection**
  (#959, D-0198). Extends the reflection-driven handler adapter (D-0092): a
  top-level function marked `@request_source` is a request-derived parameter
  resolver (`fn(Request, str, …) -> T`), and a handler parameter whose default
  calls one — the FastAPI-canonical `int id = Path()`, `str q = Query("")` — is
  injected by the adapter (`Resolver(req, "id", …)`), dropped from the
  `fn(Request) -> Response` seam, and composed with `Depends(...)`. The core
  recognizes only the `@request_source` annotation, never the resolver names, so
  the source vocabulary stays framework-defined (no language↔framework coupling).
  No new grammar. Unblocks typed per-parameter path/query/body injection in
  fastzap (zaplang-io/fastzap#24). **Experimental.**
- **`http.req_headers` — enumerate the raw request header block** (#960, D-0197).
  A new server-side accessor `http.req_headers(req) -> list[(str, str)]` returns
  every received request header as a `(name, value)` pair in received order, with
  duplicate names preserved as separate pairs and names returned verbatim — so a
  custom/arbitrary header (e.g. `X-Custom-Thing`) can be discovered, not only
  fetched by a name known in advance. The existing by-name `http.req_header` is
  unchanged (case-insensitive, first-of-duplicates). Iterates naturally with
  `for name, value in http.req_headers(req):`. Unblocks fastzap request-header
  access (zaplang-io/fastzap#25). **Experimental** (`http`, STABILITY §4.4).
- **Floating-point determinism model — `--fp` policy + `math.fma`** (#946,
  D-0196). A compile-time `--fp=strict|default|fast` flag controls whether
  codegen may change FP rounding structure for speed: `default` (the default)
  contracts `a*b+c` into an FMA but never reassociates reductions; `strict` is
  bit-exact (no FMA); `fast` adds reduction reassociation (warned, width-
  dependent). Codegen stamps the matching LLVM fast-math flags on scalar and
  vector float arithmetic. Integer / float-`min`/`max` reassociation stays
  unconditionally on (always sound). Adds the explicit `math.fma(x, y, z)` —
  a single-rounding fused multiply-add, bit-identical across targets. The pinned
  width-independent reduction grouping is defined by the policy and implemented
  in the array kernels (#896/#911). **Experimental.**
- **Numeric-array sort accelerator — vendored SIMD kernels** (#933, D-0195).
  Large unstable `sort`/`argsort` auto-dispatch to Intel x86-simd-sort (x86-64
  AVX2/AVX-512) or Google Highway vqsort (aarch64 NEON) via the `cpu_features`
  facility (epic #139), overridable with `ZAP_ACCEL`; small/strided/stable/
  other-dtype sorts and CPUs without the ISA use the own introsort floor (#932).
  A performance change only — results are identical to the floor / NumPy (a sort
  is a permutation). The vendored headers ship embedded in the compiler.
- **SIMD `memchr`/`memmem` — the first multiversioned kernel** (#945, epic #139,
  D-0194). A SIMD byte/substring search in the runtime with hand-written
  scalar/SSE2/AVX2/NEON clones and pointer-once-init dispatch reading
  `cpu_features` (#943) — the x86 floor is SSE2, AVX2 is the runtime-detected
  upgrade, NEON the aarch64 floor. `str.find` / `in` / `index` (via
  `zap_str_find_bytes`) now route through it, replacing the former O(n·m) scan
  with a first-byte SIMD scan + memcmp verify; same results, no surface change.
- **Function multiversioning — `@multiversion`** (#944, epic #139, D-0193).
  `@multiversion("avx2", "sse4.2", "default")` on a free function compiles one
  clone per CPU-feature tier (each with its LLVM `target-features`, kept as a
  non-inlined dispatch barrier) and a runtime resolver + pointer-once-init
  dispatcher that reads `cpu_features` (#943) and picks the best clone the host
  supports — callers invoke the public name unchanged. A `"default"` tier is
  mandatory (ZAP5133), so there is never a "no impl for this CPU" hole; the
  resolver/dispatcher stay baseline (no feature leak → no SIGILL); the scalable
  SVE clone stays first-class. Foundation for SIMD kernels (#945). GNU `ifunc`
  (an x86-Linux optimization) and standalone `@target_feature` are follow-ons.
  **Experimental.**
- **`cpu_features` runtime detection** (#943, epic #139, D-0192). The shared
  CPU-capability layer the ISA-acceleration facility (Discussion #920) is built
  on: a malloc-free, compute-once, read-only `zap_cpu()` probe in the C runtime
  (x86 CPUID **+ XCR0** gating, aarch64 Linux HWCAP + SVE VL, macOS sysctl,
  Windows, baseline fallback) feeding a curated per-arch feature taxonomy whose
  bit indices live in one shared header mirrored in Rust and locked by an
  agreement test. Downgrade-only env overrides (`ZAP_CPU=generic`,
  `ZAP_NO_AVX512`, `ZAP_DISABLE_CPU_FEATURES`) exercise the baseline path.
  Programmer surface (**Experimental**): read-only `sys.cpu_has(name)` /
  `sys.cpu_source()` / `sys.cpu_sve_vl()` keyed by stable feature names. Foundation
  for function multiversioning (#944) and SIMD kernels (#945); dispatch stays
  internal.
- **Numeric-array searching / selection — own kernels** (#934, D-0191). Fifth
  Phase 3 track (#512): `searchsorted(a, v, side=)`, `unique(a, return_index=/
  return_inverse=/return_counts=)`, `argmin`/`argmax(a, axis=)` and `partition`/
  `argpartition(a, kth, axis=)` (quickselect, `kth` int or sequence), as methods
  + builtins, matching NumPy (NaN to the end, argmin/argmax propagate the first
  NaN, unique collapses NaNs). Built on the sort floor; complex rejected.
- **Numeric-array `sort` / `argsort` — own floor** (#932, D-0190). Fourth Phase 3
  track (#512): `a.sort()` (in place), `sort(a)` (sorted copy), `a.argsort()` /
  `argsort(a)` (an `array[i64]` of indices), matching `numpy.sort`/`argsort` (not
  `list.sort`). `axis=` (default last axis; `None` flattens) and `kind=` — the
  default unstable own introsort, or `"stable"`/`"mergesort"` (LSD radix for ints,
  mergesort for floats). NaNs sort to the end, `-0.0 == +0.0`; sorted values match
  NumPy for any kind, argsort tie-order for the stable kind. Complex is rejected
  (no ordering). Own floor only — the SIMD accelerator is a later slice (#933).
- **`random` — NumPy-compatible bit-exact PCG64 `Generator`** (#930/#931, D-0189).
  Third Phase 3 track (#512): `random.default_rng(seed)` returns a generator whose
  draws reproduce `numpy.random.default_rng(seed).<method>(...)` **value-for-value**
  (PCG64 + NumPy `SeedSequence`, verified against NumPy 2.5.4). Free functions on
  the handle (Zap's stdlib convention): `random`/`uniform`/`integers`,
  `normal`/`standard_normal`, `exponential`/`standard_exponential`,
  `gamma`/`standard_gamma`, `beta`, `poisson`, `binomial`, `choice` (int
  population; replace / p= / no-replace), `shuffle`, `permutation`. A `size=`
  keyword (int or N-D tuple) turns a scalar draw into an array. Distributions use
  NumPy's exact algorithms (ziggurat for normal/exponential — tables vendored from
  NumPy, BSD-3 —, PTRS/BTPE for poisson/binomial, Floyd for choice). Coexists with
  the module-level xoshiro `random` (D-0056), selected by a `Generator` first arg.
- **`linalg.eig` + `eigvals` → `array[complex]`** (#928-eig, D-0188). Completes
  the deferred general-matrix eigenproblem now that `array[complex]` exists:
  `eig(a)` → `(w, v)` (eigenvalues + the complex eigenvector matrix, columns =
  eigenvectors, via `dgeev`), matching `numpy.linalg.eig`. `eigvals` is migrated
  from the `list[complex]` stopgap (D-0185) to a 1-D `array[complex]`, consistent
  with `eig`'s `w` and NumPy. (Pre-1.0 signature change to `eigvals`.)
- **`import fft` — FFTs over arrays (vendored PocketFFT)** (#929, D-0187). Second
  Phase 3 track (#512): `fft`/`ifft`, `rfft`/`irfft`, `fft2`/`ifft2`,
  `fftn`/`ifftn`, and `fftfreq`/`rfftfreq`, matching `numpy.fft`, returning
  `array[complex]` (rfft a half spectrum, irfft a real array). Optional `norm=`
  ("backward"/"ortho"/"forward"). Backed by vendored PocketFFT (the NumPy/SciPy
  transform, arbitrary sizes) — the first C++ in the runtime, via a thin
  extern-"C" wrapper linked (as a native object + the C++ stdlib) only for a
  program that imports `fft`. Builds on the complex array dtype (#938).
- **Complex arrays — `array[complex]`** (#938, D-0186). A dense `complex128` array
  dtype (each element a 16-byte `(re, im)` f64 pair; `a[i]` is a `complex`
  scalar). Constructed from `complex` literals or from promoted real/int literals;
  element-wise `+`/`-`/`*`/`/` (array⊗array of equal shape, or array⊗scalar, real
  or complex), unary neg, `a.conj()` (→ complex array) and `a.abs()` (→ f64
  magnitudes), whole-array `sum`, and real⊗complex promotion all operate
  element-wise. Unblocks NumPy-shaped complex results in the numeric epic (#512) —
  `fft` (#929) and the general-matrix `linalg.eig`. First cut: complex element-wise
  ops require equal shapes (broadcasting is a follow-up), and `complex` is a value
  element / array dtype but not a dict/set key.
- **`linalg` eigensolvers / least squares / norms / pinv / matrix_power** (#928,
  D-0185). Third `linalg` slice (Phase 3 epic #512), f64: `eigvals(a)` (general,
  returning a `list[complex]`), `eigh(a)` → `(w, v)` and `eigvalsh(a)` → `w`
  (symmetric, real, ascending), `lstsq(a, b)` → `(x, residuals, rank,
  singular_values)`, `norm(a[, ord])` (default 2-norm / Frobenius; integer and
  `±math.inf` ords), `pinv(a)` (via SVD), and `matrix_power(a, p)`. Backed by
  LAPACK (`dgeev`/`dsyevd`/`dgelsd`/`dgesdd`) through the #912 seam. `eig` (whose
  eigenvectors are a complex matrix) is deferred until a complex array dtype
  exists. Eigenvector signs and the SVD least-squares solution are
  gauge-ambiguous; eigenvalues / singular values / shapes / rank are well-defined.
- **Collections of `complex`** (#928). A `complex` value element is now admitted
  in value positions — `list` elements, `dict` values, `channel` elements — stored
  as a heap `complex`, rendered `(re±imj)`, and read back as `complex` (so
  arithmetic, indexing, and iteration work). This is what lets `linalg.eigvals`
  return a `list[complex]`. `complex` as a hashed dict/set key remains a follow-up.
- **`linalg` matrix decompositions — cholesky / qr / svd** (#927, D-0184).
  Second `linalg` slice (Phase 3 epic #512), reduced form (NumPy
  `mode='reduced'` / `full_matrices=False`), f64: `linalg.cholesky(a)` → the
  lower factor `L` (`a = L @ L.T`, `a` SPD); `linalg.qr(a)` → `(Q, R)` (unpacked
  `auto q, r = linalg.qr(a)`); `linalg.svd(a)` → `(U, S, Vt)`. Backed by LAPACK
  (`dpotrf`/`dgeqrf`+`dorgqr`/`dgesdd`) through the #912 seam, same Fortran
  interface as the first slice. Q/R and U/Vt signs are gauge-ambiguous and
  provider-dependent; the singular values and shapes are well-defined. A
  non-positive-definite `cholesky`, a non-convergent `svd`, or a bad shape raises
  a catchable `ValueError`. `eig`/`eigh`/`lstsq`/`norm`/`pinv` are a later
  increment (#928).
- **`import linalg` — LAPACK-backed linear algebra** (#926, D-0183). First slice
  of the Phase 3 numeric-breadth epic (#512): `linalg.solve(a, b)`,
  `linalg.inv(a)`, `linalg.det(a)` over square numeric matrices, matching
  `numpy.linalg`. Backed by LAPACK through the #912 acceleration seam (the
  Fortran interface, so it works on both OpenBLAS and Apple Accelerate). Integer
  input promotes to `f64`; results are `f64`; a singular matrix or bad shape
  raises a catchable `ValueError`. Eigensolvers / decompositions / `lstsq` /
  `norm` are later increments (#927/#928).
- **Numeric acceleration seam — OpenBLAS / Apple Accelerate** (#912, D-0179).
  Infrastructure for the array performance epic (#914, Phase 2): a provider-
  neutral seam the matmul dispatch (#904) will consult to choose between the
  own-kernel floor and a BLAS/LAPACK accelerator. The provider is detected at
  build time (OpenBLAS on Linux via `pkg-config`, Apple Accelerate on macOS) and,
  following the pcre2/zlib pattern, linked only for a program that reaches an
  accel-eligible op; a missing provider degrades the `fast` tier to `native` with
  no link error. Knobs (provider-neutral, all tiers `auto`/`native`/`fast`):
  `ZAP_ACCEL` selects the tier, `ZAP_ACCEL_THREADS` sizes the accelerator pool
  (default: the container-aware `MAXPROCS` budget, #905). There is no build
  opt-out — the `ZAP_NO_BLAS` knob this originally shipped was dropped in #925
  (D-0182): a program that uses no accel-eligible op already links no provider,
  and `ZAP_ACCEL` is the runtime override.
- **Scope-bound arena / region allocation — leaf-only v1** (#553, D-0158). A
  `with arena(size=?, cap=?) as a:` block bump-allocates leaf (pointer-free)
  objects into pinned, non-moving GC regions and frees them all as a unit at block
  exit — never by the collector. `a.alloc(bytes, n)` yields a non-moving byte
  buffer (the FFI-pin case: a stable address for a whole C-heavy section without
  per-call `pin`); `a.new(T, …)` constructs a single leaf struct in the arena.
  `size` is an initial-reservation hint (rounded up to the 32 KB region), growth
  is automatic in region units, and `cap` is a hard byte ceiling whose overflow
  raises a catchable error (v1: a `RuntimeError` whose message names it a memory
  error — a first-class `MemoryError` type is a tracked follow-up). The arena is a
  built-in `@scoped` resource (D-0159), so a detached `a = arena()` is rejected
  (`ZAP5128`); it is **leaf-only** — a pointer-holding arena object is rejected
  (`ZAP5130`); and an arena-allocated value may not escape its block — returned,
  stored in a longer-lived slot, captured by a closure, or carried across a
  `spawn`/`scope:` boundary (`ZAP5131`, the compile-time dual of D-0151). Passing
  one to a C `extern` for the call is a permitted borrow. Coroutine-local; served
  from the GC's own region pool (the first consumer of the #714 region-tag model's
  pinned/non-moving tag). Pointerful arena objects are v2, gated on #714's
  generational write-barrier. Spec: `docs/design/arena.md`.
- **`@scoped` affine resource marker — with-bound RAII** (#876, D-0159). A struct
  marked `@scoped` is a *with-bound affine resource*: each value must be consumed
  exactly once — by a `with` head or by a move into another `@scoped` struct's
  field — and is torn down deterministically at scope exit, enforced statically.
  A `@scoped` struct must define both `__enter__` and `__exit__` (`ZAP5127`); a
  detached construction / `return` / store of a fresh `@scoped` value is rejected
  (`ZAP5128`); a `with`-bound value escaping its scope — returned, stored, or
  carried across a `spawn`/`scope:` boundary — is rejected (`ZAP5129`). Scopedness
  is *contagious*: a struct owning a `@scoped` field is itself `@scoped`, and an
  owner's teardown auto-runs each owned `@scoped` field's `__exit__` in reverse
  declaration order (Rust `Drop`-glue). Generalizes the #553 arena's with-binding
  guarantee (D-0158) and underlies composite scoped types such as `arena_dict`
  (#873). Decorator surface only — no grammar change. Spec: `docs/design/scoped.md`.
- **The C runtime is compiled at `-O2` by default on x86_64, with a
  `zap build --debug` (and `zap run --debug`) fast-iteration build at `-O0`**
  (#867, D-0157). On the default (non-LTO) object-link path the runtime
  (`zaprt.c` — the whole dict/set/string/GC machinery) was compiled at `-O0` while
  the Zap-generated program object was already optimized (#857/D-0152), so every
  hot op called into an unoptimized runtime. Optimizing it at `-O2` takes
  `dict_int` (200k int-keyed inserts+lookups) from 26.9ms to 19.0ms (now faster
  than Go's 22.5ms); the typed accessor `zap_dict_get_i64_i64` drops from ~5
  out-of-line helper calls per lookup to ~1 inlined, register-allocated call.
  `--debug` restores `-O0` for a faster build (~0.73s vs ~3s for the large runtime
  TU) — the `cargo` debug/release intuition — with identical observable behaviour.
  The `-O2` default applies on every target (it was briefly x86_64-only
  until the aarch64 coroutine crash it exposed was fixed, #869/D-0160). This is a
  plain optimization level, not LTO: the opt-in `ZAP_LTO`
  cross-module path (D-0149/D-0150) is unchanged, and `-flto` buys ≈ nothing over
  `-O2` here for ~5× the build. The compiled runtime object is cached (keyed on
  the runtime source + `-O` level + collector + backend gates + CPython profile +
  `cc` + triple, overridable with `$ZAP_RT_CACHE`), so the larger `-O2` runtime is
  compiled once and only linked thereafter rather than recompiled per program. No
  grammar or runtime-ABI change.
- **`dict` / `set` use a cache-local struct-of-arrays table with per-slot hash
  tags** (#840, D-0156). The old flat `ZapEntry[]` (32 bytes/slot) dragged a whole
  entry into cache for every probed slot, leaving `dict_int` ~0.7× Go's map on
  table mechanics alone (#837/#858). The slot array is now one buffer carved into
  parallel `tags | keys | vals | hashes` regions, so a probe scans only a dense
  1-byte tag stream (64 slots/cache line) and touches a key/val/hash only on a tag
  match. Int keys compare their word directly (no hash read); string/struct keys
  keep the full-hash gate before `memcmp`/`__eq__` (#837). A prototype of the
  alternative full-bucketed (Go `hmap`) layout was slower, so SoA was chosen on
  the numbers. Observable semantics are unchanged — insertion/iteration order
  (still unspecified), overwrite, `del`/tombstone reuse, `len`, growth thresholds,
  `@derive(Hash)`/`@derive(Eq)` struct keys (D-0047) and float-key NaN reject
  (D-0138) — a pure runtime change (`zaprt.c` + the GC trace); all dict/set
  goldens stay green, with new collision / tombstone-churn / resize / edge stress
  fixtures added.
- **The per-iteration safepoint poll is one load, not three** (#860, D-0155).
  The inlined back-edge safepoint poll (D-0144) loaded three separate `volatile`
  globals every loop iteration (`zap_gc_wanted`, `zap_collecting`,
  `zap_preempt_any`) — 90M loads on `loop_sum`'s 30M-iteration loop, the visible
  remaining per-iteration cost once #857 register-promotes the loop locals. The
  three advisory flags are now three bit lanes of one `volatile uint32_t
  zap_safepoint_flags`, so the poll is a single `load volatile i32` + compare +
  branch. Set/clear became atomic bit RMW (`__atomic_fetch_or`/`_and`, relaxed)
  so the allocator, collector and fairness monitor never clobber one another's
  lane; every runtime read site masks the relevant lane. Nothing about *when* a
  safepoint is taken changes — same placement, frequency, latency, volatile
  semantics and opaque slow path — only the flag encoding, so GC and preemption
  correctness are unchanged (all GC / `--race` / preemption goldens stay green).
- **OpenSSL / PCRE2 / zlib are linked only when the program reaches them**
  (#853, D-0154). The sibling of the libpython gate below: a compiled binary
  used to eagerly hard-link PCRE2 (`libpcre2-8`), zlib (`libz`) and OpenSSL
  (`libssl`/`libcrypto`) as `NEEDED` even when it used no regex, compression, or
  crypto/TLS/https, paying their loader cost at every start and refusing to run
  without them. The compiler now scans the lowered program for each backend's
  runtime seam and links its library only when reached; otherwise that backend's
  runtime code is compiled out (`-DZAP_NO_PCRE2` / `-DZAP_NO_ZLIB` /
  `-DZAP_NO_OPENSSL`). So regex pulls only libpcre2, zlib only libz, and
  TLS/http/OpenSSL-crypto only libssl+libcrypto — while the self-contained
  `crypto.sha*`/`md5`/`hmac_*`/CSPRNG hashes (pure C) pull no OpenSSL. Combined
  with the libpython gate, a plain `def main(): print(0)` now carries **no**
  optional-library `NEEDED` entry at all. The explicit `--portable` profile and
  the stdlib behavior are unchanged.
- **libpython is linked only when the program `import python`s** (#852, D-0153).
  A compiled binary used to hard-link `libpython3.12` as a `NEEDED` dynamic
  dependency even when it never `import python`ed, so `ld.so` mmap'd and
  relocated several MB of libpython at every process start (the dominant term in
  the Zap-vs-Go startup-floor gap) and the binary refused to run without a
  matching libpython present. The compiler now scans the module-linked import
  graph and embeds CPython — emitting the `libpython` link and its `pkg-config
  python3-embed` flags — only when `import python` is reachable; every other
  program takes the existing `-DZAP_NO_CPYTHON` catchable-error-stub path (the
  same one `--portable` and Windows use) and links no libpython, so a plain
  `print(0)` carries no `libpython` `NEEDED` entry and also builds on a host
  without `python3-dev`. The explicit `--portable` / `ZAP_PORTABLE` override and
  the `import python` interop are both unchanged. (OpenSSL/PCRE2/zlib are a
  separate eager-link issue, #853, not addressed here.)
- **Escape analysis — stack-allocate non-escaping leaf values** (#839, D-0151).
  A conservative ZIR pass lowers a `StructNew` or transient f-string whose value
  provably does not escape its function, and which is leaf / pointer-free /
  finalizer-free, to a stack allocation instead of the GC heap: a non-escaping
  all-scalar reference struct becomes an entry-hoisted `alloca`, and a transient
  f-string builds into a 64-byte inline stack buffer with a heap spill when it
  does not fit (which also folds the f-string `zap_str_concat` chain into one
  allocation). Removes the per-iteration heap allocation behind the `f"k{i}"`
  transient-key cost (the `dict_string` lookup / `fstring_only` benches) at
  near-zero GC risk — stack slots are never relocated and hold no heap pointers.
  Pointer-holding structs and finalizable values stay on the heap. Invisible to
  the language (no grammar/semantic change).
- **LTO builds strip the dead runtime — binaries ~5.7× smaller** (#841, D-0150).
  The whole C runtime (http/json/crypto/regex/…) is merged into every `ZAP_LTO`
  program so the fast paths can inline, but a single-module `opt -O2` cannot drop
  the parts a program never calls, so the binary carried the entire runtime
  (`dict_word_count` = 430 KB). The LTO link now emits `-ffunction-sections
  -fdata-sections`, links with `-Wl,--gc-sections`, and drops `-rdynamic` (which
  would anchor every symbol): the linker garbage-collects the unreachable
  runtime, taking `dict_word_count` to **76 KB**. Smaller binaries also page in
  faster at `exec` (e.g. AWS Lambda cold start). Sound by construction — it
  strips at link, never re-optimizes, so threaded codegen is unchanged; an
  IR-level `internalize`+`globaldce` prune was rejected because it miscompiles
  the concurrent runtime (false `--race` reports + hangs). `ZAP_LTO_NO_PRUNE`
  keeps the full runtime (and `-rdynamic` profiler symbol visibility). Guarded by
  `crates/driver/tests/lto.rs`.
- **`ConcurrentSet[K]` and `ConcurrentStack[T]` — lock-free concurrent set +
  stack** (#184, D-0148). `ConcurrentSet[K: Hashable]` (`new_concurrent_set`;
  `add`/`contains`/`remove`/`length`) is a membership wrapper over
  `ConcurrentMap`, inheriting its lock-free/resizable/GC-safe properties.
  `ConcurrentStack[T]` (`new_concurrent_stack`; `push`, comma-ok `pop`) is a
  lock-free Treiber stack — one atomic head, single-CAS push/pop, lean-on-GC
  reclamation. Both `@shareable` (D-0113), Experimental (D-0076), pure Zap.
- **`ConcurrentMap[K, V]` — a lock-free, resizable hash map** (#184, D-0147).
  A split-ordered hash table (Shalev & Shavit) built on `AtomicArray[T]`
  (D-0146): one lock-free linked list of entries sorted by bit-reversed hash,
  plus a bucket directory for O(1) entry; resize is lazy and lock-free (a
  bucket's sentinel is split from its parent on first use — no entry ever
  moves). Surface: `new_concurrent_map[K, V]()`, `put`, `get(k) -> (Optional[V],
  bool)`, `delete(k) -> bool`, `contains`, `get_or`, approximate `length()`.
  `K: Hashable`, `V` unconstrained (node values are immutable; updates/deletes
  shadow via a new node). `@shareable` (D-0113), Experimental (D-0076). Leans on
  the tracing moving GC (no hazard/epoch; D-0078 §4.3–4.4). v1 limits: fixed max
  bucket count; shadowed/tombstoned nodes not physically reclaimed until the map
  is unreachable; `length()` approximate; no snapshot iteration. Completes the
  concurrent-collections surface opened by #184.
- **`AtomicArray[T]` — a fixed-capacity array of atomically CAS-able slots**
  (#844, D-0146). The pointer-array primitive the field-based `Atomic[T]`
  (D-0066) could not express: `AtomicArray[T](cap)` allocates `cap` seq_cst
  slots, with `load(i)`, `store(i, v)`, `compare_and_swap(i, old, new) -> bool`,
  and `len()`. Reference elements are genuine traced GC slots — marked and
  forwarded by the moving Immix collector exactly like a `list[T]` of pointers
  (D-0078 §4.4: a stored pointer always lives in a real reference slot, never a
  packed integer), so no hazard/epoch machinery is needed. `@shareable`
  (D-0113), Experimental (D-0076). v1 element types: a reference type or
  `int64`. Unblocks the lock-free concurrent map (#184). CAS is pointer-identity.
- **`tls` per-connection client contexts — private trust roots + client
  certificates (mutual TLS)** (#560, D-0144). An `ssl`-style client context,
  mirroring Python's `ssl` module: `tls.create_default_context()` preloads the
  system trust store (verify + hostname on — the *augment* base), `tls.SSLContext()`
  starts with an empty trust store (trusts only what is loaded — the *replace*
  base), `tls.load_verify_locations(ctx, cafile[, capath])` **additively** adds CA
  trust, and `tls.load_cert_chain(ctx, certfile[, keyfile])` configures a client
  certificate + key for mutual TLS. Dial with a context via the new optional
  trailing argument `tls.connect(host, port, ctx)`; the 2-argument
  `tls.connect(host, port)` is unchanged (system roots, verified). **Each context
  owns its own `SSL_CTX`/trust store**, so concurrent dials with different private
  CAs cannot bleed trust and nothing mutates the process-global
  `SSL_CERT_FILE`/`SSL_CERT_DIR`; SNI + hostname identity are still checked against
  `host`. Bad CA/cert/key paths and mismatched key pairs raise clear, catchable
  errors with full resource cleanup. `tls` stays **Experimental**.
- **Enums conform to interfaces structurally — both tiers** (#731, D-0016
  extension). Interface conformance now covers **any type with the matching method
  set**, not structs only: an `enum` that declares every method an interface
  requires is usable as an interface value (binding, parameter, return,
  interface-typed field), and interface methods dispatch on it dynamically. A
  **tier-3** (data-carrying) enum boxes its tagged-struct pointer into the
  `{data, itable}` fat pointer and dispatches like a struct; a **tier-1**
  (unboxed-integer) enum boxes its scalar tag into a small heap cell and dispatches
  through per-method thunks. As a consequence, **methods on a tier-1 enum now lower
  and are callable directly** (`Color.Green.rank()`), which previously raised
  `error[ZAP6001]`. The tier-1 box is an immutable, pointer-free, precisely-traced
  GC leaf, rooted through the fat pointer; each widening boxes afresh, and `is` on
  an interface value remains a compile error (value type, D-0110). Mixed
  polymorphism over a struct and both enum tiers through one call site, and Display
  rendering of an enum behind an interface (ties off #707), are supported. (A
  heterogeneous interface-typed *collection* and refined-supertype dispatch remain
  separate, pre-existing interface limitations that affect structs equally.)
- **User-defined generic containers with capability bounds — closes the capability
  epic** (#811, epic #812, D-0139). A user generic type may bound a type parameter
  on a capability exactly as the built-ins do — `struct BST[K: Comparable, V]`,
  `struct HMap[K: Hashable, V]` — reusing the existing `[T: Iface]` bound syntax
  (no new surface). The bound is enforced **at instantiation** by the same
  intrinsic rule a built-in element position uses, so a user container admits
  exactly the element types a built-in one does: scalars / `str` / `bytes` /
  `float` / tier-1 enums satisfy all three capabilities; a `value struct` or tier-3
  enum satisfies `Equatable`/`Hashable` by auto-derive (#808/#809) or a declared
  dunder set, and `Comparable` only with an explicit `__cmp__` / `@derive(Ord)`; a
  reference struct never auto-derives; mutable collections and `bigint`/`complex`
  satisfy none. A non-satisfying argument is a **capability-named** compile error
  that states the blocking reason — for a value aggregate, the offending field
  (`field 'items' of type 'list[int64]' …`) — never symptom-level wording. Inside a
  bounded generic type's method body, the capability's methods (and its refined
  supertypes') resolve on a value of the bounded type parameter (static dispatch;
  a method's own same-named parameter shadows the enclosing one), and a call the
  bound does not provide is rejected at definition. *Known limitation:* calling a
  capability dunder **explicitly** (`k.__cmp__(x)`) on a parameter whose instance
  is a scalar does not lower yet (a pre-existing I#164 gap shared by bounded free
  functions); the operator surface (`<`, `==`) lowers for every instance.
- **Automatic, total, overridable `__repr__` — confirmed for the capability model**
  (#810, epic #812, D-0139). The capability model locked that `Repr` is automatic,
  total, and overridable (a separate display category, not a membership
  capability); this is already realized by the general Display protocol
  (#274/D-0124, #707): every struct / value struct / tuple / enum (tier-1 name,
  tier-3 `Variant(field=…)`) has a default **structural field-form** render —
  `TypeName(field=value, …)`, **never an address** — shared across `print()`,
  `str()`, f-strings, the REPL, and doctests with no `@derive`, and `__str__`
  falls back to `__repr__` (hand-writing either overrides). The former
  `str(struct)` / f-string rejection is already retired — `check_renderable`
  admits user struct/enum/tuple and `list`/`dict`/`set` values. This entry records
  that the D-0139 `Repr` item is satisfied and adds a plain-`value struct`
  default-repr golden to close the explicit coverage gap. *Known limitation:* a
  recursive **reference** struct that forms an actual cycle at runtime has no
  repr recursion guard yet (would recurse); a follow-up.
- **Enums work as dict keys / set members** (#809, epic #812, D-0139). A **tier-1**
  (constant) enum is int-backed, so `dict[Color, V]`, `set[Color]`, and
  `heap[Color]` (ordered by backing value) work with no annotation; its equality
  and hashing are **intrinsic** (by backing value, D-0018) and **non-overridable**
  — a hand-written `__eq__`/`__hash__` on a tier-1 enum is a compile error
  (`ZAP5126`), since you cannot merge two distinct members (`__cmp__` stays allowed
  for ordering). A **tier-3** (data-carrying) enum is a tagged value aggregate that
  **auto-derives** `Equatable`+`Hashable` iff every payload field is hashable
  (recursively; float payloads inherit the #803 key semantics), synthesized on
  demand like a tuple key; a non-hashable payload (e.g. a `list`) makes it a clean
  "not hashable" error at key use, not an ICE. Not gated on #731 (enum→interface
  value). *Follow-ups:* `heap[tier-1 enum]` lowers but aborts at runtime — a
  pre-existing defect in the integer-heap element comparator (the push reaches
  `zap_str_cmp`), surfaced by this work and left for a separate fix — so the
  `heap[Color]` bullet and custom-`__cmp__` heap reordering are deferred; `heap`
  of a tier-3 enum (needing explicit `Comparable`) and a `NaN` tier-3
  float-payload key (the indirect-hash exception-unwinding edge from #808) also
  remain open. Enum dict keys / set members — the headline — are complete.
- **Value structs and tuples auto-derive `Equatable` + `Hashable`** (#808, epic
  #812, D-0139). A `value struct` (and a tuple) now auto-derives equality and
  hashing with **no `@derive`**, so it is usable as a `dict` key / `set` member and
  with `==`/`!=` out of the box — because a value struct is copied-on-insert and
  has no identity (D-0023/D-0051), by-value equality is its only coherent meaning.
  Synthesis is **conditional**: the pair is derived iff **every field is itself
  hashable** (recursively through nested value structs, tuples, and
  `Optional`s); a non-hashable field (e.g. a `list`) simply leaves the aggregate
  non-hashable, reported at key use with a message **naming the offending field**,
  never silently. A `float`/`float64` field canonicalizes `-0.0` → `+0.0` so a
  value struct keyed on it collides those like a bare float key (#803). Override
  is **all-or-nothing**:
  hand-writing or `@derive`-ing either `__eq__` or `__hash__` suppresses the
  synthesized pair (and the existing Eq-without-Hash guard still applies).
  `Comparable`/`Ord` stays explicit, and reference structs keep identity equality
  unless they opt in. As a side effect a **float is now a hashable element** of a
  tuple or `Optional` key too (`dict[(int64, float64), V]`, `Optional[float64]`
  keys), consistent with bare `float64` keys (#800/#803).
- **Interface refinement `interface X: Y`** (#806, epic #812, D-0139). An
  interface may now **refine** one or more supertypes — `interface Hashable:
  Equatable`, `interface C: A, B` — written between the body `:` and the header
  newline. A type conforming to a refined interface must conform to every
  supertype transitively, and a generic bound `[T: Hashable]` makes the
  supertypes' methods (here `Equatable`'s `__eq__`) callable on `T` alongside the
  interface's own. The compiler-known **capability interfaces** `Equatable`,
  `Hashable`, and `Comparable` are defined with `Hashable: Equatable` and
  `Comparable: Equatable` (definitions only — they are not yet wired into the
  collection element guards, a later epic phase). Conformance failures name the
  missing supertype (so "satisfies `Hashable` but not `Equatable`" points at
  `Equatable`); refining a non-interface (`ZAP4081`), a refinement cycle
  (`ZAP4082`), and a duplicate supertype (`ZAP4083`) are rejected at the
  definition site. No change to existing single-bound behaviour for non-refined
  interfaces.
- **Capability/bounds model for collection elements — design locked** (#805, epic
  #812, D-0139; RFC #801). Records the authoritative decision (no behavior change
  yet) that a collection's element requirement — `dict`/`set` key = `Hashable`,
  `heap` element = `Comparable`, every member storing = `Equatable` — is a **bound
  on the existing D-0047 structural interfaces**, retiring the separate enumerated
  `ZAP4024`/`ZAP4027` element guards in later phases. Fixes the capability
  vocabulary as the adjectival family **`Equatable` / `Hashable` / `Comparable`**
  (with `Hashable` and `Comparable` refining `Equatable`), settling `Comparable`
  as the single total-order name (retiring "Orderable"); rules `Storable`
  compiler-internal (so `f32`/`bigint`/`complex` stay honest "not-yet-lowered"
  gaps, not type laws); locks conditional auto-derivation of `Equatable`+`Hashable`
  for value structs and tuples (explicit for reference structs and `Comparable`);
  and keeps the scope wall at container-element typing (no `Numeric`). Implementing
  PRs follow in the epic (#806 interface refinement first).
- **`float64` dict keys and set members** (#803 / #800 Phase 2, D-0138): `float`/
  `float64` is now a first-class **dict key** (`dict[float64, V]`) and **`set`
  member** (`set[float64]`), completing #800. A float key/member is canonicalised
  `-0.0 → +0.0` (so `0.0` and `-0.0` collide to one slot — Python `==` parity) and
  then hashed/compared as its IEEE bits; `NaN` is **rejected at runtime** on every
  key operation — insert, lookup, `in`, and `del` each raise a **catchable
  `ValueError`** (`"NaN cannot be used as a dict key"` / `"... as a set member"`),
  never a silent slot or an abort. With #800 Phase 1 this makes `float64` usable
  in every collection position; only `f32` collection elements stay deferred (#49)
  and bigint/complex stay rejected (`ZAP4024`).
- **`float64` collection values** (#800 Phase 1, D-0137): `float`/`float64` is now
  a first-class element in the collection *value* positions that need no hashing —
  a **dict value** (`dict[str, float64]`, `dict[int64, float64]`), a **heap**
  element (`heap[float64]`, min/max), and a **channel** element
  (`channel[float64]`) — extending `list[float]` (#569) to the remaining
  containers. Each float reuses the uniform 8-byte collection word via a bit
  reinterpret and is not GC-traced. A `heap[float64]` orders by a documented total
  order where `NaN` sorts greatest. (Float dict **keys** and **set** members
  followed in #800 Phase 2 — see above; `f32` collection elements stay deferred,
  #49.)
- **`crypto` private-key PEM builders** (#778, D-0136): `rsa_private_key_pem(n,
  e, d, p, q, dp, dq, qi)`, `p256_private_key_pem(d)`, and
  `ed25519_private_key_pem(d)` build an unencrypted PKCS#8 `BEGIN PRIVATE KEY`
  PEM from private JWK components — the symmetric counterpart to the public-key
  builders (#643). OpenSSL does all ASN.1/validation (RSA via `RSA_check_key`;
  P-256 derives the public point and runs `EC_KEY_check_key`; Ed25519 from the
  32-byte seed); malformed/inconsistent components raise a catchable
  `ValueError`. Unblocks private-JWK signing in the `jwt` library.
- **`crypto` AEAD symmetric encryption** (#772, D-0135): `aes256gcm_encrypt`/
  `aes256gcm_decrypt` and `chacha20poly1305_encrypt`/`chacha20poly1305_decrypt`
  — `(key, nonce, data, aad="") -> bytes`, over OpenSSL EVP, mirroring Python's
  `cryptography` `AESGCM`/`ChaCha20Poly1305`. Key is 32 bytes, nonce 12, and the
  16-byte tag is appended (`ciphertext || tag`). Decrypt verifies the tag and
  raises a catchable `ValueError` on any tamper/length error — it never returns
  unauthenticated plaintext. Nonce uniqueness is the caller's responsibility
  (use `crypto.random_bytes(12)`). Pinned by the NIST GCM and RFC 8439 §2.8.2
  KATs.
- **`crypto.scrypt`** (#775, D-0134): `crypto.scrypt(password, salt, n, r, p,
  dklen=64) -> bytes`, the scrypt password-based KDF (OpenSSL `EVP_PBE_scrypt`),
  mirroring Python `hashlib.scrypt`. `n` must be a power of two greater than 1
  and `r`/`p`/`dklen` positive; a bad parameter or a derivation failure raises a
  catchable `ValueError`. Pinned by the RFC 7914 §12 KATs. Closes the epic #761
  gap review (D-0134): **Argon2** stays deferred (not in OpenSSL's stable API
  across target versions, would add a dependency); symmetric **AEAD** (#772) is
  accepted for a later `M`; **X.509/TLS** (#773) and **public-key encryption /
  raw ECDH** (#774) stay out of `crypto`.
- **Unsigned integer types** (#552, D-0019 amendment). `uint8`/`uint16`/
  `uint32`/`uint64` (with short `u8`/`u16`/`u32`/`u64` spellings) and the
  pointer-width `usize` are now first-class scalar types — the prerequisite for
  the C FFI epic (#539, `@repr(c)` #542/#544), whose ABIs are saturated with
  `unsigned`/`size_t`, and for `uint8` array data. Overflow wraps (two's
  complement, matching C); they print as unsigned decimal (a `uint64` above
  `INT64_MAX` shows its true magnitude). There is **no implicit conversion
  between signed and unsigned** — a mixed arithmetic/comparison/bitwise
  operation is the new `ZAP4015` error; convert one side explicitly (`uint64(x)`
  / `int64(x)`). Implicit widening is allowed only up the fixed-width unsigned
  tower (`uint8`→`uint64`); `usize` converts only explicitly (its width is
  platform-dependent). `>>` on an unsigned value is a logical shift; `//`/`%`
  are unsigned `udiv`/`urem`; `/` is true (float) division as for signed. There
  is no unsigned literal suffix — `uintN(x)`/`usize(x)` conversions produce them,
  wrapping on out-of-range input (`uint8(-1) == 255`). `usize` is the canonical
  pointer-width name; `size_t` is only the C mapping target at the FFI boundary,
  never a Zap alias (D-0019 locks "no type aliases"). **Reserves the new type
  keywords** `uint8`/`uint16`/`uint32`/`uint64`/`u8`/`u16`/`u32`/`u64`/`usize`.
  An unsigned subscript index zero-extends and is never read as a from-the-end
  index: a small width is a plain offset, and a `uint64`/`usize` above
  `INT64_MAX` (e.g. `uintN(-1)`) raises a catchable `IndexError` rather than
  silently wrapping to `xs[-1]`, even though its bits match a signed `-1`.
- **Language correctness hardening** (epic #374, from CPython differential
  testing). Faults that were silently wrong, uncatchable, or undefined are now
  defined and catchable: `assert` raises a catchable `AssertionError` (so
  `except AssertionError` resolves); `float(s)` on a malformed string raises a
  catchable `ValueError` like `int(s)` (#741); integer `**` with a negative
  exponent raises `ValueError` instead of silently flooring to `0`; `INT64_MIN
  // -1` and `% -1` are defined wrapping-int64 results instead of a process
  abort (#742); float `/` by zero raises `ZeroDivisionError` instead of IEEE
  `inf`; and a negative shift count raises `ValueError` while a count `>= 64` is
  a defined "shifted out" value instead of LLVM poison (#740). `str`/`print`/
  f-string/JSON render a float as its shortest round-trip decimal (CPython
  `repr`) instead of 6-significant-digit `%g` (B1). `x == None` / `x != None` are
  consistent with `is None` instead of failing in lowering (B3). `len(str)` is
  the Unicode codepoint count, consistent with codepoint indexing/slicing/
  iteration, rather than the UTF-8 byte length (B6, D-0025). Augmented
  assignment to a subscript or field target (`xs[i] += v`, `d[k] += v`,
  `obj.f += v`) now compiles to an evaluate-once read-modify-write of that one
  slot — the base and a side-effecting index are evaluated exactly once, like
  CPython — instead of a `codegen error: only simple variable aug-assignment is
  supported` (#750). Float `%` is now floored (it takes the sign of the divisor,
  consistent with floored float `//` and integer `%`) instead of C's truncated
  `fmod`/`frem`, so mixed-sign float modulo matches CPython (`5.5 % -2` is
  `-0.5`) and `x % 0.0` raises a catchable `ZeroDivisionError` (#751). A
  three-argument `range(a, b, step)` now honors the sign of the step — a negative
  step counts down (`range(5, 0, -1)` is `5,4,3,2,1`) — and a zero step raises a
  catchable `ValueError` instead of looping forever; the loop condition used to
  be an unconditional `cur < stop` (#759). The conditional expression `a if cond
  else b` now evaluates **only the chosen branch** — it lowers to a real branch
  rather than an eager `select` of both operands — so the non-taken branch's side
  effects and faults never happen (`xs[0] if xs else default` returns the default
  on an empty list instead of raising) (#776). String literals now decode the
  hex and Unicode escapes `\xHH`, `\uHHHH`, and `\UHHHHHHHH` (previously kept
  verbatim with the backslash) — in a `str` they denote a Unicode codepoint
  (UTF-8), in a `bytes` literal `\xHH` is the raw byte; a surrogate or
  out-of-range codepoint, or a malformed hex escape, is a compile error (#781).
- **`except*` exception-group handling** (#605, D-0129; epic #614 D13). A `try`
  may now use `except* <type> [as NAME]` clauses to split an aggregate
  `ExceptionGroup` — the one a `scope:` raises on two or more concurrent child
  failures (D-0045) — by type. Each `except*` clause peels the sub-exceptions
  matching its type into a sub-group, binds `NAME` to that **group** (always a
  group, even for a single match), and runs its handler; **every** matching
  clause runs (unlike plain `except`, first-match-only), and the unmatched
  remainder auto-re-raises after the last clause — the single survivor **bare**
  (so a plain enclosing `except E` still catches it, honoring Zap's
  bare-for-single rule, D-0045), a fresh `ExceptionGroup` when two or more remain.
  A **bare** exception is matched as a one-element group, so `try/except E` and
  `except*` coexist. A `try` is all-`except` or all-`except*` (mixing is
  `ZAP3001`); `except*` requires a type (a bare catch-all `except*:` is
  `ZAP3001`). The `ExceptionGroup` type is retained — `except ExceptionGroup as
  eg` still catches a whole group — and now **carries its real sub-exception
  objects**, so `eg.exceptions` yields the sub-exception messages as a `list[str]`
  for inspection/iteration (sub-exceptions are kept in a stable sorted order, so
  rendering and `.exceptions` agree regardless of scheduling). `zap fmt`
  normalizes the clause to `except* E`.
- **Display protocol renders interface values** (#707, D-0124; follow-up to
  #274/#706). An interface value — a `{data, itable}` fat pointer whose concrete
  type is erased — now renders through the same one protocol as everything else,
  consistently across `print()`, `str()`, f-strings, the REPL, and doctests,
  instead of the old clean `ZAP6001` deferral: `print(s)` where
  `Shape s = Circle(r=2.0)` renders `Circle(r=2.0)`. **Mechanism:** each
  per-interface dispatch table (itable) gains one **renderer slot** past its
  method slots, holding the concrete type's renderer (the same one a direct render
  resolves — an explicit `__str__`/`__repr__`/`@derive(Repr)`, the tier-3-enum
  structural renderer, or the default field-wise form); a new `IfaceRender`
  instruction loads that slot and dispatches to it with `data` as `self`, exactly
  as interface *method* calls dispatch (D-0016) — no bespoke runtime path, no
  object-header change. The dispatch is dynamic (two concrete types behind one
  interface variable each render as themselves) and recurses into every field type
  — so a tier-1 enum, a **tier-3 data-carrying enum (through #706's renderer)**, a
  tuple, a quoted `str`, and container fields of a struct behind an interface all
  render exactly as on a concrete value; an explicit `__str__`/`__repr__` on the
  concrete type still wins. Only structs sit behind an interface today (interface
  conformance is structural over structs), so enums are rendered through the
  interface as struct fields. The recursive **cycle guard** (the other half of
  #707) remains deferred: a cyclic object graph is still not constructible through
  the supported surface, so there is nothing yet to guard.
- **Display protocol renders tier-3 data-carrying enums structurally** (#706,
  D-0124 extended to D-0046; follow-up to #274). A tier-3 enum value with no
  hand-written `__str__`/`__repr__` now renders through the same one protocol as
  everything else — consistently across `print()`, `str()`, f-strings, the REPL,
  and doctests — instead of the old clean `ZAP6001` deferral error. A
  data-carrying variant renders `EnumName.Variant(field=value, …)` with every
  payload field labelled and rendered in `repr` mode (so a nested `str`/`char`/
  `bytes` payload quotes: `Shape.Circle(r=2.0)`, `Node.Leaf(name='hi', tag='z')`),
  and a payload-free variant renders `EnumName.Variant` with no parentheses
  (`Shape.Unit`). A **recursive** enum (`enum Expr: Add(Expr l, Expr r)`) renders
  recursively through its pointer child. **Mechanism:** one tag-dispatch renderer
  synthesized per enum (memoized) — the tier-3 analogue of the struct default
  renderer, switching on the enum's `i32` tag like the tier-1 `.name` chain — so
  no new runtime support, no GC/scheduler/object-header change. Niche
  `Optional`-shaped enums render via a null test (the `Optional` payload-vs-`None`
  path is unchanged); an explicit `__str__`/`__repr__` still overrides.
  Interface-value rendering was the remaining Display gap and shipped in #707
  (above); only the recursive cycle guard stays deferred.
- **Validated asymmetric-key metadata/import + P-256 ECDSA (ES256) and Ed25519
  sign/verify in `crypto`** (#643, D-0126; builds on #105/D-0056, #628/D-0102).
  A supported, OpenSSL-backed asymmetric-key surface of free functions —
  `crypto.key_info(pem)` (returns a `KeyInfo` value struct: `kind`, `bits`,
  `curve`, `is_private`, with RSA modulus bits so RS256 consumers can enforce
  ≥ 2048), `crypto.rsa_public_key_pem`/`p256_public_key_pem`/
  `ed25519_public_key_pem` (validated public-key import from JWK components),
  `crypto.p256_sha256_sign`/`p256_sha256_verify` (ES256; **JOSE fixed-width
  64-byte `r||s`** signatures — DER is never exposed), and
  `crypto.ed25519_sign`/`ed25519_verify` (**pure Ed25519** over the original
  message, RFC 8032). Algorithm/key-family/role binding is strict: a public key
  cannot sign, a wrong curve/family/length is rejected rather than silently
  reinterpreted, encrypted keys fail deterministically without prompting, signing
  raises catchable `ValueError`, and verification is always a plain boolean. The
  JWK JSON/base64url policy stays in the non-core JWT library; only native key
  construction and cryptographic validation live in stdlib. Unblocks
  zaplang-io/jwt.
- **Constant-time byte comparison in `crypto`** (#729, D-0131; builds on
  #105/D-0056). `crypto.constant_time_eq(a, b) -> bool` reports whether two byte
  sequences (`str` or `bytes`; empty inputs valid) are equal, comparing them in
  time **independent of their byte contents** via OpenSSL `CRYPTO_memcmp`.
  Guarantee: for equal-length inputs the timing does not reveal how many leading
  bytes matched; a length difference returns `false` and the length is
  observable, but no branch is taken on byte contents (the digest length is a
  public constant in the MAC-comparison use case). This gives HMAC/MAC
  verification a vetted constant-time compare instead of a hand-rolled
  XOR-accumulate loop whose timing the compiler/CPU could undermine, unblocking a
  documented constant-time HMAC comparison in the non-core JWT library
  (zaplang-io/jwt#11).
- **`crypto` essentials: KDFs, URL-safe tokens, and the rest of SHA-2** (#762,
  #763, #764, #765; epic #761, D-0132; builds on #105/D-0056). Four primitives
  that close the most-cited gaps from the crypto gap review (Discussion #758):
  - `crypto.pbkdf2_hmac(hash_name, password, salt, iterations, dklen=0) -> bytes`
    — PBKDF2-HMAC password-based key derivation, matching Python
    `hashlib.pbkdf2_hmac` (the first sound password-storage primitive in the
    stdlib; OpenSSL `PKCS5_PBKDF2_HMAC`). `dklen == 0` is the hash's native
    digest length.
  - `crypto.hkdf(hash_name, ikm, length, salt="", info="") -> bytes` — RFC 5869
    extract-and-expand (JOSE ECDH-ES, signed/encrypted cookies, key splitting;
    OpenSSL HKDF). An empty `salt` is the RFC-mandated HashLen zero string;
    `length` is capped at `255*HashLen`.
  - `crypto.token_urlsafe(nbytes) -> str` — URL-safe random token (sessions,
    CSRF, reset links, API keys), CSPRNG bytes base64url-encoded **without
    padding**, mirroring Python `secrets.token_urlsafe`.
  - `crypto.sha384`/`crypto.sha224` (one-shot **and** streaming `_new`/`update`/
    `hexdigest`/`digest`) complete the SHA-2 family, extending the self-contained
    FIPS 180-4 hash core in `zaprt.c` (SHA-384 is truncated SHA-512, SHA-224
    truncated SHA-256; no new dependency). Unblocks the JOSE ES384/RS384/PS384
    family in the non-core JWT library.
  The KDFs accept the SHA family by name (`sha1`/`sha224`/`sha256`/`sha384`/
  `sha512`); `password`/`salt`/`ikm`/`info` accept `str` or `bytes`; an unknown
  hash name, `iterations <= 0`, a negative `dklen`, an out-of-range `length`, or
  a negative `nbytes` raise catchable `ValueError`. Goldens pin RFC 6070
  (PBKDF2-HMAC-SHA1), RFC 5869 Appendix A (HKDF), FIPS/NIST SHA-384/224 KATs, and
  the token shape/alphabet contract. **Experimental** like the rest of `crypto`.
- **`crypto` families: streaming HMAC, `randbelow`, SHA-3/BLAKE2, RSA-PSS,
  extra ECDSA curves, and hex/base64url helpers** (#766–#771; epic #761,
  D-0133; follows D-0132). The nice-to-have follow-ups that round the
  demand-shaped `crypto` surface into deliberate families:
  - **Streaming HMAC** (#766): `crypto.hmac_new(hash_name, key)` /
    `hmac_update` / `hmac_hexdigest` / `hmac_digest` — the incremental
    counterpart to the one-shot HMACs, over the self-contained HMAC core
    (pointer-free handle, non-destructive finalize).
  - **`crypto.randbelow(n) -> int`** and **`crypto.choice(seq) -> T`** (#767):
    unbiased uniform `[0, n)` from the CSPRNG (rejection-sampled), and an
    element-generic uniform pick from a `list[T]`, mirroring `secrets.randbelow`
    / `secrets.choice`. `choice` reuses `random.choice`'s element-type and typed
    element-getter path; an empty list raises a catchable `ValueError`.
  - **SHA-3 and BLAKE2** (#770): `crypto.sha3_256`/`sha3_512`/`blake2b`/
    `blake2s`, one-shot. These come from OpenSSL `EVP_Digest` (so they depend on
    OpenSSL, unlike the self-contained SHA-1/2 + MD5 core); one-shot only for now.
  - **RSA-PSS + larger PKCS#1 v1.5** (#768): `crypto.rsa_pss_sha256/384/512_sign`
    /`_verify` (JOSE PS256/384/512; salt = digest length) and
    `crypto.rsa_sha384/512_sign`/`_verify` (RS384/RS512).
  - **ECDSA P-384 / P-521** (#769): `crypto.p384_sha384_sign`/`_verify` (ES384,
    96-byte JOSE `r||s`), `crypto.p521_sha512_sign`/`_verify` (ES512, 132-byte),
    and `crypto.p384_public_key_pem`/`p521_public_key_pem`.
  - **Encoding helpers** (#771): `crypto.hex`/`unhex` and `crypto.b64url_encode`
    /`b64url_decode` (unpadded URL-safe) — thin `crypto`-namespace aliases over
    the existing `hex`/`base64` runtime, no new C.
  `str`/`bytes` are interchangeable throughout; unknown hash names and bad
  arguments raise catchable `ValueError`. Goldens pin NIST SHA-3 / BLAKE2 KATs,
  RFC 4231 HMAC via the streaming path, RS384/512 fingerprints and
  OpenSSL-produced PSS/ECDSA signatures verified for interop, JOSE widths, and
  the encoding round-trips. **Experimental** like the rest of `crypto`.
- **General value-rendering (repr/Display) protocol for user types** (#274,
  D-0124; follow-up to #252/#159, extends D-0047/D-0046/D-0018/D-0049). A user
  type with no `__str__`/`__repr__`/`@derive(Repr)` now gets an **automatic
  default field-wise rendering** `TypeName(field=value, …)` instead of a compile
  error, and the **same renderer backs `print()`, `str()`, f-strings, the REPL,
  and doctests** — closing the old asymmetry where only `print` could render a
  struct while `str(x)`/`f"{x}"` rejected it. The renderer **recurses through
  every field/element**: integers, `bool` (`True`/`False` — fixing the old
  `-1`-bitpattern bug in `@derive(Repr)`'s bool path), `float`,
  `str`/`char`/`bytes`, `complex`/`bigint`, `Optional[T]`, **nested structs**,
  **tier-1 enums** (as the qualified variant name `EnumName.VARIANT`), **tuples**
  (Python `(v0, v1)` form, one-element tuples keeping the trailing comma
  `(v0,)`), and **`list`/`dict`/`set`** in Python shapes — `[v0, v1]`,
  `{k: v}`, `{v0, v1}`, with the Python-exact empty forms `[]`, `{}`, and
  `set()`. The protocol follows Python's **`str`/`repr` distinction**: a bare
  string at the top level of `print`/`str` is **unquoted** (`hello`), while a
  string nested as a struct field or container/tuple element is **quoted**
  (`'a'`), with `bytes` as `b'…'`. A nested user-type field renders by **calling**
  that type's renderer, so a recursive type graph terminates at compile time (one
  synthesized renderer per layout); containers reuse the existing
  list-iteration + typed dict/set entry points. `@derive(Repr)` now recurses
  through all field types (dropping its old int/bool/str-only limit), and an
  explicit `__str__` (preferred) or `__repr__` still overrides the default.
  Lowering over existing string helpers plus two small added runtime helpers
  (`zap_str_repr`/`zap_bytes_repr`) — **no** GC/evacuator/scheduler/object-header
  change.
  - **Behaviour change:** `@derive(Repr)` previously rendered a `str` field
    **unquoted** (`Point(tag=a)`) and supported only int/bool/str fields; it now
    renders a `str` field **quoted** (`Point(tag='a')`, Python repr) and recurses
    through every field type. Any code depending on the old unquoted form sees
    the quoted form.
  - **Known v1 limitations:** (**`bool` collection elements render
    `True`/`False`**, and **`char` renders Python-style `'a'` in every
    position** — scalar, struct field, tuple element, and collection element /
    dict key / dict value — since #709 made `char` a distinct IR type.) The
    default renderer has no cycle guard (like a hand-written recursive
    `__repr__`); non-printable non-ASCII in a quoted string is not escaped.
    (Tier-3 data-carrying enums, originally deferred here, now render — see the
    #706 entry above; interface values now render too — see the #707 entry above.)
    Still deferred to a #274 follow-up: the recursive cycle guard (#707), latent
    until a cycle is constructible. No object-identity (`<T @ 0x…>`) form is
    introduced.
- **`char` is a distinct IR type — fixes `char`/`int32` render conflation**
  (#709, D-0125; completes D-0124). `char` previously shared the IR type
  `Ty::I32` with `int32`, so the value layer could not tell them apart: a `char`
  in a collection rendered as its decimal codepoint (`list[char]` → `[97, 98]`),
  and — symmetrically — an `int32` *scalar* or *struct field* rendered as a
  *character* through `str()`/f-strings. `char` is now its own IR type
  (`Ty::Char`), physically the same `i32` codepoint with byte-identical
  arithmetic / comparison / coercion / hashing / codegen / GC, distinguished
  only so the Display protocol renders it correctly: a `char` renders
  Python-style (`'a'`) in **every** position — scalar, struct field, tuple
  element, list/set element, and dict key **and** value — while an `int32`
  renders as a **decimal** everywhere. `char` arises from `s[i]`, `chr()` /
  `char()`, and string iteration (there is no `char` literal). `print(c)` of a
  `char` now shows the character (e.g. `print(s[0])` → `H`) rather than its
  codepoint. **Invariants held:** `char` as a dict key / set element hashes and
  compares byte-identically (the D-0122 key path, `_i64` entry points); `char`
  arithmetic/comparison/coercion and all `int32` behaviour are unchanged except
  the rendering fix.
- **Tuples are hashable — usable as dict keys and set elements** (#680, D-0122;
  refines D-0049/D-0047). A tuple of hashable elements is now a valid dict key
  and set element with **structural** hash/equality (CPython parity):
  `{(1, 2): 7}`, `dict[(int64, str), int64]` key operations, and the set literal
  `{(1, 2)}` all work, including **nested tuples** `((1, 2), 3)` and tuples of
  `str`/`bytes`/`bool`/`char`/`enum`/hashable-struct elements. A tuple already
  lowers as an anonymous value-struct aggregate and value-struct keys already use
  the function-pointer key path, so the compiler **synthesizes** the tuple's
  structural `__hash__`/`__eq__` over its element layout (the same machinery
  `@derive(Hash, Eq)` uses), generated once per layout and reused — **no** GC,
  Immix, object-header, or C-runtime change. A tuple with an **unhashable**
  element (a `float`, a nested `list`/`dict`/`set`, or a struct lacking
  `__hash__`/`__eq__`) is rejected at compile time with a stable coded diagnostic
  (**ZAP6001**), never an internal compiler error. Previously every one of these
  forms **panicked the compiler** (ICE in `key_fn_args`, a tuple's interned
  struct id having no name entry). (The typed empty set constructor
  `set[(int64, int64)]()` and `Optional[T]` keys — flagged here as follow-ups —
  are now closed by D-0123, below.)
- **Composite-element collection constructors, and `Optional[T]` as a dict key /
  set element** (#703, #704, D-0123; closes the two D-0122 follow-ups). Two
  completeness items, fixed together — both sema/lowering, reusing the key-fn
  path, with **no** GC/Immix/object-header/C-runtime change and no grammar
  change. (A) The typed empty **collection constructors** `set[T]()` /
  `channel[T]()` / `heap[T]()` now accept any valid element type expression, not
  just a bare name: `set[(int64, int64)]()` (and nested-tuple / `(int64, str)`
  elements) work, consistent with the literal `{(1, 2)}` and `dict[(..), ..]`
  keys; `set[list[int64]]()` is still the clean unhashable reject, and
  `heap[(..)]()` / `channel[(..)]()` remain clean rejects (a heap is ordered, a
  channel stores uniform words) rather than the old misleading "expects an
  element type name". (B) **`Optional[T]`** (for hashable `T`) is now hashable
  and usable as a dict key / set element with **structural** hash/equality
  (CPython parity): `dict[Optional[int64], str]` with both a value key and a
  `None` key works — including the bare `None` literal in key position
  (`d[None]`, `None in d`, `s.add(None)`) — `None` hashing to a sentinel and
  comparing equal only to another `None`, a present value delegating to `T`.
  Tagged and niche Optional layouts and nested payloads (`Optional[(int, int)]`)
  are handled; an `Optional` of an unhashable `T` (e.g. `Optional[float]`) is a
  clean `ZAP6001` reject, never an ICE. Previously an Optional key rejected with
  `ZAP6001 "Phase 1 slice"`.
- **`spawn` of methods and first-class function values** (#475, D-0118; epic
  #469). `spawn` now accepts three callable forms, closing the gap where the
  grammar and SPEC admitted method/closure spawns but lowering rejected them:
  (1) a **named function** (`spawn worker(ch)`), (2) a **user-struct method
  call** (`spawn server.handle(conn)` — the receiver is captured as the first
  argument), and (3) a **first-class function value** (`spawn f(x)` where `f` is
  a variable, field, or expression of `fn(...)->...` type: a bound lambda, a
  closure, or a function value, lowered through a generated per-signature thunk
  that performs the indirect call). The receiver, arguments, and closure are
  captured **eagerly in the parent** (D-0034); a value-struct receiver/argument
  is copied so it outlives the frame, and a reference/closure capture is a GC
  pointer traced through the spawn environment. All forms are **positional-only**
  (no keyword, spread, or default filling), and every new form composes with the
  existing `scope:` join, cancellation, `finally`/`with` cleanup, failure
  propagation, and `scope(timeout=…)` (D-0094) — a `ScopeTimeout` pending report
  now names a method as `Struct.method` and a function value by its callee. A
  bare lambda *literal* operand (`spawn (lambda: ...)()`) stays a compile error
  (**ZAP5076**): bind it to a name first. Keyword/spread arguments, an arity
  mismatch, and a non-callable or non-struct-method operand are also ZAP5076.
- **Bare `raise` (re-raise) in an `except` handler** (#657, D-0116; Python
  parity D-0007). A bare `raise` — no operand — inside a handler now re-raises
  the exception currently being handled, **preserving its type and
  value/identity** (it re-throws the very object the handler caught, through the
  same `zap_raise` unwinding entry a bound `raise <obj>` uses, so a re-raised
  `ValueError` is still caught by an enclosing `except ValueError`). The
  innermost active exception is re-raised, so a bare `raise` in a nested handler
  re-raises that nested handler's exception. Previously this was rejected at
  lowering with the generic `ZAP6001` umbrella. Where there is **no active
  exception** — a bare `raise` in a `try` body, an `else`/`finally` not handling
  an exception, at top level, or in a function merely *called* from a handler —
  Zap rejects it at **compile time** with a dedicated diagnostic **ZAP6002**
  rather than deferring to Python's runtime `RuntimeError`; Zap tracks the
  active exception lexically and per function, so these cases are statically
  provable and it does not implement Python's dynamic, cross-call-frame re-raise
  in v1. Full traceback fidelity across the re-raise rides on the green-stack
  unwinder (I#475) and is a follow-up; type and value are preserved today. The
  grammar was unchanged (it already admitted a bare `raise`); this was a
  lowering gap.
- **`@cache` built-in decorator — memoization over module-level state** (#666,
  D-0115; closes the language work of epic #661, supersedes the D-0109 `@cache`
  deferral). `@cache` on a free function memoizes it by the typed argument tuple,
  generating **ordinary, `zap expand`-visible, type-checked Zap over a
  module-level dict** — never a hidden compiler store. Expansion (before sema, in
  the same pass as user `before`/`after`/`wrap`, so it stacks bottom-up)
  synthesizes a `@derive(Hash, Eq)` key-struct (the argument tuple, as a named
  struct — a bare tuple dict key ICEs, #680), a `@shareable` store struct holding
  a `Mutex` and the memo `dict` (so the shared mutable store does not trip the
  #664 ZAP5125 lint), an immortal module global, and a wrapper that returns a hit
  or computes-and-stores a miss. The miss is computed **outside** the lock, so a
  recursive `@cache` function cannot self-deadlock; the lock guards only the dict,
  like `functools.lru_cache`. v1 is unbounded for the process lifetime (a
  documented memory cost). The key must be **value-hashable** — an integer,
  `bool`, or `str` in v1; a **reference type** (a `struct`/`enum` or a
  collection) is a **compile error (ZAP5056)**, not silently keyed by identity
  (which would miss on equal-but-distinct arguments and give no benefit). An
  un-memoizable signature — a non-value-hashable parameter (reference,
  `float`/`bytes`, tuple, …), a variadic/`**kwargs`, zero-parameter, generic, or
  no-return function, a method, or any `@cache` argument — is a stable
  **ZAP5056** error (never an ICE). The
  sema `@cache` arm no longer rejects with ZAP5055 (that was the deferral); it now
  only catches misapplication to a non-function target.
- **Runtime data-race detector surface: `--race`** — the *dynamic* backstop for
  the light concurrency model (#665, D-0114; locked-design point 6 of epic #661,
  complementing the static sharing lint from #664). A new **`--race`** flag
  (alias **`-race`**) on `run`/`build`/`ir`/`test` enables the runtime data-race
  detector: a **test-time** diagnostic, off by default, that never changes what
  the language accepts. D-0114 settles the design — a **Zap-native happens-before
  / vector-clock** detector rather than LLVM/Clang ThreadSanitizer (which assumes
  pthreads and `malloc`, not Zap's user-space coroutine scheduler and GC heap) —
  and scopes it to the ZAP5125 set (a mutable, non-`@shareable` module global), so
  an `Atomic`/`Mutex`/`@shareable`-guarded version is clean. The feature is being
  delivered in slices: earlier work landed the design decision, the flag plumbed
  end-to-end, and the racy-vs-clean fixture pair (`tests/race/`) as the detector's
  walled-garden spec. **Slice 1 (#677) now lands the access instrumentation:**
  behind `--race`, AST→ZIR lowering emits a `__zap_race_read` / `__zap_race_write`
  hook at exactly the ZAP5125 set (a mutable, non-`@shareable` module global —
  scalar *or* reference; not a `const`, a `@shareable` cell, a shadowing local, or
  the module-init pre-pass), calling runtime **no-op stubs** (`zaprace.inc.c`) for
  now. With `--race` **off**, lowering emits nothing and the output is
  byte-identical to before, so default builds and every golden are unaffected; a
  `--race` build differs only by the inert calls. **Slice 2 (#678) now makes the
  detector live:** a **Zap-native happens-before / vector-clock engine**
  (`zaprace.inc.c`) replaces the stubs. Each coroutine carries a vector clock,
  each `Mutex` a release/acquire clock, and each instrumented global shadow state
  (per-coroutine write/read clocks); happens-before edges are taken from **spawn**
  (parent → child) and **`Mutex` lock/unlock**, with `Atomic` clean by exemption.
  A conflicting access (write–write or read–write) with no ordering edge is
  reported — naming the global and both accesses' source spans — and the process
  exits non-zero (66); the verdict is schedule-independent, so the report is a
  stable golden. All engine state is serialized under one detector lock (obvious
  correctness over speed; safe under `MAXPROCS>1`). `tests/race/` gains a
  read/write and a write/write racy variant, and all six fixtures are CI-gated
  goldens under both collectors (`racy_*` report a race on `counter`; `clean_*`
  run clean and print their exact total). **Slice 3 (#679) now widens the
  detector:** happens-before edges are added for **channels** (a send → the
  matching receive, for both an unbuffered/rendezvous and a buffered hand-off),
  **`WaitGroup`** (every `done()` → a `wait()` that returns), and **`Once`** (the
  winner's `once_end` → every other caller's `once_begin` return) — all wired in
  the runtime, so a non-`--race` build stays byte-identical. The single-lock
  engine is validated under **`ZAP_MAXPROCS>1`** (true parallelism) across the
  whole fixture set (a second CI golden), and the race report now also names each
  racing access's **coroutine function**. `tests/race/` gains `clean_chan_*`,
  `clean_waitgroup`, `clean_once`, and `racy_chan` (a soundness guard that a
  channel does not fabricate an edge between two coroutines racing on a global),
  plus a host-safe guard that `zapc ir --race` actually emits a hook (tripwire
  for a dropped-flag regression). **Slice 4 (#684) now extends the detector to
  shared heap objects:** behind `--race`, lowering emits the access hooks at
  user-source **`struct` field** and **`list` element** load/store sites too, so a
  race on a shared heap object — two coroutines mutating the same list element or
  struct field with no synchronization — is reported with a source location and
  exits non-zero, while a `Mutex`- or `concurrent`-collection-guarded version is
  clean. Heap shadow state is keyed on the object's **stable header identity** (a
  field/element index off the header pointer), not the relocatable element
  address, so it survives precise-Immix evacuation (#120); a `zap_race_on_move`
  evacuator hook is the general relocation path and keeps the design
  collector-agnostic (Boehm never moves). The happens-before engine and single
  lock are unchanged — this slice only widens *what* is instrumented. New
  `tests/race/` fixtures (`racy_heap_list`, `racy_heap_struct`, `clean_heap_mutex`,
  `clean_heap_concurrent`, and `clean_heap_evac` — a shadowed object kept live
  across an evacuating GC) run under both collectors and `ZAP_MAXPROCS>1`. The
  **main/native thread's own accesses** stay untracked (a main-vs-coroutine race
  is missed; races between spawned coroutines are caught); **dict/set element** and
  **interface/boxed-payload** heap coverage and full multi-frame stack traces (the
  I#475 green-stack unwinder) remain follow-ups.
- **Concurrency-safety surface: `@shareable` + sharing lint** — the advisory
  surface for the light concurrency model (#664, D-0113; locked-design points
  4–5 of epic #661, building on the mutable globals from #662). `@shareable` is a
  no-argument marker on a `struct` asserting — as a *trusted, unverified* claim —
  that the type is safe under concurrent shared access; it is reflectable via
  `reflect_has(T, "shareable")`, and the built-in `Atomic`/`Mutex`/`WaitGroup`/
  `Once`/`Counter`/`Queue` types carry it implicitly under one uniform rule (no
  hardcoded allowlist in the lint). The static **sharing lint** raises the
  non-fatal warning **`ZAP5125`** at each read/write of a **mutable** module
  global whose type is not `@shareable`; a `const` global never warns, and a
  mutable global of a `@shareable` (or built-in shareable) type is silent. A
  per-site **`# noqa`** (or `# noqa: ZAP5125`) comment suppresses one site. It is
  advisory — the program stays legal — never a dialect. A new
  **`--warnings-as-errors`** flag (alias **`-Werror`**) on `run`/`build`/`ir`
  makes any surviving warning fatal for CI; off by default.
- **Precise-Immix static roots + write barrier for module globals** (#663,
  D-0112; epic #661). Module-global pointer slots are now correct under the
  **precise Immix** collector, not only conservative Boehm. Every pointer slot is
  registered in the precise collector's static root table, which it walks at each
  GC and processes **move-aware** — marking the referent and rewriting the slot
  in place when the referent is evacuated — so a structure held only via a module
  global is never collected and never left with a stale pointer after relocation.
  Reassigning a **mutable** module-global pointer (`=`, `+=`, chained, tuple-leaf)
  now emits a `zap_gc_write_barrier` on the slot; an immutable reference `const`
  and the one-time initializer store emit none. The barrier is a linkable runtime
  no-op today (the stop-the-world collector re-scans every root each cycle) and is
  the reserved record point for a future generational/incremental mode. Boehm
  behavior is unchanged (the barrier and root registration are exported no-ops;
  the data segment is scanned conservatively).
- **Module-level mutable globals** — persistent, reassignable state at module
  scope (#662, D-0112; Phase 2 of the module-level-persistent-state epic #661,
  building on the `const` form from #658). A `T NAME = expr` (or
  `auto NAME = expr`) at module top level — scalars and reference/heap types
  alike — is evaluated **once before `main`** in the same import-topological +
  source order as `const`, is a module member reachable across modules as
  `module.NAME`, and may then be **reassigned** (`=`, `+=`) and **mutated**
  (container contents) from any function, persisting for the process lifetime.
  There is no `global` keyword: a bare assignment to a name that resolves to a
  module binding reassigns it in place (static lexical scoping, D-0021/D-0090).
  A reference-typed mutable global is a **permanent GC root** (its data-segment
  slot address is registered, so the collector keeps whatever heap object it
  currently holds live — including after reassignment or growth — under both the
  conservative Boehm and precise Immix collectors). Concurrency is the light
  Go/Python model of #661 (unsynchronized, never implicitly locked); the static
  sharing lint and the `@shareable` marker now ship (#664, above), and the
  precise-Immix static roots and write barrier landed in #663 (above), while a
  runtime `-race` detector is later work. A module-level tuple-destructuring
  declaration stays rejected
  (**ZAP3018**); a `const` module binding stays immutable (**ZAP3017**).
- **Module-level `const`** — persistent, immutable state at module scope (#658,
  D-0112; Phase 1 of the module-level-persistent-state epic #661). A
  `const T NAME = expr` (or `const auto NAME = expr`) at module top level, for
  scalars and reference/heap types (`const list[int64] XS = [...]`,
  `const dict[str, int64] TABLE = {...}`), is evaluated **once before `main`** in
  import-topological + source order (reusing the acyclic module graph, D-0081),
  is a module member reachable across modules as `module.NAME`, and is a
  permanent GC root when reference-typed. It is immutable: reassignment is a
  compile error (**ZAP3017**) — which also closes a latent gap by enforcing
  `const` immutability for **local** `const`s. A module-level *mutable* binding
  is reserved for #658 Phase 2 and is rejected with a dedicated **ZAP3018**
  (pointing at the planned support) rather than the blanket top-level-statement
  error. The broader design — mutable module state, a static concurrency-sharing
  lint, and the `@shareable` marker — is epic #661.
- **`as` sub-pattern capture in `match`** — `case <pattern> as name:` (#603,
  D-0111; CPython grammar-parity epic #614, D11). It matches the inner pattern
  and binds `name` to the *whole* matched value, typed as the scrutinee for that
  arm. The inner pattern still destructures, so nested captures bind alongside
  the `as` name (`case [x, y] as pair:` binds `pair`, `x`, `y`;
  `case Point(x=0) as origin:` binds `origin`), and the `as` wraps the entire
  or-pattern (`case 1 | 2 | 3 as n:`). The capture is in scope in the arm body
  and its guard (`case [x, y] as pair if len(pair) == 2:`). `name` must be a
  single plain identifier — not `_`, not dotted — rejected otherwise with the
  dedicated **`ZAP2021`**. Matches CPython's `as`-pattern surface.
- Built-in **`@deprecated`** decorator (#472, D-0109, D-0036). A function or
  method marked `@deprecated` (optionally `@deprecated("use X")`) generates no
  code but raises a non-fatal **use-site warning** (`ZAP5124`) at every call
  site — the mechanism for retiring a Stable surface with notice before removal
  (STABILITY §5). Sema warnings are now surfaced by the build pipeline at a new
  `warning[ZAPnnnn]` severity (non-fatal), which also surfaces the pre-existing
  `Eq`-without-`Hash` dict/set-key warning (D-0047) at the CLI for the first
  time. With this, the v1 built-in decorator set is complete: `@derive(...)`,
  `@default`, `@validate`, `@range`, `@deprecated`.
- Identity operators `is` / `is not` (#611, D-0110, epic #614 D18). `a is b`
  tests **reference identity** — same allocation — distinct from `==` (value /
  `__eq__` equality): two distinct reference structs with equal fields are
  `==`-equal but not `is`-equal. `x is None` / `x is not None` is the
  empty-variant / null check, consistent with `== None` and `match case None`,
  and works for both `Optional[T]` layouts and plain reference structs. `is`
  reserves a new keyword (as in Python) and, like the other comparison
  operators (and unlike `not in`), participates in Python-style comparison
  chaining (`a is b == c`). Operands must be reference types (a plain `struct`,
  a `list`/`dict`/`set`/`heap`, a `channel`, or `Optional[T]`); `is` on a value
  type or scalar is a compile error (ZAP4073), as is `is None` on a never-None
  value (ZAP4074), each pointing the user at `==` — Zap does not define `is` as
  `==` on values (see `PYTHON_DIFFERENCES.md`).
- Generator expressions: `(elem for CLAUSES)` is a lazy `Iterator`, not a
  materialized collection — it yields each element on demand (no intermediate
  list) and can be consumed once. It uses the comprehension clause grammar
  (multi-`for`/`if`), its loop variables do not leak into the enclosing scope,
  and as the sole argument of a call it needs no parentheses of its own
  (`sum(x*x for x in range(5))`; `f((x for x in xs), y)` with other arguments).
  It desugars to an anonymous generator function reusing the `yield` state
  machine, so it integrates with `for`/`sum`/etc. through the one iteration
  protocol. `sum(...)` now also accepts any iterable (generator, genexpr, list),
  not only numeric arrays (#596, D-0107, epic #614 D4).
- User-defined **behavioral decorators**, `before`/`after` form (#652 of epic
  #651, D-0108, D-0036). A `decorator` may declare `before(ctx)` and/or
  `after(ctx, result)` hooks; applying it to a free function generates — at
  compile time, before type-checking, visible via `zap expand` — a wrapper with
  the decorated function's **exact signature preserved** (automatic `@wraps`)
  that runs `before`, calls the original, runs `after` on the return value, and
  returns it. `ctx.name` is the decorated function's name; decorators stack
  bottom-up; decorator arguments (`@tag("x")`) wire into the generated code.
  Ill-formed uses are stable diagnostics (ZAP5049–ZAP5053);
  behavioral decorators on non-function targets report ZAP5050.
- User-defined **behavioral decorators**, general `wrap(call)` form (#653 of epic
  #651, D-0108, D-0036). A `decorator` may declare a `wrap(call)` hook whose body
  is a nested `def inner(*args): … return inner`; applying it generates — at
  compile time, visible via `zap expand` — a wrapper with the decorated
  function's **exact signature** in which the inner body is inlined and
  `call(*args)` becomes a typed call of the renamed original forwarding the
  decorated function's parameters. `*args` is a compile-time forwarding template,
  **not** a runtime varargs value (so it may appear only as `call(*args)`;
  reading it, using `call` as a value, mixing `wrap` with `before`/`after`, or
  omitting `return inner` are ZAP5052/ZAP5054). A declared-return wrapper whose
  body is not provably return-terminating (e.g. `retry`) gets an implicit
  `raise RuntimeError(...)` fall-through guard. `wrap` stacks with other
  decorators bottom-up. (An `args`-keyed `memoize`/`@cache` is not expressible by
  `wrap`: it needs persistent cross-call state, a separate capability.)
- Transparent type aliases: `type Name = <type>`, plus the generic form
  `type Name[T] = <type>` (#606, D-0105). An alias is not a new nominal type — it
  resolves to its target with the same identity, so an alias and the spelled-out
  type are interchangeable in signatures and collections (`list[Row]`,
  `dict[str, Row]`). Generic aliases are expanded during monomorphization
  alongside the existing generics (`Pair[int64]` → `(int64, int64)`). `type` is a
  soft keyword recognized only at item start, so it stays a usable identifier
  elsewhere. A cyclic alias (`type A = B; type B = A`) is rejected (`ZAP4090`).
- Positional-only parameters via a bare `/` separator: parameters before `/`
  may only be supplied positionally, never by name (the mirror of the keyword-only
  `*` separator). `/` appears at most once and must precede any `*`; passing a
  positional-only parameter by name is `ZAP4034`, a misplaced `/` is `ZAP2019`.
  Enforced front-end only — no IR/codegen change (#602, D-0104, epic #614 D10).
- Walrus assignment-expression `(name := expr)`: evaluates `expr` once, binds
  `name` by inference in the lexically enclosing scope, and yields the value, so
  the name outlives the construct — usable in `if`/`while` conditions and
  comprehension `if` filters (`if (n := len(xs)) > 10:`, `[y for x in xs if
  (y := f(x)) > 0]`; a comprehension target binds in the enclosing scope per PEP
  572). It is parenthesized-only and deliberately not a declaration shorthand: a
  bare `a := 10` statement is rejected (`ZAP2020`, steering to `auto a = 10`)
  (#600, D-0106, epic #614 D8).

- Array shape mismatches raise `ValueError` before SIMD kernels run; the
  Experimental array contract records supported dtypes, construction,
  arithmetic and contiguous views. Unsupported array constructors and native
  floating-point collection slots have semantic diagnostics (#476).

- **N-dimensional numeric arrays — static-rank shape + multi-axis indexing**
  (#500, D-0164, epic #499). `array[T]` now carries a static rank (`ndim`) in
  its type: a nested rectangular list literal builds a shaped array
  (`array[f64]([[1, 2], [3, 4]])` → shape `(2, 2)`; ragged literals are a
  compile error). A full index `m[i, j]` is a scalar get/set (incl. `+=`); a
  partial index `m[i]` is a rank-reduced **view** that aliases the parent.
  `a.ndim`/`a.shape`/`a.size` expose the shape (`len(a)` is the first axis);
  element-wise `+`/`-`/`*` and scalar broadcast require equal rank and preserve
  it, and `sum(a)` reduces over every element. N-D/strided slicing and whole-row
  stores remain follow-ups (#502/#511).

- **Element-wise array broadcasting** (#501, D-0165, epic #499). `+`/`-`/`*` on
  two arrays now broadcast with NumPy semantics: shapes right-align, a size-1 or
  missing (lower-rank) axis stretches, and the result takes the larger rank and
  the larger aligned dim (`matrix + row_vector`, `matrix + col_vector`, etc.).
  Shapes that cannot broadcast raise a catchable `ValueError`. Equal shapes keep
  the flat SIMD kernel; the broadcast path is a strided codegen kernel (inner-axis
  SIMD for it is a perf follow-up).

- **Full numeric array dtype matrix** (#503, #890, D-0166, epic #499). `array[T]`
  now supports floats `f32`/`f64`, signed `i8`/`i16`/`i32`/`i64`, unsigned
  `u8`/`u16`/`u32`/`u64`, and `bool`. Mixed-dtype element-wise ops promote by
  NumPy NEP-50 (a float operand forces the widest float — an int never bumps
  `f32`→`f64`; same-signedness integers take the wider; mixed signed/unsigned
  take the signed type that holds both, `u64`-with-signed → `f64`). Each integer
  dtype wraps at its own width; element access crosses as `int64`/`float64`.

- **Array constructors** (#504, D-0167, epic #499): `zeros[T](shape)`,
  `ones[T](shape)`, `full[T](shape, value)` (shape is an int for 1-D or a tuple
  literal for N-D), `arange[T](start, stop[, step])` (half-open; a zero step
  raises `ValueError`), and `linspace[T](start, stop, num)` (`num` samples, both
  ends inclusive). All accept the full dtype matrix.

- **Boolean-mask & fancy (integer-array) indexing + `where`** (#510, D-0175,
  epic #499): element-wise comparisons (`a > 3`, `a == b`) build `array[bool]`
  masks, combined with `&` `|` `^` `~`; `a[mask]` and `a[idx]` gather a fresh
  **copy**, `a[mask] = …` / `a[idx] = …` scatter in place. Multiple index arrays
  and mixed `a[1:3, idx]` broadcast and follow NumPy's transpose rule.
  `where(cond, x, y)` selects element-wise (scalars allowed); `where(cond)` is
  nonzero. An array in a boolean context (`if a:`, `and`/`or`, chained
  `lo < a < hi`) and out-of-bounds indices raise a catchable
  `ValueError`/`IndexError`. Matches NumPy; completes the #499 array feature set.
  No new syntax; no array-ABI change.

- **Array shape ops** (#511, D-0174, epic #499): `a.reshape(d…)` (one `-1`
  inferred) and `a.transpose()` / `a.T` are **views**; `a.flatten()` is a 1-D
  **copy**; `concatenate([…], axis=)` and `stack([…], axis=)` build new arrays
  (concat keeps the rank, stack adds one). A size/shape/axis fault raises a
  catchable `ValueError`. Methods + `.T` attribute + two builtins; no new syntax.

- **Matrix multiply `@` / `dot`** (#509, D-0172, PEP 465, epic #499): the infix
  `@` operator (and in-place `@=`) and the `dot(a, b)` function do matrix
  multiplication on 1-D and 2-D numeric arrays — 1-D·1-D is a scalar dot product,
  2-D·2-D a matrix product, and a mixed 1-D/2-D operand a vector. Result dtype
  follows NEP-50; a shape mismatch raises `ValueError`. `@` desugars to the
  `__matmul__` / `__imatmul__` operator dunders (D-0047), so a user struct can
  define it too; it is a type error on non-array scalars/`list`/`dict`. Batched
  (≥3-D) matmul is not yet supported. The #509 kernel is a correct *scalar*
  baseline; the performance direction — Zap auto-dispatches between an own
  blocked+SIMD kernel and a BLAS hand-off (both linked; "the language optimizes
  for you"), with BLAS pinned to `MAXPROCS` by default (overridable) — is locked
  in **D-0173** and tracked by #904 (benchmarks) / discussion #906 (RFC).

- **Strided array views** (#502, D-0171, epic #499): stepped/reversed 1-D slices
  (`a[::2]`, `a[::-1]`), N-D axis-0 windows (`m[lo:hi]`, rank-preserving), and a
  sliced axis inside a multi-axis index (`m[:, j]`, `m[lo:hi, k]`, `m[i, ::2]`)
  are now **views** that alias the parent buffer. The array header gains per-axis
  `strides` (NULL = contiguous); arithmetic over a strided operand transparently
  compacts it to a contiguous copy first. Assigning *through* a sliced index (a
  strided-view store) is not yet supported.

- **Array reductions + axis** (#507, D-0170, epic #499): `a.sum()`, `a.min()`,
  `a.max()`, `a.mean()`, `a.prod()` as array methods, each with an optional
  `axis=`. Full reductions keep the dtype (`mean` is a float); `axis=k` collapses
  one axis to a rank-(n-1) array (on a 1-D array, the scalar reduction). A
  negative axis is normalized; an out-of-range axis raises `ValueError`. Empty
  `sum`/`prod`/`mean` are `0`/`1`/`nan`; empty `min`/`max` raise `ValueError`.

- **Array division + non-commutative scalar-on-left** (#506, D-0169, epic #499):
  `/` now works element-wise on numeric arrays as NumPy **true division** — the
  result is always a float, so an all-integer `/` lifts to `f64`
  (`array[i64] / 2 → f64`) while a float operand keeps its width
  (`array[f32] / 2 → f32`). A zero divisor yields IEEE `±inf`/`nan` and does not
  raise (unlike scalar `/`). Scalar-on-the-left now lowers for every operator:
  the non-commutative `scalar - a` and `scalar / a` keep left-operand order.
  Floor division `//` and `%` over arrays remain unsupported.

- **Element-wise math over arrays** (#505, D-0168, epic #499): `math.sqrt`,
  `math.exp`, `math.log`, `math.sin`, `math.cos`, `math.tan`, and `math.fabs`
  now map over a numeric array (not just a scalar), returning a new float array
  of the same shape — `f32` stays `f32`, every other dtype promotes to `f64`.
  Lowers to a vectorized unary SIMD kernel over LLVM math intrinsics.

- `scope(timeout=<ms>)` deadlines (integer milliseconds, no unit suffix): on
  expiry the scope cancels and awaits its children through the shared channel-aware
  cancellation path (preserving `finally`/`with` cleanup), then raises the new
  `ScopeTimeout` exception to the caller. `ScopeTimeout` reports the deadline and
  every coroutine still outstanding at it (by name and park reason), never a sample.
  `timeout`, `on_error`, and `cancel_on` are orthogonal; `grace` still bounds an
  uncooperative drain. Nested joins park their coroutine (#475, D-0094).

- Scope cleanup cancels and awaits children on return/break/continue; unsupported
  spawn call forms now report `ZAP5076` during semantic checking (#475). The
  concurrency contract documents supported scope options without a timeout API.

- Structural `match` lowering for tuples and lists with rest captures, recursive
  enum/struct payload tests and bindings, and guard fallthrough (#474).

- **Language.** Type-first declarations and `const` (D-0003); scalars and
  conversions, including arbitrary-precision `bigint` and native `complex`
  arithmetic (D-0019); `str`/`bytes` with interpolation, codepoint indexing/slicing/
  iteration, comparison, substring `in`, the core method set
  (`upper`/`lower`/`strip`/`split`/`join`/`find`/`index`/`replace`/
  `startswith`/`endswith`/`contains`/`encode`) and `ord`/`chr`/`char`/`str`/
  `int` conversions (#284);
  `list`/`dict`/tuples/`set` with value/reference semantics; structs, methods
  and `value struct` (D-0051); interfaces; enums — tier-1 values with
  canonical `.name` and source-order iteration, plus tier-3 sum types
  (D-0018/D-0046); operators with overloading and `@derive(Eq, Ord, Hash, Repr)`;
  control flow including `match` and the iteration protocol (D-0048);
  functions, lambdas, generators, default/keyword/variadic args, comprehensions
  and slicing; first-class function values and closures (D-0067); typed built-in
  exceptions with source-order `except` dispatch and subclass matching; `with`/
  context managers (D-0069); modules, imports and visibility; regex
  (D-0010); decorators and annotations (D-0036); generics with bounds (D-0064);
  coroutines, channels, `select`, `scope:` and `spawn detached`
  (D-0031/0044/0045); sync primitives and `Atomic[T]` (D-0032/0066);
  `Optional[T]` (D-0065); numeric arrays / SIMD with dtype promotion (D-0011);
  C-style bitfields (D-0068); Python interop; `@derive(Json/Yaml/Csv)`; and
  `when target.*` compile-time conditional compilation (D-0079, Experimental).
- **Standard library.** `io`, `fs`, `os`, `sys`, `process`, `math`, `random`,
  `time`, `datetime` (incl. `strftime` / 2-arg `format` custom date formatting,
  #286); `collections` extras (`deque`, `bisect`, `oset`), `sync`,
  `json`, `logging`, `argparse`; the `signal`/`gc`/`runtime` APIs; and the
  Experimental `crypto`, `net`, `http`, `tls`, `zlib`, `gzip`, `yaml`,
  `xml` — a core DOM parser + deterministic serializer for the AWS rest-xml /
  query protocols (D-0085, #351);
  migration-only `threading`, and `concurrent` lock-free `Counter` + MPSC
  `Queue[T]` (D-0078).
- **Runtime & GC.** Boehm and precise moving-Immix collectors with finalizers
  and evacuation (D-0009); the coroutine scheduler with preemption; the
  netpoller (epoll / IOCP); signal-triggered preemption and runtime diagnostics.
- **Tooling.** The `zap` CLI (`run`, `build`, `test`, `fmt`, `new`, `init`,
  `add`, `remove`, `zenv`, `explain`, `doc`, `version`, `help`); `zap fmt`
  canonical formatter (D-0037); doctests via `zap test --doc` (D-0074); the
  `ZAPnnnn` diagnostic scheme with `zap explain` (D-0071); the LSP server and
  VS Code extension; the in-process-JIT REPL (D-0073); the web playground
  (D-0075); the MCP server; and the package manager with `zenv`, MVS resolver,
  lockfile, checksum DB and read-only registry index (D-0052/D-0027).
- **Platform.** Linux x86-64 and Windows x86-64 (tier-1); macOS x86-64
  (tier-2, CI runner pending); aarch64-Linux and macOS arm64 (experimental).
  See the ratified matrix in STABILITY §7.3.
- **Process & docs.** `SPEC.md`, `docs/GRAMMAR.ebnf`, the `DECISIONS.md` log,
  `docs/STABILITY.md` versioning & stability policy (D-0070/D-0071) with the
  D-0076 1.0 spec-freeze, and this changelog plus the release process
  (`docs/RELEASING.md`, I#207).

### Changed

- **Dict/set string-key hash is now wyhash, seeded per process** (#1064).
  The string-key hash (and the `@derive(Hash)` / value-struct string-field hash)
  moved from byte-at-a-time FNV-1a to **wyhash** (vendored public-domain scalar
  final v3; portable x86_64/aarch64, no SIMD/CPU-dispatch, so standalone and not
  under #139/#947). Collision quality is unchanged (statistically identical on a
  1M-key study); throughput is far higher on the 4-32B identifier / JSON-field
  keys dicts see most (FNV's serial multiply/xor chain was ~3-5x slower at 16B
  and up to ~31x at 1KB). The in-table cached-hash design (#837) and the byte
  compare are unchanged — only the hash function. The hash is now **seeded** from
  OS entropy, captured once at process startup and inherited across `fork`,
  closing the former unseeded hash-flooding exposure and making str hashes differ
  across independent processes (Python-like). `ZAPHASHSEED=<uint>` pins a fixed
  seed for reproducible runs (à la `PYTHONHASHSEED`); unset keeps a random seed.
  `@derive(Hash)` field mixing (`hash_combine`) also moved to wyhash-style mixing.
  **Consequence:** `dict`/`set` iteration order is unspecified and (for str/bytes
  keys) now varies across processes — a map guarantees no order, matching Go /
  Rust `HashMap` / Java `HashMap` rather than Python's insertion-ordered `dict`
  (decided against insertion order, #1066 / D-0235). So `print`/`repr`/`str` of a
  str-keyed `dict`/`set` is not order-stable across runs; sort the keys, or use
  the insertion-ordered `oset` (#983), for deterministic output. The fork/exec/
  multiprocessing seed-domain semantics are recorded in `DECISIONS.md`.
- **`DECISIONS.md` consistency pass: stale/amended decisions marked in place**
  (docs-only). Every decision whose stated ruling was later reversed or superseded
  now carries a `⚠️`/`⛔` status banner pointing at the governing decision, and a new
  **"Amendments & supersessions index"** table near the top gives the whole override
  map at a glance. Banners were added to D-0064 (point X / override #3 — the
  built-in-collection re-skin was declined by the I#170 update in the same entry),
  D-0120 (the "benign residual window" reasoning superseded by D-0128), D-0137 (the
  Phase-2 float-key ruling landed as reject-`NaN` in D-0138, not the canonicalize-`NaN`
  it tentatively recommended), and D-0185 (`eigvals` → `array[complex]` and `eig`
  implemented by D-0188). The pass also synced one drifted classification: D-0076's
  summary still listed `set` as Experimental, but `set` graduated to Stable (#608/#609)
  and `docs/STABILITY.md` §4.4 already records it as Stable — D-0076 is corrected to
  match. No decision substance changed by this pass (the `set` graduation itself
  landed earlier under #608/#609).
- **Matrix multiply auto-dispatches between the own kernel and BLAS** (#904,
  D-0181, sharpening D-0173). `a @ b` now picks the fastest kernel for the
  `(dtype, size, CPU budget)`: the own blocked+SIMD floor (#913) by default, or a
  `cblas_{d,s}gemm` hand-off for large float products when a BLAS provider is
  linked (#912). Overridable with `ZAP_ACCEL` (`auto` / `native` / `fast`); the
  BLAS pool is pinned to the container-aware `MAXPROCS` (#905), set by
  `ZAP_ACCEL_THREADS`, never the library default. Integer products always use the
  exact own kernel (BLAS routes ints through f64). The dispatch is a performance
  choice — a large float product via BLAS matches the own kernel within
  floating-point tolerance (BLAS reassociates), as NumPy's BLAS-backed `@` does.
  Completes Phase 2 of the array performance epic (#914). The BLAS floor
  (`~n≥64`) is hardcoded and tunable, not an API promise.
- **The matrix-multiply floor kernel is vectorized (blocked + SIMD)** (#913,
  D-0180). `@` / `dot` (#509/D-0172) ran a scalar triple loop that read each
  element through a per-element dtype switch and walked B down a column; it now
  materializes the operands into contiguous accumulator-typed buffers and runs
  the cache-friendly `ikj` order whose innermost loop is a vectorized contiguous
  SAXPY. This is the own-kernel FLOOR for the array performance epic (#914) — the
  kernel the matmul dispatch (#904) picks for small / integer / no-BLAS cases;
  simple and portable, tuning deferred (#909). Results are bit-identical to the
  scalar kernel for every dtype and shape (per-cell contraction order preserved;
  no fp reassociation).
- **The broadcast element-wise kernel is vectorized** (#896, D-0178). Element-wise
  `+`/`-`/`*`/`/` on arrays of unequal-but-compatible shapes (`m + row`, `m + col`,
  outer products, N-D, mixed dtype) ran a per-element scalar loop that decoded each
  operand's offset with a runtime call per element; the equal-shape path was
  already SIMD. The broadcast path now walks the result one inner row at a time
  (one offset call per row) and vectorizes the innermost axis — a contiguous
  operand is vector-loaded, a stretched one is splat across the lanes — matching
  the equal-shape kernel. Phase 1 of the array performance epic (#914), the
  broadcast half (sibling of #911). Pure codegen change; results unchanged.
- **Array reductions are vectorized (multiple accumulators)** (#911, D-0177).
  `sum`/`min`/`max`/`mean`/`prod` — whole-array and `axis=` (#507/D-0170) — ran a
  scalar accumulator loop with a single, latency-bound dependency chain. They now
  run an eight-lane multi-accumulator body plus a scalar tail, which the compiler
  packs into SIMD, targeting the ~4–8× that a bandwidth-bound reduction leaves on
  the table (#909). Phase 1 of the array performance epic (#914); the FLOOR
  kernel stays simple, portable C (no intrinsics, tuning deferred). Behaviour is
  unchanged: integer reductions are bit-identical at any size, every `axis=`
  reduction preserves its per-element accumulation order (bit-identical for all
  dtypes), and only a floating-point whole-array or last-axis `sum`/`prod`/`mean`
  may differ from a strict left-to-right fold within IEEE-754 reassociation
  tolerance. Accumulator widths are unchanged (int sum → int64, float → double).
- **Codegen runs the LLVM middle-end `-O2` pipeline before object emission —
  loop locals are register-promoted** (#857, D-0152). `zapc` handed its IR
  straight to the backend (`TargetMachine::write_to_file`, `llc`-equivalent),
  which runs instruction selection / register allocation but **not** the IR
  transform passes (`mem2reg`/SROA, instcombine, GVN, LICM, …). So every local
  stayed in its `alloca` stack slot and a tight loop reloaded/stored its
  induction variable and accumulator to memory every iteration — a GC-free
  integer loop ran ~6× slower than Go. The normal (non-LTO) native build now
  runs the new-pass-manager `default<O2>` pipeline (`Module::run_passes`) on the
  program module before emitting the object, so scalar loop/temporary locals are
  promoted to SSA registers and the hot loop stops touching the stack. This is
  the single broadest compute lever — it helps every function with loop locals,
  not one benchmark. `$ZAP_OPT_LEVEL` (`0`/`1`/`2`/`3`/`s`/`z`) tunes the level;
  `$ZAP_NO_OPT` restores the pre-#857 unoptimized emission for bisection. No
  double-opt with LTO: the default path optimizes its native object here, the
  `ZAP_LTO` path optimizes its merged bitcode module with `opt -O2` later
  (D-0149/D-0150) — the same `-O2` over generated code on both paths. GC safety
  (precise moving Immix, D-0144) is preserved: the shadow-frame `alloca` escapes
  via `*zap_shadow_head = &frame` so its root stores survive, and the back-edge
  safepoint poll's **volatile** flag loads cannot be hoisted, deleted, or let the
  loop be removed — only GC-meaningless scalars move to registers. The
  `tight_loop`/`fib` perf benches and the full GC / `--race` / preemption golden
  suites gate it.
- **Runtime fast paths can inline into generated code via LTO** (#841, D-0149).
  The C runtime was compiled to its own object and linked against the program
  object, so at the program's optimize step the hot runtime helpers
  (`zap_dict_get_str_i64`, `zap_str_concat`, `zap_i64_to_str`, …) were opaque
  external symbols the inliner never saw — every `d[k]` paid an out-of-line call
  (#837, #568). A new **`ZAP_LTO` build flag** instead emits the program as LLVM
  bitcode, compiles the runtime to bitcode, **merges the two into one module with
  `llvm-link`**, strips the per-function target/FP attributes that would block
  cross-function inlining, and optimizes that module with `opt -O2` before `clang`
  codegens + links it — so LLVM's cross-module inliner pulls those fast paths into
  the generated hot loops (everything stays on LLVM 18, no version skew). The
  runtime bitcode is **cached** (compiled once per source/collector/clang/triple
  and reused across builds) so an LTO build does not recompile the whole runtime
  per program. The hot
  runtime ops are **split into a small `always_inline` fast path + a `noinline`
  slow path** (e.g. `zap_dict_get` inlines a first-probe identity check and
  tail-calls the out-of-line probe) so there is something small enough for the
  cost model to inline into a loop; this also speeds the ordinary object-link
  build. Records the language decision that **Zap has no `inline` keyword**:
  inlining is purely the optimizer's job (`-O2` on `def`s, this LTO runtime
  boundary, and codegen open-coding #842 later), never a source annotation. The
  flag is **off by default** (unset ⇒ the unchanged object-link build); a
  toolchain image / CI opts in with `ZAP_LTO=1` (`ZAP_LTO_CC=clang-18`).
  Correctness is preserved under whole-program LTO: `zap_shadow_head_addr` keeps
  `noinline` (coroutine-migration GC safety, I#223/#568), the GC-frame +
  safepoint discipline (D-0144) is unchanged, and the runtime bitcode is
  compiled with **`-fexceptions`** so its throwing functions (`zap_raise`,
  `zap_scope_exit`, the `except*` group machinery) are not blanket-marked
  `nounwind` — without it, `opt -O2` over the merged module trusts that
  attribute, rewrites the program's `invoke`s to the runtime into plain `call`s,
  deletes the landing pads, and any caught Zap exception unwinds past every
  handler to `std::terminate` (an LTO-only miscompile; the object-link path
  never merges the modules). `crates/driver/tests/lto.rs` asserts the hot `d[k]`
  fast path inlines while the `noinline` helper stays a call; CI re-runs a small
  representative golden slice (dict / coroutine / concurrency / `except*`) under
  `ZAP_LTO=1` on both collectors, while the full corpus runs under the default
  object-link build. The cheapest, broadest lever of the gap-to-Go
  set (#837/#839/#840/#841/#842); codegen open-coding (#842) sequences after this
  and the dict-layout change (#840).
- **String-keyed `dict` and string allocation made ~2× faster** (#837, D-0145).
  After #568/#835 fixed `fib`/loops, a string-keyed `dict` (build + look up 200k
  `str → int`, keys `f"k{i}"`) was the one microbenchmark still ~2× slower than
  CPython. Three ranked changes close the gap, none touching the hash table
  itself (int-keyed dict already beats CPython): (1) **each dict entry now caches
  its key's 64-bit hash**, so `get`/`set`/`del` gate the `memcmp`/`__eq__` on a
  cheap hash-word match and `resize` rehashes from the stored hash instead of
  recomputing FNV for every live key on each of ~18 grows (helps string, tuple
  and `@derive(Hash)` struct keys too); (2) **a `str` is now a single GC object** —
  header and bytes are contiguous (a flexible array member) rather than a header
  plus a separate char buffer — halving both the allocation count and the live-set
  tracing cost (the string ABI change; the string descriptor is now ATOMIC and the
  collector may relocate a string, relocation-transparent); and (3) **string
  literals are interned** — each distinct literal lowers to one never-freed
  constant-global `ZapStr` reused at every use instead of re-allocating per use, so
  the constant prefix of an f-string key costs no allocations. Interning is
  transparent (`str` is a value type with no observable identity — `is` on `str`
  is a compile error — so `==` and dict/set keying, which are by value, are
  unchanged). Codepoint semantics, immutability, `bytes`↔`str`, JSON, equality and
  hashing are all preserved. `crates/driver/tests/perf.rs` now reports the
  `dict_string` / `dict_int` / `fstring_only` within-run split each CI run.
- **Calling-convention / GC overhead removed from GC-free code** (#568, D-0144).
  An external language review found the default calling convention taxed even
  integer-only code: every call set up a GC shadow frame and a non-inlinable
  `zap_safepoint` ran at the top of **every** basic block (three times per `fib`
  call), so GC-free `fib(38)` ran ~1.70 s vs C's 0.16 s. Under the precise
  collector (gc-immix) codegen now (1) **skips the shadow frame entirely for
  provably-GC-free functions** — conservatively: a frame is kept whenever a
  managed reference could appear on any path, so roots are never dropped — and (2)
  emits the GC/preemption safepoint as an **inlined flag check** (`volatile` loads
  of `zap_gc_wanted | zap_collecting | zap_preempt_any`, branching to the
  out-of-line `zap_safepoint` only when set) placed **only at function entry and
  loop headers**, not at every block. The hot path of a GC-free call now carries
  no frame, no safepoint call, and no thread-local read, while stop-the-world
  liveness and async preemption are preserved (every call chain polls at a
  callee's entry; every loop polls on its back-edge). A new monitor-maintained
  global `zap_preempt_any` lets the inlined poll observe a pending fairness
  preemption without an unsafe `cur_m` read. Functions that hold GC references are
  unchanged (frame + root tracking retained); Boehm is unaffected. A standing
  perf-bench harness (`crates/driver/tests/perf.rs`: `fib`, a tight GC-free loop,
  a leaf-call loop, and a dict+string workload) now runs under CI, gating on
  correctness and lenient machine-independent floors and recording wall-clock as a
  trend in the run summary — the baseline for the GC Immix++ epic (#714).
- **Collection element checks are capability/representation-driven** (#807, epic
  #812, D-0139). The hand-maintained per-container element guards fold into the
  capability model: a container's element/key/value position carries a semantic
  bound (`dict`/`set` key = `Hashable`, `heap` element = `Comparable`,
  `list`/`array`/`channel` + `dict` value = none), and every type admitted today
  satisfies it (`f64` included), so what actually gates admission is
  representation readiness. `f32`/`float32` as a collection element is now
  diagnosed as an honest **representation-readiness gap** — *"'f32'/'float32' is
  not supported as a collection element yet (only 'f64' is); use 'array[f32]' for
  dense f32 data"* (`ZAP4027`, retired from its old "floating-point collection
  elements are unsupported" enumerated-float wording) — rather than a type law;
  `bigint`/`complex` stay rejected unchanged (`ZAP4024`). No behaviour change for
  any currently-accepted shape (all #800/#803 `f64` cases still type-check); the
  enumerated float arms are gone in favour of the uniform bound/representation
  walk.
- **The three aarch64 concurrency stress goldens run on every arch again**
  (#698, D-0121). `immix_evac_coro_stress`, `concurrent_queue_mpsc_coro_stress`
  and `concurrent_queue_mpsc_thread_stress` were quarantined on aarch64 via
  `.skip_arch` sidecars (PR #445) solely because they intermittently **hung** on
  the parked #223 scheduler deadlock. That deadlock is fixed (PR #694, D-0117),
  so the sidecars are deleted and the goldens are no longer skipped on aarch64.
  CI runs each once through the normal harness with **no** `GC_FREE_SPACE_DIVISOR`
  pressure knob, at which point all three are clean; the divisor-only OOM that
  `concurrent_queue_mpsc_coro_stress` could hit is now a clean abort, not a
  SIGSEGV (#697/#699, D-0119), and CI never sets that knob. No other test was
  weakened, quarantined, or skipped.
- Built-in decorators `@cache` and `@inject` are out of the v1 set (#472,
  D-0109). **`@cache` is deferred** — it needs module-level persistent state,
  not yet a language feature (tracked in #658/#661; the built-in in #666).
  **`@inject` is declined for core** — dependency injection is a framework
  concern, provided by reflection-driven `Depends(...)` adapters (D-0089/D-0092),
  not a core decorator. Both names stay reserved and are rejected with a
  dedicated diagnostic (`ZAP5055`) — for `@inject`, a redirect to `Depends(...)`
  — instead of being advertised and then failing at lowering.

### Deprecated

- _Nothing yet._

### Removed

- _Nothing yet._

### Fixed

- **`len()` on a `bytes` element read back from a collection** (#1074, D-0241).
  A `bytes` value stored in a `list`/`dict`/`set` and read back — via indexing
  (`rows[0]`), iteration (`for row in rows`), a dict value, or a set member — now
  reports its **byte** length, matching a direct `bytes` binding; it previously
  reported the UTF-8 **codepoint** count (`len(bytes([195, 169, 0, 255, 128]))`
  from a list element gave `4`, not `5`). The IR lowering had collapsed a `bytes`
  collection element into the `str` pointer kind, so read-back lost the `bytes`
  identity and took the `str` codepoint-length path; a dedicated `Elem::Bytes`
  element kind now carries `bytes` through to read-back (byte-identical storage,
  GC, and key hashing to `str` — only the read-back type and `len`/index/slice/
  Display semantics differ). Unblocks the Mandelbrot `list[bytes]` benchmark.
  Distinguishing `bytes` from `str` also realigned several module handle types
  the IR had lowered as a bare `str` pointer though sema types them `bytes` — the
  `net`/`tls` socket handles, the `http` response/request handle, `io.reader`,
  the `sync` primitives, the `sys` standard streams, and the `process` subprocess
  reads — so a handle is now storable in a `bytes`-typed collection and a
  subprocess read reports its byte length (same pointer word; no runtime change).
- **Collection constructors with a type-parameter element** (#1013). `list[T]()`
  / `dict[K, V]()` / `set[T]()` (and `heap`/`channel`) inside a **generic body**
  now monomorphise to the concrete element type instead of reaching codegen as a
  bare `T` (*type 'T' not supported*); the monomorphiser now substitutes a
  collection constructor's type-argument subscript, as it already did for type
  annotations. Completes the generic-body half of #1004.
- **Sliced assignment `xs[lo:hi:step] = ys`** (#1005, D-0207). A slice
  assignment target — grammatical, and the single-element `xs[i] = v` already
  worked — no longer fails at lowering. A step-1 slice splices (replace / grow /
  shrink / insert, `xs[:] = ys` replaces all); an extended slice assigns
  element-wise and raises `ValueError` on a length mismatch. `list` targets with
  a `list` right-hand side (a general-iterable RHS is a follow-up).
- **`list[T]()` / `dict[K, V]()` empty constructors** (#1004). The construction
  forms the `type_args` grammar note advertised now work, as synonyms for the
  `[]` / `{}` empty literals (parity with `set[T]()`); previously only `set[T]()`
  had a constructor and `list[int64]()` / `dict[str, int64]()` were rejected with
  *unknown name 'list'/'dict'*. Zero-arg only — a populated collection still uses
  a `[...]` / `{...}` literal. (A type-parameter element in a generic body,
  `list[T]()`, remains a follow-up, shared with `set[T]()`.)
- **Tuple-typed declarations now parse** (#1003, D-0206). A statement-level
  `(int64, str) t = (1, "a")` — a `tuple_type` in leading declaration position,
  which the grammar always allowed and which already worked as a parameter,
  return, or alias type — no longer fails to parse (it was mistaken for a
  parenthesized destructuring target). Destructuring (`(a, b) = t`) and grouped
  expressions are unchanged.
- **`MAXPROCS` is now container-aware** (#905, D-0176). When `MAXPROCS` is unset,
  the default worker-M count clamps the online-core count DOWN to the cgroup CFS
  CPU quota (`min(online, affinity, ceil(cfs_quota/period))`), so a Zap service
  under a Kubernetes `resources.limits.cpu` quota no longer over-threads its
  scheduler to the node's core count (the cause of GC-coordination overhead and
  CFS-throttle latency spikes). Readers are file-based (cgroup v2 `cpu.max`, v1
  `cpu.cfs_quota_us`/`cpu.cfs_period_us`, affinity via `/proc/self/status`), so
  the portable and Windows builds are unaffected. An explicit `MAXPROCS=` still
  overrides. New `ZAP_CPU_MAX` diagnostic/testing seam overrides the detected
  cgroup-v2 quota. Foundation (Phase 0) of the performance & acceleration epic
  #914 — the single CPU budget a future BLAS hand-off is pinned to.

- **gc-boehm: a coroutine preempted inside `gc.collect()` (or another libgc call)
  deadlocked the program** (#888, D-0162). The async-preemption handler may switch a
  coroutine away at any instruction unless it is in a no-preempt window. Allocation
  was always inside one, but `gc.collect()` (`GC_gcollect`, which holds the bdwgc
  allocator lock for the whole collection), finalizer registration, heap statistics,
  the raw `zap_alloc`, the scheduler's infrastructure allocations and thread
  create/join/detach were not: a coroutine preempted while holding the lock left the
  next coroutine on the same OS thread to block on a mutex its own thread owned, and
  every worker piled up behind it (`gc_switch_alloc_stress` hung ~7% of runs). Every
  such libgc entry point now lives in a guarded no-preempt layer, and a source test
  forbids raw calls outside it. New golden `gc_collect_preempt_stress`.

- **gc-boehm: a coroutine preempted between publishing its state and the swap was
  lost** (#889, D-0162). `g_bootstrap`, `copark` and `cosched` store `g->state`
  (`G_DEAD` / `G_PARKED` / `G_RUNNABLE`) and then swap; `cosched`/`copark` cleared the
  no-preempt depth before the swap and `g_bootstrap` never raised it, so a preemption in
  that microseconds-wide span rewrote the state, and the resumed sequence swapped out
  with `G_RUNNING` — which the scheduler has no branch for: an exiting coroutine was
  never reclaimed (hang at join) and a parking one never had its channel mutex released
  nor was woken. The span is now a no-preempt window cleared by the scheduler after
  the swap. New testing knob `ZAP_PREEMPT_SLICE_US` (POSIX; shortens the preemption
  slice) and golden `coroutine_preempt_window_stress`.

- **aarch64: a thread-local read after a coroutine parked used a stale thread
  pointer — the no-preempt bookkeeping hit the wrong coroutine, and a gc-immix
  collection could wait forever** (#891, D-0163; found with the aarch64 re-run in
  #223). At `-O2` the compiler keeps a thread-local's address in a callee-saved
  register that `swapcontext` restores unchanged, so after a park (`chan_block`'s
  `zap_np_lock/unlock`, `zap_safepoint`'s `zap_self`) the access touched the thread the
  coroutine had left. `cur_m`, `zap_self` and `zap_shadow_head` are now reached only
  through `noinline` accessors that recompute the thread pointer on every use, a source
  test forbids a new bare runtime `__thread`, and the gc-boehm preemption handler only
  switches a coroutine when the interrupted instruction is in the program's own text
  (not inside libgc/libc). The collect-loop stress on aarch64 goes from 105/120 clean to
  150/150.

- **gc-boehm: a stop-the-world landing during a coroutine context switch crashed
  the collector** (#885, D-0161). The scheduler moved Boehm's per-thread stack end
  to the coroutine's stack top *before* the `swapcontext` that moves `sp`, and back
  only *after* swapping out, so a collection catching a worker in that gap scanned
  `[native sp, green stack top)` — a multi-MB range over unmapped memory — and a
  Boehm mark thread died with a bare SIGSEGV (~80% of runs of a program that
  switches constantly; ~1 in 1000-3000 for a mild one; every architecture and
  `-O` level; gc-immix unaffected). The stack end is now never moved; instead a
  `GC_set_sp_corrector` hook maps a thread captured while running on a coroutine's
  stack to an empty range at scan time, when the world is stopped (the stack is
  still scanned as heap through its `G`). The per-switch `GC_set_stackbottom` calls
  are gone. New golden `coroutine_switch_gc_stress` plus source-contract tests.

- **aarch64 `-O2` runtime: a coroutine that parked and finished on a different
  worker thread crashed (SIGSEGV / stack smashing)** (#869, D-0160). `g_bootstrap`
  re-read the `cur_m` thread-local after the coroutine body; on aarch64 at `-O2`
  the compiler keeps the thread-local's address in a callee-saved register that
  `swapcontext` restores unchanged, so the "re-read" returned the *old* thread's
  scheduler and the coroutine swapped into a scheduler stack another thread was
  running on. The resuming M is now recorded in the coroutine (`G.run_m`, set by
  `switch_to_g`) and `g_bootstrap` uses that. With it fixed, the `-O2` runtime
  default (D-0157) now applies on aarch64 too. x86_64 executables were not
  affected. New golden `coroutine_park_migrate_exit` plus source-contract tests.

- **Sema rejected a conformer at an interface-typed collection element**
  (#831, D-0016). Type-checking admitted the `struct`/`enum → interface`
  coercion only at the top level, so `list[Shape] xs = [Tri()]` and
  `dict[int, Shape] d = {1: Tri()}` failed with `error[ZAP4001]` at the binding —
  a single conformer keeps its concrete element type (`list[Tri]`), which
  `coercible`/`assignable` did not lift into `list[Shape]`. Only a *heterogeneous*
  literal happened to type-check, because its distinct element types joined to
  `Unknown`. Element-wise interface coercion is now admitted at collection VALUE
  positions — a `list`/`array` element and a `dict` **value** — wherever
  collection covariance already applies, by the same structural conformance check
  (including transitive refined supertypes, D-0139) used at the top level, and it
  nests (`list[list[Shape]]`). The matching IR boxing (#829/#832) was already in
  place, so admitted literals, bindings, assignments, and returns now work
  end-to-end. **Keys stay exact**: a `dict` key and a `set` member are hash
  positions and an interface value is unhashable, so a conformer there is still
  rejected. The fix also closes a latent hazard: a literal of two distinct
  **non-conformers** (`[Bad(), Other()]`) previously joined to `Unknown`, slipped
  sema, and crashed lowering (`'Bad__sides' not implemented`); its elements are
  now verified against the declared interface, so it is a clean `ZAP4001` at the
  binding.
- **Concrete values could not be stored into an interface-typed collection
  element** (#829, I#84 follow-up, D-0016). A `list[Iface]` element / `dict[K,
  Iface]` value is a single uniform word, so storing a conformer there raised
  `error[ZAP6001]` at IR lowering — the element path checked representation
  equality against the interface's fat-struct instead of coercing the value into
  the `{data, itable}` fat pointer, and the stack-inline fat pointer would dangle
  once stored. The list-literal, `append`, and `dict`-value element paths now
  route a conformer through the same `IfaceMake` boxing used for bindings,
  parameters, returns, and fields, and then **heap-box** the fat pointer so the
  stored word is a stable, precisely-traced pointer (its `data` word is followed,
  its static-global `itable` word skipped as a non-heap pointer). This works for
  struct conformers and for **both enum tiers** (#731): a tier-3 enum boxes its
  tagged-struct pointer, a tier-1 enum its scalar-tag cell. Reading an element
  back dispatches dynamically through the itable. (The *sema* admission of such
  an element — element-wise interface coercion at collection value positions — is
  the companion fix #831, above.)
- **A refined-supertype method could not be dispatched on an interface value**
  (#830, D-0139/#806). With `interface Ranked: Named`, calling the inherited
  `name()` on a `Ranked`-typed value raised `error[ZAP6001]: interface 'Ranked'
  has no method 'name'` at lowering, even though conformance across the refinement
  is accepted — `lower_iface_call` searched only the bound interface's own method
  list. An interface's dispatch table now folds in its **transitive refined
  supertype** methods: own methods first (declaration order), then each
  supertype's effective methods in declaration order, each name once. This single
  list is the source of truth for both the itable layout (codegen builds slot *k*
  from it by name → `Concrete__name`) and dynamic dispatch (the call resolves its
  slot by searching it), so an inherited method lands on the slot the itable laid
  out, and the slot order is stable across conformers. Works for struct, tier-3,
  and tier-1 enum conformers (the tier-1 box emits a thunk per enum method, so the
  inherited slot resolves too).
- **`scope(timeout=…)` force-exited the whole process (with `grace`) or hung
  forever (without) when a child would not drain** (#825, D-0142; cross-refs
  D-0094/D-0045/D-0044 and the memory model D-0141/#826). A deadline whose child
  never reached a cancellation point — a tight compute loop with no safepoint, or a
  blocking FFI/syscall — never delivered the `ScopeTimeout` the contract promises:
  with `grace=<ms>` the runtime reused the signal-shutdown hard-exit timer and
  `_exit(1)`'d the entire process (one faulty endpoint taking down every concurrent
  healthy request); with no `grace` the join blocked indefinitely. The two
  conflated timer semantics are now split. A per-scope `timeout` deadline cancels
  cooperatively and then **severs** a still-live child — detaches it to leaked
  `spawn detached` accounting (never force-unwound or freed, mid-FFI-safe), surfaces
  it on stderr and in the `coroutine_dump`, and raises a catchable `ScopeTimeout` to
  the caller — so the process keeps running. A bare `scope(timeout=T)` uses an
  implicit grace of 0 (sever immediately); `grace=G` only widens the cooperative
  drain window before the sever. Hard process `_exit` is now reserved for
  signal-driven shutdown (`scope(cancel_on=…, grace=…)`), whose backstop is
  unchanged. A severed orphan has no happens-before join edge to the caller, so
  reading its partial state is a bounded data race caught by `--race` (D-0141).

- **`heap[T]` of a tier-1 enum aborted at runtime on the first `push`** (#818;
  surfaced by #809, epic #812, D-0139). A tier-1 (constant) enum element is an
  `i64` discriminant, but `heap` construction classified it into the `str`/pointer
  comparator kind (only `Elem::I64` selected the integer comparator; `Elem::Enum`
  fell through to the `str` arm), so the first `push` routed the enum word into
  `zap_str_cmp` and crashed — `dict[Color, V]` and `set[Color]` were unaffected.
  `heap[Color]` now selects the `i64`-word comparator and orders by backing value;
  push/pop/peek (min and max) run correctly. This realizes the capability-model
  promise that a tier-1 enum is `Comparable` and `heap[Color]` works out of the box
  (D-0018 / D-0057).
- **Explicit capability-dunder call on a scalar-bound generic parameter aborted at
  lowering** (#820; surfaced by #811, epic #812, D-0139). Calling a capability
  dunder by name — `k.__cmp__(x)`, `k.__eq__(x)`, `k.__hash__()` — on a value of a
  type parameter bounded on `Comparable`/`Equatable`/`Hashable` failed with
  `ZAP6001: method call on a non-struct value` whenever the parameter was
  monomorphized to a scalar / `char` / tier-1 enum / `float` / `str` / `bytes`
  (a pre-existing I#164 gap that also affected bounded free functions — only user
  types carrying the actual method symbol lowered). The dunder now lowers to the
  same primitive the operator surface (`<`, `==`) and the dict/set key path already
  emit (three-way `zap_str_cmp` / integer compare / `FCmp`; `zap_i64_hash` /
  `zap_str_hash` / the #803 float key word), so the method and operator surfaces
  agree for every type a capability admits. The idiomatic operator form was
  unaffected and continues to work.
- **Indexed store of a `bool`/`char`/`int` collection element rejected with a
  self-contradictory "expects `i64`, found `i64`"** (#727; regression from #708,
  widened by #712). `int`, `bool` (`Elem::Bool`) and `char` (`Elem::Char`)
  collection elements are one physical cell — an `i64` word, the `i64` setter
  suffix, an `i64` read-back — distinct `Elem` kinds only so the Display protocol
  can render them as a decimal, `True`/`False`, or `'a'`. A value read back from
  such a collection therefore carries the bare `i64` read-back type, so
  `want[i] = flags[j]` (and the issue's `objects[depth] = True` /
  `want_key[depth - 1] = objects[depth - 1]`) stored an `i64`-word value into a
  `list[bool]`/`list[char]` element. `check_index_value` compared exact `Elem`
  identity, so `Elem::I64` (the stored value) ≠ `Elem::Bool`/`Elem::Char` (the
  destination) was rejected — and since both render `i64`, the message named the
  same type on both sides. Before #708 added the `Elem::Bool` render tag these
  elements were all `Elem::I64`, so the store was accepted; the store path still
  coerces the word to the destination cell and emits the `i64` setter regardless,
  so this was purely a bogus front-end rejection. The check now treats the
  integer-word family (`i64`/`bool`/`char`) as mutually store-compatible while
  keeping exact identity for every other kind (`Elem::Enum`, `Elem::Ptr`,
  `Elem::Struct`, `Elem::F64`, nested collections — a genuine type mismatch such
  as a `str` into a `list[int]` or one enum into another still errors). Covered
  by the `list_index_store_int_word` / `list_index_store_composite` goldens and a
  `tests/diff` CPython case.
- **gc-boehm multicore hang + queue-node use-after-free: the fairness monitor no
  longer preempts a worker during a stop-the-world** (#710, D-0128; follow-up to
  #223). The #172 monitor sent its `SIGURG` fairness-preempt signal to a worker M
  unconditionally, including while bdwgc was mid-stop-the-world. Under gc-boehm at
  high core count (`MAXPROCS≈32-64`, `GC_FREE_SPACE_DIVISOR=3`, on **both** aarch64
  and x86_64) that raced the collector's suspend/ack handshake — a **hang** with
  `main` spinning in `GC_generic_malloc_many` while every worker sat in bdwgc's
  suspend handler — and, via the handler's in-signal `copreempt` stack-swap landing
  as a collection began, moved a mutator out from under the mark, reclaiming a live
  `concurrent.Queue` node (a **use-after-free** surfacing on the consumer as
  `called unwrap on an Optional.None value`). The monitor now gates the signal on
  the seq-cst `g_boehm_in_stw` flag, so preemption still fires for fairness but
  never into a live collection; the handler's existing #700/D-0120 re-check closes
  the sub-microsecond residue. Default gc-immix has no signal-based stop-the-world
  and is unaffected. The three aarch64 `.skip_arch` stress goldens
  (`concurrent_queue_mpsc_coro_stress`, `concurrent_queue_mpsc_thread_stress`,
  `immix_evac_coro_stress`), re-quarantined in #711 after #698 proved premature,
  run on every arch again; a new walled-garden golden
  `concurrent_queue_gc_preempt_stress` exercises the preempt-vs-STW overlap under
  both collectors. Root cause was box-confirmed on a 32-vCPU x86 host (disabling
  the signal ran the coro stress 800+ iters clean vs. failing by ~iter 100);
  final 0-failure confirmation of the gated build at scale is a many-core re-run
  (the maintainer's Graviton acceptance step), the same posture as D-0117/D-0120.
- **Weak-memory audit: cross-thread runtime flags are now `__atomic`, not plain
  `volatile`** (#213, D-0121). A plain `volatile` guarantees nothing across
  threads — x86's TSO hides this, but AArch64's weaker model does not — so the
  runtime's genuine cross-thread signal flags, those read and written by
  different threads with no mutex ordering either side, were converted to
  `__atomic_*` with a documented ordering (building on D-0120, which already did
  this for the one STW guard). Converted, all **RELAXED** because each is a pure
  signal with no data payload: the preemption monitor's `M.schedtick` (monotone
  liveness counter) and `M.preempt` (advisory "please yield" latch, also set from
  the SIGURG handler — `__atomic` on an aligned int stays async-signal-safe and
  lock-free), the one-shot exit latches `g_shutdown`, `g_np_shutdown` and
  `g_sig_shutdown` (their real liveness/ordering already comes from the paired
  broadcast/kick + join, not the flag), and the `g_sig_delivered` async-handler
  test-sync counter. GC-root safety of a preemption is independent of these
  flags' ordering (D-0117), so RELAXED is provably sufficient throughout.
  Deliberately **left as-is** (each documented in place): `Waiter.done` and the
  dedicated-M `ded_runnable`/`ded_stop` flags are fully ordered by their channel
  / `ded_mu` mutex on both sides; `g_np_started` and `g_sig_active` are ordered
  by `pthread_once` init and only mutated at init / post-join shutdown; the
  netpoller self-test's `g_np_t_byte`/`g_np_t_status` are ordered by the channel
  send/recv that frames them; the Windows-only `in_hijack` uses the Win32
  interlocked hijack primitive. No known failure was traced to these — this is a
  weak-memory correctness hardening with no behavior change, verified green by CI
  (the C runtime cannot be built on the authoring host).
- **Out-of-memory is now a clean abort, not a nil-deref crash** (#697, D-0119).
  Generated code stores into an allocation result without a null check, so on
  heap exhaustion — where gc-boehm's `GC_MALLOC` returns `NULL` (bdwgc's default
  OOM handler returns `0`) — the runtime handed `NULL` to that store and faulted
  as a wild SIGSEGV at address 0 (pinned from a Graviton core, #650: a
  `zap_alloc(8)` returned `NULL` under the stress harness's artificial tight-heap
  knob and was dereferenced unchecked). The allocator wrappers now treat a `NULL`
  result as out of memory and print `zap: out of memory` then `abort()` with a
  nonzero exit. Collector-agnostic: one shared `zap_oom` helper is the single exit
  for both the boehm `GC_MALLOC`-NULL path and the immix map-failure /
  `ZAP_GC_HEAP_LIMIT`-cap paths, which it unifies. Robustness only — it makes an
  OOM diagnosable; it does not change any GC-state behavior and is independent of
  the #223 deadlock fix.
- **gc-boehm async-preempt vs stop-the-world: the `g_boehm_in_stw` guard is now
  a correctly-ordered atomic** (#693, D-0120; folds in #213 for this flag). Under
  the conservative collector the SIGURG fairness-preemption handler performs an
  in-signal coroutine switch (`copreempt`) gated by `g_boehm_in_stw`, which
  brackets bdwgc's stop-the-world. The flag was a plain `volatile sig_atomic_t`,
  which carries **no cross-thread ordering**: on a weak-memory arch (aarch64) the
  collector's "STW starting" store and the handler's load have no happens-before,
  so the handler could read a **stale 0 after STW had already begun** and switch a
  thread out from under the collector — the memory-ordering half of a latent
  TOCTOU. The flag is now accessed only via `__atomic` seq-cst: a release-ordered
  store around the STW bracket (`zap_boehm_gc_event`) paired with acquire loads in
  the preempt handler and the SIGPROF sampler, so once stop-the-world is announced
  no later handler can observe it unset. The handler also reads the guard **last**,
  after its cheap SP/`no_preempt` checks, minimizing the check→act window. The
  residual window (STW begins after the handler's load but before its swap
  completes) is left as a benign fairness race, not a correctness lock: a switch
  that races STW is GC-root-safe by the same invariant that makes the lock-free
  switch-path bottom update safe (D-0117) — registers are captured by bdwgc's STW
  register snapshot and the green stack is scanned as heap via its `G`. POSIX
  deliberately does **not** mirror Windows' `g_preempt_stw_mu` across the swap
  (`pthread_mutex_lock` is not async-signal-safe). This hardens a real latent
  ordering hazard; note the originally-reported #295 flake (`threading_counter`
  under Boehm) was **never confirmed to reproduce** and now passes 2000× on
  aarch64 after D-0117, so definitive confirmation needs an x86 gc-boehm loop
  under load (CI/a box), not a local run. New walled-garden golden
  `gc_preempt_stw_stress` exercises the preempt-during-STW overlap under both
  collectors.
- **aarch64 multicore GC deadlock: the scheduler's stack-bottom update is now
  lock-free** (#223, D-0117). The M:N scheduler retargets the conservative
  collector's stack bottom on every context switch (`switch_to_g` →
  `set_bottom`); it used to do so under the bdwgc **global allocator lock**,
  which is also held inside `GC_MALLOC`. A coroutine descheduled while briefly
  holding that lock could then never be resumed — resuming any coroutine demanded
  the same lock — deadlocking the whole scheduler (confirmed by gdb on a 32-vCPU
  Graviton box; masked on x86 and small CI runners). `set_bottom` now calls
  `GC_set_stackbottom` directly (a single pointer store to this thread's own
  stack cold-end), so the switch path takes no global GC lock and the scheduler
  can always resume the lock-holder. Collector-agnostic: a no-op under gc-immix
  (the shim/`GC_call_with_alloc_lock` were already no-ops). Note: this fixes the
  gdb-confirmed lock-ordering deadlock; box-level confirmation on the high-core
  Graviton host (#650) is pending. The three `.skip_arch` aarch64 stress-golden
  quarantines it introduced (PR #445) have since been removed (#698, D-0121) now
  that the deadlock is fixed.
- **`dict.get` (and other receiver-type-driven specializations) on a
  module-level dict global** (#671, D-0112). Monomorphization now seeds
  explicitly-typed module-level globals (epic #661: `const` #658, mutable #662)
  into each function body's type environment, so a method call whose receiver is
  a bare module-global name resolves the receiver's concrete type exactly as it
  does for a local. Previously `t.get(k)` / `t.get(k, default)` on a module-global
  dict fell through IR lowering as a bare `get` and was rejected with the generic
  `ZAP6001` umbrella (`dict.get() takes no arguments`), while the identical call
  on a *local* dict worked. The fix is general — any receiver-type-driven
  specialization (`dict.get`'s `Optional[V]`/`get_default` rewrites, generic-method
  dispatch) now fires on a module global — and a shadowing local of the same name
  still takes precedence (static lexical scoping). `auto`-typed module globals,
  whose type mono does not re-derive, keep the prior opaque-receiver behavior.
- **Module-level globals of a user *generic* type** (#690, epic #661 / D-0112).
  Monomorphization now rewrites module-level global bindings (`Item::Stmt`) the
  same way it already rewrites a local `Stmt::Let`: it requests the global's
  declared generic type as a concrete instance (`Box[int64]` → `Box$int64`) and
  monomorphizes its initializer. Previously a top-level `Box[int64] g = Box(7)`
  passed through mono unchanged, so the instance was never emitted and lowering
  failed with `type 'Box' is not supported by codegen yet` / `unknown variable
  'g'`, while the identical binding as a *local* worked. Const and mutable
  generic globals, distinct instantiations as separate globals, and method calls
  on them all resolve now.
- **Member access on a user struct whose name collides with a prelude type**
  (#689, epic #661). A user type named after a prelude type (e.g. `Counter`,
  which the `concurrent` prelude also defines) is still shadowed by the user's,
  but a prelude *helper function* that references the shadowed type — the
  concrete `__concurrent_counter`, whose body builds `Counter(_cell=Atomic(…))` —
  was injected regardless and bound its `._cell` access to the user's unrelated
  struct, failing at lowering with `no field '_cell' on struct` (for both a
  field read and a method call, and for a *local* as well as a module global).
  `with_prelude` now drops a prelude helper that mentions a user-shadowed prelude
  type, so such member access resolves against the user's struct. Programs with
  no such collision are byte-for-byte unchanged, and `concurrent.Counter(…)`
  itself still lowers when the user does not redefine `Counter`. (Non-colliding
  struct-typed module globals were never affected.)
- Preserve `bytes` result types for `crypto.digest`, `crypto.hmac_sha256_raw`,
  and `crypto.random_bytes` during IR lowering (#647), fixing binary indexing,
  slicing, concatenation, and equality on inferred locals. Hex/text APIs and
  opaque streaming handles retain their existing representation. Centralize
  crypto result typing in one explicit table and share call emission, including
  integer count coercion, RSA exception handling, and boolean normalization.

### Security

- Bind RSA-named signing and verification to ordinary RSA keys and explicit
  PKCS#1 v1.5 padding (#642). Previously generic EVP dispatch could sign with
  an EC/DSA key or verify a foreign-family signature. Wrong-family signing
  raises `ValueError`; verification returns `false`, including RSA-PSS keys.
  Emit sign calls through the throwing-call path so local handlers catch
  parsing, key-family, and signing errors.

- Preserve the RSA sign result as `bytes` during IR lowering (#644), fixing
  byte operations on inferred signature locals without changing the runtime ABI.
- Share RSA key-family/padding enforcement between signing and verification;
  emit DEBUG diagnostics for verifier key/configuration errors through the
  existing logging configuration, without including cryptographic inputs.

[Unreleased]: https://github.com/zaplang-io/zap/commits/main
