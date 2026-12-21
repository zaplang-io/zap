//! Recursive-descent parser with a precedence-climbing ("Pratt") expression
//! parser (Phase 1).
//!
//! Consumes the token stream from [`crate::lexer`] (including the synthesized
//! `Newline`/`Indent`/`Dedent` layout tokens) and produces the [`crate::ast`].
//! Errors are collected rather than aborting, with best-effort recovery to the
//! next line.
//!
//! Precedence (low → high): lambda · `if`/`else` · `or` · `and` · `not` ·
//! comparison / `in` / `=~` / `!~` · `|` · `^` · `&` · `<<`/`>>` · `+`/`-` ·
//! `*`/`/`/`//`/`%` · unary `+`/`-`/`~` · `**` · call/index/slice/attr.

use crate::ast::*;
use crate::lexer::{tokenize, tokenize_with_trivia};
use crate::span::Span;
use crate::token::{Keyword, Token, TokenKind};
use crate::trivia::Comment;
use zapc_diag::ErrorCode;

/// A parse error with its stable [`ErrorCode`] and the offending source span.
///
/// The `code` is the machine-parseable identifier (see `zapc_diag`); `message`
/// is human-facing prose that may change between releases.
#[derive(Clone, Debug, PartialEq)]
pub struct ParseError {
    pub code: ErrorCode,
    pub message: String,
    pub span: Span,
}

/// Parse a token stream into a module plus any errors.
pub fn parse(tokens: Vec<Token>) -> (Module, Vec<ParseError>) {
    parse_with_source(tokens, "")
}

/// Like [`parse`], but with the original source so nodes that need to echo the
/// exact source text (e.g. `assert` for power-assert diagnostics, D-0054) can
/// slice it by span.
pub fn parse_with_source(tokens: Vec<Token>, src: &str) -> (Module, Vec<ParseError>) {
    let mut p = Parser::new(tokens, src);
    let module = p.parse_module();
    (module, p.errors)
}

/// Convenience: lex and parse `src`. Lex errors are returned alongside parse
/// errors.
pub fn parse_str(src: &str) -> (Module, Vec<ParseError>, Vec<crate::lexer::LexError>) {
    let (tokens, lex_errors) = tokenize(src);
    let (module, parse_errors) = parse_with_source(tokens, src);
    (module, parse_errors, lex_errors)
}

/// Like [`parse_str`], but also recovers comment trivia (I#157/A1, #225) for
/// tooling that must re-emit source faithfully (`zap fmt`, `zap doc`). The
/// `Module`/errors are identical to [`parse_str`]; the `Vec<Comment>` is the
/// additive side-channel.
pub fn parse_str_with_trivia(
    src: &str,
) -> (
    Module,
    Vec<ParseError>,
    Vec<crate::lexer::LexError>,
    Vec<Comment>,
) {
    let (tokens, lex_errors, comments) = tokenize_with_trivia(src);
    let (module, parse_errors) = parse_with_source(tokens, src);
    (module, parse_errors, lex_errors, comments)
}

/// Parse a single stand-alone expression from `src` (an f-string replacement
/// field, D-0026). Token spans are shifted by `base` so diagnostics land inside
/// the enclosing f-string literal rather than at offset 0. Returns the parsed
/// expression together with any lex/parse errors, including a trailing-token
/// error when `src` is not a single expression (e.g. `f"{a b}"`).
pub fn parse_expr_fragment(src: &str, base: u32) -> (Expr, Vec<ParseError>) {
    let (mut tokens, lex_errors) = tokenize(src);
    for t in &mut tokens {
        t.span = Span::new(
            t.span.start.saturating_add(base),
            t.span.end.saturating_add(base),
        );
    }
    let mut errors: Vec<ParseError> = lex_errors
        .into_iter()
        .map(|e| ParseError {
            code: e.code,
            message: e.message,
            span: Span::new(
                e.span.start.saturating_add(base),
                e.span.end.saturating_add(base),
            ),
        })
        .collect();
    let mut p = Parser::new(tokens, "");
    let expr = p.parse_expr();
    // A bare expression lexes with trailing layout tokens (a synthesized
    // `Newline`, then `Eof`); only a real token left over means the field held
    // more than one expression.
    while matches!(
        p.peek(),
        TokenKind::Newline | TokenKind::Indent | TokenKind::Dedent
    ) {
        p.bump();
    }
    if !matches!(p.peek(), TokenKind::Eof) {
        errors.push(ParseError {
            code: ErrorCode::ZAP2017,
            message: "f-string field must be a single expression".to_string(),
            span: p.peek_span(),
        });
    }
    errors.append(&mut p.errors);
    (expr, errors)
}

/// The compiler-known built-in prelude (ticket #77, D-0058; ticket #99): the
/// `Signal` enum and `MemStats`/`DateTime` structs that back the `signal`/`gc`/
/// `runtime`/`datetime` surface. They are injected ahead of the user's items
/// (see [`prelude_items`]) so every ordinary enum/struct path — member access,
/// `match`, `channel[Signal]`, field access — works unchanged. A `Signal`
/// variant uses a stable Zap number. The runtime translates to native signal
/// numbers at its OS boundary, and rejects subscriptions to reserved signals. `MemStats` mirrors `gc.stats()`; `DateTime` is the civil-time
/// value `datetime.*` produces (its methods live on the module, so the struct
/// itself stays method-free and emits no code when a program never uses it).
/// `KeyInfo` is the validated asymmetric-key metadata `crypto.key_info()`
/// returns (#643, D-0126) — likewise method-free and zero-code when unused.
/// `JsonValue` is the dynamic JSON DOM sum type (D-0059, I#100/I#131): a
/// data-carrying enum (D-0046) with `Int(int64)`/`Float(float64)` kept distinct,
/// and recursive `Array(list[JsonValue])` / `Object(dict[str, JsonValue])`
/// variants; `json.loads`/`dumps` and `@derive(Json)` are built on it.
pub const PRELUDE_SRC: &str = "\
enum Signal:
    SIGHUP = 1
    SIGINT = 2
    SIGQUIT = 3
    SIGILL = 4
    SIGTRAP = 5
    SIGABRT = 6
    SIGBUS = 7
    SIGFPE = 8
    SIGKILL = 9
    SIGUSR1 = 10
    SIGSEGV = 11
    SIGUSR2 = 12
    SIGPIPE = 13
    SIGALRM = 14
    SIGTERM = 15
    SIGSTKFLT = 16
    SIGCHLD = 17
    SIGCONT = 18
    SIGSTOP = 19
    SIGTSTP = 20
    SIGTTIN = 21
    SIGTTOU = 22
    SIGURG = 23
    SIGXCPU = 24
    SIGXFSZ = 25
    SIGVTALRM = 26
    SIGPROF = 27
    SIGWINCH = 28
    SIGIO = 29
    SIGPWR = 30
    SIGSYS = 31
    SIGBREAK = 32
    SIGRTMIN = 34
    SIGRTMIN1 = 35
    SIGRTMIN2 = 36
    SIGRTMIN3 = 37
    SIGRTMIN4 = 38
    SIGRTMIN5 = 39
    SIGRTMIN6 = 40
    SIGRTMIN7 = 41
    SIGRTMIN8 = 42
    SIGRTMIN9 = 43
    SIGRTMIN10 = 44
    SIGRTMIN11 = 45
    SIGRTMIN12 = 46
    SIGRTMIN13 = 47
    SIGRTMIN14 = 48
    SIGRTMIN15 = 49
    SIGRTMIN16 = 50
    SIGRTMIN17 = 51
    SIGRTMIN18 = 52
    SIGRTMIN19 = 53
    SIGRTMIN20 = 54
    SIGRTMIN21 = 55
    SIGRTMIN22 = 56
    SIGRTMIN23 = 57
    SIGRTMIN24 = 58
    SIGRTMIN25 = 59
    SIGRTMIN26 = 60
    SIGRTMIN27 = 61
    SIGRTMIN28 = 62
    SIGRTMIN29 = 63
    SIGRTMAX = 64

# `gc.stats()` snapshot (#2080). All four byte/count fields are read from one
# consistent reading. heap_bytes: bytes mapped from the OS for the heap.
# live_bytes: bytes reachable as of the last collection (0 until gc_count >= 1);
# allocations since then and open-arena reservations are not live. free_bytes:
# mapped bytes that nothing claims, so it never counts allocated or reserved
# memory (heap_bytes >= live_bytes + free_bytes). gc_count: completed
# collections. coroutines: live coroutines. On the Boehm fallback live_bytes is
# heap_bytes - free_bytes and so includes not-yet-collected garbage.
value struct MemStats:
    int64 heap_bytes
    int64 live_bytes
    int64 free_bytes
    int64 gc_count
    int64 coroutines

value struct StructTime:
    int64 tm_year
    int64 tm_mon
    int64 tm_mday
    int64 tm_hour
    int64 tm_min
    int64 tm_sec
    int64 tm_wday
    int64 tm_yday
    int64 tm_isdst
    str tm_zone
    int64 tm_gmtoff
    bool _has_offset

value struct ClockInfo:
    str implementation
    bool monotonic
    bool adjustable
    float64 resolution

value struct DateTime:
    int64 year
    int64 month
    int64 day
    int64 hour
    int64 minute
    int64 second
    int64 offset
    bool is_aware
    # `zone_id` is an index into the bundled IANA zone table; the sentinel for a
    # naive or fixed-offset value is -1 (index 0 is a real zone, Africa/Abidjan).
    # A directly constructed `DateTime(year=..., month=..., day=...)` omits the
    # internal fields, so `zone_id` MUST default to the -1 naive sentinel rather
    # than to 0, or a hand-built naive value silently carries a named zone
    # (zaplang-io/zap#1742). The module constructors set `zone_id` explicitly.
    int64 zone_id = -1
    int64 nanosecond

    # `str(dt)` / `print(dt)` / f-strings render like CPython `str(datetime)` —
    # the ISO form with a SPACE separator, offset suffix when aware (#1749).
    # `repr` stays the default structural form.
    def __str__(self) -> str:
        return datetime.isoformat(self, sep=\" \")

    # Instant-based equality + hashing (#1747): two aware values for the SAME
    # instant are equal (and hash alike), unlike the field-by-field auto-derive.
    # Declaring BOTH __eq__ and __hash__ opts out of the structural auto-derive
    # (D-0139). A naive/aware mismatch is unequal (False), never an error.
    def __eq__(self, DateTime other) -> bool:
        return datetime.equal(self, other)

    def __hash__(self) -> int64:
        return datetime._dt_hash(self)

    # Ordering (#1747): instant-based three-way compare; a naive/aware mismatch
    # raises TypeError (#1748), matching CPython `<`/`<=`/`>`/`>=`.
    def __cmp__(self, DateTime other) -> int64:
        return datetime._dt_cmp(self, other)

    # Arithmetic operators (`dt + duration`, `dt - dt2`) are spelled
    # `datetime.add` / `datetime.diff` for now: a forward `__add__`/`__sub__` on
    # DateTime collides with the reflected-operator fall-through when the operand
    # is a type with its own reflected handler (the #1200 lowering gap,
    # zaplang-io/zap#2270), so they are withheld pending that core fix.

value struct TimeZone:
    str name
    int64 offset
    bool fixed

@derive(Eq, Ord, Repr)
value struct Duration:
    int64 nanos

    def __add__(self, Duration other) -> Duration:
        return Duration(nanos=self.nanos + other.nanos)

    def __sub__(self, Duration other) -> Duration:
        return Duration(nanos=self.nanos - other.nanos)

    def __mul__(self, int64 k) -> Duration:
        return Duration(nanos=self.nanos * k)

    # Reflected scalar multiply so `2 * d` works, not just `d * 2` (#1750).
    def __rmul__(self, int64 k) -> Duration:
        return Duration(nanos=self.nanos * k)

    # Unary negation: `-d` (#1750).
    def __neg__(self) -> Duration:
        return Duration(nanos=0 - self.nanos)

    # `d % d2` -> the Python floor-modulo remainder as a Duration (#1750).
    def __mod__(self, Duration other) -> Duration:
        int64 r = self.nanos % other.nanos
        if r != 0 and (r < 0) != (other.nanos < 0):
            r = r + other.nanos
        return Duration(nanos=r)

    # `str(d)` / `print(d)` -> CPython `str(timedelta)` form `1 day, 1:01:01`
    # (#1750). `repr` stays the derived `Duration(nanos=...)`.
    def __str__(self) -> str:
        return time._dur_str(self)

    # Python-normalized `timedelta` components (#1750): `days` is signed,
    # `seconds` is 0..86399, `microseconds` is 0..999999 (methods, since the
    # module-level `time.seconds`/`micros` are the unit constructors).
    def days(self) -> int64:
        return time._td_days(self)

    def seconds(self) -> int64:
        return time._td_seconds(self)

    def microseconds(self) -> int64:
        return time._td_micros(self)

    # Total span in seconds as a float (CPython `timedelta.total_seconds()`).
    def total_seconds(self) -> float64:
        return time.to_seconds(self)

# A periodic timer (#1409): `time.ticker(d)` returns this handle. Receive the
# monotonic-ns instant of each tick from `chan`; call `stop()` to end the firing
# loop. A reference struct, so copies share the same channels.
struct Ticker:
    channel[int64] chan
    channel[int64] _done

    def stop(self):
        # Idempotent, race-free stop: a cap-1 `_done` absorbs the first signal; a
        # repeat (or a stop after the firing loop already drained it) hits the
        # full buffer and drops via `default`, so there is no double-stop fault.
        select:
            case self._done <- 1:
                pass
            default:
                pass

# The periodic firing loop, spawned detached by `time.ticker` so it never joins
# at program exit (a never-stopped ticker is simply terminated at exit). It MUST
# never raise (D-0044: a detached coroutine that raises aborts the program); on a
# scope-less coroutine every op below is non-raising. The schedule is fixed to
# absolute multiples of the period, so wake latency does not accumulate as drift.
def __ticker_fire(channel[int64] out, channel[int64] done, int64 period_ns):
    if period_ns <= 0:
        return
    auto next = time.monotonic_ns() + period_ns
    while True:
        auto now = time.monotonic_ns()
        auto remaining = next - now
        if remaining < 0:
            remaining = 0
        select:
            case _stop = <-done:
                return
            case fired = <-time.after(time.nanos(remaining)):
                # Deliver the tick, or drop it when the consumer has not drained
                # the previous one: a cap-1 channel + non-blocking send keeps the
                # ticker on schedule instead of queuing or blocking on a slow peer.
                select:
                    case out <- fired:
                        pass
                    default:
                        pass
                next = next + period_ns
                auto now2 = time.monotonic_ns()
                if next <= now2:
                    # Fell behind (slow consumer): resync to the next future
                    # deadline rather than firing a catch-up burst.
                    next = now2 + period_ns

@derive(Eq, Ord)
value struct Date:
    int64 year
    int64 month
    int64 day

    # `str(d)` / `print(d)` render `YYYY-MM-DD` like CPython `str(date)` (#1749).
    def __str__(self) -> str:
        return datetime.isoformat(self)

    # Ordering / equality come from @derive(Eq, Ord) above (civil compare).
    # Arithmetic operators (`date + duration`, `date - date2`) are withheld like
    # DateTime's (the #1200 reflected-operator fall-through gap, zaplang-io/zap
    # #2270); use `datetime.add` / `datetime.diff` meanwhile.

@derive(Eq, Ord)
value struct Time:
    int64 hour
    int64 minute
    int64 second
    # Sub-second fraction, nanoseconds-of-second 0..=999_999_999 (#1745). Last
    # field so the derived Ord compares (hour, minute, second, nanosecond)
    # lexicographically; StructNew zero-inits it, so a whole-second `time(h,mi,s)`
    # defaults to 0.
    int64 nanosecond

    # `str(t)` / `print(t)` render `HH:MM:SS[.ffffff]` like CPython `str(time)`.
    def __str__(self) -> str:
        return datetime.isoformat(self)

value struct KeyInfo:
    str kind
    int64 bits
    str curve
    bool is_private

# Uuid — an RFC 4122 / RFC 9562 UUID value (#975, D-0232; Python-parity #1958).
# A `value struct` wrapping the 16 raw bytes, so it auto-derives structural
# Eq + Hash (D-0139): `==`/`!=` and dict/set-key use work by byte content.
# `@derive(Ord)` adds total ordering by the 16 raw bytes as an unsigned
# big-endian 128-bit integer, so `<`/`<=`/`>`/`>=` and `sorted`/`min`/`max`
# match CPython (#1954). `@validate(min_len=16, max_len=16)` makes the positional
# constructor `Uuid(raw)` raise a catchable `ValueError` on a wrong-length value,
# and `u.raw` is read-only, so no accessor can ever read past the representation
# (#1953); the module generators build valid values directly.
#
# Produced by the `uuid` module (`uuid4`/`uuid6`/`uuid7`/`uuid1`/`uuid8`/`uuid3`/
# `uuid5`/`parse`/`UUID`/`from_*`/`nil`/`max`/the `NAMESPACE_*` constants). The
# accessors have CPython attribute spelling (`u.hex`, `u.int`, `u.version`, …;
# see `threading_property_getter`) AND the method spelling (`u.hex()`); the one
# CPython name with no spelling is `u.bytes` (`bytes` is a type keyword) — the
# raw big-endian bytes are `u.to_bytes()`. The method bodies delegate to the
# `uuid` module's `_format`/`_hex`/`_urn`/`_bytes_le`/`_int`/`_field`/`_version`/
# `_variant` seam helpers. The canonical 8-4-4-4-12 form is the Display protocol
# (`str(u)` / `print(u)` / f-strings, #274); `repr(u)` is `UUID('…')`.
@derive(Ord)
value struct Uuid:
    @validate(min_len=16, max_len=16)
    bytes raw

    def __str__(self) -> str:
        return uuid._format(self.raw)

    def __repr__(self) -> str:
        return \"UUID('\" + uuid._format(self.raw) + \"')\"

    def hex(self) -> str:
        return uuid._hex(self.raw)

    def urn(self) -> str:
        return uuid._urn(self.raw)

    def to_bytes(self) -> bytes:
        return self.raw

    def bytes_le(self) -> bytes:
        return uuid._bytes_le(self.raw)

    def int(self) -> bigint:
        return uuid._int(self.raw)

    # version(): the RFC 4122/9562 version 1..8, or None for a non-RFC variant
    # (CPython returns None unless variant == RFC_4122).
    def version(self) -> Optional[int64]:
        if uuid._variant(self.raw) != 1:
            return None
        return uuid._version(self.raw)

    # variant(): the CPython classification string, equal to the module's
    # `RESERVED_NCS` / `RFC_4122` / `RESERVED_MICROSOFT` / `RESERVED_FUTURE`.
    def variant(self) -> str:
        int64 v = uuid._variant(self.raw)
        if v == 0:
            return \"reserved for NCS compatibility\"
        if v == 1:
            return \"specified in RFC 4122\"
        if v == 2:
            return \"reserved for Microsoft compatibility\"
        return \"reserved for future definition\"

    def time_low(self) -> int64:
        return uuid._field(self.raw, 0)

    def time_mid(self) -> int64:
        return uuid._field(self.raw, 1)

    def time_hi_version(self) -> int64:
        return uuid._field(self.raw, 2)

    def clock_seq_hi_variant(self) -> int64:
        return uuid._field(self.raw, 3)

    def clock_seq_low(self) -> int64:
        return uuid._field(self.raw, 4)

    def node(self) -> int64:
        return uuid._field(self.raw, 5)

    def clock_seq(self) -> int64:
        return uuid._field(self.raw, 6)

    def time(self) -> int64:
        return uuid._field(self.raw, 7)

    # fields(): (time_low, time_mid, time_hi_version, clock_seq_hi_variant,
    # clock_seq_low, node), matching CPython's `UUID.fields` tuple.
    def fields(self) -> (int64, int64, int64, int64, int64, int64):
        return (uuid._field(self.raw, 0), uuid._field(self.raw, 1), uuid._field(self.raw, 2), uuid._field(self.raw, 3), uuid._field(self.raw, 4), uuid._field(self.raw, 5))

value struct UrlParts:
    str scheme
    bool has_authority
    str userinfo
    str host
    int64 port
    str path
    str query
    str fragment
    str netloc

    # WHATWG-style accessors (#1967), layered on the RFC-3986 core. `netloc` is
    # the raw authority (a direct field, Python-property-like). `hostname()`
    # ASCII-lowercases the (bracket-stripped) `host`; `username()` / `password()`
    # parse `netloc` the way Python's SplitResult does (userinfo before the last
    # '@', split on the first ':'), returning None when absent and an empty
    # string when present-but-empty.
    def hostname(self) -> str:
        return url._lower(self.host)

    def username(self) -> Optional[str]:
        if url._ui_has(self.netloc) == 0:
            return None
        return url._ui_user(self.netloc)

    def password(self) -> Optional[str]:
        if url._ui_has(self.netloc) == 0:
            return None
        if url._ui_has_pass(self.netloc) == 0:
            return None
        return url._ui_pass(self.netloc)

# url.defrag(s) result (#1968): the URL with its fragment removed, and the
# fragment (without '#'), mirroring Python's DefragResult.
value struct Defrag:
    str url
    str fragment

# url.parse(s) result (#1968): like UrlParts (SplitResult) but with the legacy
# `;params` component Python keeps distinct in ParseResult. Same WHATWG-style
# accessors. `params` sits between `path` and `query` (field index 6).
value struct ParseResult:
    str scheme
    bool has_authority
    str userinfo
    str host
    int64 port
    str path
    str params
    str query
    str fragment
    str netloc

    def hostname(self) -> str:
        return url._lower(self.host)

    def username(self) -> Optional[str]:
        if url._ui_has(self.netloc) == 0:
            return None
        return url._ui_user(self.netloc)

    def password(self) -> Optional[str]:
        if url._ui_has(self.netloc) == 0:
            return None
        if url._ui_has_pass(self.netloc) == 0:
            return None
        return url._ui_pass(self.netloc)

# os.stat_result / fs.stat (#968, D-0211; extended for #1781). Built from ONE
# stat(2)/lstat(2) snapshot (the lowering reads every field from one cached
# handle). Field names follow the existing Zap convention (no Python `st_`
# prefix). Times are exposed as integer whole seconds (mtime/ctime/atime) AND
# integer nanoseconds (mtime_ns/ctime_ns/atime_ns) rather than a lossy float —
# this mirrors Python's precise `st_*_ns` form. `is_symlink` reflects the stat
# that was performed: `fs.stat`/`os.stat` follow symlinks, so it is False for a
# followed link; `fs.lstat`/`os.lstat` do not, so it is True for a symlink.
# Fields 0..6 are the original #968 layout (unchanged indices); 7..15 are the
# #1781 additions. The field order here IS the lowering's FieldSet index order.
value struct Stat:
    int64 size
    int64 mtime
    int64 ctime
    int64 mode
    bool is_dir
    bool is_file
    bool is_symlink
    int64 atime
    int64 mtime_ns
    int64 ctime_ns
    int64 atime_ns
    int64 ino
    int64 dev
    int64 nlink
    int64 uid
    int64 gid

# fs.disk_usage(path) -> DiskUsage (#2034, Python shutil.disk_usage): total, used
# and free bytes of the filesystem containing the path, from one statvfs snapshot.
# A value struct built in the lowering (StructNew + a FieldSet per field fed by a
# zap_fs_disk_usage_<field> getter, the Stat pattern); the field order here IS the
# lowering's FieldSet index order (0 total, 1 used, 2 free). `free` is a reserved
# word in neither context here, so it keeps Python's name.
value struct DiskUsage:
    int64 total
    int64 used
    int64 free

# One entry from fs.scandir (#1032, D-0224; extended for #1781): the entry name,
# its cached type, its full `path` (the scandir argument joined with the name),
# and whether the entry itself is a symlink — all from the one directory read (no
# per-entry stat in the common case). `is_dir`/`is_file`/`is_symlink` are FIELDS
# (an eager snapshot), not Python's methods: write `e.is_dir`, not `e.is_dir()`.
# `stat()` and `inode()` ARE methods (they may touch the filesystem). A reference
# struct (a heap object), so a `list[DirEntry]` holds pointers — built element by
# element in the lowering. Field order matches that lowering.
struct DirEntry:
    str name
    bool is_dir
    bool is_file
    str path
    bool is_symlink

    # Metadata of the entry's target, following symlinks (Python DirEntry.stat()
    # default). One stat(2) at call time — the fields above stay the cheap
    # directory-read snapshot.
    def stat(self) -> Stat:
        return fs.stat(self.path)

    # The entry's own inode number, without following a symlink (Python
    # DirEntry.inode()).
    def inode(self) -> int64:
        return fs.lstat(self.path).ino

# os.uname() result (#1784): the five POSIX uname(2) fields, one snapshot.
value struct UnameResult:
    str sysname
    str nodename
    str release
    str version
    str machine

# os.get_terminal_size() result (#1784): matches CPython os.terminal_size.
value struct TerminalSize:
    int64 columns
    int64 lines

enum Optional[T]:
    Some(T value)
    None

    def is_some(self) -> bool:
        match self:
            case Optional.Some(v):
                return True
            case Optional.None:
                return False

    def is_none(self) -> bool:
        match self:
            case Optional.Some(v):
                return False
            case Optional.None:
                return True

    def unwrap(self) -> T:
        match self:
            case Optional.Some(v):
                return v
            case Optional.None:
                raise \"called unwrap on an Optional.None value\"

    def unwrap_or(self, T fallback) -> T:
        match self:
            case Optional.Some(v):
                return v
            case Optional.None:
                return fallback

    def and_opt[U](self, Optional[U] other) -> Optional[U]:
        match self:
            case Optional.Some(v):
                return other
            case Optional.None:
                return None

# Atomic[T] — lock-free atomic cell (I#176, sync primitive alongside Mutex/
# WaitGroup/Once). A machine-word wrapper over a native type T (int64/int32/bool
# or a reference). All operations are sequentially consistent. The method bodies
# below are compiler intrinsics: lowering recognizes an `Atomic[T]` receiver and
# emits inline LLVM atomic instructions (atomic load/store, atomicrmw, cmpxchg)
# over the `value` cell, so these source bodies are never executed. They are
# written as plain field access only so the generic surface type-checks and
# monomorphizes like any other generic struct (which also yields the correct
# per-instance GC descriptor — a reference cell is traced, a scalar cell is not).
struct Atomic[T]:
    T value

    def load(self) -> T:
        return self.value

    def store(self, T v):
        self.value = v

    def add(self, T n) -> T:
        return n

    def sub(self, T n) -> T:
        return n

    def swap(self, T v) -> T:
        return v

    def compare_and_swap(self, T old, T new) -> bool:
        return False

# threading (I#175) — Python-`threading`-shaped OS-thread compat (migration
# escape hatch, NOT recommended; idiomatic Zap = coroutines + channels). A
# `Thread` runs its target on a dedicated OS thread beyond MAXPROCS by pinning
# its coroutine via the #172 LockOSThread substrate, so it still participates in
# precise-GC stop-the-world + safepoints and roots through the shadow stack. The
# method bodies delegate to the `threading` module's flat runtime entry points.
struct Thread:
    fn() _target
    threading.ThreadHandle _handle
    str name

    def start(self):
        threading._register(self._handle)
        spawn detached __thread_entry(self)
        threading._await_entry(self._handle)

    def run(self):
        fn() target = self._target
        target()

    def join(self, Optional[float64] timeout = None):
        if timeout.is_some():
            threading._join_timeout(self._handle, timeout.unwrap())
        else:
            threading._join(self._handle)

    def join_timeout(self, float64 timeout) -> bool:
        return threading._join_timeout(self._handle, timeout)

    def is_alive(self) -> bool:
        return threading._is_alive(self._handle)

    def _get_ident(self) -> Optional[int64]:
        int64 ident = threading._ident(self._handle)
        if ident == 0:
            return None
        return ident

    def _get_native_id(self) -> Optional[int64]:
        int64 native_id = threading._native_id(self._handle)
        if native_id == 0:
            return None
        return native_id

    def _get_daemon(self) -> bool:
        return threading._daemon(self._handle)

    def _set_daemon(self, bool daemon):
        threading._set_daemon(self._handle, daemon)

# Pin before publishing the real OS ID. Always publish completion after the
# target returns or raises, then let detached exception policy apply.
def __thread_entry(Thread thread):
    threading._pin()
    threading._enter(thread._handle, thread)
    try:
        thread.run()
    finally:
        threading._unpin()
        threading._finish(thread._handle)

def __threading_main_target():
    pass

def __threading_main() -> Thread:
    if not threading._has_main():
        auto candidate = threading.Thread(target=__threading_main_target, name=\"MainThread\")
        threading._install_main(candidate._handle, candidate)
    return threading._load_main()

def __threading_current() -> Thread:
    __threading_main()
    return threading._current()

def __threading_enumerate() -> list[Thread]:
    __threading_main()
    return threading._enumerate()

# The synchronization primitives are implemented ONCE in the runtime and exposed
# on two surfaces: the flat `sync.*` functions (idiomatic, over opaque handles)
# and these Python-`threading`-shaped wrappers. Each wrapper is a thin reference
# struct over the same handle; its methods delegate to `sync.*`. The method
# bodies run on whatever coroutine (or dedicated Thread) calls them, parking
# cooperatively on the shared scheduler primitive — so they work equally from a
# coroutine and from a `threading.Thread`.

# Plain Lock and RLock share the blocking/timeout contract.
def __threading_check_blocking(bool blocking, bool has_timeout):
    if not blocking and has_timeout:
        raise ValueError(\"can't specify a timeout for a non-blocking call\")

struct SyncMutex:
    def acquire(self, bool blocking = True, float64 timeout = -1.0) -> bool:
        __threading_check_blocking(blocking, timeout != -1.0)
        if not blocking:
            return sync.trylock(self)
        return sync.lock_timeout(self, timeout)

    def release(self):
        sync._mutex_release(self)

    def locked(self) -> bool:
        return sync._mutex_locked(self)

    def lock(self):
        sync.lock(self)

    def unlock(self):
        self.release()

    def trylock(self) -> bool:
        return sync.trylock(self)

    def __enter__(self) -> SyncMutex:
        self.lock()
        return self

    def __exit__(self):
        self.release()

struct SyncWaitGroup:
    def add(self, int64 n):
        sync.add(self, n)

    def done(self):
        sync.done(self)

    def wait(self, Optional[float64] timeout = None) -> bool:
        if timeout.is_some():
            return self.wait_timeout(timeout.unwrap())
        sync.wait(self)
        return True

    def wait_timeout(self, float64 timeout) -> bool:
        return sync.wait_timeout(self, timeout)

    def tracked(self) -> SyncWaitGroup:
        return self

    def __enter__(self) -> SyncWaitGroup:
        self.add(1)
        return self

    def __exit__(self):
        self.done()

struct SyncOnce:
    def do(self, fn() init):
        __sync_once_do(self, init)

def __sync_once_do(SyncOnce once, fn() init):
    if sync.once_begin(once):
        try:
            init()
        except BaseException:
            sync.once_abort(once)
            raise
        sync.once_end(once)

struct SyncRLock:
    def acquire(self, bool blocking = True, float64 timeout = -1.0) -> bool:
        __threading_check_blocking(blocking, timeout != -1.0)
        if not blocking:
            return sync.rlock_trylock(self)
        return sync._rlock_timeout(self, timeout)

    def release(self):
        sync.rlock_unlock(self)

    def locked(self) -> bool:
        return sync._rlock_locked(self)

    def __enter__(self) -> SyncRLock:
        sync.rlock_lock(self)
        return self

    def __exit__(self):
        self.release()

struct SyncEvent:
    def set(self):
        sync.event_set(self)

    def clear(self):
        sync.event_clear(self)

    def is_set(self) -> bool:
        return sync.event_is_set(self)

    def wait(self, Optional[float64] timeout = None) -> bool:
        if timeout.is_some():
            return self.wait_timeout(timeout.unwrap())
        sync.event_wait(self)
        return True

    def wait_timeout(self, float64 timeout) -> bool:
        return sync.event_wait_timeout(self, timeout)

struct SyncSemaphore:
    def acquire(self, bool blocking = True, Optional[float64] timeout = None) -> bool:
        return __threading_sem_acquire(self, blocking, timeout)

    def release(self, int64 n = 1):
        sync._sem_release(self, n)

    def __enter__(self) -> SyncSemaphore:
        sync.sem_acquire(self)
        return self

    def __exit__(self):
        self.release()

struct SyncCondition:
    def acquire(self, bool blocking = True, float64 timeout = -1.0) -> bool:
        __threading_check_blocking(blocking, timeout != -1.0)
        if not blocking:
            return sync._cond_acquire_timeout(self, 0.0)
        return sync._cond_acquire_timeout(self, timeout)

    def release(self):
        sync.cond_release(self)

    def wait(self, Optional[float64] timeout = None) -> bool:
        if timeout.is_some():
            return self.wait_timeout(timeout.unwrap())
        sync.cond_wait(self)
        return True

    def wait_timeout(self, float64 timeout) -> bool:
        return sync._cond_wait_timeout(self, timeout)

    def notify(self, int64 n = 1):
        sync.cond_notify(self, n)

    def notify_all(self):
        sync.cond_notify_all(self)

    def __enter__(self) -> SyncCondition:
        sync.cond_acquire(self)
        return self

    def __exit__(self):
        self.release()

struct SyncRWMutex:
    def acquire_read(self):
        sync._rw_rlock(self)

    def release_read(self):
        sync._rw_runlock(self)

    def acquire_write(self):
        sync._rw_wlock(self)

    def release_write(self):
        sync._rw_wunlock(self)

    def rlock(self) -> SyncReadGuard:
        return SyncReadGuard(lock=self)

    def wlock(self) -> SyncWriteGuard:
        return SyncWriteGuard(lock=self)

struct SyncReadGuard:
    SyncRWMutex lock

    def __enter__(self) -> SyncRWMutex:
        self.lock.acquire_read()
        return self.lock

    def __exit__(self):
        self.lock.release_read()

struct SyncWriteGuard:
    SyncRWMutex lock

    def __enter__(self) -> SyncRWMutex:
        self.lock.acquire_write()
        return self.lock

    def __exit__(self):
        self.lock.release_write()

struct Lock:
    sync.Mutex _h

    def acquire(self, bool blocking = True, float64 timeout = -1.0) -> bool:
        __threading_check_blocking(blocking, timeout != -1.0)
        if not blocking:
            return self.try_acquire()
        return self.acquire_timeout(timeout)

    def acquire_timeout(self, float64 timeout) -> bool:
        return sync.lock_timeout(self._h, timeout)

    def try_acquire(self) -> bool:
        return sync.trylock(self._h)

    def locked(self) -> bool:
        return threading._lock_locked(self._h)

    def release(self):
        threading._lock_release(self._h)

    def __enter__(self) -> Lock:
        self.acquire()
        return self

    def __exit__(self):
        self.release()

struct RLock:
    sync.RLock _h

    def acquire(self, bool blocking = True, float64 timeout = -1.0) -> bool:
        __threading_check_blocking(blocking, timeout != -1.0)
        if not blocking:
            return self.try_acquire()
        return self.acquire_timeout(timeout)

    def acquire_timeout(self, float64 timeout) -> bool:
        return threading._rlock_timeout(self._h, timeout)

    def try_acquire(self) -> bool:
        return sync.rlock_trylock(self._h)

    def locked(self) -> bool:
        return threading._rlock_locked(self._h)

    def release(self):
        sync.rlock_unlock(self._h)

    def __enter__(self) -> RLock:
        self.acquire()
        return self

    def __exit__(self):
        self.release()

struct Event:
    sync.Event _h

    def set(self):
        sync.event_set(self._h)

    def set_(self):
        self.set()

    def clear(self):
        sync.event_clear(self._h)

    def is_set(self) -> bool:
        return sync.event_is_set(self._h)

    def wait(self, Optional[float64] timeout = None) -> bool:
        if timeout.is_some():
            return self.wait_timeout(timeout.unwrap())
        sync.event_wait(self._h)
        return True

    def wait_timeout(self, float64 timeout) -> bool:
        return sync.event_wait_timeout(self._h, timeout)

def __threading_sem_acquire(sync.Semaphore handle, bool blocking, Optional[float64] timeout) -> bool:
    __threading_check_blocking(blocking, timeout.is_some())
    if not blocking:
        return sync.sem_acquire_timeout(handle, 0.0)
    if timeout.is_some():
        return sync.sem_acquire_timeout(handle, timeout.unwrap())
    sync.sem_acquire(handle)
    return True

struct Semaphore:
    sync.Semaphore _h

    def acquire(self, bool blocking = True, Optional[float64] timeout = None) -> bool:
        return __threading_sem_acquire(self._h, blocking, timeout)

    def acquire_timeout(self, float64 timeout) -> bool:
        return sync.sem_acquire_timeout(self._h, timeout)

    def try_acquire(self) -> bool:
        return self.acquire_timeout(0.0)

    def release(self, int64 n = 1):
        threading._sem_release(self._h, n)

    def __enter__(self) -> Semaphore:
        self.acquire()
        return self

    def __exit__(self):
        self.release()

struct BoundedSemaphore:
    sync.Semaphore _h

    def acquire(self, bool blocking = True, Optional[float64] timeout = None) -> bool:
        return __threading_sem_acquire(self._h, blocking, timeout)

    def acquire_timeout(self, float64 timeout) -> bool:
        return sync.sem_acquire_timeout(self._h, timeout)

    def try_acquire(self) -> bool:
        return self.acquire_timeout(0.0)

    def release(self, int64 n = 1):
        threading._sem_release(self._h, n)

    def __enter__(self) -> BoundedSemaphore:
        self.acquire()
        return self

    def __exit__(self):
        self.release()

struct Condition:
    sync.Condition _h

    def acquire(self, bool blocking = True, float64 timeout = -1.0) -> bool:
        __threading_check_blocking(blocking, timeout != -1.0)
        if not blocking:
            return self.try_acquire()
        return self.acquire_timeout(timeout)

    def try_acquire(self) -> bool:
        return self.acquire_timeout(0.0)

    def acquire_timeout(self, float64 timeout) -> bool:
        return threading._cond_acquire_timeout(self._h, timeout)

    def release(self):
        sync.cond_release(self._h)

    def __enter__(self) -> Condition:
        self.acquire()
        return self

    def __exit__(self):
        self.release()

    def wait(self, Optional[float64] timeout = None) -> bool:
        if timeout.is_some():
            return self.wait_timeout(timeout.unwrap())
        sync.cond_wait(self._h)
        return True

    def wait_timeout(self, float64 timeout) -> bool:
        return threading._cond_wait_timeout(self._h, timeout)

    def wait_for(self, fn() -> bool predicate, Optional[float64] timeout = None) -> bool:
        bool result = predicate()
        if result:
            return True
        if timeout.is_none():
            while not result:
                self.wait()
                result = predicate()
            return result
        float64 remaining = timeout.unwrap()
        threading._validate_timeout(remaining)
        float64 deadline = time.monotonic() + remaining
        while not result:
            if not self.wait_timeout(remaining):
                return predicate()
            result = predicate()
            remaining = deadline - time.monotonic()
            if remaining <= 0.0:
                return result
        return result

    def notify(self, int64 n = 1):
        sync.cond_notify(self._h, n)

    def notify_all(self):
        sync.cond_notify_all(self._h)

struct ThreadBarrierCycle:
    int64 waiting = 0
    bool released = False
    bool broken = False

struct Barrier:
    int64 _parties
    Optional[fn()] _action
    Optional[float64] _timeout
    Condition _condition
    ThreadBarrierCycle _cycle

    def _break_cycle(self, ThreadBarrierCycle cycle):
        cycle.broken = True
        self._condition.notify_all()

    def wait(self, Optional[float64] timeout = None) -> int64:
        if timeout.is_none():
            timeout = self._timeout
        if timeout.is_some():
            threading._validate_timeout(timeout.unwrap())
        with self._condition:
            auto cycle = self._cycle
            if cycle.broken:
                raise BrokenBarrierError(\"barrier is broken\")
            int64 index = cycle.waiting
            cycle.waiting += 1
            if cycle.waiting == self._parties:
                try:
                    if self._action.is_some():
                        fn() action = self._action.unwrap()
                        action()
                except BaseException:
                    self._break_cycle(cycle)
                    raise
                if cycle.broken:
                    raise BrokenBarrierError(\"barrier is broken\")
                cycle.released = True
                self._cycle = ThreadBarrierCycle()
                self._condition.notify_all()
                return index
            if not self._condition.wait_for(lambda: cycle.released or cycle.broken, timeout):
                self._break_cycle(cycle)
            if cycle.broken:
                raise BrokenBarrierError(\"barrier is broken\")
            return index

    def reset(self):
        with self._condition:
            self._break_cycle(self._cycle)
            self._cycle = ThreadBarrierCycle()

    def abort(self):
        with self._condition:
            self._break_cycle(self._cycle)

    def _get_parties(self) -> int64:
        return self._parties

    def _get_n_waiting(self) -> int64:
        with self._condition:
            if self._cycle.broken:
                return 0
            return self._cycle.waiting

    def _get_broken(self) -> bool:
        with self._condition:
            return self._cycle.broken

def __threading_barrier(int64 parties, Optional[fn()] action = None, Optional[float64] timeout = None) -> Barrier:
    if parties < 1:
        raise ValueError(\"barrier parties must be positive\")
    if timeout.is_some():
        threading._validate_timeout(timeout.unwrap())
    return Barrier(parties, action, timeout, threading.Condition(), ThreadBarrierCycle())

struct Timer:
    Thread _thread
    Event _cancelled

    def start(self):
        self._thread.start()

    def cancel(self):
        self._cancelled.set()

    def join(self, Optional[float64] timeout = None):
        self._thread.join(timeout)

    def join_timeout(self, float64 timeout) -> bool:
        return self._thread.join_timeout(timeout)

    def is_alive(self) -> bool:
        return self._thread.is_alive()

def __threading_timer_target(float64 interval, fn() function, Event cancelled):
    cancelled.wait_timeout(interval)
    if not cancelled.is_set():
        function()

def __threading_timer(float64 interval, fn() function) -> Timer:
    threading._validate_timeout(interval)
    auto cancelled = threading.Event()
    auto worker = threading.Thread(target=lambda: __threading_timer_target(interval, function, cancelled))
    return Timer(worker, cancelled)

# ContextVar provides a typed reference key. The threading runtime selects
# storage by logical thread, without inheriting any of the caller's bindings.
struct ThreadLocalCell[T]:
    T value

struct ThreadLocal[T]:
    ContextVar[ThreadLocalCell[T]] _key

    def get(self) -> Optional[T]:
        try:
            auto cell = self._key.get()
            return cell.value
        except LookupError:
            return None

    def set(self, T value):
        self._key.set(ThreadLocalCell[T](value))

    def clear(self):
        threading._local_clear(self._key)

def __threading_local[T]() -> ThreadLocal[T]:
    auto key = ContextVar[ThreadLocalCell[T]](\"threading.local\")
    threading._local_key(key)
    return ThreadLocal[T](key)

# LineReader — a line iterator over a buffered io.reader handle (#1031, D-0223).
# A thin reference struct over the opaque reader (like Lock/Thread wrap the
# sync/threading handles) so `for line in ...` works through the D-0048 iterator
# protocol. __next__ yields the next line WITH its trailing newline, and the
# empty string with false at EOF — io.readline returns the empty string only at
# end of stream, so a blank line (which reads as a lone newline) is preserved,
# not mistaken for EOF. Built by io.lines(reader) / fs.open_reader(path).
# Ownership (#1807): a reader from fs.open_reader(path) OWNS the descriptor it
# opened and releases it on close_() / `with` exit, as soon as iteration
# reaches end of file, or when the collector reclaims an abandoned reader. A
# reader from io.lines(io.reader(fd)) BORROWS `fd`: close_() marks it closed
# but the caller keeps (and closes) the descriptor. Any read after close_()
# raises ValueError; `with` on a closed reader raises ValueError.
struct LineReader:
    io.Reader _h

    def __iter__(self) -> LineReader:
        return self

    def __next__(self) -> (str, bool):
        auto line = io.readline(self._h)
        if line == \"\":
            return (\"\", False)
        return (line, True)

    # The TextReader surface (#1811). The reader is byte-level: `size` counts
    # bytes, and the result is the UTF-8 text read so far.
    def read(self, int64 size = -1) -> str:
        return io._reader_read(self._h, size)

    def readline(self, int64 size = -1) -> str:
        return io._reader_readline(self._h, size)

    # Python's `close()` spelling (#2525); `close_()` remains an alias.
    def close(self):
        self.close_()

    def close_(self):
        io._reader_close(self._h)

    def closed(self) -> bool:
        return io._reader_closed(self._h)

    def __enter__(self) -> LineReader:
        if io._reader_closed(self._h):
            raise ValueError(\"I/O operation on closed file.\")
        return self

    def __exit__(self):
        io._reader_close(self._h)

# Writer — a buffered writable file object over an io.writer handle (#1071,
# D-0240). The write twin of LineReader: a thin reference struct over the opaque
# buffered-writer handle (like Lock / LineReader wrap their handles) giving the
# method and context-manager surface the raw handle cannot. `write` returns the
# number of bytes written, `flush` drains the buffer, and `close_` flushes then
# closes the underlying fd (idempotent). `close` is a reserved word in Zap
# (channel close), so the method is spelled `close_` — the trailing-underscore
# convention Event uses for Python's reserved `set` (`set_`). The
# `with io.writer(fd) as w:` form auto-closes on scope exit via the D-0069
# protocol, even on unwind. Built by io.writer(fd).
# #1800: io.writer(fd) checks the descriptor up front (a closed fd raises
# OSError, a read-only one io.UnsupportedOperation); close_() always releases
# the fd, even when its final flush fails (the flush error is still raised);
# `with` on a closed writer raises ValueError; queued bytes are written at exit
# (normal return, sys.exit, uncaught exception) even if close_ is never called.
struct Writer:
    io.WriterHandle _h

    def write(self, str data) -> int64:
        return io._writer_write(self._h, data)

    def flush(self):
        io._writer_flush(self._h)

    # Python's `close()` spelling (#2525); `close_()` remains an alias.
    def close(self):
        self.close_()

    def close_(self):
        io._writer_close(self._h)

    def closed(self) -> bool:
        return io._writer_closed(self._h)

    def __enter__(self) -> Writer:
        if io._writer_closed(self._h):
            raise ValueError(\"I/O operation on closed file.\")
        return self

    def __exit__(self):
        io._writer_close(self._h)

# File — a buffered file object over a single fd (#1791 #1796 #1798 #1794),
# returned by the `open` function (superseding D-0247/#1388's int64-fd sugar) and
# by fs.temp_file / tempfile.TemporaryFile. A text file (the default) reads and
# writes `str`, validating bytes against the file's encoding and translating
# universal newlines; a binary file (a 'b' in the mode) carries raw `bytes` via
# read_bytes / write_bytes. A wrong-direction call (text read on a binary file,
# a write on a read-only file, ...) raises io.UnsupportedOperation; any call on a
# closed file raises ValueError (\"I/O operation on closed file\"). `close` is a
# reserved word (channel close), so the method is `close_` — the trailing-
# underscore convention Writer / Event use. `with open(...) as f:` auto-closes on
# scope exit (even on unwind) via the D-0069 protocol, and `for line in f:`
# streams text lines through the D-0048 iterator protocol.
struct File:
    io.FileHandle _h
    str name
    str mode

    # Read up to `size` characters (text); the rest of the file when size < 0.
    def read(self, int64 size = -1) -> str:
        return io._file_read(self._h, size)

    # One line including its trailing '\\n' (\"\" at end of file). A size >= 0
    # caps the characters returned.
    def readline(self, int64 size = -1) -> str:
        return io._file_readline(self._h, size)

    # Every remaining line. `hint` >= 0 stops once that many characters are read.
    def readlines(self, int64 hint = -1) -> list[str]:
        auto out = list[str]()
        int64 total = 0
        while True:
            auto line = io._file_readline(self._h, -1)
            if line == \"\":
                break
            out.append(line)
            total = total + len(line)
            # CPython: hint <= 0 reads everything; otherwise stop once the
            # total EXCEEDS the hint (TextIOWrapper / IOBase.readlines).
            if hint > 0 and total > hint:
                break
        return out

    # Read up to `size` bytes (binary); the rest of the file when size < 0.
    def read_bytes(self, int64 size = -1) -> bytes:
        return io._file_read_bytes(self._h, size)

    # Write text; returns the number of characters written.
    def write(self, str data) -> int64:
        return io._file_write(self._h, data)

    # Write bytes; returns the number of bytes written.
    def write_bytes(self, bytes data) -> int64:
        return io._file_write_bytes(self._h, data)

    def writelines(self, list[str] lines):
        for line in lines:
            io._file_write(self._h, line)

    # Reposition. whence: io.SEEK_SET (0) = start, io.SEEK_CUR (1) = current,
    # io.SEEK_END (2) = end. Returns the new offset. Any other whence, or a
    # negative absolute position, raises ValueError; a pipe or terminal raises
    # OSError (#1792).
    def seek(self, int64 offset, int64 whence = 0) -> int64:
        return io._file_seek(self._h, offset, whence)

    def tell(self) -> int64:
        return io._file_tell(self._h)

    # Resize to `size` bytes (the current position when size is None) and
    # return the new size; the position does not move (#1792). Needs a
    # writable file; a negative size raises OSError.
    def truncate(self, Optional[int64] size = None) -> int64:
        match size:
            case Optional.Some(n):
                return io._file_truncate(self._h, n, False)
            case _:
                return io._file_truncate(self._h, 0, True)

    # Capability queries (#1792). A closed file raises ValueError.
    def seekable(self) -> bool:
        return io._file_seekable(self._h)

    def readable(self) -> bool:
        return io._file_readable(self._h)

    def writable(self) -> bool:
        return io._file_writable(self._h)

    def flush(self):
        io._file_flush(self._h)

    # Python's `close()` spelling (#2525); `close_()` remains an alias.
    def close(self):
        self.close_()

    def close_(self):
        io._file_close(self._h)

    def closed(self) -> bool:
        return io._file_closed(self._h)

    def fileno(self) -> int64:
        return io._file_fileno(self._h)

    def isatty(self) -> bool:
        return io._file_isatty(self._h)

    def __iter__(self) -> File:
        return self

    def __next__(self) -> (str, bool):
        auto line = io._file_readline(self._h, -1)
        if line == \"\":
            return (\"\", False)
        return (line, True)

    def __enter__(self) -> File:
        io._file_check_enter(self._h)
        return self

    def __exit__(self):
        io._file_close(self._h)

# Stream interfaces (#1811). Zap interfaces are structural: any struct with
# these methods conforms, so a function can take \"somewhere to write\" without
# knowing whether it is a File, a Writer, sys.stdout(), a StringIO or a user
# type. print(file=...) accepts an int fd or any TextWriter. Text streams carry
# `str`; binary streams carry `bytes` through `read_bytes` / `write_bytes` (the
# File object's binary surface, also provided by BytesIO and
# SpooledTemporaryFile). Python's IOBase / RawIOBase / BufferedIOBase /
# TextIOBase class hierarchy is deliberately not reproduced.
interface TextWriter:
    def write(self, str data) -> int64
    def flush(self)

interface TextReader:
    def read(self, int64 size) -> str
    def readline(self, int64 size) -> str

interface BinaryWriter:
    def write_bytes(self, bytes data) -> int64
    def flush(self)

interface BinaryReader:
    def read_bytes(self, int64 size) -> bytes

# StdStream — sys.stdout() / sys.stderr() (#1805, #1811): a TextWriter over the
# process's standard output streams, sharing print's buffer (writes appear in
# program order with print). `write` returns the number of characters written.
# Not closable: Zap never closes the standard streams.
struct StdStream:
    io.StdHandle _h

    def write(self, str data) -> int64:
        sys._write(self._h, data)
        return len(data)

    def write_bytes(self, bytes data) -> int64:
        return sys._write(self._h, data)

    def flush(self):
        sys._flush(self._h)

    def fileno(self) -> int64:
        return sys._fileno(self._h)

    def isatty(self) -> bool:
        return io.isatty(sys._fileno(self._h))

    def readable(self) -> bool:
        return False

    def writable(self) -> bool:
        return True

    def seekable(self) -> bool:
        return False

    def closed(self) -> bool:
        return False

# StringIO — an in-memory text stream (#1809), CPython's io.StringIO: built by
# io.StringIO(initial_value=\"\", newline=\"\\n\"). Positions count characters.
# newline=None translates \"\\r\\n\" and \"\\r\" to \"\\n\" on write; \"\\r\" / \"\\r\\n\"
# translate \"\\n\" on write; \"\" ends lines at any of \"\\n\" / \"\\r\" / \"\\r\\n\".
# truncate never extends; seeking past the end and writing pads with \"\\0\";
# nonzero cur / end relative seeks raise OSError. After close_() every operation
# raises ValueError (flush excepted, as in CPython). A TextWriter and a
# TextReader, so it works with print(file=buf).
struct StringIO:
    io.StringBuffer _h

    def read(self, int64 size = -1) -> str:
        return io._sio_read(self._h, size)

    def readline(self, int64 size = -1) -> str:
        return io._sio_readline(self._h, size)

    def readlines(self, int64 hint = -1) -> list[str]:
        auto out = list[str]()
        int64 total = 0
        while True:
            auto line = io._sio_readline(self._h, -1)
            if line == \"\":
                break
            out.append(line)
            total = total + len(line)
            # CPython's StringIO stops once the total EXCEEDS the hint.
            if hint > 0 and total > hint:
                break
        return out

    def write(self, str s) -> int64:
        return io._sio_write(self._h, s)

    def writelines(self, list[str] lines):
        for line in lines:
            io._sio_write(self._h, line)

    def seek(self, int64 pos, int64 whence = 0) -> int64:
        return io._sio_seek(self._h, pos, whence)

    def tell(self) -> int64:
        return io._sio_tell(self._h)

    def truncate(self, Optional[int64] size = None) -> int64:
        match size:
            case Optional.Some(n):
                return io._sio_truncate(self._h, n, False)
            case _:
                return io._sio_truncate(self._h, 0, True)

    def getvalue(self) -> str:
        return io._sio_getvalue(self._h)

    def flush(self):
        pass

    # Python's `close()` spelling (#2525); `close_()` remains an alias.
    def close(self):
        self.close_()

    def close_(self):
        io._sio_close(self._h)

    def closed(self) -> bool:
        return io._sio_closed(self._h)

    def readable(self) -> bool:
        io._sio_check(self._h)
        return True

    def writable(self) -> bool:
        io._sio_check(self._h)
        return True

    def seekable(self) -> bool:
        io._sio_check(self._h)
        return True

    def isatty(self) -> bool:
        io._sio_check(self._h)
        return False

    def __iter__(self) -> StringIO:
        io._sio_check(self._h)
        return self

    def __next__(self) -> (str, bool):
        auto line = io._sio_readline(self._h, -1)
        if line == \"\":
            return (\"\", False)
        return (line, True)

    def __enter__(self) -> StringIO:
        io._sio_check(self._h)
        return self

    def __exit__(self):
        io._sio_close(self._h)

# BytesIO — an in-memory binary stream (#1809), CPython's io.BytesIO: built by
# io.BytesIO(initial_bytes=b\"\"). Positions count bytes; relative seeks clamp at
# 0; truncate never extends; writing past the end pads with zero bytes.
# read_bytes / write_bytes alias read / write so a BytesIO is a BinaryReader /
# BinaryWriter like a binary File. getbuffer() and readinto() are not
# provided (Zap has no memoryview; read() returns a fresh bytes).
struct BytesIO:
    io.BytesBuffer _h

    def read(self, int64 size = -1) -> bytes:
        return io._bio_read(self._h, size)

    def read1(self, int64 size = -1) -> bytes:
        return io._bio_read(self._h, size)

    def read_bytes(self, int64 size = -1) -> bytes:
        return io._bio_read(self._h, size)

    def readline(self, int64 size = -1) -> bytes:
        return io._bio_readline(self._h, size)

    def readlines(self, int64 hint = -1) -> list[bytes]:
        auto out = list[bytes]()
        int64 total = 0
        while True:
            auto line = io._bio_readline(self._h, -1)
            if len(line) == 0:
                break
            out.append(line)
            total = total + len(line)
            if hint > 0 and total >= hint:
                break
        return out

    def write(self, bytes b) -> int64:
        return io._bio_write(self._h, b)

    def write_bytes(self, bytes b) -> int64:
        return io._bio_write(self._h, b)

    def writelines(self, list[bytes] lines):
        for line in lines:
            io._bio_write(self._h, line)

    def seek(self, int64 pos, int64 whence = 0) -> int64:
        return io._bio_seek(self._h, pos, whence)

    def tell(self) -> int64:
        return io._bio_tell(self._h)

    def truncate(self, Optional[int64] size = None) -> int64:
        match size:
            case Optional.Some(n):
                return io._bio_truncate(self._h, n, False)
            case _:
                return io._bio_truncate(self._h, 0, True)

    def getvalue(self) -> bytes:
        return io._bio_getvalue(self._h)

    def flush(self):
        io._bio_check(self._h)

    # Python's `close()` spelling (#2525); `close_()` remains an alias.
    def close(self):
        self.close_()

    def close_(self):
        io._bio_close(self._h)

    def closed(self) -> bool:
        return io._bio_closed(self._h)

    def readable(self) -> bool:
        io._bio_check(self._h)
        return True

    def writable(self) -> bool:
        io._bio_check(self._h)
        return True

    def seekable(self) -> bool:
        io._bio_check(self._h)
        return True

    def isatty(self) -> bool:
        io._bio_check(self._h)
        return False

    def __iter__(self) -> BytesIO:
        io._bio_check(self._h)
        return self

    def __next__(self) -> (bytes, bool):
        auto line = io._bio_readline(self._h, -1)
        if len(line) == 0:
            return (b\"\", False)
        return (line, True)

    def __enter__(self) -> BytesIO:
        io._bio_check(self._h)
        return self

    def __exit__(self):
        io._bio_close(self._h)

# __zap_open — the factory behind the `open(...)` BUILT-IN (#1791). `open` is a
# built-in rather than a prelude `def open` on purpose: a top-level prelude
# function named `open` is emitted as a global `open` symbol that interposes
# libc `open()`, so any program that links OpenSSL (or otherwise opens a file in
# C) crashes when its call lands in Zap's `open`. The built-in (sema/lower)
# applies the CPython `open(file, mode=\"r\", buffering=-1, encoding=\"utf-8\",
# errors=\"strict\", newline=None, closefd=True)` surface (#1793) and forwards
# here positionally: __zap_open for a path, __zap_open_fd for an int `file`
# (wrapping that open descriptor; closefd=False leaves it open on close_).
# The text/binary split, universal-newline translation and encoding/errors
# policy are applied by the shared io decode path (`io._file_*`). `mode` is r / w
# / a / x with optional + and b / t; `encoding` is one of utf-8, ascii or
# latin-1; `errors` is strict, replace or ignore; `newline` is the sentinel
# \"__zap_newline_default__\" (Python's newline=None, universal), \"\",
# \"\\n\", \"\\r\\n\" or \"\\r\".
def __zap_open(str path, str mode, int64 buffering, str encoding, str errors, str newline, bool closefd) -> File:
    auto h = io._file_open(path, -1, mode, buffering, encoding, errors, newline, closefd)
    return File(_h=h, name=path, mode=mode)

def __zap_open_fd(int64 fd, str mode, int64 buffering, str encoding, str errors, str newline, bool closefd) -> File:
    if fd < 0:
        raise ValueError(\"negative file descriptor\")
    auto h = io._file_open(\"\", fd, mode, buffering, encoding, errors, newline, closefd)
    return File(_h=h, name=str(fd), mode=mode)

# TempFile — a named temporary file (#1077, D-0242; #2434 made it readable),
# Zap's take on Python's tempfile.NamedTemporaryFile. fs.temp_file(...) creates a
# uniquely-named file (mkstemp's O_EXCL no-clobber create, opened read+write)
# under the temp dir and wraps its fd in an io FILE handle (#2434), so the object
# has read-back and seek on top of the write / flush / close_ surface, plus the
# on-disk path in `name`. A reference struct over the opaque file handle (like
# File / Writer wrap theirs). A text temp file (binary=False, the default) uses
# str `write` / `read`; a binary one (binary=True) uses `write_bytes` /
# `read_bytes` — the wrong-surface call raises io.UnsupportedOperation. `delete`
# (true by default, matching Python) makes close_ unlink the file after closing
# the fd. close_ is idempotent: io._file_close early-returns once closed, and
# _unlink_quiet tolerates an already-gone file, so a second close_ or the
# with-exit after an explicit close_ is a harmless no-op. `with fs.temp_file()
# as t:` auto-closes (and auto-deletes) on scope exit, even on unwind (D-0069).
struct TempFile:
    io.FileHandle _h
    str name
    bool _delete

    def write(self, str data) -> int64:
        return io._file_write(self._h, data)

    def write_bytes(self, bytes data) -> int64:
        return io._file_write_bytes(self._h, data)

    def read(self, int64 size = -1) -> str:
        return io._file_read(self._h, size)

    def readline(self, int64 size = -1) -> str:
        return io._file_readline(self._h, size)

    def read_bytes(self, int64 size = -1) -> bytes:
        return io._file_read_bytes(self._h, size)

    def seek(self, int64 offset, int64 whence = 0) -> int64:
        return io._file_seek(self._h, offset, whence)

    def tell(self) -> int64:
        return io._file_tell(self._h)

    # #1792: the File positioning / capability surface.
    def truncate(self, Optional[int64] size = None) -> int64:
        match size:
            case Optional.Some(n):
                return io._file_truncate(self._h, n, False)
            case _:
                return io._file_truncate(self._h, 0, True)

    def seekable(self) -> bool:
        return io._file_seekable(self._h)

    def readable(self) -> bool:
        return io._file_readable(self._h)

    def writable(self) -> bool:
        return io._file_writable(self._h)

    def flush(self):
        io._file_flush(self._h)

    # Python's `close()` spelling (#2525); `close_()` remains an alias.
    def close(self):
        self.close_()

    def close_(self):
        io._file_close(self._h)
        if self._delete:
            fs._unlink_quiet(self.name)

    def closed(self) -> bool:
        return io._file_closed(self._h)

    def __enter__(self) -> TempFile:
        io._file_check_enter(self._h)
        return self

    def __exit__(self):
        self.close_()

# SpooledTemporaryFile — an in-memory temp file that spills to disk once it grows
# past `max_size` bytes (#2434), Zap's take on Python's
# tempfile.SpooledTemporaryFile. Binary only (bytes), matching CPython's default.
# While spooled, `_file` is None and the data lives in a growable bytearray with
# an independent read cursor `_pos`; `rollover` (or crossing the threshold on a
# write) materialises an unnamed on-disk File (fs.temporary_file) into `_file` and
# copies the buffer across, after which every op delegates to that File. Built by
# `spooled_temp_file(max_size)`.
struct SpooledTemporaryFile:
    int64 _max
    bytearray _buf
    int64 _pos
    Optional[File] _file

    # True once the data has spilled to disk. Uses `match` (not `if x is not
    # None`) because Optional flow-narrowing is unreliable inside the prelude —
    # the sema TypeMap is span-keyed and prelude code shares the user offset
    # space (#2234), so a narrowed type can be dropped at lowering; a `match`
    # pattern binds a fresh File with a concrete type and is robust.
    def rolled(self) -> bool:
        match self._file:
            case Optional.Some(_):
                return True
            case _:
                return False

    # Materialise the on-disk file and copy the spooled bytes across (idempotent).
    def rollover(self):
        match self._file:
            case Optional.Some(_):
                return
            case _:
                auto nf = fs.temporary_file(binary=True)
                if len(self._buf) > 0:
                    nf.write_bytes(bytes(self._buf))
                self._file = Optional.Some(nf)

    def write_bytes(self, bytes data) -> int64:
        match self._file:
            case Optional.Some(f):
                return f.write_bytes(data)
            case _:
                if len(self._buf) + len(data) > self._max:
                    self.rollover()
                    match self._file:
                        case Optional.Some(g):
                            return g.write_bytes(data)
                        case _:
                            return 0
                for b in data:
                    self._buf.append(b)
                self._pos = len(self._buf)
                return len(data)

    def read_bytes(self, int64 size = -1) -> bytes:
        match self._file:
            case Optional.Some(f):
                return f.read_bytes(size)
            case _:
                int64 start = self._pos
                int64 stop = len(self._buf)
                if size >= 0 and start + size < stop:
                    stop = start + size
                auto out = bytearray()
                int64 i = start
                while i < stop:
                    out.append(self._buf[i])
                    i = i + 1
                self._pos = stop
                return bytes(out)

    def seek(self, int64 offset, int64 whence = 0) -> int64:
        match self._file:
            case Optional.Some(f):
                return f.seek(offset, whence)
            case _:
                int64 base = 0
                if whence == 1:
                    base = self._pos
                elif whence == 2:
                    base = len(self._buf)
                self._pos = base + offset
                return self._pos

    def tell(self) -> int64:
        match self._file:
            case Optional.Some(f):
                return f.tell()
            case _:
                return self._pos

    def flush(self):
        match self._file:
            case Optional.Some(f):
                f.flush()
            case _:
                pass

    # Python's `close()` spelling (#2525); `close_()` remains an alias.
    def close(self):
        self.close_()

    def close_(self):
        match self._file:
            case Optional.Some(f):
                f.close_()
            case _:
                pass

    def __enter__(self) -> SpooledTemporaryFile:
        return self

    def __exit__(self):
        self.close_()

# spooled_temp_file(max_size=65536) -> SpooledTemporaryFile (#2434). An in-memory
# binary temp file that spills to an unnamed on-disk file once it exceeds
# `max_size` bytes.
def spooled_temp_file(int64 max_size = 65536) -> SpooledTemporaryFile:
    return SpooledTemporaryFile(_max=max_size, _buf=bytearray(), _pos=0, _file=None)

# TemporaryDirectory — a context-managed temporary directory (#2035), Zap's take
# on Python's tempfile.TemporaryDirectory. fs.temp_dir(...) creates a uniquely-
# named directory (mkdtemp, absolute path) under the temp dir and returns a
# TemporaryDirectory whose `name` is that path. `with fs.temp_dir() as d:` binds
# `d` to the path STRING (Python's __enter__ returns the name, not the object) and
# removes the whole tree on scope exit (even on unwind) via the D-0069 protocol,
# without following a symlink out of the tree (fs.rmtree semantics). cleanup()
# does it explicitly and is idempotent: fs._rmtree_quiet tolerates an already-gone
# root, so a second cleanup (or the with-exit after an explicit cleanup) is a
# harmless no-op.
struct TemporaryDirectory:
    str name

    def cleanup(self):
        fs._rmtree_quiet(self.name)

    def __enter__(self) -> str:
        return self.name

    def __exit__(self):
        self.cleanup()

# zlib streaming objects (#2104) — the compressor/decompressor returned by
# zlib.compressobj()/zlib.decompressobj(). Each is a thin reference struct over
# an opaque, GC-finalized native z_stream handle (_h, the tls-context pattern):
# the handle runs deflateEnd/inflateEnd and frees its scratch when the collector
# proves it unreachable, so no explicit close is needed. The method/attribute
# surface mirrors CPython's zlib.Compress / zlib.Decompress. Built by the
# __zlib_compressobj / __zlib_decompressobj factories.
struct Compress:
    zlib.CompressHandle _h

    # Compress `data`, returning whatever output is now available (possibly b\"\").
    def compress(self, bytes data) -> bytes:
        return zlib._compressobj_compress(self._h, data)

    # Flush the compressor. `mode` defaults to Z_FINISH (4), which ends the
    # stream; a sync/partial-flush mode keeps it open. Compressing after a
    # Z_FINISH flush raises zlib.error.
    def flush(self, int64 mode = 4) -> bytes:
        return zlib._compressobj_flush(self._h, mode)

    # An independent copy of the compressor's current state (CPython's copy()).
    def copy(self) -> Compress:
        return Compress(_h=zlib._compressobj_copy(self._h))

# The decompressor keeps CPython's attributes current after every call:
# `unused_data` (bytes after the end of the stream), `unconsumed_tail` (input
# left unconsumed under a `max_length` cap) and `eof` (the stream has ended).
struct Decompress:
    zlib.DecompressHandle _h
    bytes unused_data = b\"\"
    bytes unconsumed_tail = b\"\"
    bool eof = False

    # Decompress `data`. With `max_length` > 0 at most that many bytes are
    # returned and the unconsumed input is kept in `unconsumed_tail` to feed back.
    def decompress(self, bytes data, int64 max_length = 0) -> bytes:
        auto out = zlib._decompressobj_decompress(self._h, data, max_length)
        self.unconsumed_tail = zlib._decompressobj_unconsumed_tail(self._h)
        self.unused_data = zlib._decompressobj_unused_data(self._h)
        self.eof = zlib._decompressobj_eof(self._h)
        return out

    # Finish decompression, returning any remaining buffered output. `length`
    # only hints the output buffer size (CPython's DEF_BUF_SIZE default).
    def flush(self, int64 length = 0) -> bytes:
        auto out = zlib._decompressobj_flush(self._h, length)
        self.unused_data = zlib._decompressobj_unused_data(self._h)
        self.eof = zlib._decompressobj_eof(self._h)
        return out

    # An independent copy of the decompressor's current state (CPython's copy()).
    def copy(self) -> Decompress:
        return Decompress(
            _h=zlib._decompressobj_copy(self._h),
            unused_data=self.unused_data,
            unconsumed_tail=self.unconsumed_tail,
            eof=self.eof,
        )

# Decimal — exact base-10 arithmetic (#981, #981, epic #966). A reference
# struct over an arbitrary-precision coefficient with a base-10 exponent.
# Nonzero finite values carry their sign in the coefficient. Special values
# and zero carry a separate sign. Finite +, - and * are exact.
struct Decimal:
    bigint coeff
    int64 exp
    str special = \"\"
    bool negative = False

    def __add__(self, Decimal other) -> Decimal:
        if not self.is_finite() or not other.is_finite():
            return __dec_native(self, \"add\", other)
        int64 te = self.exp
        if other.exp < te:
            te = other.exp
        bigint a = __dec_at(self, te)
        bigint b = __dec_at(other, te)
        return __dec_make(a + b, te, self.is_zero() and other.is_zero() and self.negative and other.negative)

    def __sub__(self, Decimal other) -> Decimal:
        if not self.is_finite() or not other.is_finite():
            return __dec_native(self, \"subtract\", other)
        return self.__add__(other.copy_negate())

    def __neg__(self) -> Decimal:
        if not self.is_finite():
            return __dec_math(self, \"minus\", 28, \"ROUND_HALF_EVEN\")
        if self.is_zero():
            return self.copy_abs()
        return self.copy_negate()

    def __pos__(self) -> Decimal:
        if not self.is_finite():
            return __dec_math(self, \"plus\", 28, \"ROUND_HALF_EVEN\")
        if self.is_zero():
            return self.copy_abs()
        return self

    def __abs__(self) -> Decimal:
        if not self.is_finite():
            return __dec_math(self, \"abs\", 28, \"ROUND_HALF_EVEN\")
        return self.copy_abs()

    def __floordiv__(self, Decimal other) -> Decimal:
        if not self.is_finite() or not other.is_finite() or other.is_zero():
            return __dec_native(self, \"divide_int\", other)
        return self.__divmod__(other)[0]

    def __mod__(self, Decimal other) -> Decimal:
        if not self.is_finite() or not other.is_finite() or other.is_zero():
            return __dec_native(self, \"remainder\", other)
        return self.__divmod__(other)[1]

    def __divmod__(self, Decimal other) -> (Decimal, Decimal):
        if not self.is_finite() or not other.is_finite() or other.is_zero():
            auto remainder = __dec_native(self, \"remainder\", other)
            return (__dec_native(self, \"divide_int\", other), remainder)
        int64 target = min(self.exp, other.exp)
        bigint a = __dec_abs_coeff(__dec_at(self, target))
        bigint b = __dec_abs_coeff(__dec_at(other, target))
        bigint q = a // b
        bigint r = a % b
        bool neg_q = self.is_signed() != other.is_signed()
        if neg_q:
            q = bigint(0) - q
        if self.is_signed():
            r = bigint(0) - r
        return (__dec_make(q, 0, neg_q), __dec_make(r, target, self.is_signed()))

    def remainder_near(self, Decimal other) -> Decimal:
        if not self.is_finite() or not other.is_finite() or other.is_zero():
            return __dec_native(self, \"remainder_near\", other)
        auto pair = self.__divmod__(other)
        auto remainder = pair[1]
        bigint b = __dec_abs_coeff(__dec_at(other, remainder.exp))
        bigint twice = __dec_abs_coeff(remainder.coeff) * bigint(2)
        if twice < b or (twice == b and pair[0].coeff % bigint(2) == bigint(0)):
            return remainder
        if remainder.coeff < bigint(0):
            return Decimal(coeff=remainder.coeff + b, exp=remainder.exp)
        return Decimal(coeff=remainder.coeff - b, exp=remainder.exp)

    def __pow__(self, Decimal other) -> Decimal:
        if self.is_zero() or not self.is_finite() or not other.is_finite():
            return __dec_native(self, \"power\", other)
        return __dec_power(self, other)

    def __mul__(self, Decimal other) -> Decimal:
        if not self.is_finite() or not other.is_finite():
            return __dec_native(self, \"multiply\", other)
        return __dec_make(self.coeff * other.coeff, self.exp + other.exp, self.is_signed() != other.is_signed())

    def __cmp__(self, Decimal other) -> int64:
        if self.is_nan() or other.is_nan():
            raise ValueError(\"decimal: NaN is unordered\")
        if self.is_infinite():
            if other.is_infinite() and self.negative == other.negative:
                return 0
            if self.negative:
                return -1
            return 1
        if other.is_infinite():
            if other.negative:
                return 1
            return -1
        if self.coeff <= bigint(0) and other.coeff >= bigint(0):
            if self.is_zero() and other.is_zero():
                return 0
            return -1
        if self.coeff >= bigint(0) and other.coeff <= bigint(0):
            return 1
        str a = str(__dec_abs_coeff(self.coeff))
        str b = str(__dec_abs_coeff(other.coeff))
        int64 a_adj = self.exp + len(a)
        int64 b_adj = other.exp + len(b)
        int64 sign = 1
        if self.coeff < bigint(0):
            sign = -1
        if a_adj < b_adj:
            return -sign
        if a_adj > b_adj:
            return sign
        # At equal adjusted exponents, dropping right-hand zeros makes a
        # string comparison equivalent to comparing zero-padded significands.
        a = a.rstrip(\"0\")
        b = b.rstrip(\"0\")
        if a < b:
            return -sign
        if a > b:
            return sign
        return 0

    def __eq__(self, Decimal other) -> bool:
        if self.is_snan() or other.is_snan():
            raise ValueError(\"decimal: signaling NaN\")
        if self.is_qnan() or other.is_qnan():
            return False
        return self.__cmp__(other) == 0

    def __hash__(self) -> int64:
        if self.is_snan():
            raise TypeError(\"decimal: signaling NaN is unhashable\")
        if self.is_qnan():
            return id(self).__hash__()
        if self.is_infinite():
            return self.__float__().__hash__()
        if self.is_zero():
            return (0).__hash__()
        str full = str(self.coeff)
        str digits = full.rstrip(\"0\")
        int64 exp = self.exp + len(full) - len(digits)
        if exp >= 0 and exp + len(digits) <= 21:
            bigint integral = bigint(digits) * __dec_pow10(exp)
            if integral >= bigint(-9223372036854775807 - 1) and integral <= bigint(9223372036854775807):
                return int(integral).__hash__()
            if integral >= bigint(0) and integral <= bigint(\"18446744073709551615\"):
                return uint64(integral).__hash__()
        return (digits + \"e\" + str(exp)).__hash__()

    def div(self, Decimal other, int64 prec=28, str rounding=\"ROUND_HALF_EVEN\") -> Decimal:
        return __dec_divide(self, other, prec, rounding)

    def __truediv__(self, Decimal other) -> Decimal:
        return __dec_divide(self, other, 28, \"ROUND_HALF_EVEN\")

    def quantize(self, Decimal exp, str rounding=\"ROUND_HALF_EVEN\") -> Decimal:
        if not self.is_finite() or not exp.is_finite():
            return __dec_math(self, \"quantize\", 28, rounding, str(exp))
        return __dec_quantize(self, exp.exp, rounding)

    def to_integral_value(self, str rounding=\"ROUND_HALF_EVEN\") -> Decimal:
        if not self.is_finite():
            return __dec_math(self, \"integral\", 28, rounding)
        if self.exp >= 0:
            __dec_check_mode(rounding)
            return self
        return __dec_quantize(self, 0, rounding)

    def exponent(self) -> int64:
        if not self.is_finite():
            raise ValueError(\"decimal: nonfinite values have no integer exponent\")
        return self.exp

    def is_zero(self) -> bool:
        return self.is_finite() and self.coeff == bigint(0)

    def __bool__(self) -> bool:
        return not self.is_zero()

    def to_int(self) -> int64:
        if not self.is_zero() and self.exp + __dec_ndigits(self.coeff) > 19:
            raise OverflowError(\"decimal: value does not fit in int64\")
        return int(self.to_bigint())

    def to_bigint(self) -> bigint:
        if self.is_infinite():
            raise OverflowError(\"decimal: cannot convert Infinity to an integer\")
        if self.is_nan():
            raise ValueError(\"decimal: cannot convert NaN to an integer\")
        if self.is_zero():
            return bigint(0)
        if self.exp >= 0:
            return self.coeff * __dec_pow10(self.exp)
        if -self.exp >= __dec_ndigits(self.coeff):
            return bigint(0)
        bigint mag = __dec_abs_coeff(self.coeff) // __dec_pow10(-self.exp)
        if self.coeff < bigint(0):
            return bigint(0) - mag
        return mag

    def __float__(self) -> float:
        if self.is_snan():
            raise ValueError(\"decimal: cannot convert signaling NaN to float\")
        if self.is_qnan():
            if self.negative:
                return -math.nan
            return math.nan
        return float(self.__str__())

    def __round__(self) -> bigint:
        return self.to_integral_value().to_bigint()

    def __round_places(self, bigint ndigits) -> Decimal:
        if ndigits < bigint(-1000000000) or ndigits > bigint(1000000000):
            raise ValueError(\"decimal: round scale outside [-1000000000, 1000000000]\")
        return __dec_quantize(self, -int(ndigits), \"ROUND_HALF_EVEN\")

    def normalize(self) -> Decimal:
        if not self.is_finite():
            return __dec_math(self, \"normalize\", 28, \"ROUND_HALF_EVEN\")
        if self.is_zero():
            return __dec_make(bigint(0), 0, self.negative)
        str full = str(self.coeff)
        str digits = full.rstrip(\"0\")
        return __dec_make(bigint(digits), self.exp + len(full) - len(digits))

    def to_eng_string(self) -> str:
        return __dec_to_str(self, True)

    def adjusted(self) -> int64:
        if not self.is_finite():
            return 0
        return self.exp + __dec_ndigits(self.coeff) - 1

    def as_tuple(self) -> (int64, tuple[int64], int64):
        if not self.is_finite():
            raise ValueError(\"decimal: nonfinite tuple exponents are not integers\")
        int64 sign = 0
        if self.is_signed():
            sign = 1
        str text = str(__dec_abs_coeff(self.coeff))
        list[int64] digits = []
        for i in range(len(text)):
            digits.append(int(text[i:i + 1]))
        return (sign, tuple(digits), self.exp)

    def as_integer_ratio(self) -> (bigint, bigint):
        if self.is_zero() or self.exp >= 0:
            return (self.to_bigint(), bigint(1))
        auto reduced = self.normalize()
        if reduced.exp >= 0:
            return (reduced.to_bigint(), bigint(1))
        bigint denominator = __dec_pow10(-reduced.exp)
        bigint divisor = __dec_gcd(__dec_abs_coeff(reduced.coeff), denominator)
        return (reduced.coeff // divisor, denominator // divisor)

    def to_integral(self, str rounding=\"ROUND_HALF_EVEN\") -> Decimal:
        return self.to_integral_value(rounding)

    # Finite-only arithmetic has no Inexact/Rounded status flags.
    def to_integral_exact(self, str rounding=\"ROUND_HALF_EVEN\") -> Decimal:
        return self.to_integral_value(rounding)

    def compare(self, Decimal other) -> Decimal:
        if self.is_nan() or other.is_nan():
            return __dec_native(self, \"compare\", other)
        return __decimal_from_int(bigint(self.__cmp__(other)))

    def compare_signal(self, Decimal other) -> Decimal:
        if self.is_nan() or other.is_nan():
            raise ValueError(\"decimal: NaN is unordered\")
        return self.compare(other)

    def compare_total(self, Decimal other) -> Decimal:
        return __decimal_from_int(bigint(__dec_total_order(self, other)))

    def compare_total_mag(self, Decimal other) -> Decimal:
        return self.copy_abs().compare_total(other.copy_abs())

    def min(self, Decimal other) -> Decimal:
        if self.is_nan() or other.is_nan():
            return __dec_native(self, \"min\", other)
        if __dec_total_order(self, other) <= 0:
            return self
        return other

    def max(self, Decimal other) -> Decimal:
        if self.is_nan() or other.is_nan():
            return __dec_native(self, \"max\", other)
        if __dec_total_order(self, other) >= 0:
            return self
        return other

    def min_mag(self, Decimal other) -> Decimal:
        if self.is_nan() or other.is_nan():
            return __dec_native(self, \"min_mag\", other)
        int64 magnitudes = self.copy_abs().__cmp__(other.copy_abs())
        if magnitudes == 0:
            return self.min(other)
        if magnitudes < 0:
            return self
        return other

    def max_mag(self, Decimal other) -> Decimal:
        if self.is_nan() or other.is_nan():
            return __dec_native(self, \"max_mag\", other)
        int64 magnitudes = self.copy_abs().__cmp__(other.copy_abs())
        if magnitudes == 0:
            return self.max(other)
        if magnitudes > 0:
            return self
        return other

    def same_quantum(self, Decimal other) -> bool:
        if not self.is_finite() or not other.is_finite():
            return (self.is_nan() and other.is_nan()) or (self.is_infinite() and other.is_infinite())
        return self.exp == other.exp

    def copy_abs(self) -> Decimal:
        if self.is_signed():
            return self.copy_negate()
        return self

    def copy_negate(self) -> Decimal:
        if self.coeff == bigint(0):
            return Decimal(coeff=self.coeff, exp=self.exp, special=self.special, negative=not self.negative)
        return Decimal(coeff=bigint(0) - self.coeff, exp=self.exp)

    def copy_sign(self, Decimal other) -> Decimal:
        if self.is_signed() == other.is_signed():
            return self
        return self.copy_negate()

    def is_signed(self) -> bool:
        return self.negative or self.coeff < bigint(0)

    def is_finite(self) -> bool:
        return self.special == \"\"

    def is_nan(self) -> bool:
        return self.is_qnan() or self.is_snan()

    def is_qnan(self) -> bool:
        return self.special.startswith(\"NaN\")

    def is_snan(self) -> bool:
        return self.special.startswith(\"sNaN\")

    def is_infinite(self) -> bool:
        return self.special == \"Infinity\"

    def is_canonical(self) -> bool:
        return True

    def canonical(self) -> Decimal:
        return self

    def conjugate(self) -> Decimal:
        return self

    def radix(self) -> Decimal:
        return __decimal_from_int(bigint(10))

    def sqrt(self, int64 prec=28, str rounding=\"ROUND_HALF_EVEN\") -> Decimal:
        return __dec_math(self, \"sqrt\", prec, rounding)

    def exp(self, int64 prec=28, str rounding=\"ROUND_HALF_EVEN\") -> Decimal:
        return __dec_math(self, \"exp\", prec, rounding)

    def ln(self, int64 prec=28, str rounding=\"ROUND_HALF_EVEN\") -> Decimal:
        return __dec_math(self, \"ln\", prec, rounding)

    def log10(self, int64 prec=28, str rounding=\"ROUND_HALF_EVEN\") -> Decimal:
        return __dec_math(self, \"log10\", prec, rounding)

    def logb(self, int64 prec=28, str rounding=\"ROUND_HALF_EVEN\") -> Decimal:
        return __dec_math(self, \"logb\", prec, rounding)

    def fma(self, Decimal other, Decimal third, int64 prec=28, str rounding=\"ROUND_HALF_EVEN\") -> Decimal:
        return __dec_math(self, \"fma\", prec, rounding, str(other), str(third))

    def scaleb(self, Decimal other, int64 prec=28, str rounding=\"ROUND_HALF_EVEN\") -> Decimal:
        return __dec_math(self, \"scaleb\", prec, rounding, str(other))

    def __str__(self) -> str:
        return __dec_to_str(self)

    def __repr__(self) -> str:
        return \"Decimal('\" + __dec_to_str(self) + \"')\"


def __dec_math(Decimal value, str op, int64 prec, str rounding, str other=\"\", str third=\"\") -> Decimal:
    # Rounded operations can return subnormals down to Emin - prec + 1.
    auto result = decimal._eval(op, __dec_to_str(value), other, third, prec, rounding)
    return __dec_parse(result, -1000000000 - (prec - 1))


def __dec_native(Decimal value, str op, Decimal other) -> Decimal:
    return __dec_math(value, op, 28, \"ROUND_HALF_EVEN\", str(other))


def __dec_total_order(Decimal a, Decimal b) -> int64:
    if not a.is_finite() or not b.is_finite() or (a.is_zero() and b.is_zero()):
        return __dec_native(a, \"compare_total\", b).to_int()
    int64 value_order = a.__cmp__(b)
    if value_order != 0 or a.exp == b.exp:
        return value_order
    if (a.exp > b.exp) != a.is_signed():
        return 1
    return -1


def __dec_gcd(bigint a, bigint b) -> bigint:
    while b != bigint(0):
        bigint r = a % b
        a = b
        b = r
    return a


def __dec_make(bigint coeff, int64 exp, bool negative=False) -> Decimal:
    # The smallest supported quantum uses Emin=-1000000000 and prec=10000.
    if exp < -1000009999 or exp > 1000000000:
        raise ValueError(\"decimal: result exponent outside the supported range\")
    return Decimal(coeff=coeff, exp=exp, negative=negative and coeff == bigint(0))


def __dec_pow10(int64 k) -> bigint:
    if k < 0 or k > 10000:
        raise ValueError(\"decimal: power of ten exceeds the 10000-digit alignment limit\")
    return bigint(10) ** bigint(k)


def __dec_abs_coeff(bigint n) -> bigint:
    if n < bigint(0):
        return bigint(0) - n
    return n


def __dec_ndigits(bigint a) -> int64:
    return len(str(__dec_abs_coeff(a)))


def __dec_zeros(int64 n) -> str:
    str s = \"\"
    int64 i = 0
    while i < n:
        s = s + \"0\"
        i = i + 1
    return s


def __dec_at(Decimal d, int64 target) -> bigint:
    if d.is_zero() or d.exp == target:
        return d.coeff
    return d.coeff * __dec_pow10(d.exp - target)


def __decimal_from_int(bigint i) -> Decimal:
    return Decimal(coeff=i, exp=0)


def __decimal_from_float(float f) -> Decimal:
    return __decimal_parse(str(f))


def __decimal_parse(str raw) -> Decimal:
    return __dec_parse(raw, -1000000000)


def __dec_parse(str raw, int64 min_exp) -> Decimal:
    # Python whitespace is recognized only at the original input boundary.
    str s = __strip_numeric_whitespace(raw).replace(\"_\", \"\")
    int64 m = len(s)
    if m == 0:
        raise ValueError(\"decimal: empty string\")
    int64 k = 0
    bool neg = False
    if s[k:k + 1] == \"+\" or s[k:k + 1] == \"-\":
        neg = s[k:k + 1] == \"-\"
        k = k + 1
    str text = s[k:m].lower()
    if text == \"inf\" or text == \"infinity\":
        return Decimal(coeff=bigint(0), exp=0, special=\"Infinity\", negative=neg)
    if text.startswith(\"nan\") or text.startswith(\"snan\"):
        str kind = \"NaN\"
        int64 offset = 3
        if text.startswith(\"snan\"):
            kind = \"sNaN\"
            offset = 4
        str payload = text[offset:len(text)]
        if payload != \"\" and not payload.isdigit():
            raise ValueError(\"decimal: invalid NaN payload\")
        return Decimal(coeff=bigint(0), exp=0, special=kind + payload.lstrip(\"0\"), negative=neg)
    int64 start = k
    int64 frac = 0
    bool seen_dot = False
    bool seen_digit = False
    while k < m:
        str c = s[k:k + 1]
        if c == \".\":
            if seen_dot:
                raise ValueError(\"decimal: multiple decimal points\")
            seen_dot = True
            k = k + 1
            continue
        if c == \"e\" or c == \"E\":
            break
        if not c.isdigit():
            raise ValueError(\"decimal: invalid character in literal\")
        seen_digit = True
        if seen_dot:
            frac = frac + 1
        k = k + 1
    if not seen_digit:
        raise ValueError(\"decimal: no digits in literal\")
    bigint coeff = bigint(s[start:k].replace(\".\", \"\"))
    int64 expv = 0
    if k < m and (s[k:k + 1] == \"e\" or s[k:k + 1] == \"E\"):
        k = k + 1
        bool eneg = False
        if k < m and (s[k:k + 1] == \"+\" or s[k:k + 1] == \"-\"):
            eneg = s[k:k + 1] == \"-\"
            k = k + 1
        bool edig = False
        while k < m:
            str c = s[k:k + 1]
            if not c.isdigit():
                raise ValueError(\"decimal: invalid exponent\")
            if expv > (0 - min_exp + frac) // 10:
                raise ValueError(\"decimal: input exponent outside the supported range\")
            expv = expv * 10 + int(c)
            edig = True
            k = k + 1
        if not edig:
            raise ValueError(\"decimal: empty exponent\")
        if eneg:
            expv = 0 - expv
    if neg:
        coeff = bigint(0) - coeff
    int64 exp = expv - frac
    if exp < min_exp or exp > 1000000000:
        raise ValueError(\"decimal: input exponent outside the supported range\")
    return __dec_make(coeff, exp, neg)


def __dec_round_inc(bigint kept, bigint dropped, bigint divisor10, bool sticky, bool neg_flag, str mode) -> bool:
    if dropped == bigint(0) and not sticky:
        return False
    bigint half = divisor10 // bigint(2)
    int64 c = 0
    if dropped < half:
        c = 0 - 1
    elif dropped > half:
        c = 1
    if mode == \"ROUND_DOWN\":
        return False
    if mode == \"ROUND_UP\":
        return True
    if mode == \"ROUND_FLOOR\":
        return neg_flag
    if mode == \"ROUND_CEILING\":
        return not neg_flag
    if mode == \"ROUND_HALF_UP\":
        return c >= 0
    if mode == \"ROUND_HALF_DOWN\":
        if c > 0:
            return True
        if c < 0:
            return False
        return sticky
    if mode == \"ROUND_HALF_EVEN\":
        if c > 0:
            return True
        if c < 0:
            return False
        if sticky:
            return True
        int64 lastd = int(kept % bigint(10))
        return lastd % 2 == 1
    if mode == \"ROUND_05UP\":
        int64 last = int(kept % bigint(10))
        return last == 0 or last == 5
    raise ValueError(\"decimal: unknown rounding mode: \" + mode)


def __dec_quantize(Decimal d, int64 target, str rounding) -> Decimal:
    __dec_check_mode(rounding)
    if not d.is_finite():
        return __dec_math(d, \"quantize\", 28, rounding, str(__dec_make(bigint(1), target)))
    if d.is_zero() or target <= d.exp:
        return __dec_make(__dec_at(d, target), target, d.is_signed())
    int64 extra = target - d.exp
    bool neg_flag = d.coeff < bigint(0)
    bigint mag = __dec_abs_coeff(d.coeff)
    bigint kept = bigint(0)
    # When the magnitude is strictly below one tenth of the target unit,
    # these sentinels preserve its nonzero, below-half rounding category.
    bigint divisor10 = bigint(10)
    bigint dropped = bigint(1)
    if extra <= __dec_ndigits(mag):
        divisor10 = __dec_pow10(extra)
        kept = mag // divisor10
        dropped = mag % divisor10
    if __dec_round_inc(kept, dropped, divisor10, False, neg_flag, rounding):
        kept = kept + bigint(1)
    if neg_flag:
        kept = bigint(0) - kept
    return __dec_make(kept, target, neg_flag)


# Integral powers are exact, with the standard per-call division defaults for
# reciprocals. A fractional power uses a reduced rational exponent and rounds
# the exact root comparison at 28 digits; no intermediate binary float.
def __dec_power(Decimal base, Decimal exponent) -> Decimal:
    if exponent.is_zero():
        return __decimal_from_int(bigint(1))
    bigint numerator = exponent.coeff
    bigint denominator = bigint(1)
    if exponent.exp > 0:
        numerator = numerator * __dec_pow10(exponent.exp)
    elif exponent.exp < 0:
        denominator = __dec_pow10(-exponent.exp)
        bigint divisor = __dec_gcd(__dec_abs_coeff(numerator), denominator)
        numerator = numerator // divisor
        denominator = denominator // divisor
    bigint magnitude = __dec_abs_coeff(numerator)
    if magnitude > bigint(10000) or denominator > bigint(256):
        raise ValueError(\"decimal: power exceeds the numerator or root-degree limit\")
    int64 power = int(magnitude)
    if (__dec_ndigits(base.coeff) - 1) * power > 10000:
        raise ValueError(\"decimal: power exceeds the coefficient size limit\")
    if denominator == bigint(1):
        auto result = __dec_make(base.coeff ** magnitude, base.exp * power)
        if numerator < bigint(0):
            return __dec_divide(__decimal_from_int(bigint(1)), result, 28, \"ROUND_HALF_EVEN\")
        return result
    if base.coeff < bigint(0):
        raise ValueError(\"decimal: fractional power of a negative value\")
    bigint top = base.coeff ** magnitude
    bigint bottom = bigint(1)
    int64 shift = base.exp * power
    if numerator < bigint(0):
        bottom = top
        top = bigint(1)
        shift = -shift
    return __dec_root_ratio(top, bottom, shift, denominator)


def __dec_root_ratio(bigint top, bigint bottom, int64 shift, bigint degree) -> Decimal:
    int64 digits = __dec_ndigits(top) - __dec_ndigits(bottom)
    if Decimal(coeff=top, exp=0) < Decimal(coeff=bottom, exp=digits):
        digits = digits - 1
    int64 order = int(degree)
    int64 exp = (shift + digits) // order - 27
    int64 scale = shift - exp * order
    if scale >= 0:
        top = top * __dec_pow10(scale)
    else:
        bottom = bottom * __dec_pow10(-scale)
    bigint low = __dec_pow10(27)
    bigint high = __dec_pow10(28)
    while high - low > bigint(1):
        bigint mid = (low + high) // bigint(2)
        if (mid ** degree) * bottom <= top:
            low = mid
        else:
            high = mid
    bigint midpoint = (bigint(2) * low + bigint(1)) ** degree * bottom
    bigint scaled = (bigint(2) ** degree) * top
    if scaled > midpoint or (scaled == midpoint and low % bigint(2) != bigint(0)):
        low = low + bigint(1)
    if low == __dec_pow10(28):
        low = low // bigint(10)
        exp = exp + 1
    return __dec_make(low, exp)


def __dec_check_mode(str mode):
    if mode == \"ROUND_HALF_EVEN\" or mode == \"ROUND_HALF_UP\" or mode == \"ROUND_HALF_DOWN\" or mode == \"ROUND_DOWN\" or mode == \"ROUND_UP\" or mode == \"ROUND_FLOOR\" or mode == \"ROUND_CEILING\" or mode == \"ROUND_05UP\":
        return
    raise ValueError(\"decimal: unknown rounding mode: \" + mode)


def __dec_divide(Decimal num, Decimal den, int64 prec, str rounding) -> Decimal:
    __dec_check_mode(rounding)
    if prec < 1 or prec > 10000:
        raise ValueError(\"decimal: division precision must be in [1, 10000]\")
    if not num.is_finite() or not den.is_finite() or den.is_zero():
        return __dec_math(num, \"divide\", prec, rounding, str(den))
    bool neg_flag = num.is_signed() != den.is_signed()
    if num.is_zero():
        return __dec_make(bigint(0), num.exp - den.exp, neg_flag)
    bigint a = __dec_abs_coeff(num.coeff)
    bigint b = __dec_abs_coeff(den.coeff)
    int64 e0 = num.exp - den.exp
    int64 da = __dec_ndigits(a)
    int64 db = __dec_ndigits(b)
    int64 sh = prec + db - da + 2
    bigint aS = a
    bigint bS = b
    # This shift is bounded by the number of input coefficient digits
    # plus the requested precision and two guard digits. It never depends
    # on the operand exponents.
    if sh >= 0:
        aS = a * (bigint(10) ** bigint(sh))
    else:
        bS = b * (bigint(10) ** bigint(-sh))
    bigint q = aS // bS
    bigint r = aS % bS
    int64 dq = __dec_ndigits(q)
    int64 extra = dq - prec
    if extra < 1:
        extra = 1
    bigint divisor10 = __dec_pow10(extra)
    bigint kept = q // divisor10
    bigint dropped = q % divisor10
    bool sticky = r != bigint(0)
    bool inc = __dec_round_inc(kept, dropped, divisor10, sticky, neg_flag, rounding)
    if inc:
        kept = kept + bigint(1)
    int64 resexp = e0 - sh + extra
    bool exact = r == bigint(0) and dropped == bigint(0) and not inc
    if __dec_ndigits(kept) > prec:
        kept = kept // bigint(10)
        resexp = resexp + 1
    if exact:
        while kept % bigint(10) == bigint(0) and resexp < e0 and kept != bigint(0):
            kept = kept // bigint(10)
            resexp = resexp + 1
    if neg_flag:
        kept = bigint(0) - kept
    return __dec_make(kept, resexp, neg_flag)


def __dec_to_str(Decimal d, bool engineering=False) -> str:
    str sign = \"\"
    if d.is_signed():
        sign = \"-\"
    if not d.is_finite():
        return sign + d.special
    str digits = str(__dec_abs_coeff(d.coeff))
    int64 nd = len(digits)
    int64 adj = d.exp + (nd - 1)
    str body = \"\"
    if d.exp <= 0 and adj >= 0 - 6:
        if d.exp == 0:
            body = digits
        else:
            int64 dotpos = nd + d.exp
            if dotpos <= 0:
                body = \"0.\" + __dec_zeros(0 - dotpos) + digits
            else:
                body = digits[0:dotpos] + \".\" + digits[dotpos:nd]
    else:
        int64 e = adj
        int64 places = 1
        if engineering:
            if d.is_zero():
                e = -( (-d.exp) // 3) * 3
            else:
                e = (adj // 3) * 3
                places = adj - e + 1
        str mant = digits
        if places > nd:
            mant = digits + __dec_zeros(places - nd)
        elif places < nd:
            mant = digits[0:places] + \".\" + digits[places:nd]
        if engineering and d.is_zero() and e > d.exp:
            mant = \"0.\" + __dec_zeros(e - d.exp)
        if engineering and e == 0:
            return sign + mant
        str esign = \"+\"
        int64 ea = e
        if e < 0:
            esign = \"-\"
            ea = -e
        body = mant + \"E\" + esign + str(ea)
    return sign + body


# Exact immutable rational over bigint, normalized to a positive denominator.
# Construction and explicit conversions use the fractions seam. Mixed rational
# operators require explicit construction of the other operand. Integral powers
# use a bigint exponent. See decisions/stdlib/1838-fractions-parity.md.
struct Fraction:
    bigint num
    bigint den

    def __add__(self, Fraction other) -> Fraction:
        return __frac_make(self.num * other.den + other.num * self.den, self.den * other.den)

    def __sub__(self, Fraction other) -> Fraction:
        return __frac_make(self.num * other.den - other.num * self.den, self.den * other.den)

    def __neg__(self) -> Fraction:
        return Fraction(num=bigint(0) - self.num, den=self.den)

    def __mul__(self, Fraction other) -> Fraction:
        return __frac_make(self.num * other.num, self.den * other.den)

    def __truediv__(self, Fraction other) -> Fraction:
        # a/b / c/d = a*d / b*c; a zero divisor drives den to 0.
        return __frac_make(self.num * other.den, self.den * other.num)

    def __pos__(self) -> Fraction:
        return self

    def __abs__(self) -> Fraction:
        return __frac_abs(self)

    def __pow__(self, bigint exponent) -> Fraction:
        if exponent < bigint(0):
            return __frac_make(self.den ** -exponent, self.num ** -exponent)
        return Fraction(num=self.num ** exponent, den=self.den ** exponent)

    def __floordiv__(self, Fraction other) -> bigint:
        return (self.num * other.den) // (self.den * other.num)

    def __mod__(self, Fraction other) -> Fraction:
        return self.__divmod__(other)[1]

    def __divmod__(self, Fraction other) -> (bigint, Fraction):
        bigint quotient = self // other
        return (quotient, self - __fraction_from_int(quotient) * other)

    def __cmp__(self, Fraction other) -> int64:
        # den > 0 for both, so cross-multiplication preserves the sign.
        bigint lhs = self.num * other.den
        bigint rhs = other.num * self.den
        if lhs < rhs:
            return 0 - 1
        if lhs > rhs:
            return 1
        return 0

    def __eq__(self, Fraction other) -> bool:
        # Both operands are reduced + sign-normalized, so structural equality
        # is value equality.
        return self.num == other.num and self.den == other.den

    def __bool__(self) -> bool:
        return self.num != bigint(0)

    def __hash__(self) -> int64:
        # Canonical components give every equal Fraction the same text and hash.
        return self.__str__().__hash__()

    def numerator(self) -> bigint:
        return self.num

    def denominator(self) -> bigint:
        return self.den

    def as_integer_ratio(self) -> (bigint, bigint):
        return (self.num, self.den)

    def is_integer(self) -> bool:
        return self.den == bigint(1)

    def real(self) -> Fraction:
        return self

    def imag(self) -> bigint:
        return bigint(0)

    def conjugate(self) -> Fraction:
        return self

    def __floor__(self) -> bigint:
        return self.num // self.den

    def __ceil__(self) -> bigint:
        return -((-self.num) // self.den)

    def to_bigint(self) -> bigint:
        if self.num < bigint(0):
            return self.__ceil__()
        return self.__floor__()

    def __round__(self) -> bigint:
        return __frac_round_ratio(self.num, self.den)

    def __round_places(self, bigint ndigits) -> Fraction:
        if ndigits < bigint(-10000) or ndigits > bigint(10000):
            raise ValueError(\"fractions: round places must be in [-10000, 10000]\")
        int64 places = int(ndigits)
        if places >= 0:
            bigint scale = __frac_pow10(places)
            return __frac_make(__frac_round_ratio(self.num * scale, self.den), scale)
        bigint unit = __frac_pow10(-places)
        return __fraction_from_int(__frac_round_ratio(self.num, self.den * unit) * unit)

    def __fixed_text(self, int64 places) -> str:
        bigint q = __frac_round_ratio(self.num * __frac_pow10(places), self.den)
        str coeff = str(q)
        if q == bigint(0) and self.num < bigint(0):
            coeff = \"-0\"
        return coeff + \"e-\" + str(places)

    def __float__(self) -> float64:
        return self.to_float()

    def to_float(self) -> float64:
        # Locate the exponent of the exact quotient. Clamp to the normal
        # exponent floor so subnormals use the fixed quantum 2**-1074.
        if self.num == bigint(0):
            return 0.0
        bigint n = self.num
        bool negative = n < bigint(0)
        if negative:
            n = -n
        if n >= self.den * __frac_pow2(1024):
            raise OverflowError(\"fractions: quotient exceeds float64 range\")
        int64 low = -1022
        int64 high = 1024
        while high - low > 1:
            int64 mid = (low + high) // 2
            bool at_least = False
            if mid < 0:
                at_least = n * __frac_pow2(-mid) >= self.den
            else:
                at_least = n >= self.den * __frac_pow2(mid)
            if at_least:
                low = mid
            else:
                high = mid
        int64 shift = 52 - low
        bigint d = self.den
        if shift >= 0:
            n = n * __frac_pow2(shift)
        else:
            d = d * __frac_pow2(-shift)
        bigint significand = __frac_round_ratio(n, d)
        if low == 1023 and significand == bigint(9007199254740992):
            raise OverflowError(\"fractions: rounded quotient exceeds float64 range\")
        float64 rounded = math.ldexp(float(significand), -shift)
        if negative:
            return -rounded
        return rounded

    def limit_denominator(self, bigint max_denominator=1000000) -> Fraction:
        # Use signed floor quotients so a half-way tie between integers
        # selects the smaller integer, including on the negative side.
        if max_denominator < bigint(1):
            raise ValueError(\"fractions: max_denominator must be at least 1\")
        if self.den <= max_denominator:
            return self
        bigint n = self.num
        bigint d = self.den
        bigint p0 = bigint(0)
        bigint q0 = bigint(1)
        bigint p1 = bigint(1)
        bigint q1 = bigint(0)
        while True:
            bigint a = n // d
            bigint q2 = q0 + a * q1
            if q2 > max_denominator:
                break
            bigint np1 = p0 + a * p1
            p0 = p1
            q0 = q1
            p1 = np1
            q1 = q2
            bigint nn = d
            bigint nd = n - a * d
            n = nn
            d = nd
        bigint k = (max_denominator - q0) // q1
        Fraction bound1 = __frac_make(p0 + k * p1, q0 + k * q1)
        Fraction bound2 = __frac_make(p1, q1)
        Fraction diff1 = __frac_abs(bound1 - self)
        Fraction diff2 = __frac_abs(bound2 - self)
        if diff2 <= diff1:
            return bound2
        return bound1

    def __str__(self) -> str:
        if self.den == bigint(1):
            return str(self.num)
        return str(self.num) + \"/\" + str(self.den)

    def __repr__(self) -> str:
        return \"Fraction(\" + str(self.num) + \", \" + str(self.den) + \")\"


def __frac_gcd(bigint a, bigint b) -> bigint:
    # Euclid's algorithm; `a` and `b` must be non-negative.
    bigint x = a
    bigint y = b
    while y != bigint(0):
        bigint t = x % y
        x = y
        y = t
    return x


def __frac_abs(Fraction f) -> Fraction:
    if f.num < bigint(0):
        return Fraction(num=bigint(0) - f.num, den=f.den)
    return f


def __frac_pow2(int64 k) -> bigint:
    return bigint(2) ** bigint(k)


def __frac_round_ratio(bigint n, bigint d) -> bigint:
    # Round to the nearest integer. A positive denominator means floor
    # division leaves a positive remainder even for a negative numerator.
    bigint q = n // d
    bigint twice = bigint(2) * (n - q * d)
    if twice > d or (twice == d and q % bigint(2) != bigint(0)):
        return q + bigint(1)
    return q


def __frac_pow10(int64 k) -> bigint:
    return bigint(10) ** bigint(k)


def __frac_make(bigint n, bigint d) -> Fraction:
    # Normalize to lowest terms with den > 0, zero as 0/1. A zero denominator
    # raises a catchable arithmetic error.
    if d == bigint(0):
        raise ZeroDivisionError(\"fractions: denominator must not be zero\")
    bigint num = n
    bigint den = d
    if den < bigint(0):
        num = bigint(0) - num
        den = bigint(0) - den
    if num == bigint(0):
        return Fraction(num=bigint(0), den=bigint(1))
    bigint mag = num
    if mag < bigint(0):
        mag = bigint(0) - mag
    bigint g = __frac_gcd(mag, den)
    return Fraction(num=num // g, den=den // g)


def __fraction_from_int(bigint i) -> Fraction:
    return Fraction(num=i, den=bigint(1))


def __fraction_from_decimal(Decimal dec) -> Fraction:
    auto n, d = dec.as_integer_ratio()
    return __frac_make(n, d)


def __fraction_from_float(float64 value) -> Fraction:
    if math.isnan(value):
        raise ValueError(\"fractions: cannot convert NaN to Fraction\")
    if math.isinf(value):
        raise OverflowError(\"fractions: cannot convert infinity to Fraction\")
    if value == 0.0:
        return __fraction_from_int(bigint(0))
    auto mantissa, exponent = math.frexp(value)
    # Move the exact binary64 significand into an integer. The correction
    # accounts for the same power of two on the other side of the ratio.
    bigint numerator = bigint(math.ldexp(mantissa, 53))
    int64 shift = exponent - 53
    if shift >= 0:
        return __fraction_from_int(numerator * __frac_pow2(shift))
    return __frac_make(numerator, __frac_pow2(-shift))


def __strip_numeric_whitespace(str raw) -> str:
    str whitespace = \" \\t\\n\\r\\x0b\\x0c\\x1c\\x1d\\x1e\\x1f\\u0085\\u00a0\\u1680\\u2000\\u2001\\u2002\\u2003\\u2004\\u2005\\u2006\\u2007\\u2008\\u2009\\u200a\\u2028\\u2029\\u202f\\u205f\\u3000\"
    return raw.strip(whitespace)


def __frac_parse_int(str s) -> bigint:
    # A plain signed integer (ratio numerator / denominator component).
    int64 m = len(s)
    if m == 0:
        raise ValueError(\"fractions: empty integer in literal\")
    int64 k = 0
    bool neg = False
    if s[k:k + 1] == \"+\" or s[k:k + 1] == \"-\":
        neg = s[k:k + 1] == \"-\"
        k = k + 1
    bigint acc = bigint(0)
    bigint ten = bigint(10)
    bool seen = False
    while k < m:
        str c = s[k:k + 1]
        if not c.isdigit():
            raise ValueError(\"fractions: invalid integer in literal\")
        acc = acc * ten + bigint(int(c))
        seen = True
        k = k + 1
    if not seen:
        raise ValueError(\"fractions: no digits in integer literal\")
    if neg:
        acc = bigint(0) - acc
    return acc


def __frac_parse_decimal(str s) -> Fraction:
    # A decimal / integer literal: optional sign, digits, optional `.frac`,
    # optional `e`/`E` exponent. Produces coeff * 10**exp, then num/den.
    int64 m = len(s)
    int64 k = 0
    bool neg = False
    if k < m and (s[k:k + 1] == \"+\" or s[k:k + 1] == \"-\"):
        neg = s[k:k + 1] == \"-\"
        k = k + 1
    bigint coeff = bigint(0)
    bigint ten = bigint(10)
    int64 frac = 0
    bool seen_dot = False
    bool seen_digit = False
    while k < m:
        str c = s[k:k + 1]
        if c == \".\":
            if seen_dot:
                raise ValueError(\"fractions: multiple decimal points\")
            seen_dot = True
            k = k + 1
            continue
        if c == \"e\" or c == \"E\":
            break
        if not c.isdigit():
            raise ValueError(\"fractions: invalid character in literal\")
        coeff = coeff * ten + bigint(int(c))
        seen_digit = True
        if seen_dot:
            frac = frac + 1
        k = k + 1
    if not seen_digit:
        raise ValueError(\"fractions: no digits in literal\")
    int64 expv = 0
    if k < m and (s[k:k + 1] == \"e\" or s[k:k + 1] == \"E\"):
        k = k + 1
        bool eneg = False
        if k < m and (s[k:k + 1] == \"+\" or s[k:k + 1] == \"-\"):
            eneg = s[k:k + 1] == \"-\"
            k = k + 1
        bool edig = False
        while k < m:
            str c = s[k:k + 1]
            if not c.isdigit():
                raise ValueError(\"fractions: invalid exponent\")
            expv = expv * 10 + int(c)
            if expv > 10000:
                raise ValueError(\"fractions: exponent magnitude exceeds 10000\")
            edig = True
            k = k + 1
        if not edig:
            raise ValueError(\"fractions: empty exponent\")
        if eneg:
            expv = 0 - expv
    if neg:
        coeff = bigint(0) - coeff
    if frac > expv + 10000:
        raise ValueError(\"fractions: decimal scale exceeds 10000\")
    int64 e = expv - frac
    if e >= 0:
        return __frac_make(coeff * __frac_pow10(e), bigint(1))
    return __frac_make(coeff, __frac_pow10(0 - e))


def __fraction_parse(str raw) -> Fraction:
    str s = __strip_numeric_whitespace(raw)
    int64 m = len(s)
    if m == 0:
        raise ValueError(\"fractions: empty string\")
    # A separator is legal only between two digits, in every component.
    for i in range(m):
        if s[i:i + 1] == \"_\":
            if i == 0 or i + 1 == m or not s[i - 1:i].isdigit() or not s[i + 1:i + 2].isdigit():
                raise ValueError(\"fractions: underscore must separate digits\")
    s = s.replace(\"_\", \"\")
    m = len(s)
    # A ratio `num/den` or a decimal literal.
    int64 slash = 0 - 1
    int64 p = 0
    while p < m:
        if s[p:p + 1] == \"/\":
            slash = p
            break
        p = p + 1
    if slash >= 0:
        str dens = __strip_numeric_whitespace(s[slash + 1:m])
        # Like CPython: a sign is allowed only on the numerator; the
        # denominator of a `num/den` ratio is unsigned.
        if len(dens) > 0 and (dens[0:1] == \"+\" or dens[0:1] == \"-\"):
            raise ValueError(\"fractions: signed denominator in ratio literal\")
        bigint pn = __frac_parse_int(__strip_numeric_whitespace(s[0:slash]))
        bigint pd = __frac_parse_int(dens)
        return __frac_make(pn, pd)
    return __frac_parse_decimal(s)

enum JsonValue:
    Null
    Bool(bool b)
    Int(bigint i)
    Float(float64 f)
    Str(str s)
    Array(list[JsonValue] items)
    Object(dict[str, JsonValue] fields)
    Decimal(Decimal d)


    def get(self, str key, JsonValue default = JsonValue.Null) -> JsonValue:
        match self:
            case JsonValue.Object(fields):
                if key in fields:
                    return fields[key]
                return default
            case _:
                raise TypeError(\"JsonValue.get requires an object\")

    def at(self, int64 index) -> JsonValue:
        match self:
            case JsonValue.Array(items):
                return items[index]
            case JsonValue.Str(text):
                return JsonValue.Str(str(text[index]))
            case _:
                raise TypeError(\"JSON integer indexing requires an array or string\")

    def __getitem__(self, int64 index) -> JsonValue:
        return self.at(index)

    def as_null(self):
        match self:
            case JsonValue.Null:
                return
            case _:
                raise TypeError(\"expected JsonValue.Null\")

    def as_bool(self) -> bool:
        match self:
            case JsonValue.Bool(b):
                return b
            case _:
                raise TypeError(\"expected JsonValue.Bool\")

    def as_int(self) -> bigint:
        match self:
            case JsonValue.Int(i):
                return i
            case _:
                raise TypeError(\"expected JsonValue.Int\")

    def as_float(self) -> float64:
        match self:
            case JsonValue.Float(f):
                return f
            case JsonValue.Int(i):
                return float64(i)
            case _:
                raise TypeError(\"expected JsonValue.Float or JsonValue.Int\")

    def as_str(self) -> str:
        match self:
            case JsonValue.Str(text):
                return text
            case _:
                raise TypeError(\"expected JsonValue.Str\")

    def as_array(self) -> list[JsonValue]:
        match self:
            case JsonValue.Array(items):
                return items
            case _:
                raise TypeError(\"expected JsonValue.Array\")

    def as_object(self) -> dict[str, JsonValue]:
        match self:
            case JsonValue.Object(fields):
                return fields
            case _:
                raise TypeError(\"expected JsonValue.Object\")

    def as_decimal(self) -> Decimal:
        match self:
            case JsonValue.Decimal(d):
                return d
            case _:
                raise TypeError(\"expected JsonValue.Decimal\")

    def __len__(self) -> int64:
        match self:
            case JsonValue.Array(items):
                return len(items)
            case JsonValue.Object(fields):
                return len(fields)
            case JsonValue.Str(text):
                return len(text)
            case _:
                raise TypeError(\"JSON length requires an array, object, or string\")

    def __iter__(self) -> JsonValueIterator:
        list[JsonValue] values = []
        match self:
            case JsonValue.Array(items):
                return JsonValueIterator(items, 0)
            case JsonValue.Object(fields):
                for key in fields:
                    values.append(JsonValue.Str(key))
            case JsonValue.Str(text):
                for ch in text:
                    values.append(JsonValue.Str(str(ch)))
            case _:
                raise TypeError(\"JSON iteration requires an array, object, or string\")
        return JsonValueIterator(values, 0)

    def __contains__(self, JsonValue needle) -> bool:
        match self:
            case JsonValue.Array(items):
                for item in items:
                    if item == needle:
                        return True
                return False
            case JsonValue.Object(fields):
                # Only a string can be a key; anything else is absent, as in
                # Python's `1 in {\"a\": 1}`.
                match needle:
                    case JsonValue.Str(key):
                        return key in fields
                    case _:
                        return False
            case JsonValue.Str(text):
                return needle.as_str() in text
            case _:
                raise TypeError(\"JSON membership requires an array, object, or string\")

    def __eq__(self, JsonValue other) -> bool:
        return __json_equal(self, other)

    # `str`, `print` and interpolation never raise for an in-memory value:
    # non-finite numbers use Python's spellings (`NaN`, `Infinity`,
    # `-Infinity`) and a container met again on its own path prints as
    # `[...]` / `{...}`, like Python's repr of a recursive list.
    def __str__(self) -> str:
        list[str] parts = []
        list[int64] path = []
        auto fmt = __JsonFormat(False, \"\", \",\", \":\", True, False, True)
        __json_dump(self, parts, path, fmt)
        return json._join(parts)

struct JsonValueIterator:
    list[JsonValue] _items
    int64 _index

    def __iter__(self) -> JsonValueIterator:
        return self

    def __next__(self) -> (JsonValue, bool):
        if self._index >= len(self._items):
            return (JsonValue.Null, False)
        auto item = self._items[self._index]
        self._index += 1
        return (item, True)

def __json_index_key(JsonValue value, str key) -> JsonValue:
    return value.as_object()[key]

def __json_contains_text(JsonValue value, str key) -> bool:
    return value.__contains__(JsonValue.Str(key))

def __json_equal_float(float64 f, JsonValue other) -> bool:
    match other:
        case JsonValue.Float(g):
            return f == g
        case JsonValue.Int(i):
            return math.isfinite(f) and f == math.trunc(f) and bigint(f) == i
        case JsonValue.Bool(b):
            return f == (1.0 if b else 0.0)
        case JsonValue.Decimal(d):
            if d.is_nan() or math.isnan(f):
                return False
            if not d.is_finite() or not math.isfinite(f):
                return not d.is_finite() and math.isinf(f) and d.is_signed() == math.signbit(f)
            if f == 0.0:
                return d.is_zero()
            # Expand the bounded binary64 exponent, even when d carries a
            # much larger decimal exponent. Decimal comparison first checks
            # each adjusted exponent and never scales the input coefficient.
            auto mantissa, exponent = math.frexp(f)
            bigint coefficient = bigint(math.ldexp(mantissa, 53))
            int64 shift = exponent - 53
            if shift >= 0:
                return d == __decimal_from_int(coefficient * __frac_pow2(shift))
            return d == Decimal(coeff=coefficient * bigint(5) ** bigint(-shift), exp=shift)
        case _:
            return False

def __json_equal_int(bigint i, JsonValue other) -> bool:
    match other:
        case JsonValue.Int(j):
            return i == j
        case JsonValue.Bool(b):
            return i == bigint(1 if b else 0)
        case JsonValue.Float(f):
            return __json_equal_float(f, JsonValue.Int(i))
        case JsonValue.Decimal(d):
            return d == __decimal_from_int(i)
        case _:
            return False

def __json_equal(JsonValue a, JsonValue b) -> bool:
    # Iterative, so deep values do not exhaust the native stack. A pair of
    # containers already being compared is assumed equal when met again, so
    # cyclic values compare without looping.
    list[JsonValue] left = [a]
    list[JsonValue] right = [b]
    set[str] seen = set[str]()
    while len(left) > 0:
        auto x = left.pop()
        auto y = right.pop()
        match x:
            case JsonValue.Array(xs):
                match y:
                    case JsonValue.Array(ys):
                        if len(xs) != len(ys):
                            return False
                        str pair = str(id(xs)) + \":\" + str(id(ys))
                        if pair not in seen:
                            seen.add(pair)
                            for i in range(len(xs)):
                                left.append(xs[i])
                                right.append(ys[i])
                    case _:
                        return False
            case JsonValue.Object(xs):
                match y:
                    case JsonValue.Object(ys):
                        if len(xs) != len(ys):
                            return False
                        str pair = str(id(xs)) + \":\" + str(id(ys))
                        if pair not in seen:
                            seen.add(pair)
                            for k in xs:
                                if k not in ys:
                                    return False
                                left.append(xs[k])
                                right.append(ys[k])
                    case _:
                        return False
            case _:
                if not __json_scalar_equal(x, y):
                    return False
    return True

def __json_scalar_equal(JsonValue a, JsonValue b) -> bool:
    match a:
        case JsonValue.Null:
            match b:
                case JsonValue.Null:
                    return True
                case _:
                    return False
        case JsonValue.Bool(x):
            return __json_equal_int(bigint(1 if x else 0), b)
        case JsonValue.Int(x):
            return __json_equal_int(x, b)
        case JsonValue.Float(x):
            return __json_equal_float(x, b)
        case JsonValue.Decimal(x):
            match b:
                case JsonValue.Decimal(y):
                    return x == y
                case JsonValue.Float(y):
                    return __json_equal_float(y, a)
                case JsonValue.Int(y):
                    return __json_equal_int(y, a)
                case JsonValue.Bool(y):
                    return __json_equal_int(bigint(1 if y else 0), a)
                case _:
                    return False
        case JsonValue.Str(x):
            match b:
                case JsonValue.Str(y):
                    return x == y
                case _:
                    return False
        case _:
            return False
# `exact` selects how a fraction/exponent literal is carried (#1806): False keeps
# a lossy `Float(float64)` (the default), True reads it into an exact
# `Decimal(Decimal)`. An INTEGER literal is ALWAYS an arbitrary-precision
# `Int(bigint)` — reconstructed from the raw token text, so a value of any
# magnitude keeps every digit and re-serializes byte-exactly — regardless of
# `exact`.
def __json_value(bytes c, int64 k, bool exact) -> JsonValue:
    if k == 1:
        return JsonValue.Null
    if k == 2:
        return JsonValue.Bool(True)
    if k == 3:
        return JsonValue.Bool(False)
    if k == 4:
        return JsonValue.Int(bigint(json._lex_num(c)))
    if k == 5:
        if exact:
            return JsonValue.Decimal(__decimal_parse(json._lex_num(c)))
        return JsonValue.Float(json._lex_float(c))
    if k == 6:
        return JsonValue.Str(json._lex_str(c))
    if k == 9:
        return __json_array(c, exact)
    if k == 7:
        return __json_object(c, exact)
    return JsonValue.Null

# The DOM builders assume `_lex_new` already validated a complete document
# (zap_json_open), so a well-formed array always closes with EndArray
# and a well-formed object with EndObject. The explicit End (token 0) guard below
# is defence-in-depth: without it a truncated array (e.g. `[1,`) would spin
# forever re-reading End at EOF. It raises a catchable error instead.
def __json_array(bytes c, bool exact) -> JsonValue:
    list[JsonValue] xs = []
    auto k = json._lex_next(c)
    while k != 10:
        if k == 0:
            raise \"truncated JSON array: unexpected end of input\"
        xs.append(__json_value(c, k, exact))
        k = json._lex_next(c)
        if k == 12:
            k = json._lex_next(c)
    return JsonValue.Array(xs)

def __json_object(bytes c, bool exact) -> JsonValue:
    dict[str, JsonValue] m = {}
    auto k = json._lex_next(c)
    while k == 6:
        auto key = json._lex_str(c)
        json._lex_next(c)
        auto vk = json._lex_next(c)
        m[key] = __json_value(c, vk, exact)
        k = json._lex_next(c)
        if k == 12:
            k = json._lex_next(c)
    return JsonValue.Object(m)

def __json_loads(str s) -> JsonValue:
    auto c = json._lex_new(s)
    auto k = json._lex_next(c)
    return __json_value(c, k, False)

# `json.loads(s, parse_float=...)` (#1806). `parse_float` picks the fraction
# carrier: \"float\" (default, lossy float64) or \"decimal\" (exact Decimal). An
# unknown tag raises `ValueError` up front (Python-eager, matching the decimal
# module's rounding-mode tags). Integers are exact under both.
def __json_loads_pf(str s, str parse_float) -> JsonValue:
    if parse_float != \"float\" and parse_float != \"decimal\":
        raise ValueError(\"json.loads: parse_float must be \\\"float\\\" or \\\"decimal\\\"\")
    auto c = json._lex_new(s)
    auto k = json._lex_next(c)
    return __json_value(c, k, parse_float == \"decimal\")

def __json_raw_decode(str s, int64 idx, str parse_float) -> (JsonValue, int64):
    if parse_float != \"float\" and parse_float != \"decimal\":
        raise ValueError(\"json.raw_decode: parse_float must be \\\"float\\\" or \\\"decimal\\\"\")
    auto c = json._lex_prefix(s, idx)
    auto value = __json_value(c, json._lex_next(c), parse_float == \"decimal\")
    return (value, json._lex_end(c))

def __json_load_file(File fp, str parse_float) -> JsonValue:
    if \"b\" in fp.mode:
        return json.loads(fp.read_bytes(), parse_float=parse_float)
    return json.loads(fp.read(), parse_float=parse_float)

def __json_load_temp(TempFile fp, str parse_float) -> JsonValue:
    str text = \"\"
    try:
        text = fp.read()
    except io.UnsupportedOperation:
        return json.loads(fp.read_bytes(), parse_float=parse_float)
    return json.loads(text, parse_float=parse_float)

def __json_load_lines(LineReader fp, str parse_float) -> JsonValue:
    return __json_load_reader(fp._h, parse_float)

def __json_load_reader(io.Reader fp, str parse_float) -> JsonValue:
    return json.loads(io.readall(fp), parse_float=parse_float)

# In-memory streams (#2509). Both read from the current position to the end,
# like CPython: a StringIO decodes its text (an initial BOM is rejected, as for
# a str), a BytesIO its bytes (UTF-8 with an optional BOM, as for bytes).
def __json_load_sio(StringIO fp, str parse_float) -> JsonValue:
    return json.loads(fp.read(), parse_float=parse_float)

def __json_load_bio(BytesIO fp, str parse_float) -> JsonValue:
    return json.loads(fp.read(), parse_float=parse_float)

def __json_write_file(File fp, str text):
    fp.write(text)

def __json_write_temp(TempFile fp, str text):
    fp.write(text)

def __json_write_buffer(Writer fp, str text):
    fp.write(text)

def __json_write_sio(StringIO fp, str text):
    fp.write(text)

# Enter a container; False means it is already open on the path and the
# lenient `str` form prints it as `[...]` / `{...}`.
def __json_push_container(list[int64] path, int64 container, bool lenient) -> bool:
    if container in path:
        if lenient:
            return False
        raise ValueError(\"json.dumps: circular reference\")
    if len(path) == 128:
        raise ValueError(\"json.dumps: nesting exceeds 128\")
    path.append(container)
    return True

struct __JsonFormat:
    bool pretty
    str indent
    str item
    str key
    bool sort_keys
    bool ensure_ascii
    bool lenient

def __json_dump_line(list[str] out, __JsonFormat fmt, int64 depth):
    if fmt.pretty:
        out.append(\"\\n\" + fmt.indent * depth)

def __json_dump(JsonValue v, list[str] out, list[int64] path, __JsonFormat fmt):
    match v:
        case JsonValue.Null:
            out.append(\"null\")
        case JsonValue.Bool(b):
            if b:
                out.append(\"true\")
            else:
                out.append(\"false\")
        case JsonValue.Int(i):
            out.append(str(i))
        case JsonValue.Float(f):
            if math.isnan(f) and fmt.lenient:
                out.append(\"NaN\")
            elif math.isinf(f) and fmt.lenient:
                out.append(\"-Infinity\" if f < 0.0 else \"Infinity\")
            elif not math.isfinite(f):
                raise ValueError(\"json.dumps: float value must be finite\")
            else:
                out.append(json._f64_str(f))
        case JsonValue.Decimal(d):
            if d.is_nan() and fmt.lenient:
                out.append(\"NaN\")
            elif not d.is_finite() and fmt.lenient:
                out.append(\"-Infinity\" if d.is_signed() else \"Infinity\")
            elif not d.is_finite():
                raise ValueError(\"json.dumps: decimal value must be finite\")
            else:
                out.append(__dec_to_str(d))
        case JsonValue.Str(s):
            out.append(json._escape_fmt(s, fmt.ensure_ascii))
        case JsonValue.Array(items):
            if not __json_push_container(path, id(items), fmt.lenient):
                out.append(\"[...]\")
                return
            out.append(\"[\")
            auto first = True
            for x in items:
                if first:
                    first = False
                else:
                    out.append(fmt.item)
                __json_dump_line(out, fmt, len(path))
                __json_dump(x, out, path, fmt)
            if not first:
                __json_dump_line(out, fmt, len(path) - 1)
            out.append(\"]\")
            path.pop()
        case JsonValue.Object(fields):
            if not __json_push_container(path, id(fields), fmt.lenient):
                out.append(\"{...}\")
                return
            out.append(\"{\")
            auto first = True
            list[str] ks = json._obj_keys(fields)
            if fmt.sort_keys:
                ks.sort()
            for key in ks:
                if first:
                    first = False
                else:
                    out.append(fmt.item)
                __json_dump_line(out, fmt, len(path))
                out.append(json._escape_fmt(key, fmt.ensure_ascii))
                out.append(fmt.key)
                __json_dump(fields[key], out, path, fmt)
            if not first:
                __json_dump_line(out, fmt, len(path) - 1)
            out.append(\"}\")
            path.pop()

def __json_dumps_fmt(JsonValue v, bool pretty, str indent, str item_separator, str key_separator, bool sort_keys, bool ensure_ascii) -> str:
    list[str] parts = []
    list[int64] path = []
    auto fmt = __JsonFormat(pretty, indent, item_separator, key_separator, sort_keys, ensure_ascii, False)
    __json_dump(v, parts, path, fmt)
    return json._join(parts)

def __json_dumps(JsonValue v) -> str:
    return __json_dumps_fmt(v, False, \"\", \",\", \":\", False, False)

# Native values (#1810) encode to compact JSON text in the order their own
# encoder writes it: a record's `to_json` keeps declaration order, a list keeps
# element order. `__json_dumps_text` then re-renders that text with the
# formatting options, so a native value never passes through the unordered DOM
# dictionary unless `sort_keys` asks for an order. The monomorphizer expands a
# fixed tuple by position because its element types can differ.
struct __JsonText:
    str text

def __json_text_array(list[str] items) -> str:
    return \"[\" + \",\".join(items) + \"]\"

def __json_text_object(list[str] keys, list[str] values) -> str:
    list[str] parts = []
    for i in range(len(keys)):
        parts.append(json._escape(keys[i]) + \":\" + values[i])
    return \"{\" + \",\".join(parts) + \"}\"

def __json_native[T](T value) -> str:
    if reflect.type_info(T).name == \"JsonValue\":
        return __json_dumps(value)
    elif reflect.type_info(T).name == \"str\":
        return json._escape(value)
    elif reflect.type_info(T).name == \"char\":
        return json._escape(str(value))
    elif reflect.type_info(T).name == \"bool\":
        if value:
            return \"true\"
        return \"false\"
    elif reflect.type_info(T).name == \"float64\" or reflect.type_info(T).name == \"float32\":
        float64 f = float64(value)
        if not math.isfinite(f):
            raise ValueError(\"json.dumps: float value must be finite\")
        return json._f64_str(f)
    elif reflect.type_info(T).name == \"Decimal\":
        if not value.is_finite():
            raise ValueError(\"json.dumps: decimal value must be finite\")
        return __dec_to_str(value)
    elif reflect.type_info(T).name == \"int64\" or reflect.type_info(T).name == \"int32\" or reflect.type_info(T).name == \"int16\" or reflect.type_info(T).name == \"int8\":
        return str(value)
    elif reflect.type_info(T).name == \"uint64\" or reflect.type_info(T).name == \"uint32\" or reflect.type_info(T).name == \"uint16\" or reflect.type_info(T).name == \"uint8\" or reflect.type_info(T).name == \"usize\":
        return str(value)
    elif reflect.type_info(T).name == \"bigint\":
        return str(value)
    elif reflect.type_info(T).kind.name == \"optional\":
        if value.is_some():
            return __json_native[reflect.type_info(T).inner](value.unwrap())
        return \"null\"
    elif reflect.type_info(T).kind.name == \"list\" or reflect.type_info(T).kind.name == \"tuple\":
        list[str] items = []
        for item in value:
            items.append(__json_native[reflect.type_info(T).elem](item))
        return __json_text_array(items)
    elif reflect.type_info(T).kind.name == \"dict\":
        list[str] keys = []
        list[str] values = []
        for k, v in value.items():
            keys.append(k)
            values.append(__json_native[reflect.type_info(T).value](v))
        return __json_text_object(keys, values)
    else:
        return value.to_json()

# Render one value from a validated token stream with the formatting options.
# Numbers keep their exact source text; strings are re-escaped.
def __json_render(bytes c, int64 k, __JsonFormat fmt, int64 depth, list[str] out):
    if k == 1:
        out.append(\"null\")
    elif k == 2:
        out.append(\"true\")
    elif k == 3:
        out.append(\"false\")
    elif k == 4 or k == 5:
        out.append(json._lex_num(c))
    elif k == 6:
        out.append(json._escape_fmt(json._lex_str(c), fmt.ensure_ascii))
    elif k == 9:
        out.append(\"[\")
        auto first = True
        auto t = json._lex_next(c)
        while t != 10:
            if first:
                first = False
            else:
                out.append(fmt.item)
            __json_dump_line(out, fmt, depth + 1)
            __json_render(c, t, fmt, depth + 1, out)
            t = json._lex_next(c)
            if t == 12:
                t = json._lex_next(c)
        if not first:
            __json_dump_line(out, fmt, depth)
        out.append(\"]\")
    elif k == 7:
        list[str] keys = []
        dict[str, str] texts = {}
        auto t = json._lex_next(c)
        while t == 6:
            str key = json._lex_str(c)
            json._lex_next(c)
            list[str] member = []
            __json_render(c, json._lex_next(c), fmt, depth + 1, member)
            if key not in texts:
                keys.append(key)
            texts[key] = json._join(member)
            t = json._lex_next(c)
            if t == 12:
                t = json._lex_next(c)
        if fmt.sort_keys:
            keys.sort()
        out.append(\"{\")
        auto first = True
        for key in keys:
            if first:
                first = False
            else:
                out.append(fmt.item)
            __json_dump_line(out, fmt, depth + 1)
            out.append(json._escape_fmt(key, fmt.ensure_ascii))
            out.append(fmt.key)
            out.append(texts[key])
        if not first:
            __json_dump_line(out, fmt, depth)
        out.append(\"}\")

def __json_dumps_text(__JsonText value, bool pretty, str indent, str item_separator, str key_separator, bool sort_keys, bool ensure_ascii) -> str:
    auto fmt = __JsonFormat(pretty, indent, item_separator, key_separator, sort_keys, ensure_ascii, False)
    bytes c = b\"\"
    try:
        c = json._lex_new(value.text)
    except json.JSONDecodeError as e:
        # Only a value nested past the decoder limit, or a hand-written
        # `to_json` that returns invalid JSON, reaches here.
        raise ValueError(\"json.dumps: \" + e.msg)
    list[str] out = []
    __json_render(c, json._lex_next(c), fmt, 0, out)
    return json._join(out)

def __json_indent(int64 width) -> str:
    return \" \" * max(0, width)

def __json_as_int(JsonValue v) -> int64:
    match v:
        case JsonValue.Int(i):
            return int64(i)
        case _:
            return 0

def __json_as_float(JsonValue v) -> float64:
    match v:
        case JsonValue.Float(f):
            return f
        case JsonValue.Int(i):
            return float64(i)
        case _:
            return 0.0

def __json_as_bool(JsonValue v) -> bool:
    match v:
        case JsonValue.Bool(b):
            return b
        case _:
            return False

def __json_as_str(JsonValue v) -> str:
    match v:
        case JsonValue.Str(s):
            return s
        case _:
            return \"\"

def __json_field(JsonValue v, str k) -> JsonValue:
    match v:
        case JsonValue.Object(m):
            return m[k]
        case _:
            return JsonValue.Null

def __json_as_array(JsonValue v) -> list[JsonValue]:
    match v:
        case JsonValue.Array(xs):
            return xs
        case _:
            return []

def __json_as_object(JsonValue v) -> dict[str, JsonValue]:
    match v:
        case JsonValue.Object(m):
            return m
        case _:
            return {}

struct __YamlFormat:
    bool sort_keys
    bool flow
    int64 indent
    int64 width
    bool unicode
    bool start
    bool end

def __yaml_format(bool sort_keys, bool flow, int64 indent, int64 width, bool unicode, bool start, bool end) -> __YamlFormat:
    if indent < 1 or indent > 9:
        raise yaml.YAMLError(\"yaml.dump: indent must be from 1 to 9\")
    if width < 0:
        raise yaml.YAMLError(\"yaml.dump: width must be non-negative\")
    return __YamlFormat(sort_keys, flow, indent, width, unicode, start, end)

def __yaml_push(list[int64] path, int64 container):
    if container in path:
        raise yaml.YAMLError(\"yaml.dump: circular reference\")
    if len(path) == 128:
        raise yaml.YAMLError(\"yaml.dump: nesting exceeds 128 containers\")
    path.append(container)

def __yaml_block_child(JsonValue v, __YamlFormat fmt) -> bool:
    if fmt.flow:
        return False
    match v:
        case JsonValue.Object(m):
            return len(m) > 0
        case JsonValue.Array(xs):
            return len(xs) > 0
        case _:
            return False

def __yaml_float(float64 f) -> str:
    if math.isnan(f):
        return \".nan\"
    if math.isinf(f):
        return \"-.inf\" if f < 0.0 else \".inf\"
    str text = json._f64_str(f)
    int64 e = text.find(\"e\")
    if e < 0:
        e = text.find(\"E\")
    if e < 0:
        return text if \".\" in text else text + \".0\"
    str mantissa = text[:e]
    str exponent = text[e + 1:]
    if \".\" not in mantissa:
        mantissa = mantissa + \".0\"
    if not exponent.startswith(\"+\") and not exponent.startswith(\"-\"):
        exponent = \"+\" + exponent
    return mantissa + \"e\" + exponent

# Encode a native value for `yaml.dump` with the JSON encoder. Its own limits
# (a non-finite float, nesting, a cycle) are reported as YAML errors. A
# ValueError from a user `to_json` passes through.
def __yaml_native[T](T value) -> str:
    if reflect.type_info(T).name == \"Decimal\":
        raise yaml.YAMLError(\"yaml.dump: Decimal has no YAML core type\")
    try:
        return __json_native[T](value)
    except ValueError as e:
        str message = str(e)
        if message.startswith(\"json.dumps: \"):
            raise yaml.YAMLError(\"yaml.dump: \" + message[12:])
        raise

def __yaml_derive_quote(str s) -> str:
    return yaml._quote(s, 1, 0, 0, 0)

def __yaml_derive_key(str s) -> str:
    str quoted = __yaml_derive_quote(s)
    return \"? \" + quoted + \" \" if len(quoted) > 1020 else quoted

def __yaml_node(JsonValue v, int64 depth, int64 column, list[str] out, list[int64] path, __YamlFormat fmt):
    int64 pad = depth * fmt.indent
    match v:
        case JsonValue.Null:
            out.append(\"null\")
        case JsonValue.Bool(b):
            out.append(\"true\" if b else \"false\")
        case JsonValue.Int(i):
            out.append(str(i))
        case JsonValue.Float(f):
            out.append(__yaml_float(f))
        case JsonValue.Decimal(d):
            raise yaml.YAMLError(\"yaml.dump: JsonValue.Decimal has no YAML core type\")
        case JsonValue.Str(s):
            # Flow strings can begin after any preceding item. Limit wrapping
            # to block values so the starting column is well-defined.
            int64 width = 0 if fmt.flow else fmt.width
            out.append(yaml._quote(s, 1 if fmt.unicode else 0, width, column, pad + fmt.indent))
        case JsonValue.Object(m):
            __yaml_push(path, id(m))
            __yaml_mapping(m, depth, out, path, fmt)
            path.pop()
        case JsonValue.Array(xs):
            __yaml_push(path, id(xs))
            __yaml_sequence(xs, depth, out, path, fmt)
            path.pop()

def __yaml_mapping(dict[str, JsonValue] m, int64 depth, list[str] out, list[int64] path, __YamlFormat fmt):
    if len(m) == 0:
        out.append(\"{}\")
        return
    auto keys = json._obj_keys(m)
    if fmt.sort_keys:
        keys.sort()
    int64 pad = depth * fmt.indent
    str spaces = \" \" * pad
    if fmt.flow:
        out.append(\"{\")
    bool first = True
    for key in keys:
        if not first:
            out.append(\", \" if fmt.flow else \"\\n\")
        first = False
        if not fmt.flow:
            out.append(spaces)
        str quoted = yaml._quote(key, 1 if fmt.unicode else 0, 0, 0, 0)
        bool explicit = len(quoted) > 1020
        if explicit:
            out.append(\"? \")
        out.append(quoted)
        int64 column = pad + len(quoted) + 2
        if explicit:
            if fmt.flow:
                out.append(\" \")
            else:
                out.append(\"\\n\")
                out.append(spaces)
            column = pad + 2
        JsonValue child = m[key]
        if __yaml_block_child(child, fmt):
            out.append(\":\\n\")
            __yaml_node(child, depth + 1, 0, out, path, fmt)
        else:
            out.append(\": \")
            __yaml_node(child, depth, column, out, path, fmt)
    if fmt.flow:
        out.append(\"}\")

def __yaml_sequence(list[JsonValue] xs, int64 depth, list[str] out, list[int64] path, __YamlFormat fmt):
    if len(xs) == 0:
        out.append(\"[]\")
        return
    int64 pad = depth * fmt.indent
    str spaces = \" \" * pad
    if fmt.flow:
        out.append(\"[\")
    bool first = True
    for child in xs:
        if not first:
            out.append(\", \" if fmt.flow else \"\\n\")
        first = False
        if fmt.flow:
            __yaml_node(child, depth, 0, out, path, fmt)
        else:
            out.append(spaces)
            if __yaml_block_child(child, fmt):
                out.append(\"-\\n\")
                __yaml_node(child, depth + 1, 0, out, path, fmt)
            else:
                out.append(\"- \")
                __yaml_node(child, depth, pad + 2, out, path, fmt)
    if fmt.flow:
        out.append(\"]\")

def __yaml_document(JsonValue v, bool start, list[str] out, __YamlFormat fmt):
    if start:
        out.append(\"---\\n\")
    list[int64] path = []
    __yaml_node(v, 0, 0, out, path, fmt)
    out.append(\"\\n\")
    if fmt.end:
        out.append(\"...\\n\")

def __yaml_dumps(JsonValue v, __YamlFormat fmt) -> str:
    list[str] out = []
    __yaml_document(v, fmt.start, out, fmt)
    return json._join(out)

def __yaml_dump_all(list[JsonValue] values, __YamlFormat fmt) -> str:
    list[str] out = []
    bool start = fmt.start
    for v in values:
        __yaml_document(v, start, out, fmt)
        start = True
    return json._join(out)

def __yaml_loads(str s) -> JsonValue:
    auto c = yaml._lex(s, 0)
    return __json_value(c, json._lex_next(c), False)

def __yaml_load_all(str s) -> list[JsonValue]:
    auto c = yaml._lex(s, 1)
    json._lex_next(c)
    return __json_as_array(__json_array(c, False))

def __yaml_read_file(File fp) -> bytes:
    if \"b\" in fp.mode:
        return fp.read_bytes()
    return fp.read().encode()

def __yaml_read_temp(TempFile fp) -> bytes:
    try:
        return fp.read().encode()
    except io.UnsupportedOperation:
        return fp.read_bytes()

def __yaml_read_lines(LineReader fp) -> str:
    return io.readall(fp._h)

def __yaml_read_reader(io.Reader fp) -> str:
    return io.readall(fp)

def __yaml_read_sio(StringIO fp) -> str:
    return fp.read()

def __yaml_read_bio(BytesIO fp) -> bytes:
    return fp.read()

def __yaml_write_file(File fp, str text):
    if \"b\" in fp.mode:
        fp.write_bytes(text.encode())
    else:
        fp.write(text)

def __yaml_write_temp(TempFile fp, str text):
    try:
        fp.write(text)
    except io.UnsupportedOperation:
        fp.write_bytes(text.encode())

def __yaml_write_bio(BytesIO fp, str text):
    fp.write(text.encode())

enum JsonToken:
    End
    Null
    Bool(bool b)
    Int(bigint i)
    Float(float64 f)
    Str(str s)
    BeginObject
    EndObject
    BeginArray
    EndArray
    Colon
    Comma

struct JsonScanner:
    bytes cur
    def __iter__(self) -> JsonScanner:
        return self
    def __next__(self) -> (JsonToken, bool):
        auto k = json._lex_next(self.cur)
        if k == 1:
            return (JsonToken.Null, True)
        if k == 2:
            return (JsonToken.Bool(True), True)
        if k == 3:
            return (JsonToken.Bool(False), True)
        if k == 4:
            return (JsonToken.Int(bigint(json._lex_num(self.cur))), True)
        if k == 5:
            return (JsonToken.Float(json._lex_float(self.cur)), True)
        if k == 6:
            return (JsonToken.Str(json._lex_str(self.cur)), True)
        if k == 7:
            return (JsonToken.BeginObject, True)
        if k == 8:
            return (JsonToken.EndObject, True)
        if k == 9:
            return (JsonToken.BeginArray, True)
        if k == 10:
            return (JsonToken.EndArray, True)
        if k == 11:
            return (JsonToken.Colon, True)
        if k == 12:
            return (JsonToken.Comma, True)
        return (JsonToken.End, False)

# concurrent (I#184, D-0078) — Experimental lock-free collections built on the
# prelude Atomic[T] (D-0066). Reclamation leans entirely on the tracing moving
# Immix collector (D-0008/I#120): a node is an ordinary GC heap struct and every
# stored pointer lives in a genuine reference slot (an Atomic cell or a struct
# field), never packed into an integer word, so the existing GC machinery traces
# and (under the moving collector) forwards every link with NO new runtime code.
# These types ship Experimental (STABILITY.md 4.4) and are namespaced under
# `import concurrent`; concurrency lives in the type name, not in new syntax.

# A lock-free counter: a thin, discoverable wrapper over Atomic[int64]. Every op
# is an indivisible seq_cst atomic, so concurrent increments never lose an update
# the way a non-atomic load/add/store would. Correct on every platform, aarch64
# included (no pointer payload). Build one with concurrent.Counter().
struct Counter:
    Atomic[int64] _cell

    # add(n): atomically add n and return the NEW value (Go atomic.Int64 add).
    def add(self, int64 n) -> int64:
        return self._cell.add(n)

    # incr(): add 1 and return the new value.
    def incr(self) -> int64:
        return self._cell.add(1)

    # get(): the current value (a seq_cst atomic load).
    def get(self) -> int64:
        return self._cell.load()

# The backing constructor for `concurrent.Counter(start)` (its lowering emits a
# call to this; see crates/ir/src/lower/modules/concurrent.rs). Kept internal
# (`__`-prefixed) so the public surface is `concurrent.Counter()`.
def __concurrent_counter(int64 start) -> Counter:
    return Counter(_cell=Atomic(start))

# ---- concurrent.futures (#2072-#2076, epic #2068) --------------------------
# `concurrent.ThreadPoolExecutor` / `concurrent.Future[T]` / `concurrent.wait`
# / `concurrent.as_completed` (also spelled `concurrent.futures.X`). Pure Zap
# over `sync.Condition`: workers are detached coroutines on the M:N scheduler,
# so a task never cancels its siblings or the submitter's `scope:`, and every
# blocking wait parks the calling coroutine, not the scheduler worker. The
# backing names are `Futures*` (and the condition is built with the
# lowercase `sync.condition()`, so a user type named `Condition` does not
# shadow-drop this code) so the Python names (`Future`, `Executor`) stay
# free for user types; `concurrent.X` reaches them through seam sugar.

# `return_when` of `concurrent.wait` (`concurrent.FIRST_COMPLETED`, ...).
enum FuturesReturnWhen:
    FIRST_COMPLETED
    FIRST_EXCEPTION
    ALL_COMPLETED

# One waiter shared by every future a `wait` / `as_completed` call watches: a
# completing future bumps `_events` and wakes it.
@shareable
struct FuturesWaiter:
    sync.Condition _cond
    int64 _events

    def _signal(self):
        with self._cond:
            self._events += 1
            self._cond.notify_all()

def __futures_deadline(Optional[float64] timeout) -> Optional[float64]:
    if timeout.is_none():
        return None
    float64 seconds = timeout.unwrap()
    if seconds < 0.0:
        seconds = 0.0
    return time.monotonic() + seconds

def __futures_remaining(Optional[float64] deadline) -> float64:
    return deadline.unwrap() - time.monotonic()

# A done-callback that raises is reported and otherwise ignored: it changes
# neither the future's outcome nor the callbacks after it.
def __futures_invoke_callback(fn() cb):
    try:
        cb()
    except Exception as e:
        print(f\"exception calling callback for future: {e}\", file=2)

# A future's states: 0 pending, 1 running, 2 cancelled, 3 finished.
@shareable
struct FuturesFuture[T]:
    sync.Condition _cond
    int64 _state
    Optional[T] _result
    Optional[Exception] _exception
    list[fn()] _callbacks
    list[FuturesWaiter] _waiters

    def __str__(self) -> str:
        return f\"<Future state={self._state_name()}>\"

    def __repr__(self) -> str:
        return f\"<Future state={self._state_name()}>\"

    def _state_name(self) -> str:
        with self._cond:
            if self._state == 0:
                return \"pending\"
            if self._state == 1:
                return \"running\"
            if self._state == 2:
                return \"cancelled\"
            if self._exception.is_some():
                return \"finished raised\"
            return \"finished returned\"

    # Wake the waiters and run the callbacks registered so far, outside the
    # future's lock, in registration order.
    def _finish(self):
        list[FuturesWaiter] ws = []
        list[fn()] cbs = []
        with self._cond:
            ws = list(self._waiters)
            cbs = self._callbacks
            self._callbacks = []
        for w in ws:
            w._signal()
        for cb in cbs:
            __futures_invoke_callback(cb)

    def _add_waiter(self, FuturesWaiter w):
        with self._cond:
            self._waiters.append(w)

    def _remove_waiter(self, FuturesWaiter w):
        with self._cond:
            list[FuturesWaiter] keep = []
            for x in self._waiters:
                if x is not w:
                    keep.append(x)
            self._waiters = keep

    def cancel(self) -> bool:
        with self._cond:
            if self._state == 1 or self._state == 3:
                return False
            if self._state == 2:
                return True
            self._state = 2
            self._cond.notify_all()
        self._finish()
        return True

    def cancelled(self) -> bool:
        with self._cond:
            return self._state == 2

    def running(self) -> bool:
        with self._cond:
            return self._state == 1

    def done(self) -> bool:
        with self._cond:
            return self._state >= 2

    # Wait (holding the lock) until the future is done; a timeout raises
    # `TimeoutError` and leaves the task running.
    def _wait_done(self, Optional[float64] timeout):
        auto deadline = __futures_deadline(timeout)
        while self._state < 2:
            if deadline.is_some():
                float64 remaining = __futures_remaining(deadline)
                if remaining <= 0.0:
                    raise TimeoutError(\"\")
                self._cond.wait_timeout(remaining)
            else:
                self._cond.wait()

    def result(self, Optional[float64] timeout = None) -> T:
        with self._cond:
            self._wait_done(timeout)
            if self._state == 2:
                raise concurrent.CancelledError(\"\")
            if self._exception.is_some():
                raise self._exception.unwrap()
            return self._result.unwrap()

    def exception(self, Optional[float64] timeout = None) -> Optional[Exception]:
        with self._cond:
            self._wait_done(timeout)
            if self._state == 2:
                raise concurrent.CancelledError(\"\")
            return self._exception

    def add_done_callback(self, fn(FuturesFuture[T]) f):
        with self._cond:
            if self._state < 2:
                self._callbacks.append(lambda: f(self))
                return
        __futures_invoke_callback(lambda: f(self))

    def set_running_or_notify_cancel(self) -> bool:
        with self._cond:
            if self._state == 2:
                return False
            if self._state == 0:
                self._state = 1
                return True
        raise RuntimeError(\"Future in unexpected state\")

    def set_result(self, T result):
        with self._cond:
            if self._state == 2:
                raise concurrent.InvalidStateError(\"CANCELLED: the future was cancelled\")
            if self._state == 3:
                raise concurrent.InvalidStateError(\"FINISHED: the future is already done\")
            self._result = Optional.Some(result)
            self._state = 3
            self._cond.notify_all()
        self._finish()

    def set_exception(self, Exception exception):
        with self._cond:
            if self._state == 2:
                raise concurrent.InvalidStateError(\"CANCELLED: the future was cancelled\")
            if self._state == 3:
                raise concurrent.InvalidStateError(\"FINISHED: the future is already done\")
            self._exception = Optional.Some(exception)
            self._state = 3
            self._cond.notify_all()
        self._finish()

    # A queued work item: mode 0 runs the task, 1 cancels it (shutdown with
    # `cancel_futures=True`), 2 fails it with `BrokenThreadPool(message)`.
    def _job(self, fn() -> T f, int64 mode, str message):
        if mode == 1:
            self.cancel()
            return
        if mode == 2:
            if self.set_running_or_notify_cancel():
                self.set_exception(concurrent.BrokenThreadPool(message))
            return
        if not self.set_running_or_notify_cancel():
            return
        try:
            self.set_result(f())
        except Exception as e:
            self.set_exception(e)

# `concurrent.Future[T]()`: a future completed by hand (`set_result` /
# `set_exception`), e.g. to bridge a callback or channel API.
def __concurrent_future[T]() -> FuturesFuture[T]:
    return FuturesFuture[T](
        _cond=sync.condition(),
        _state=0,
        _result=None,
        _exception=None,
        _callbacks=[],
        _waiters=[],
    )

# The lazy, ordered result iterator of `Executor.map`.
struct FuturesMapIterator[U]:
    list[FuturesFuture[U]] _futures
    Optional[float64] _deadline
    int64 _i

    def __iter__(self) -> FuturesMapIterator[U]:
        return self

    def _cancel_rest(self):
        while self._i < len(self._futures):
            self._futures[self._i].cancel()
            self._i += 1

    def __next__(self) -> U:
        if self._i >= len(self._futures):
            raise StopIteration
        FuturesFuture[U] fut = self._futures[self._i]
        self._i += 1
        try:
            if self._deadline.is_some():
                return fut.result(__futures_remaining(self._deadline))
            return fut.result()
        except Exception:
            self._cancel_rest()
            raise

@shareable
struct FuturesThreadPoolExecutor:
    sync.Condition _cond
    int64 _max_workers
    str _thread_name_prefix
    Optional[fn()] _initializer
    list[fn(int64, str)] _work
    int64 _workers
    int64 _idle
    bool _shutdown
    Optional[str] _broken

    def submit[T](self, fn() -> T fn_, /) -> FuturesFuture[T]:
        FuturesFuture[T] fut = __concurrent_future[T]()
        fn(int64, str) job = lambda mode, message: fut._job(fn_, mode, message)
        with self._cond:
            if self._broken.is_some():
                raise concurrent.BrokenThreadPool(self._broken.unwrap())
            if self._shutdown:
                raise RuntimeError(\"cannot schedule new futures after shutdown\")
            self._work.append(job)
            # Start a worker while queued tasks outnumber the workers waiting
            # for work (`_idle` counts workers blocked in `wait`, including one
            # already woken that has not taken its task yet), up to the bound.
            if len(self._work) > self._idle and self._workers < self._max_workers:
                self._workers += 1
                spawn detached __futures_worker(self)
            self._cond.notify_all()
        return fut

    def _submit_call[T, U](self, fn(T) -> U fn_, T item) -> FuturesFuture[U]:
        return self.submit(lambda: fn_(item))

    def map[T, U](
        self,
        fn(T) -> U fn_,
        list[T] iterable,
        /,
        *,
        Optional[float64] timeout = None,
        int64 chunksize = 1,
    ) -> FuturesMapIterator[U]:
        if chunksize < 1:
            raise ValueError(\"chunksize must be >= 1.\")
        auto deadline = __futures_deadline(timeout)
        list[FuturesFuture[U]] fs = []
        for item in iterable:
            fs.append(self._submit_call(fn_, item))
        return FuturesMapIterator[U](_futures=fs, _deadline=deadline, _i=0)

    def shutdown(self, bool wait = True, *, bool cancel_futures = False):
        list[fn(int64, str)] dropped = []
        with self._cond:
            self._shutdown = True
            if cancel_futures:
                dropped = self._work
                self._work = []
            self._cond.notify_all()
        for job in dropped:
            job(1, \"\")
        if wait:
            with self._cond:
                while self._workers > 0:
                    self._cond.wait()

    def __enter__(self) -> FuturesThreadPoolExecutor:
        return self

    def __exit__(self):
        self.shutdown(True)

    # A worker's `initializer` failed: the pool is broken. Pending work fails
    # with `BrokenThreadPool`, and later `submit` calls raise it.
    def _break(self, str message):
        list[fn(int64, str)] pending = []
        with self._cond:
            if self._broken.is_none():
                self._broken = Optional.Some(message)
            pending = self._work
            self._work = []
            self._cond.notify_all()
        for job in pending:
            job(2, message)

def __futures_worker(FuturesThreadPoolExecutor ex):
    if ex._initializer.is_some():
        fn() init = ex._initializer.unwrap()
        try:
            init()
        except Exception as e:
            ex._break(f\"A thread initializer failed, the thread pool is not usable anymore: {e}\")
            with ex._cond:
                ex._workers -= 1
                ex._cond.notify_all()
            return
    while True:
        Optional[fn(int64, str)] next_job = None
        with ex._cond:
            while len(ex._work) == 0 and not ex._shutdown and ex._broken.is_none():
                ex._idle += 1
                ex._cond.wait()
                ex._idle -= 1
            if len(ex._work) == 0 or ex._broken.is_some():
                ex._workers -= 1
                ex._cond.notify_all()
                return
            next_job = Optional.Some(ex._work.pop(0))
        fn(int64, str) job = next_job.unwrap()
        job(0, \"\")

# `concurrent.ThreadPoolExecutor(max_workers=None, thread_name_prefix=\"\",
# initializer=None)`. Python's default worker count is min(32, cpus + 4).
def __concurrent_executor(
    Optional[int64] max_workers = None,
    str thread_name_prefix = \"\",
    Optional[fn()] initializer = None,
) -> FuturesThreadPoolExecutor:
    int64 workers = 0
    if max_workers.is_none():
        workers = min(32, os.cpu_count() + 4)
    else:
        workers = max_workers.unwrap()
        if workers <= 0:
            raise ValueError(\"max_workers must be greater than 0\")
    return FuturesThreadPoolExecutor(
        _cond=sync.condition(),
        _max_workers=workers,
        _thread_name_prefix=thread_name_prefix,
        _initializer=initializer,
        _work=[],
        _workers=0,
        _idle=0,
        _shutdown=False,
        _broken=None,
    )

def __futures_unique[T](list[FuturesFuture[T]] fs) -> list[FuturesFuture[T]]:
    list[FuturesFuture[T]] out = []
    for f in fs:
        bool seen = False
        for g in out:
            if g is f:
                seen = True
        if not seen:
            out.append(f)
    return out

def __futures_failed[T](FuturesFuture[T] f) -> bool:
    with f._cond:
        return f._state == 3 and f._exception.is_some()

# `concurrent.wait(fs, timeout=None, return_when=ALL_COMPLETED)`: the
# (done, not_done) futures, each in input order, duplicates once. Never raises a
# task's exception and never cancels; a timeout returns with the unfinished
# futures in the second list.
def __concurrent_wait[T](
    list[FuturesFuture[T]] fs,
    Optional[float64] timeout = None,
    FuturesReturnWhen return_when = FuturesReturnWhen.ALL_COMPLETED,
) -> (list[FuturesFuture[T]], list[FuturesFuture[T]]):
    list[FuturesFuture[T]] uniq = __futures_unique(fs)
    auto deadline = __futures_deadline(timeout)
    FuturesWaiter w = FuturesWaiter(_cond=sync.condition(), _events=0)
    for f in uniq:
        f._add_waiter(w)
    list[FuturesFuture[T]] done = []
    list[FuturesFuture[T]] not_done = []
    while True:
        int64 seen = 0
        with w._cond:
            seen = w._events
        done = []
        not_done = []
        bool failed = False
        for f in uniq:
            if f.done():
                done.append(f)
                if __futures_failed(f):
                    failed = True
            else:
                not_done.append(f)
        if len(not_done) == 0:
            break
        if return_when == FuturesReturnWhen.FIRST_COMPLETED and len(done) > 0:
            break
        if return_when == FuturesReturnWhen.FIRST_EXCEPTION and failed:
            break
        bool timed_out = False
        with w._cond:
            if w._events == seen:
                if deadline.is_some():
                    float64 remaining = __futures_remaining(deadline)
                    if remaining <= 0.0:
                        timed_out = True
                    else:
                        w._cond.wait_timeout(remaining)
                else:
                    w._cond.wait()
        if timed_out:
            break
    for f in uniq:
        f._remove_waiter(w)
    return (done, not_done)

# The iterator of `concurrent.as_completed`.
struct FuturesAsCompleted[T]:
    list[FuturesFuture[T]] _all
    list[FuturesFuture[T]] _pending
    list[FuturesFuture[T]] _ready
    FuturesWaiter _waiter
    Optional[float64] _deadline
    int64 _total

    def __iter__(self) -> FuturesAsCompleted[T]:
        return self

    def _release(self):
        for f in self._all:
            f._remove_waiter(self._waiter)

    def __next__(self) -> FuturesFuture[T]:
        while True:
            if len(self._ready) > 0:
                return self._ready.pop(0)
            if len(self._pending) == 0:
                self._release()
                raise StopIteration
            int64 seen = 0
            with self._waiter._cond:
                seen = self._waiter._events
            list[FuturesFuture[T]] still = []
            for f in self._pending:
                if f.done():
                    self._ready.append(f)
                else:
                    still.append(f)
            self._pending = still
            if len(self._ready) > 0:
                continue
            bool timed_out = False
            with self._waiter._cond:
                if self._waiter._events == seen:
                    if self._deadline.is_some():
                        float64 remaining = __futures_remaining(self._deadline)
                        if remaining <= 0.0:
                            timed_out = True
                        else:
                            self._waiter._cond.wait_timeout(remaining)
                    else:
                        self._waiter._cond.wait()
            if timed_out:
                self._release()
                raise TimeoutError(f\"{len(self._pending)} (of {self._total}) futures unfinished\")

# `concurrent.as_completed(fs, timeout=None)`: the futures in completion order;
# those already finished come first, a future listed twice is yielded once. The
# timeout runs from this call and raises `TimeoutError` from the iterator.
def __concurrent_as_completed[T](
    list[FuturesFuture[T]] fs,
    Optional[float64] timeout = None,
) -> FuturesAsCompleted[T]:
    list[FuturesFuture[T]] uniq = __futures_unique(fs)
    FuturesWaiter w = FuturesWaiter(_cond=sync.condition(), _events=0)
    for f in uniq:
        f._add_waiter(w)
    return FuturesAsCompleted[T](
        _all=uniq,
        _pending=uniq,
        _ready=[],
        _waiter=w,
        _deadline=__futures_deadline(timeout),
        _total=len(uniq),
    )

# An internal node of the MPSC Queue. `value` is None only for the sentinel/stub
# node; a live node carries Some(payload). `next` is an atomic nullable link
# (None == no successor yet) — a genuine traced reference slot, so the moving
# collector scans and forwards it with no special runtime code.
struct QNode[T]:
    Optional[T] value
    Atomic[Optional[QNode[T]]] next

# An unbounded multi-producer / single-consumer (MPSC) lock-free FIFO queue
# (Vyukov). ANY number of producers may call push() concurrently; EXACTLY ONE
# consumer calls pop(). A permanent stub node keeps _head/_tail non-null, so a
# drained queue refills correctly. There is intentionally no len()/iteration: a
# lock-free queue has no consistent snapshot, so exposing either would be a
# Python-faithful lie (D-0078). Construct with new_queue[T]() — or, equivalently,
# the natural module-qualified form concurrent.Queue[T]() (sugar for new_queue,
# I#996/D-0202; T may instead be inferred from the binding's annotation).
#
# The queue allocates a GC-managed node per element whatever the payload type, so
# node liveness rides the collector's root scan. The multicore hang + queue-node
# use-after-free seen at high core count under gc-boehm (I#710, a #223 follow-up)
# was root-caused NOT to this algorithm but to the #172 fairness monitor sending
# its preempt signal to a worker during a bdwgc stop-the-world; it is fixed by
# gating that signal on the STW flag (D-0128). The defect reproduced on x86_64 as
# well as aarch64, so it was never arch- or queue-specific. Box confirmation of
# the fix at scale on the Graviton host (#650) is the remaining acceptance step
# before aarch64-Linux leaves experimental; the node-free concurrent.Counter was
# never affected.
struct Queue[T]:
    Atomic[QNode[T]] _head   # consumer end: the stub / last-consumed node
    Atomic[QNode[T]] _tail   # producer end: the most recently pushed node

    # push(v): enqueue v. Safe from any number of producer coroutines/threads.
    # The atomic swap on _tail is the single serialization point; the follow-up
    # store links the previous tail to the new node, publishing it to the
    # consumer. seq_cst throughout (Atomic[T], D-0066).
    def push(self, T v):
        Optional[QNode[T]] empty = None
        QNode[T] n = QNode(value=Optional.Some(v), next=Atomic(empty))
        auto prev = self._tail.swap(n)
        prev.next.store(Optional.Some(n))

    # pop() -> (Optional[T], bool): dequeue the oldest element. Call from the
    # SINGLE consumer only. Returns (Some(v), True) on success and (None, False)
    # when the queue is observably empty — which also covers the transient window
    # where a producer has swapped the tail but not yet linked its node, so the
    # consumer simply retries. comma-ok, like a channel receive: `v, ok = q.pop()`.
    def pop(self) -> (Optional[T], bool):
        auto head = self._head.load()
        auto nxt = head.next.load()
        if nxt.is_none():
            Optional[T] none = None
            return (none, False)
        auto nn = nxt.unwrap()
        self._head.store(nn)
        return (nn.value, True)

# Build an empty MPSC Queue[T]. A free constructor (rather than a bare, field-
# defaulted `Queue()`) because the stub node and its nullable atomic links must
# be initialized from typed None values.
def new_queue[T]() -> Queue[T]:
    Optional[QNode[T]] elink = None
    Optional[T] eval = None
    QNode[T] stub = QNode(value=eval, next=Atomic(elink))
    return Queue(_head=Atomic(stub), _tail=Atomic(stub))

# ---------------------------------------------------------------------------
# ConcurrentMap[K, V] — lock-free, resizable hash map (#184, D-0147).
#
# A split-ordered hash table (Shalev & Shavit): one lock-free singly linked list
# of all entries, kept sorted by the BIT-REVERSED hash (split order), plus a
# bucket directory (an `AtomicArray` of sentinel-node pointers, #844) giving
# O(1) entry into the list. Resize is lazy and lock-free: a bucket's sentinel is
# created on first use by splitting its parent bucket; growing `size` adds new
# sentinels without ever moving an entry — the entire point of split order.
#
# Concurrency is entirely via seq_cst atomics (`Atomic[T]`/`AtomicArray[T]`,
# D-0066/D-0146): the only mutable field on a node is its `next` link (a
# single-word `Atomic` reference), CAS-updated. Values are IMMUTABLE per node —
# `set` and `delete` publish a new node at the front of the key's split-order
# group (an update/tombstone shadows the older node), so no multi-word atomic is
# needed and `V` is unconstrained. Reclamation leans on the tracing moving GC
# (D-0078 §4.3): an unlinked/shadowed node is collected once unreachable; CAS is
# pointer-identity and ABA is moot (a referenced node is never reclaimed).
#
# v1 (Experimental, D-0076) scope / limits, documented:
#   * K: Hashable (dict-key capability: __hash__ + __eq__). V: any type.
#   * Fixed maximum bucket count (`_CMAP_MAXB`); `size` doubles lazily up to it.
#   * Shadowed (updated) and tombstoned (deleted) nodes are not physically
#     reclaimed until the whole map is unreachable — an update-/delete-heavy
#     workload grows the backing list. Physical unlink is a follow-up.
#   * `len()` is an approximate live-entry count (racy by construction).
#   * No consistent snapshot: iteration is intentionally not offered (a lock-free
#     map has none), matching the Queue's honest surface (D-0078).
# aarch64-Linux inherits the node-liveness caveat (#223/#650) like every other
# node-allocating concurrent structure.

# Low 32 bits of `x`, bit-reversed — the core of the split-order key.
def _cmap_reverse32(int64 x) -> int64:
    int64 r = 0
    int64 v = x & 4294967295
    int64 i = 0
    while i < 32:
        r = (r << 1) | (v & 1)
        v = v >> 1
        i = i + 1
    return r

# Regular (data) split-order key: odd, so a data node sorts AFTER the sentinel of
# its bucket. Setting bit 31 before reversing makes the reversed bit 0 a 1.
def _cmap_regular(int64 h) -> int64:
    return _cmap_reverse32((h & 4294967295) | 2147483648)

# Dummy (sentinel) split-order key for bucket `b`: even.
def _cmap_dummy(int64 b) -> int64:
    return _cmap_reverse32(b)

# A node in the split-order list. A sentinel marks a bucket's entry point
# (`sentinel=True`, `key`/`val` = None); a data node carries `key=Some(k)` and
# an immutable `val` (`Some(v)` live, `None` tombstone). `next` is the only
# mutable field — a single-word atomic reference (null == end of list).
struct MNode[K, V]:
    int64 sokey
    Optional[K] key
    Optional[V] val
    Atomic[MNode[K, V]] next
    bool sentinel

struct ConcurrentMap[K: Hashable, V]:
    AtomicArray[MNode[K, V]] buckets
    Atomic[int64] size
    Atomic[int64] count

    # The last node with sokey < `so` and the first with sokey >= `so`, starting
    # from `start`. The list is insert-only (no physical unlink), so no
    # marker-helping is needed here.
    def _search(self, MNode[K, V] start, int64 so) -> (MNode[K, V], MNode[K, V]):
        auto prev = start
        auto cur = start.next.load()
        while cur is not None and cur.sokey < so:
            prev = cur
            cur = cur.next.load()
        return (prev, cur)

    # Parent of bucket `b` (b with its most-significant set bit cleared); only
    # called for b > 0 (bucket 0's sentinel is created eagerly at construction).
    def _parent(self, int64 b) -> int64:
        int64 bit = 1
        while (bit << 1) <= b:
            bit = bit << 1
        return b - bit

    # The sentinel node for bucket `b`, created lazily on first use.
    def _get_bucket(self, int64 b) -> MNode[K, V]:
        auto s = self.buckets.load(b)
        if s is None:
            return self._init_bucket(b)
        return s

    def _init_bucket(self, int64 b) -> MNode[K, V]:
        int64 parent = self._parent(b)
        auto psent = self._get_bucket(parent)
        int64 so = _cmap_dummy(b)
        Optional[K] nk = None
        Optional[V] nv = None
        MNode[K, V] nil = None
        while True:
            auto prev, cur = self._search(psent, so)
            if cur is not None and cur.sokey == so:
                self.buckets.store(b, cur)
                return cur
            MNode[K, V] sent = MNode(sokey=so, key=nk, val=nv, next=Atomic[MNode[K, V]](cur), sentinel=True)
            if prev.next.compare_and_swap(cur, sent):
                self.buckets.store(b, sent)
                return sent
        return nil

    def _maybe_grow(self, int64 cnt, int64 sz):
        if sz >= 65536:
            return
        if cnt > sz * 4:
            self.size.compare_and_swap(sz, sz + sz)

    # Insert or update `key` -> `v`. A new node is published at the front of the
    # key's split-order group, shadowing any older node for the same key.
    def put(self, K key, V v):
        int64 h = key.__hash__()
        int64 so = _cmap_regular(h)
        Optional[K] sk = Optional.Some(key)
        Optional[V] sv = Optional.Some(v)
        while True:
            int64 sz = self.size.load()
            int64 b = h & (sz - 1)
            auto sent = self._get_bucket(b)
            auto prev, cur = self._search(sent, so)
            bool existed_live = False
            auto scan = cur
            while scan is not None and scan.sokey == so:
                if (not scan.sentinel) and scan.key.unwrap() == key:
                    existed_live = scan.val.is_some()
                    break
                scan = scan.next.load()
            MNode[K, V] nn = MNode(sokey=so, key=sk, val=sv, next=Atomic[MNode[K, V]](cur), sentinel=False)
            if prev.next.compare_and_swap(cur, nn):
                if not existed_live:
                    auto c = self.count.add(1)
                    self._maybe_grow(c, sz)
                return

    # get(key) -> (Optional[V], bool), comma-ok like a channel receive. The
    # newest node for a key sorts first, so the first match wins.
    def get(self, K key) -> (Optional[V], bool):
        int64 h = key.__hash__()
        int64 so = _cmap_regular(h)
        int64 sz = self.size.load()
        int64 b = h & (sz - 1)
        auto sent = self._get_bucket(b)
        auto node = sent.next.load()
        while node is not None and node.sokey < so:
            node = node.next.load()
        Optional[V] none = None
        while node is not None and node.sokey == so:
            if (not node.sentinel) and node.key.unwrap() == key:
                if node.val.is_some():
                    return (node.val, True)
                return (none, False)
            node = node.next.load()
        return (none, False)

    def contains(self, K key) -> bool:
        auto r, ok = self.get(key)
        return ok

    def get_or(self, K key, V default) -> V:
        auto r, ok = self.get(key)
        if ok:
            return r.unwrap()
        return default

    # Remove `key`; returns True iff it was present and live. Publishes a
    # tombstone node that shadows the live node.
    def delete(self, K key) -> bool:
        int64 h = key.__hash__()
        int64 so = _cmap_regular(h)
        Optional[K] sk = Optional.Some(key)
        Optional[V] nv = None
        while True:
            int64 sz = self.size.load()
            int64 b = h & (sz - 1)
            auto sent = self._get_bucket(b)
            auto prev, cur = self._search(sent, so)
            bool live = False
            auto scan = cur
            while scan is not None and scan.sokey == so:
                if (not scan.sentinel) and scan.key.unwrap() == key:
                    live = scan.val.is_some()
                    break
                scan = scan.next.load()
            if not live:
                return False
            MNode[K, V] tomb = MNode(sokey=so, key=sk, val=nv, next=Atomic[MNode[K, V]](cur), sentinel=False)
            if prev.next.compare_and_swap(cur, tomb):
                self.count.sub(1)
                return True

    # Approximate number of live entries (racy by construction).
    def length(self) -> int64:
        return self.count.load()

# Build an empty ConcurrentMap[K, V]. Bucket 0's sentinel (the list head) is
# created eagerly so lazy bucket init always has a parent to split.
def new_concurrent_map[K: Hashable, V]() -> ConcurrentMap[K, V]:
    AtomicArray[MNode[K, V]] bk = AtomicArray[MNode[K, V]](65536)
    Optional[K] nk = None
    Optional[V] nv = None
    MNode[K, V] nil = None
    MNode[K, V] s0 = MNode(sokey=0, key=nk, val=nv, next=Atomic[MNode[K, V]](nil), sentinel=True)
    bk.store(0, s0)
    return ConcurrentMap(buckets=bk, size=Atomic[int64](2), count=Atomic[int64](0))

# ---------------------------------------------------------------------------
# ConcurrentSet[K] — lock-free, resizable concurrent set (#184, D-0148). A thin
# membership wrapper over ConcurrentMap[K, bool]: the stored value is unused
# (membership is the key's presence), so every lock-free / resizable / GC-safety
# property of the map (D-0147) carries over unchanged. @shareable (D-0113).
struct ConcurrentSet[K: Hashable]:
    ConcurrentMap[K, bool] _m

    # Add `key` to the set (idempotent).
    def add(self, K key):
        self._m.put(key, True)

    def contains(self, K key) -> bool:
        return self._m.contains(key)

    # Remove `key`; returns True iff it was present.
    def remove(self, K key) -> bool:
        return self._m.delete(key)

    # Approximate number of members (racy by construction, like the map).
    def length(self) -> int64:
        return self._m.length()

def new_concurrent_set[K: Hashable]() -> ConcurrentSet[K]:
    ConcurrentMap[K, bool] m = new_concurrent_map()
    return ConcurrentSet(_m=m)

# ---------------------------------------------------------------------------
# ConcurrentStack[T] — a lock-free Treiber stack (#184, D-0148). One atomic head
# pointer; push and pop are each a single-CAS retry loop. Reclamation leans on
# the tracing moving GC (D-0078 §4.3): a popped node is collected once
# unreachable, CAS is pointer-identity, and ABA is moot (a node any party still
# references is never reclaimed, so its address is never reused under a stale
# CAS). `pop` is comma-ok, like the Queue. @shareable (D-0113).
struct CStackNode[T]:
    Optional[T] value
    Atomic[CStackNode[T]] next

struct ConcurrentStack[T]:
    Atomic[CStackNode[T]] _head

    # push(v): LIFO insert. Safe from any number of coroutines/threads.
    def push(self, T v):
        while True:
            auto head = self._head.load()
            CStackNode[T] n = CStackNode(value=Optional.Some(v), next=Atomic[CStackNode[T]](head))
            if self._head.compare_and_swap(head, n):
                return

    # pop() -> (Optional[T], bool): remove and return the top, comma-ok. Returns
    # (None, False) when the stack is observably empty.
    def pop(self) -> (Optional[T], bool):
        while True:
            auto head = self._head.load()
            if head is None:
                Optional[T] none = None
                return (none, False)
            auto nxt = head.next.load()
            if self._head.compare_and_swap(head, nxt):
                return (head.value, True)

def new_concurrent_stack[T]() -> ConcurrentStack[T]:
    CStackNode[T] nil = None
    return ConcurrentStack(_head=Atomic[CStackNode[T]](nil))

# xml (I#351, D-0085) — Experimental core XML DOM for the AWS rest-xml / query
# protocols. `XmlElement`/`XmlAttr` are compiler-known reference structs (like
# `JsonValue`); the tree build + serialize walk live in these prelude functions,
# which drive the `xml._lex_*` C tokenizer and the `_esc_*`/`_join` C helpers, so
# the runtime never depends on the DOM layout (design/0033-xml.md).
struct XmlAttr:
    str name
    str value

struct XmlElement:
    str name
    str namespace
    str text
    list[XmlAttr] attrs
    list[XmlElement] children

    def find(self, str name) -> Optional[XmlElement]:
        for c in self.children:
            if c.name == name:
                return Optional.Some(c)
        return Optional.None

    def find_all(self, str name) -> list[XmlElement]:
        list[XmlElement] out = []
        for c in self.children:
            if c.name == name:
                out.append(c)
        return out

    def get_attr(self, str name) -> Optional[str]:
        for a in self.attrs:
            if a.name == name:
                return Optional.Some(a.value)
        return Optional.None

    def get_text(self) -> str:
        return self.text

    def local_name(self) -> str:
        auto i = self.name.find(\":\")
        if i < 0:
            return self.name
        return self.name[i + 1:]

    def set_text(self, str t) -> XmlElement:
        self.text = t
        return self

    def set_attr(self, str name, str value) -> XmlElement:
        for a in self.attrs:
            if a.name == name:
                a.value = value
                return self
        self.attrs.append(XmlAttr(name=name, value=value))
        return self

    def add_child(self, XmlElement c) -> XmlElement:
        self.children.append(c)
        return self

# xml.element(name): a fresh empty element — the builder entry point.
def __xml_element(str name) -> XmlElement:
    list[XmlAttr] a = []
    list[XmlElement] c = []
    return XmlElement(name=name, namespace=\"\", text=\"\", attrs=a, children=c)

# Resolve an element's namespace URI from its (possibly prefixed) name and the
# in-scope default + prefix bindings.
def __xml_resolve_ns(str nm, str cdef, dict[str, str] cpre) -> str:
    auto i = nm.find(\":\")
    if i < 0:
        return cdef
    auto p = nm[0:i]
    return cpre.get(p).unwrap_or(\"\")

# Build the element whose OPEN token the cursor currently sits on, recursing into
# children. `pdef`/`ppre` are the inherited default namespace and prefix map.
def __xml_build(bytes c, str pdef, dict[str, str] ppre) -> XmlElement:
    str nm = xml._lex_name(c)
    list[XmlAttr] at = []
    auto k = xml._lex_next(c)
    while k == 2:
        at.append(XmlAttr(name=xml._lex_name(c), value=xml._lex_value(c)))
        k = xml._lex_next(c)
    str cdef = pdef
    dict[str, str] cpre = ppre.copy()
    for a in at:
        if a.name == \"xmlns\":
            cdef = a.value
        elif a.name.startswith(\"xmlns:\"):
            cpre[a.name[6:]] = a.value
    str ns = __xml_resolve_ns(nm, cdef, cpre)
    list[XmlElement] ch = []
    list[str] tx = []
    if k == 3:
        k = xml._lex_next(c)
        while k != 6 and k != 0:
            if k == 5:
                tx.append(xml._lex_value(c))
            elif k == 1:
                ch.append(__xml_build(c, cdef, cpre))
            k = xml._lex_next(c)
    return XmlElement(name=nm, namespace=ns, text=xml._join(tx), attrs=at, children=ch)

# xml.parse(s): parse a document and return its root element.
def __xml_parse(str s) -> XmlElement:
    auto c = xml._lex_new(s)
    dict[str, str] pre = {}
    auto k = xml._lex_next(c)
    while k == 5:
        k = xml._lex_next(c)
    if k == 1:
        return __xml_build(c, \"\", pre)
    return __xml_element(\"\")

# Serialize one element (and its subtree) into the fragment list.
def __xml_dump(XmlElement e, list[str] out):
    out.append(\"<\")
    out.append(e.name)
    for a in e.attrs:
        out.append(\" \")
        out.append(a.name)
        out.append(\"=\")
        out.append(xml._esc_attr(a.value))
    auto has_text = e.text != \"\"
    if len(e.children) == 0 and not has_text:
        out.append(\"/>\")
        return
    out.append(\">\")
    if has_text:
        out.append(xml._esc_text(e.text))
    for ch in e.children:
        __xml_dump(ch, out)
    out.append(\"</\")
    out.append(e.name)
    out.append(\">\")

# xml.dumps(e): deterministic serialization of an element tree.
def __xml_dumps(XmlElement e) -> str:
    list[str] parts = []
    __xml_dump(e, parts)
    return xml._join(parts)

# arena — scope-bound, non-moving, bulk-freed region allocator (#553, D-0158;
# docs/design/arena.md). A @scoped affine resource (D-0159): constructible only
# as a `with` head, freed deterministically at block exit. Allocation is explicit
# and handle-targeted: `a.alloc(bytes, n)` for a non-moving byte buffer (the FFI
# pin case), `a.new(T, ...)` for a single leaf (pointer-free) object. Arena v1 is
# LEAF-ONLY — arena objects hold no outgoing heap pointers (sema rejects a
# pointerful `T`), and an arena-allocated value may not escape its block.
#
# The method / with bodies below are COMPILER INTRINSICS: lowering recognizes an
# `arena` with-head and `arena`-typed receiver and emits the runtime region calls
# (zap_arena_open / zap_arena_alloc_* / zap_arena_close — crates/ir/src/lower.rs),
# never these Zap bodies. They exist only so the type checks and so `arena`
# satisfies the @scoped context-manager protocol (ZAP5127).
@scoped
struct arena:
    def __enter__(self) -> arena:
        return self

    def __exit__(self):
        pass


# pin — exclude a Zap heap buffer from the moving collector for a block so its
# address can be handed to C (C FFI, FFI-3 / #543; docs/design/c-ffi.md §2.2
# Rule 1, §5). `with pin(buf) as p:` exposes `p.ptr` (the raw payload base, as a
# `cptr[cvoid]`) and `p.len` (its byte length). The with-head `pin(...)` and the
# block teardown are COMPILER INTRINSICS: lowering recognizes a `pin` with-head
# and emits the runtime pin calls (zap_ffi_pin / zap_ffi_unpin —
# crates/ir/src/lower/stmts.rs), never this Zap body. The struct exists only so
# `p` has a type, `p.ptr` / `p.len` type-check, and `Pin` satisfies the
# `__enter__`/`__exit__` context-manager protocol (I#185). The field values are
# produced by `zap_ffi_pin`, not by this body.
struct Pin:
    cptr[cvoid] ptr
    int64 len

    def __enter__(self) -> Pin:
        return self

    def __exit__(self):
        pass


# leaf — allocate a zeroed, pointer-free (atomic) buffer of `n` bytes and pin it
# for a block so its address can be handed to C (C FFI, FFI-4 / #544; docs/design/
# c-ffi.md §5). `with leaf(n) as b:` exposes `b.ptr` (the raw data base, a
# `cptr[cvoid]`) and `b.len` (its byte length). The with-head `leaf(...)` and the
# block teardown are COMPILER INTRINSICS: lowering recognizes a `leaf` with-head
# and emits the runtime alloc + pin / unpin calls (zap_ffi_leaf_alloc / zap_ffi_pin
# / zap_ffi_unpin — crates/ir/src/lower/stmts.rs), never this Zap body. The struct
# exists only so `b` has a type, `b.ptr` / `b.len` type-check, and `Leaf` satisfies
# the `__enter__`/`__exit__` context-manager protocol. The field values are
# produced by the runtime, not by this body. Unlike `pin` (which borrows an
# existing buffer), `leaf` creates a FRESH buffer the marker never scans, so a
# pointer-shaped value C writes into it is never falsely retained.
struct Leaf:
    cptr[cvoid] ptr
    int64 len

    def __enter__(self) -> Leaf:
        return self

    def __exit__(self):
        pass


# ffi.root(obj) -> Handle — a rooted + pinned handle to a Zap pointer C retains
# across a safepoint (C FFI, FFI-4 / #544; docs/design/c-ffi.md §2.2 Rule 2, §5).
# `ffi.root` registers `obj` in the releasable FFI root table (kept live AND
# pinned in place) and wraps the returned generation-tagged id in this handle.
# Call `.release()` to drop the root explicitly; if the Handle is itself
# collected first, an auto-unroot finalizer (armed by the `ffi.root` lowering)
# releases the id, so a dropped handle leaks nothing. A second `.release()` — or
# the finalizer firing after an explicit release — is a safe no-op: `release`
# zeroes `_id` and the slot's generation has moved on. `_id` is set by the
# `ffi.root` lowering (the struct exists so the handle has a type and a
# `release` method).
struct Handle:
    int64 _id

    def release(self):
        ffi.unroot(self._id)
        self._id = 0


# ffi.allocator() -> Allocator — an accounted per-library allocator context (C FFI,
# FFI-8 / #548; docs/design/c-ffi.md §9 option 1). Hand `.opaque()` to a C library's
# own allocator-registration API (through its `opaque`/`pAppData` channel); that
# library's malloc/free/realloc then route to an accounted, system-`malloc`-backed
# passthrough (NOT the moving GC — see §9), giving a single accounting + soft-limit
# choke point. `.live_bytes()` is the outstanding byte total, `.total_bytes()` the
# cumulative requested total, `.allocations()` the cumulative successful-alloc count,
# and `.set_limit(n)` caps `live_bytes` (a hook over the cap returns NULL, the C
# library's OOM path). The context is process-lifetime (a library may call its hooks
# until shutdown); `_ctx` is the opaque token set by the `ffi.allocator` lowering.
struct Allocator:
    cptr[cvoid] _ctx

    def opaque(self) -> cptr[cvoid]:
        return self._ctx

    def live_bytes(self) -> int64:
        return ffi._alloc_live(self._ctx)

    def total_bytes(self) -> int64:
        return ffi._alloc_bytes(self._ctx)

    def allocations(self) -> int64:
        return ffi._alloc_count(self._ctx)

    def set_limit(self, int64 n):
        ffi._alloc_set_limit(self._ctx, n)


# a.c_allocator() -> CArena — an EXPERIMENTAL arena-backed C allocator context
# (C FFI, FFI-11 / #551; docs/design/c-ffi.md §9 option 3 + Appendix A). Returned
# by the `c_allocator` method of a `with arena(...) as a:` handle (a compiler
# intrinsic, like `a.alloc`/`a.new` — the body below is never run; lowering emits
# `zap_ffi_arena_allocator_new(<arena handle>)` and this struct only gives `ca` a
# type and `ca.opaque()` a type-check). Hand `.opaque()` to a TRUSTED LEAF
# library's own allocator-registration API (through its `opaque`/`pAppData`
# channel) so the library's malloc/free/realloc route into the arena's
# NON-MOVING, bulk-freed region (NOT system `malloc` and NOT the moving heap);
# `free` is a no-op (the whole region is freed at the arena's block exit) and
# `realloc`-grow copies into a fresh arena block. Sound ONLY when the library
# allocates synchronously, on this coroutine's own thread, inside the `with arena`
# block — an async/background/pre-init allocator must use `ffi.allocator()`
# (FFI-8) instead. `.reserved_bytes()` is the cumulative byte total this
# allocator has drawn from the arena (free is a no-op, so it only grows until
# block exit) and `.allocations()` the successful-alloc count; the arena's `cap`
# bounds total reservation (past it a hook returns NULL, the library's OOM path).
# A `CArena` is region-bound to its arena and may not escape the block (the
# @scoped escape check, ZAP5129/ZAP5131). `_ctx` is the opaque token set by the
# lowering (a leaf control block allocated in the arena, freed with it).
struct CArena:
    cptr[cvoid] _ctx

    def opaque(self) -> cptr[cvoid]:
        return self._ctx

    def reserved_bytes(self) -> int64:
        return ffi._arena_alloc_reserved(self._ctx)

    def allocations(self) -> int64:
        return ffi._arena_alloc_count(self._ctx)


# The parsed form of one `Set-Cookie` header value (#989, D-0231), returned by
# `http.parse_set_cookie(value)`. Field order is load-bearing: the lowering sets
# fields by index (name 0 … same_site 8). Absent string attributes are empty and
# absent flags are false; `expires` is the raw HTTP-date string (the cookie jar
# parses it). `max_age` is `Optional[int64]` seconds: `None` for an absent or
# malformed `Max-Age`, `Some(n)` for a parsed value — including `Some(0)` and
# `Some(-1)`, which RFC 6265 §5.2.2 treats as immediate deletion (and which take
# precedence over any future `Expires`). This lets a caller tell an absent
# `Max-Age` (defer to `expires`/session) apart from a valid non-positive one
# (delete now) — #1524.
value struct Cookie:
    str name
    str value
    str domain
    str path
    str expires
    Optional[int64] max_age
    bool secure
    bool http_only
    str same_site


# The keep-alive HTTP client (#990, D-0230). `http.Client(...)` desugars (D-0202
# seam ctor sugar) to the `__http_client` factory, which creates a connection
# pool (a stable non-GC handle) and returns this struct. Methods reuse pooled
# keep-alive connections per host and follow redirects per the client's policy
# (#1049: `follow` / `max_redirects`). The pool primitives (`http._pool_*`) are
# internal, positional-only seam calls (like `json._lex_*`). Call `.close()` to
# drain and free the pool.
struct HttpClient:
    http.Pool _pool
    int64 _max_redirects
    bool _follow
    int64 _timeout
    int64 _max_response_bytes

    # The shared request path. Per-request `timeout` and `max_redirects` (#2002)
    # are sentinel-encoded: a negative value means \"inherit the client policy\".
    # A per-request `max_redirects` of 0 disables redirect following for that one
    # request (a per-request redirect policy); a positive value follows with that
    # cap; a negative value inherits the client's `follow` + `max_redirects`.
    def _do(self, str method, str url, str body, dict[str, str] headers, list[(str, str)] header_pairs, int64 timeout, int64 max_redirects) -> http.Response:
        auto eff_timeout = timeout
        if eff_timeout < 0:
            eff_timeout = self._timeout
        auto eff_follow = 0
        auto eff_max = self._max_redirects
        if max_redirects < 0:
            if self._follow:
                eff_follow = 1
        else:
            eff_max = max_redirects
            if max_redirects > 0:
                eff_follow = 1
        if len(header_pairs) > 0:
            return http._pool_do_l(self._pool, method, url, body, header_pairs, eff_timeout, eff_follow, eff_max, self._max_response_bytes)
        return http._pool_do(self._pool, method, url, body, headers, eff_timeout, eff_follow, eff_max, self._max_response_bytes)

    def get(self, str url, dict[str, str] headers = {}, list[(str, str)] header_pairs = [], int64 timeout = -1, int64 max_redirects = -1) -> http.Response:
        return self._do(\"GET\", url, \"\", headers, header_pairs, timeout, max_redirects)

    def post(self, str url, str body, dict[str, str] headers = {}, list[(str, str)] header_pairs = [], int64 timeout = -1, int64 max_redirects = -1) -> http.Response:
        return self._do(\"POST\", url, body, headers, header_pairs, timeout, max_redirects)

    def put(self, str url, str body, dict[str, str] headers = {}, list[(str, str)] header_pairs = [], int64 timeout = -1, int64 max_redirects = -1) -> http.Response:
        return self._do(\"PUT\", url, body, headers, header_pairs, timeout, max_redirects)

    def patch(self, str url, str body, dict[str, str] headers = {}, list[(str, str)] header_pairs = [], int64 timeout = -1, int64 max_redirects = -1) -> http.Response:
        return self._do(\"PATCH\", url, body, headers, header_pairs, timeout, max_redirects)

    def delete(self, str url, dict[str, str] headers = {}, list[(str, str)] header_pairs = [], int64 timeout = -1, int64 max_redirects = -1) -> http.Response:
        return self._do(\"DELETE\", url, \"\", headers, header_pairs, timeout, max_redirects)

    def head(self, str url, dict[str, str] headers = {}, list[(str, str)] header_pairs = [], int64 timeout = -1, int64 max_redirects = -1) -> http.Response:
        return self._do(\"HEAD\", url, \"\", headers, header_pairs, timeout, max_redirects)

    def options(self, str url, dict[str, str] headers = {}, list[(str, str)] header_pairs = [], int64 timeout = -1, int64 max_redirects = -1) -> http.Response:
        return self._do(\"OPTIONS\", url, \"\", headers, header_pairs, timeout, max_redirects)

    # The body is optional (#2002): `c.request(\"DELETE\", url)` sends no body.
    def request(self, str method, str url, str body = \"\", dict[str, str] headers = {}, list[(str, str)] header_pairs = [], int64 timeout = -1, int64 max_redirects = -1) -> http.Response:
        return self._do(method, url, body, headers, header_pairs, timeout, max_redirects)

    # Streaming request over this Client's TLS policy (#2380): the response body
    # is read on demand through `http.body_reader`, and the Client's `verify` /
    # TLS context governs the https handshake (so `http.Client(verify=False)` can
    # stream from a self-signed server). Streaming does not pool; the per-request
    # timeout is sentinel-encoded (negative inherits the Client's).
    def stream(self, str method, str url, str body = \"\", dict[str, str] headers = {}, int64 timeout = -1) -> http.Response:
        auto eff_timeout = timeout
        if eff_timeout < 0:
            eff_timeout = self._timeout
        return http._stream_pool(self._pool, method, url, body, headers, eff_timeout)

    # `close` is a reserved word in Zap (channel close), so the pool-draining
    # method is spelled `shutdown()`.
    def shutdown(self):
        http._pool_close(self._pool)

    # Context-manager surface (#2002): `with http.Client() as c:` drains and
    # frees the pool on scope exit (even on unwind) via the D-0069 protocol, the
    # Writer / TempFile pattern. `_pool_close` is idempotent, so a `with` after an
    # explicit `shutdown()` is a harmless no-op.
    def __enter__(self) -> HttpClient:
        return self

    def __exit__(self):
        http._pool_close(self._pool)


# `tls_context` (#2002) shares the `tls` module's client context — custom CA
# (tls.create_default_context + load_verify_locations), a client certificate
# (load_cert_chain) or an empty trust store (tls.SSLContext). When given it
# governs every https dial (verification per the context). `verify=False`
# (no context) disables peer verification for https dials — the loud opt-out,
# like tls.connect_insecure. The one-shot verbs always verify; custom TLS is a
# Client property, matching Python's HTTPSConnection(context=...).
#
# `source_address` (#2378) binds a local address before each dial —
# `http.Client(source_address=(\"127.0.0.1\", 0))`, a numeric IP and a local port
# (0 lets the OS pick), CPython HTTPConnection(source_address=...). `proxy`
# (#2379) overrides the environment proxy per Client: an omitted `proxy` uses the
# environment (HTTP_PROXY/HTTPS_PROXY/NO_PROXY, #2367), a non-empty
# `proxy=\"http://host:port\"` uses that explicit proxy (ignoring the environment),
# and an empty `proxy=\"\"` forces a direct connection (ignoring the environment) —
# the set_tunnel equivalent. Both are applied to the pool once at construction.
# The connection pool for a new Client under its TLS policy: a custom context,
# verification off, or the default verifying policy.
def __http_pool_new(Optional[tls.Context] tls_context, bool verify) -> http.Pool:
    if tls_context.is_some():
        return http._pool_new_tls(8, tls_context.unwrap())
    if not verify:
        return http._pool_new_insecure(8)
    return http._pool_new(8)

def __http_client(int64 max_redirects=10, bool follow=True, int64 timeout=0, int64 max_response_bytes=0, Optional[tls.Context] tls_context=None, bool verify=True, Optional[(str, int64)] source_address=None, Optional[str] proxy=None) -> HttpClient:
    auto pool = __http_pool_new(tls_context, verify)
    if source_address.is_some():
        http._pool_set_source(pool, source_address.unwrap())
    if proxy.is_some():
        auto pv = proxy.unwrap()
        if len(pv) == 0:
            http._pool_set_proxy(pool, 2, \"\")
        else:
            http._pool_set_proxy(pool, 1, pv)
    return HttpClient(_pool=pool, _max_redirects=max_redirects, _follow=follow, _timeout=timeout, _max_response_bytes=max_response_bytes)


# argparse ArgumentParser object (I#997, D-0238) — a real parser VALUE, replacing
# the process-global singleton (#101, still present as the flat `argparse.*`
# back-compat shim). Pure Zap over `list`/`dict`/`str`/`int()` — NO runtime C —
# so parsers are reentrant: two independent parsers never clobber each other, a
# parser can be built in a function and returned, and libraries parse their own
# args without touching an app's parser.
#
# Construct with `argparse.ArgumentParser(prog=\"\", description=\"\")` (lowers to
# `__argparse_new`, the `concurrent.Counter` pattern). Declare arguments with the
# Python-shaped `add_argument(name, action=, type=, ...)`; `action`/`type` are
# string tags (static-language adaptation of Python's callables): `action` is
# \"store\" (default), \"store_true\" or \"store_false\"; `type` is \"str\" (default),
# \"int\" or \"float\". A name starting with \"-\" is an optional, otherwise a
# positional (Python's rule). Subcommands: `add_subparsers()` -> `SubParsers`,
# then `add_parser(name)` -> a nested `ArgumentParser`. Grouping:
# `add_argument_group(title)` (help sectioning) and
# `add_mutually_exclusive_group(required=)` (at most one member; conflict raises).
#
# `parse_args(argv)` takes argv WITHOUT the program name (Python's
# `parse_args(sys.argv[1:])`) and returns a `Namespace`; read values back with
# the typed getters. Parse errors raise a catchable error (no process exit, so a
# library parser never kills its host); `-h`/`--help` sets `help_requested()`
# (no auto-print, no exit) — a deliberate divergence from Python's exit(0)/exit(2)
# that keeps parsing composable and testable.

# The parsed result: a frozen snapshot of values keyed by destination name (an
# argument's name with leading prefixes stripped and \"-\" turned into \"_\").
# Unspecified destinations use their defaults unless suppression leaves them
# unset. Values are strings and typed getters convert them on read.
struct Namespace:
    dict[str, str] _vals = {}
    dict[str, bool] _present = {}
    bool _help = False
    # Whether the `version` action fired (#1713 G19); mirrors `_help`.
    bool _version = False
    # List-valued bindings (#1713 G2): nargs */+/N and the append/extend
    # actions accumulate here, read back with `get_list`. A list-valued
    # destination keeps its `_vals` entry as the empty string.
    dict[str, list[str]] _lists = {}

    # The raw string value for `name` (an option/positional destination).
    def get(self, str name) -> str:
        return self._vals[name]

    # The list binding for a nargs-`*`/`+`/`N` or append/extend destination
    # (#1713 G2). Returns the accumulated raw strings in order (empty when the
    # argument was absent and had no list default).
    def get_list(self, str name) -> list[str]:
        if name in self._lists:
            return self._lists[name]
        return []

    # The list binding converted element-wise to ints (#1713 G2/G8).
    def get_int_list(self, str name) -> list[int64]:
        list[int64] out = []
        for v in self.get_list(name):
            out.append(int(v))
        return out

    # The list binding converted element-wise to floats (#1713 G2/G8).
    def get_float_list(self, str name) -> list[float64]:
        list[float64] out = []
        for v in self.get_list(name):
            out.append(float(v))
        return out

    # The `count` action's running total for `name` (#1713 G4): the number of
    # times the flag was seen (0 when absent).
    def get_count(self, str name) -> int64:
        return int(self._vals[name])

    # Whether `--version` (the `version` action) appeared (#1713 G19); parsing
    # does not auto-print or exit, exactly like `help_requested`.
    def version_requested(self) -> bool:
        return self._version

    # Same as `get` — the explicit string accessor.
    def get_str(self, str name) -> str:
        return self._vals[name]

    # The value parsed as an int (raises if it is not a valid integer).
    def get_int(self, str name) -> int64:
        return int(self._vals[name])

    # The value parsed as a float (raises if it is not a valid float).
    def get_float(self, str name) -> float64:
        return float(self._vals[name])

    # A boolean flag's value (True once the flag was seen, else its default).
    def get_flag(self, str name) -> bool:
        return self._vals[name].lower() == \"true\"

    # Read a boolean value or convert the elements of a boolean list.
    def get_bool(self, str name) -> bool:
        return __argparse_bool(self._vals[name]) == \"true\"

    def get_bool_list(self, str name) -> list[bool]:
        list[bool] out = []
        for value in self.get_list(name):
            out.append(__argparse_bool(value) == \"true\")
        return out

    # The value as `bytes` — the raw argument string's UTF-8 encoding (#1655).
    def get_bytes(self, str name) -> bytes:
        return bytes(self._vals[name])

    # The value as a single `char` (#1655): the argument must be exactly one
    # Unicode codepoint, otherwise a catchable `ValueError` (empty or multi-char).
    def get_char(self, str name) -> char:
        str v = self._vals[name]
        if len(v) != 1:
            raise ValueError(\"argument is not a single character: '\" + v + \"'\")
        return v[0]

    # The value parsed as an arbitrary-precision integer (#1657; raises a
    # catchable `ValueError` if it is not a valid integer literal).
    def get_bigint(self, str name) -> bigint:
        return bigint(self._vals[name])

    # The value parsed as a complex number (#1657; raises a catchable `ValueError`
    # on a malformed literal, e.g. accepts \"1+2j\").
    def get_complex(self, str name) -> complex:
        return complex(self._vals[name])

    # Replace the resolved binding for an already-declared destination `name`
    # with a new raw string `value`, in place (#1698). The destination MUST
    # already exist (every declared argument is seeded by `_fill_defaults`, so
    # any declared dest qualifies); replacing an unknown destination raises a
    # catchable `KeyError` — the documented typed error path. Argv presence
    # (`has`) and help state are left untouched, so a value swapped in by a
    # validation/transform callback keeps its supplied-vs-default status and
    # every other binding (and every separate parse) is unaffected.
    def _replace(self, str name, str value):
        if name not in self._vals:
            raise KeyError(\"no such argparse destination: '\" + name + \"'\")
        self._vals[name] = value

    # Replace `name`'s binding with a raw string — the universal setter, mirror
    # of `get`/`get_str` (`set` alone is a reserved type name). Works for any
    # declared destination whatever its declared `type`, since every typed
    # getter reads this same stored string, so it is also how a
    # `char`/`bytes`/`bigint`/`complex` binding is replaced.
    def set_str(self, str name, str value):
        self._replace(name, value)

    # Replace `name`'s binding with an integer; a later `get_int` (or a narrowing
    # scalar read built on it) sees it. Mirror of `get_int`.
    def set_int(self, str name, int64 value):
        self._replace(name, str(value))

    # Replace `name`'s binding with a float; a later `get_float` read sees it.
    # Mirror of `get_float`; stored in canonical string form, exactly like a
    # declared `default`.
    def set_float(self, str name, float64 value):
        self._replace(name, str(value))

    # Replace a boolean flag's binding; a later `get_flag` read sees it. Mirror
    # of `get_flag`: stored as the canonical \"true\"/\"false\" string `get_flag`
    # reads back, never a raw `str(bool)`.
    def set_flag(self, str name, bool value):
        if value:
            self._replace(name, \"true\")
        else:
            self._replace(name, \"false\")

    # Whether `name` was explicitly supplied on the command line (vs defaulted).
    def has(self, str name) -> bool:
        if name in self._present:
            return self._present[name]
        return False

    # Whether `-h`/`--help` appeared (parsing does not auto-print or exit).
    def help_requested(self) -> bool:
        return self._help

# One declared argument (flag / option / positional). Built by `_add`; callers
# use `add_argument`, never this struct directly.
struct Argument:
    str name
    # A second option spelling (#1713 G1), e.g. `-v` for `--verbose`; `\"\"` when
    # the argument has only one spelling. Either spelling matches during parse
    # and both are shown in help.
    str alias
    str dest
    str metavar
    bool optional
    bool is_flag
    bool store_val
    str kind
    str default_raw
    bool required
    bool has_choices
    list[str] choices
    str help
    bool hidden
    int64 mx_group
    str group_title
    # The raw action tag (#1713 G4): one of \"store\", \"store_true\",
    # \"store_false\", \"store_const\", \"append\", \"append_const\", \"count\",
    # \"extend\", \"version\". `is_flag`/`store_val` stay as the fast path for the
    # two original boolean actions.
    str action
    # `nargs` (#1713 G2): \"\" (exactly one), \"?\" (optional one, uses `const`/
    # default), \"*\" (zero or more), \"+\" (one or more), a decimal count like
    # \"2\", or \"...\" (REMAINDER). Only meaningful for value-taking args and
    # positionals.
    str nargs
    # The `const` value (#1713 G4/G2) for store_const/append_const and for an
    # omitted `nargs=\"?\"` optional. Named `const_val` because `const` is a
    # reserved Zap keyword; the `add_argument` keyword is `const_value`.
    str const_val
    # The version string for the `version` action (#1713 G4/G19).
    str version
    # Whether this argument accumulates into a list binding (nargs */+/N or the
    # append/extend actions) read back through `Namespace.get_list` (#1713 G2).
    bool is_list
    int64 order
    bool has_default
    str metavar_override
    bool deprecated = False
    bool explicit_type = False
    bool has_const = False
    list[str] negated = []

    def _spellings(self) -> list[str]:
        list[str] names = []
        for spelling in [self.name, self.alias]:
            if spelling != \"\" and spelling not in names:
                names.append(spelling)
                if self.action == \"boolean_optional\" and spelling.startswith(\"--\"):
                    auto negation = \"--no-\" + spelling[2:]
                    if negation in self.negated and negation not in names:
                        names.append(negation)
        for spelling in self.negated:
            if spelling not in names:
                names.append(spelling)
        return names

    def _copy_at(self, int64 order, int64 group) -> Argument:
        return Argument(name=self.name, alias=self.alias, dest=self.dest, metavar=self.metavar, optional=self.optional, is_flag=self.is_flag, store_val=self.store_val, kind=self.kind, default_raw=self.default_raw, required=self.required, has_choices=self.has_choices, choices=self.choices, help=self.help, hidden=self.hidden, mx_group=group, group_title=self.group_title, action=self.action, nargs=self.nargs, const_val=self.const_val, version=self.version, is_list=self.is_list, order=order, has_default=self.has_default, metavar_override=self.metavar_override, deprecated=self.deprecated, explicit_type=self.explicit_type, has_const=self.has_const, negated=self.negated[:])

# The handle returned by `add_subparsers()`; `add_parser` registers a nested
# parser on the owning parent and hands it back for independent configuration.
struct SubParsers:
    ArgumentParser _p

    def add_parser(self, str name, list[str] aliases=[], str help=\"\", str description=\"\", str epilog=\"\", str prog=\"\", str usage=\"\", bool add_help=True, list[ArgumentParser] parents=[]) -> ArgumentParser:
        list[str] names = [name]
        for alias in aliases:
            if alias in names:
                raise ValueError(\"conflicting subparser name: \" + repr(alias))
            names.append(alias)
        for spelling in names:
            if spelling == \"\" or self._p._find_sub(spelling) >= 0:
                raise ValueError(\"conflicting subparser name: \" + repr(spelling))
        if prog == \"\":
            prog = self._p._sub_program() + \" \" + name
        ArgumentParser child = __argparse_new(prog, description, usage)
        child.epilog = epilog
        child.set_add_help(add_help)
        for parent in parents:
            child.inherit(parent)
        auto idx = len(self._p._sub_names)
        self._p._sub_names.append(name)
        self._p._sub_help.append(help)
        self._p._sub_parsers.append(child)
        for alias in aliases:
            self._p._sub_alias_names.append(alias)
            self._p._sub_alias_idx.append(idx)
        return child

# A named help section. Its `add_argument` registers on the owning parent (so
# parsing is identical to a top-level argument) but tags the argument with the
# group title so `format_help` lists it under that heading.
struct ArgumentGroup:
    ArgumentParser _p
    str _title
    str _desc = \"\"

    def add_mutually_exclusive_group(self, bool required=False) -> MutuallyExclusiveGroup:
        return self._p._add_exclusive_group(required, self._title)

    def add_argument(self, str name, str alias=\"\", str action=\"store\", Optional[str] type=None, Optional[str] default=None, bool required=False, Optional[list[str]] choices=None, str help=\"\", Optional[str] metavar=None, bool hidden=False, str nargs=\"\", Optional[str] const_value=None, str dest=\"\", Optional[str] version=None, bool deprecated=False) -> Argument:
        return self._p._add(name, alias, action, type, default, required, choices, help, metavar, hidden, -1, self._title, nargs, const_value, dest, version, deprecated)

# A set of arguments at most one of which may appear; supplying two raises. When
# the group is `required`, exactly one must appear.
struct MutuallyExclusiveGroup:
    ArgumentParser _p
    int64 _idx
    str _title = \"\"

    def add_argument(self, str name, str alias=\"\", str action=\"store\", Optional[str] type=None, Optional[str] default=None, bool required=False, Optional[list[str]] choices=None, str help=\"\", Optional[str] metavar=None, bool hidden=False, str nargs=\"\", Optional[str] const_value=None, str dest=\"\", Optional[str] version=None, bool deprecated=False) -> Argument:
        return self._p._add(name, alias, action, type, default, required, choices, help, metavar, hidden, self._idx, self._title, nargs, const_value, dest, version, deprecated)

# A resolved member of an option token, e.g. one member of a short cluster.
struct ArgparseOptionToken:
    int64 index
    str spelling
    str value = \"\"
    bool attached = False

# The result of `ArgumentParser.completion_context` (#1712): a read-only view of
# what the cursor word is completing in a partial command line, with no parsing
# side effects. `kind` is \"option\" (an option name), \"value\" (the value of
# `active_option`, with `value_prefix` the part typed so far), \"positional\" (the
# next positional `active_dest`), or \"subcommand\" (a child command). `command_path`
# is the chain of subcommands already selected; `options_allowed` is False once a
# `--` separator has been seen; `invalid` is True when a COMPLETED word (never the
# incomplete cursor word) was an unknown option or an invalid subcommand;
# `candidates` is the declared completions matching the cursor prefix (option
# names, choice values, or subcommand names), a best-effort convenience.
struct CompletionContext:
    str kind = \"\"
    str active_option = \"\"
    str value_prefix = \"\"
    str active_dest = \"\"
    list[str] command_path = []
    list[str] candidates = []
    bool options_allowed = True
    bool invalid = False

# A command-line argument parser. A real value — build as many as you like.
struct ArgumentParser:
    str prog
    str description
    # Text shown after the argument help (#1713 G15). Set with `set_epilog`.
    str epilog = \"\"
    str _usage = \"\"
    list[Argument] _opts = []
    list[Argument] _pos = []
    int64 _next_order = 0
    bool _has_sub = False
    int64 _sub_index = 0
    int64 _sub_order = 0
    str _sub_dest = \"command\"
    list[str] _sub_names = []
    list[str] _sub_help = []
    list[ArgumentParser] _sub_parsers = []
    # Alias name -> child index, parallel arrays (#1713 G11).
    list[str] _sub_alias_names = []
    list[int64] _sub_alias_idx = []
    # Subparsers metadata (#1713 G11): a required selector raises when no command
    # is given; title/description/metavar steer help rendering.
    bool _sub_required = False
    str _sub_title = \"\"
    str _sub_desc = \"\"
    str _sub_metavar = \"\"
    str _sub_prefix = \"\"
    str _sub_summary = \"\"
    list[bool] _mx_required = []
    # Construction knobs (#1713 G14). Zap's module-facet constructor takes only
    # `(prog, description)`, so the rest are set with chainable methods
    # (`set_*`/`inherit`) rather than CPython's constructor keywords. `_add_help`
    # toggles the implicit `-h/--help`; `_allow_abbrev` enables unambiguous
    # long-option prefix matching; `_prefix_chars` is the set of option-leader
    # characters; `_formatter` is \"default\" or \"raw\"; `_argument_default` (when
    # `_has_argdefault`) seeds every argument that declares no `default` of its
    # own; `_conflict` is \"error\" or \"resolve\"; `_fromfile` enables @file
    # argument expansion; `_exit_on_error` is accepted for parity and is inert
    # because the parser never exits.
    bool _add_help = True
    bool _help_short_enabled = True
    bool _help_long_enabled = True
    bool _allow_abbrev = True
    str _prefix_chars = \"-\"
    str _formatter = \"default\"
    str _argument_default = \"\"
    bool _has_argdefault = False
    str _conflict = \"error\"
    str _fromfile = \"\"
    bool _exit_on_error = True
    # `set_defaults(...)`-style seeded destinations (#1713 G12), applied after
    # per-argument defaults and overridable by argv.
    dict[str, str] _defaults = {}
    list[str] _default_names = []
    # Help-group descriptions (#1713 B3), parallel to the titles seen on
    # `Argument.group_title`.
    list[str] _group_titles = []
    list[str] _group_descs = []

    # Declare an argument. A `name` starting with \"-\" is an optional (`--name`
    # VALUE, or a boolean flag under action \"store_true\"/\"store_false\"); anything
    # else is a positional consumed in declaration order. `type` (\"str\"/\"int\"/
    # \"float\") validates the value at parse time; `choices` restricts it;
    # `required` forces an optional to appear; `default` (a string) seeds the
    # value when the argument is absent. For a boolean flag (`store_true`/
    # `store_false`) an omitted `default` keeps the action's implied value
    # (False / True); an explicit `default` must be \"true\" or \"false\" and seeds
    # the absent flag, leaving it marked not-present (#1692). `hidden` (#1702)
    # registers the argument so it parses exactly as normal but omits it from
    # the generated usage line and help rows (Python argparse's suppression /
    # Click's `hidden` option visibility flag).
    def add_argument(self, str name, str alias=\"\", str action=\"store\", Optional[str] type=None, Optional[str] default=None, bool required=False, Optional[list[str]] choices=None, str help=\"\", Optional[str] metavar=None, bool hidden=False, str nargs=\"\", Optional[str] const_value=None, str dest=\"\", Optional[str] version=None, bool deprecated=False) -> Argument:
        return self._add(name, alias, action, type, default, required, choices, help, metavar, hidden, -1, \"\", nargs, const_value, dest, version, deprecated)

    # Shared registration for `add_argument` and the group variants (`hidden`
    # suppresses the argument from usage/help only; `mx` is the
    # mutually-exclusive group index or -1; `group` is the help-section title).
    # `self` is always the owning parser, so parser-wide settings (#1713:
    # `_argument_default`, `_prefix_chars`) are read here.
    def _add(self, str name, str alias, str action, Optional[str] type, Optional[str] default, bool required, Optional[list[str]] choice_values, str help, Optional[str] metavar, bool hidden, int64 mx, str group, str nargs, Optional[str] const_value, str dest_override, Optional[str] version, bool deprecated) -> Argument:
        # A leading option-prefix character marks an optional (#1713 G14:
        # `_prefix_chars`, default \"-\"); anything else is a positional.
        auto optional = False
        if len(name) > 0 and self._prefix_chars.find(name[:1]) >= 0:
            optional = True
        # Destination (#1713 G7): an explicit `dest=` wins; otherwise derive from
        # the long spelling if there is one (CPython's rule), else from `name`.
        auto dest = dest_override
        if dest == \"\":
            dest = name.replace(\"-\", \"_\")
            if optional:
                auto src = name
                if len(alias) >= 2 and self._prefix_chars.find(alias[1:2]) >= 0 and self._prefix_chars.find(name[1:2]) < 0:
                    src = alias
                dest = __argparse_dest(src, self._prefix_chars)
        # B2 (#1713): `required` is only meaningful for optionals.
        if mx >= 0 and (required or (not optional and nargs not in [\"?\", \"*\", \"...\"])):
            raise ValueError(\"argument \" + name + \": mutually exclusive arguments must be optional\")
        if required and not optional:
            raise ValueError(\"argument \" + name + \": 'required' is only valid for optional arguments\")
        self._validate_declaration(name, alias, optional, action, type, choice_values, metavar, nargs, const_value, version)
        auto kind = type.unwrap_or(\"str\")
        list[str] choices = choice_values.unwrap_or([])
        auto is_flag = action in [\"store_true\", \"store_false\", \"boolean_optional\"]
        auto storev = action == \"store_true\"
        # Does this argument accumulate into a list binding (#1713 G2)?
        auto islist = action == \"append\" or action == \"extend\" or action == \"append_const\"
        if nargs == \"*\" or nargs == \"+\" or nargs == \"...\":
            islist = True
        elif len(nargs) > 0 and nargs != \"?\" and nargs.isdigit():
            islist = True
        auto explicit_default = default.is_some()
        auto dflt = default.unwrap_or(\"\")
        # A parser-wide `argument_default` (#1713 G9) seeds any argument that
        # declares no `default` of its own, except boolean flags (whose implied
        # default is action-defined).
        if not explicit_default and self._has_argdefault and not is_flag:
            dflt = self._argument_default
        if is_flag and dflt != argparse.SUPPRESS:
            # A zero-arity flag stores a boolean. With `default` omitted (the \"\"
            # sentinel) keep the action's implied default — False for store_true,
            # True for store_false. An explicitly supplied default must be a
            # canonical boolean string (\"true\"/\"false\", as `get_flag` reads it)
            # and seeds the absent value verbatim (#1692); anything else is a
            # declaration error raised as a catchable `ValueError`.
            if not explicit_default:
                if action == \"store_true\" or action == \"boolean_optional\":
                    dflt = \"false\"
                else:
                    dflt = \"true\"
            elif dflt != \"true\" and dflt != \"false\":
                raise ValueError(\"argument \" + name + \": invalid boolean default: '\" + dflt + \"' (expected \\\"true\\\" or \\\"false\\\")\")
        elif action == \"count\":
            # A counter's default is its starting count (0 unless overridden).
            if not explicit_default:
                dflt = \"0\"
        # The display metavar (#1713 G17): an explicit metavar wins; a
        # choice-restricted argument shows `{a,b,c}`; otherwise the dest.
        auto metavar_override = metavar.unwrap_or(\"\")
        auto mv = metavar_override
        if mv == \"\":
            if len(choices) > 0:
                mv = __argparse_choice_str(choices)
            elif optional:
                mv = dest.upper()
            else:
                mv = dest
        Argument a = Argument(name=name, alias=alias, dest=dest, metavar=mv, optional=optional, is_flag=is_flag, store_val=storev, kind=kind, default_raw=dflt, required=required, has_choices=len(choices) > 0, choices=choices, help=help, hidden=hidden, mx_group=mx, group_title=group, action=action, nargs=nargs, const_val=const_value.unwrap_or(\"\"), version=version.unwrap_or(\"\"), is_list=islist, order=self._next_order, has_default=explicit_default or (self._has_argdefault and not is_flag), metavar_override=metavar_override, deprecated=deprecated, explicit_type=type.is_some(), has_const=const_value.is_some())
        if help == argparse.SUPPRESS:
            a.hidden = True
        if action == \"boolean_optional\":
            for spelling in a._spellings():
                if spelling.startswith(\"--\"):
                    auto negation = \"--no-\" + spelling[2:]
                    if negation in a._spellings():
                        raise ValueError(\"conflicting option string: \" + negation)
                    a.negated.append(negation)
        self._next_order = self._next_order + 1
        if optional:
            self._register_option(a)
        else:
            self._pos.append(a)
        return a

    def _validate_declaration(self, str name, str alias, bool optional, str action, Optional[str] type, Optional[list[str]] choices, Optional[str] metavar, str nargs, Optional[str] const_value, Optional[str] version):
        auto kind = type.unwrap_or(\"str\")
        auto label = \"argument \" + name + \": \"
        if name == \"\" or (optional and (len(name) == 1 or name == \"--\")):
            raise ValueError(label + \"invalid argument name\")
        if alias != \"\" and (not optional or alias == name or len(alias) < 2 or alias == \"--\" or self._prefix_chars.find(alias[:1]) < 0):
            raise ValueError(label + \"invalid option alias: \" + repr(alias))
        if action not in [\"store\", \"store_true\", \"store_false\", \"store_const\", \"append\", \"append_const\", \"extend\", \"count\", \"help\", \"version\", \"boolean_optional\"]:
            raise ValueError(label + \"unknown action \" + repr(action))
        if __argparse_zero_action(action):
            if not optional:
                raise ValueError(label + \"zero-arity actions require an option\")
            if nargs != \"\":
                raise ValueError(label + \"this action does not accept nargs\")
            if type.is_some():
                raise TypeError(label + \"this action does not accept type\")
            if choices.is_some():
                raise TypeError(label + \"this action does not accept choices\")
            if metavar.is_some() and action not in [\"store_const\", \"append_const\", \"boolean_optional\"]:
                raise TypeError(label + \"this action does not accept metavar\")
            if const_value.is_some() and action not in [\"store_const\", \"append_const\"]:
                raise TypeError(label + \"this action does not accept const_value\")
        elif nargs not in [\"\", \"?\", \"*\", \"+\", \"...\"]:
            auto valid = False
            if nargs.isdigit():
                try:
                    # Zap int() wraps on overflow. Check the arity before
                    # the parser converts it to an int64 token count.
                    auto width = bigint(nargs)
                    valid = width > bigint(0) and width <= bigint(sys.maxsize)
                except ValueError:
                    pass
            if not valid:
                raise ValueError(label + \"invalid nargs value \" + repr(nargs))
        if kind not in [\"str\", \"int\", \"float\", \"bigint\", \"complex\", \"bool\", \"char\", \"bytes\"]:
            raise ValueError(label + \"unknown type \" + repr(kind))
        if not __argparse_zero_action(action) and const_value.is_some() and nargs != \"?\":
            raise ValueError(label + \"const_value requires nargs='?'\")
        if action == \"version\" and version.is_none():
            raise ValueError(label + \"version text is required\")
        if action != \"version\" and version.is_some():
            raise TypeError(label + \"this action does not accept version\")

    # The automatic help spellings follow the configured prefix characters.
    def _help_prefix(self) -> str:
        if self._prefix_chars.find(\"-\") >= 0:
            return \"-\"
        return self._prefix_chars[:1]

    def _help_spellings(self) -> list[str]:
        list[str] names = []
        if self._add_help:
            auto lead = self._help_prefix()
            if self._help_short_enabled:
                names.append(lead + \"h\")
            if self._help_long_enabled:
                names.append(lead + lead + \"help\")
        return names

    def _check_option_conflict(self, str spelling):
        if spelling != \"\" and self._find_opt(spelling) >= 0:
            raise ValueError(\"conflicting option string: \" + spelling)

    def _remove_option_spelling(self, str spelling):
        if spelling == \"\":
            return
        auto index = self._find_opt(spelling)
        if index < 0:
            return
        if index == len(self._opts):
            auto lead = self._help_prefix()
            if spelling == lead + \"h\":
                self._help_short_enabled = False
            else:
                self._help_long_enabled = False
            return
        Argument old = self._opts[index]
        if spelling in old.negated:
            old.negated.remove(spelling)
        if spelling == old.alias:
            old.alias = \"\"
        elif spelling == old.name:
            if old.alias != \"\":
                old.name = old.alias
                old.alias = \"\"
            elif len(old.negated) > 0:
                old.name = old.negated[0]
            else:
                self._opts.pop(index)

    def _register_option(self, Argument a):
        for spelling in a._spellings():
            if self._conflict == \"resolve\":
                self._remove_option_spelling(spelling)
            else:
                self._check_option_conflict(spelling)
        self._opts.append(a)

    # Enable git-style subcommands (#1713 G11). The chosen command name is stored
    # under `dest` in the Namespace; each child parser handles the remaining argv.
    # `required` makes an absent command a parse error; `title`/`description`/
    # `metavar` steer help rendering.
    def add_subparsers(self, str dest=\"command\", str title=\"\", str description=\"\", str metavar=\"\", str prog=\"\", str help=\"\", bool required=False) -> SubParsers:
        if self._has_sub:
            raise ValueError(\"cannot have multiple subparser arguments\")
        self._has_sub = True
        self._sub_index = len(self._pos)
        self._sub_order = self._next_order
        self._sub_dest = dest
        self._sub_title = title
        self._sub_desc = description
        self._sub_metavar = metavar
        self._sub_prefix = prog
        self._sub_summary = help
        self._sub_required = required
        return SubParsers(_p=self)

    # A titled help section; arguments added to it parse as normal top-level
    # arguments. `description` (#1713 B3) now renders under the heading.
    def add_argument_group(self, str title=\"\", str description=\"\") -> ArgumentGroup:
        self._group_titles.append(title)
        self._group_descs.append(description)
        return ArgumentGroup(_p=self, _title=title, _desc=description)

    # The registered description for help group `title`, or \"\".
    def _group_description(self, str title) -> str:
        auto i = 0
        for t in self._group_titles:
            if t == title:
                return self._group_descs[i]
            i = i + 1
        return \"\"

    # A mutually-exclusive set; supplying more than one member raises, and when
    # `required` is set, omitting all of them raises.
    def add_mutually_exclusive_group(self, bool required=False) -> MutuallyExclusiveGroup:
        return self._add_exclusive_group(required, \"\")

    def _add_exclusive_group(self, bool required, str title) -> MutuallyExclusiveGroup:
        auto idx = len(self._mx_required)
        self._mx_required.append(required)
        return MutuallyExclusiveGroup(_p=self, _idx=idx, _title=title)

    # Construction knobs (#1713 G14), set after construction because Zap's
    # module-facet `argparse.ArgumentParser(...)` takes only `(prog,
    # description)`. Each returns `self` so calls chain.
    def set_usage(self, str text) -> ArgumentParser:
        self._usage = text
        return self

    def set_epilog(self, str text) -> ArgumentParser:
        self.epilog = text
        return self

    def set_add_help(self, bool on) -> ArgumentParser:
        self._add_help = on
        return self

    def set_allow_abbrev(self, bool on) -> ArgumentParser:
        self._allow_abbrev = on
        return self

    def set_prefix_chars(self, str chars) -> ArgumentParser:
        if chars == \"\":
            raise ValueError(\"prefix_chars must not be empty\")
        self._prefix_chars = chars
        return self

    def set_formatter(self, str kind) -> ArgumentParser:
        if kind not in [\"default\", \"raw\"]:
            raise ValueError(\"unknown formatter \" + repr(kind))
        self._formatter = kind
        return self

    def _format_text(self, str text) -> str:
        if self._formatter == \"raw\":
            return text
        return \" \".join(text.split())

    def set_conflict_handler(self, str kind) -> ArgumentParser:
        if kind not in [\"error\", \"resolve\"]:
            raise ValueError(\"unknown conflict handler \" + repr(kind))
        self._conflict = kind
        return self

    def set_fromfile_prefix_chars(self, str chars) -> ArgumentParser:
        self._fromfile = chars
        return self

    # Accepted for CPython parity; inert, because a Zap parser raises catchable
    # errors instead of calling `exit()` (#1713 G14).
    def set_exit_on_error(self, bool on) -> ArgumentParser:
        self._exit_on_error = on
        return self

    # Parser-wide default for any argument that declares no `default` of its own
    # (#1713 G9). Mirrors CPython's `argument_default=`.
    def set_argument_default(self, str value) -> ArgumentParser:
        self._argument_default = value
        self._has_argdefault = True
        return self

    # Copy declarations and their group indices. Child parsers can change
    # their option spellings without modifying the parent's declarations.
    def inherit(self, ArgumentParser parent) -> ArgumentParser:
        auto declarations = parent._ordered_args()
        if self._has_sub and parent._has_sub:
            raise ValueError(\"cannot inherit multiple subparser arguments\")
        if self._conflict == \"error\":
            for a in declarations:
                if a.optional:
                    for spelling in a._spellings():
                        self._check_option_conflict(spelling)
        auto group_offset = len(self._mx_required)
        auto positional_offset = len(self._pos)
        auto sub_order = self._next_order
        for group in parent._mx_required[:]:
            self._mx_required.append(group)
        for a in declarations:
            if a.order < parent._sub_order:
                sub_order = sub_order + 1
            auto group = a.mx_group
            if group >= 0:
                group = group + group_offset
            Argument copy_arg = a._copy_at(self._next_order, group)
            self._next_order = self._next_order + 1
            if copy_arg.optional:
                self._register_option(copy_arg)
            else:
                self._pos.append(copy_arg)
        for name in parent._default_names[:]:
            self.set_default(name, parent._defaults[name])
        auto gi = 0
        for title in parent._group_titles[:]:
            self._group_titles.append(title)
            self._group_descs.append(parent._group_descs[gi])
            gi = gi + 1
        if parent._has_sub:
            self._has_sub = True
            self._sub_index = positional_offset + parent._sub_index
            self._sub_order = sub_order
            self._sub_dest = parent._sub_dest
            self._sub_names = parent._sub_names
            self._sub_help = parent._sub_help
            self._sub_parsers = parent._sub_parsers
            self._sub_alias_names = parent._sub_alias_names
            self._sub_alias_idx = parent._sub_alias_idx
            self._sub_required = parent._sub_required
            self._sub_title = parent._sub_title
            self._sub_desc = parent._sub_desc
            self._sub_metavar = parent._sub_metavar
            self._sub_prefix = parent._sub_prefix
            self._sub_summary = parent._sub_summary
        return self

    # Argument files contain one argument per line, including blank lines.
    # Nested paths use the process working directory, like top-level paths.
    def _expand_argument_files(self, list[str] argv, list[str] active) -> list[str]:
        if self._fromfile == \"\":
            return argv
        list[str] expanded = []
        for token in argv:
            if token == \"\" or self._fromfile.find(token[:1]) < 0:
                expanded.append(token)
            else:
                auto path = token[1:]
                auto canonical = os.path_realpath(path)
                if canonical in active or len(active) >= 64:
                    self.error(\"argument file recursion: \" + path)
                auto data = \"\"
                try:
                    data = fs.read_file(path)
                except Exception as err:
                    self.error(\"argument file \" + repr(path) + \": \" + str(err))
                active.append(canonical)
                for word in self._expand_argument_files(data.splitlines(), active):
                    expanded.append(word)
                active.pop()
        return expanded

    # Seed `name` with `value` up front (#1713 G12); argv still overrides it.
    # The subcommand-handler idiom (`func=`) is adapted as an ordinary stored
    # string the caller dispatches on.
    def set_default(self, str name, str value) -> ArgumentParser:
        if name not in self._defaults:
            self._default_names.append(name)
        self._defaults[name] = value
        return self

    # The configured (or seeded) default for `name` (#1713 G12), or \"\" when
    # none is known.
    def get_default(self, str name) -> str:
        if name in self._defaults:
            return self._defaults[name]
        for a in self._ordered_args():
            if a.dest == name and a.default_raw != argparse.SUPPRESS:
                return a.default_raw
        return \"\"

    def _argument_default_value(self, Argument a) -> str:
        if a.dest in self._defaults:
            return self._defaults[a.dest]
        return a.default_raw

    # Omitted argv uses the process arguments after the program name.
    def _argv_words(self, Optional[list[str]] argv) -> list[str]:
        if argv.is_some():
            return argv.unwrap()
        auto raw = sys.argv()
        if len(raw) == 0:
            return []
        return raw[1:]

    # Parse argv without the program name. Unknown tokens raise in strict mode.
    def parse_args(self, Optional[list[str]] argv=None) -> Namespace:
        auto ns, extras = self.parse_known_args(argv)
        return self._require_known(ns, extras)

    def parse_known_args(self, Optional[list[str]] argv=None) -> (Namespace, list[str]):
        Namespace ns = Namespace()
        self._fill_defaults(ns)
        list[str] extras = []
        self._parse_into(ns, self._expand_argument_files(self._argv_words(argv), []), extras)
        return (ns, extras)

    # Intermixed parsing permits variable positionals to span option tokens.
    def parse_intermixed_args(self, Optional[list[str]] argv=None) -> Namespace:
        auto ns, extras = self.parse_known_intermixed_args(argv)
        return self._require_known(ns, extras)

    def parse_known_intermixed_args(self, Optional[list[str]] argv=None) -> (Namespace, list[str]):
        if self._has_sub:
            self.error(\"parse_intermixed_args: subparsers are unsupported\")
        for a in self._pos:
            if a.nargs == \"...\":
                self.error(\"parse_intermixed_args: positional arg with nargs=...\")
        Namespace ns = Namespace()
        self._fill_defaults(ns)
        auto extras = self._parse_intermixed(ns, self._expand_argument_files(self._argv_words(argv), []))
        return (ns, extras)

    def _require_known(self, Namespace ns, list[str] extras) -> Namespace:
        if len(extras) > 0 and not ns._help and not ns._version:
            self.error(\"unrecognized arguments: \" + \" \".join(extras))
        return ns

    # Raise a catchable parser error from application-side validation.
    def error(self, str message):
        raise argparse.ArgumentError(message)

    # Read-only completion query (#1712): given the already-decoded words BEFORE
    # the cursor and the incomplete `prefix` being typed (\"\" starts a new word),
    # report the selected subcommand path and what the cursor word completes,
    # reusing the same token matching as `parse_args` (subcommand selection,
    # value-taking options vs flags, `--option=value`, `--`). The cursor word is
    # treated as incomplete: it is never validated as a full choice and the
    # selected parser's required arguments are never enforced. Pure: it never
    # parses, prints, exits, invokes a handler, or changes `parse_args` behavior.
    def completion_context(self, list[str] words, str prefix) -> CompletionContext:
        ArgumentParser cur = self
        list[str] path = []
        auto opts_allowed = True
        auto invalid = False
        auto pending_opt = \"\"
        auto pos_i = 0
        auto i = 0
        auto n = len(words)
        while i < n:
            auto tok = words[i]
            if pending_opt != \"\":
                # This COMPLETED word is the value for the pending option. An
                # option-like token or a `--` separator cannot satisfy a required
                # value — strict `parse_args` raises \"expected one argument\"
                # here — so mark the command line invalid and reprocess the
                # token as an option/separator (do not consume it). A lone \"-\"
                # and a negative number are still accepted as values (#1715).
                if opts_allowed and (tok == \"--\" or cur._looks_option(tok)):
                    invalid = True
                    pending_opt = \"\"
                else:
                    pending_opt = \"\"
                    i = i + 1
            elif opts_allowed and tok == \"--\":
                opts_allowed = False
                i = i + 1
            elif opts_allowed and cur._looks_option(tok):
                auto next_i, pending, bad = cur._completion_option(words, i)
                i = next_i
                pending_opt = pending
                invalid = invalid or bad
            else:
                auto indices, end, literal = cur._positional_run(words, i, len(words), not opts_allowed)
                auto available = len(indices)
                if end == len(words) and (literal or prefix == \"\" or not cur._looks_option(prefix)):
                    if not cur._completed_subcommand(words, indices, pos_i):
                        available = available + 1
                auto widths = cur._positional_widths(pos_i, available)
                auto used = 0
                auto entered_child = False
                auto pending_positional = False
                for width in widths:
                    if cur._is_remainder_slot(pos_i):
                        used = len(indices)
                        end = n
                        literal = True
                        break
                    if used + width > len(indices):
                        pending_positional = True
                        break
                    if cur._is_sub_slot(pos_i):
                        auto word_index = indices[used]
                        auto command = words[word_index]
                        auto child = cur._find_sub(command)
                        if child < 0:
                            invalid = True
                            i = word_index + 1
                            break
                        path.append(command)
                        ArgumentParser child_parser = cur._sub_parsers[child]
                        auto child_start = word_index + 1
                        auto parent_literal = not opts_allowed or \"--\" in words[i:word_index]
                        auto child_end = cur._subparser_end(words, child_start, n, parent_literal)
                        auto resume_parent = child_end < n
                        if not resume_parent and pos_i + 1 < cur._slot_count():
                            auto bare_prefix = len(prefix) == 1 and cur._prefix_chars.find(prefix) >= 0
                            if parent_literal or (not bare_prefix and not cur._looks_option(prefix)):
                                auto projected = words[:]
                                projected.append(prefix)
                                if cur._subparser_end(projected, child_start, n + 1, parent_literal) == n:
                                    auto probe = child_parser.completion_context(words[child_start:n], prefix)
                                    resume_parent = probe.kind != \"value\"
                        if resume_parent:
                            auto child_ctx = child_parser.completion_context(words[child_start:child_end], \"\")
                            for step in child_ctx.command_path:
                                path.append(step)
                            invalid = invalid or child_ctx.invalid
                            pos_i = pos_i + 1
                            opts_allowed = not (parent_literal or \"--\" in words[child_start:child_end])
                            i = child_end
                        else:
                            cur = child_parser
                            pos_i = 0
                            opts_allowed = True
                            i = child_start
                        entered_child = True
                        break
                    if width == 0 and used == len(indices):
                        break
                    used = used + width
                    pos_i = pos_i + 1
                if not entered_child:
                    if used < len(indices) and not pending_positional:
                        invalid = True
                    opts_allowed = not literal
                    i = end
        CompletionContext ctx = CompletionContext()
        ctx.command_path = path
        ctx.options_allowed = opts_allowed
        ctx.invalid = invalid
        list[str] cands = []
        # The cursor word is the value of a pending value-taking option.
        if pending_opt != \"\":
            ctx.kind = \"value\"
            ctx.active_option = pending_opt
            ctx.value_prefix = prefix
            auto oi = cur._find_opt(pending_opt)
            # A hidden option (#1702/#1716) parses normally but offers no choice
            # suggestions, exactly like option-name completion.
            if oi >= 0 and not cur._option_at(oi).hidden:
                for c in cur._option_at(oi).choices:
                    if c.startswith(prefix):
                        cands.append(c)
            ctx.candidates = cands
            return ctx
        # An option-shaped cursor word (name completion, or `--opt=valuepart`).
        auto bare_prefix = len(prefix) == 1 and cur._prefix_chars.find(prefix) >= 0
        if opts_allowed and (bare_prefix or cur._looks_option(prefix)):
            auto eq = prefix.find(\"=\")
            if eq >= 0:
                auto nm = prefix[:eq]
                auto vp = prefix[eq + 1:]
                ctx.kind = \"value\"
                ctx.active_option = nm
                ctx.value_prefix = vp
                auto oi = cur._resolve_option(nm)
                # Hidden options (#1716) get no choice suggestions, whether
                # resolved by exact spelling or a unique abbreviation.
                if oi >= 0 and not cur._option_at(oi).hidden:
                    for c in cur._option_at(oi).choices:
                        if c.startswith(vp):
                            cands.append(c)
                ctx.candidates = cands
                return ctx
            ctx.kind = \"option\"
            for spelling in cur._help_spellings():
                if spelling.startswith(prefix):
                    cands.append(spelling)
            for a in cur._opts:
                if not a.hidden:
                    for spelling in a._spellings():
                        if spelling.startswith(prefix):
                            cands.append(spelling)
            ctx.candidates = cands
            return ctx
        # Allocate the cursor as one more positional word, without binding it.
        for width in cur._positional_widths(pos_i, 1):
            if width > 0:
                break
            pos_i = pos_i + 1
        if cur._is_sub_slot(pos_i):
            ctx.kind = \"subcommand\"
            ctx.active_dest = cur._sub_dest
            for nm in cur._sub_names:
                if nm.startswith(prefix):
                    cands.append(nm)
            for al in cur._sub_alias_names:
                if al.startswith(prefix):
                    cands.append(al)
            ctx.candidates = cands
            return ctx
        ctx.kind = \"positional\"
        if pos_i < cur._slot_count():
            Argument pa = cur._positional_at(pos_i)
            ctx.active_dest = pa.dest
            # A hidden positional (#1702/#1716) is still the completion target but
            # offers no choice suggestions, like a hidden option.
            if not pa.hidden:
                for c in pa.choices:
                    if c.startswith(prefix):
                        cands.append(c)
        ctx.candidates = cands
        return ctx

    # Merge options and positionals in declaration order.
    def _ordered_args(self) -> list[Argument]:
        list[Argument] out = []
        auto oi = 0
        auto pi = 0
        while oi < len(self._opts) and pi < len(self._pos):
            if self._opts[oi].order < self._pos[pi].order:
                out.append(self._opts[oi])
                oi = oi + 1
            else:
                out.append(self._pos[pi])
                pi = pi + 1
        while oi < len(self._opts):
            out.append(self._opts[oi])
            oi = oi + 1
        while pi < len(self._pos):
            out.append(self._pos[pi])
            pi = pi + 1
        return out

    # The first declaration supplies the default. A scalar default on a list
    # destination is a one-element seed.
    def _fill_defaults(self, Namespace ns):
        dict[str, bool] seeded = {}
        for a in self._ordered_args():
            if a.dest not in seeded:
                auto value = self._argument_default_value(a)
                if value != argparse.SUPPRESS:
                    seeded[a.dest] = True
                    auto has_default = a.has_default or a.dest in self._defaults
                    ns._vals[a.dest] = value
                    ns._present[a.dest] = False
                    if a.is_list:
                        list[str] values = []
                        if has_default:
                            values.append(value)
                        ns._lists[a.dest] = values
        for nm in self._default_names:
            if self._defaults[nm] != argparse.SUPPRESS:
                ns._vals[nm] = self._defaults[nm]
        if self._has_sub and self._sub_dest not in ns._vals:
            ns._vals[self._sub_dest] = \"\"

    # A list-valued store replaces its previous occurrence, including when
    # this occurrence supplies zero values. Append and extend retain the seed.
    def _begin_values(self, Namespace ns, Argument a):
        if a.is_list:
            if a.action == \"store\" or a.dest not in ns._lists:
                ns._lists[a.dest] = []
            if a.action == \"store\" or a.dest not in ns._vals:
                ns._vals[a.dest] = \"\"
            ns._present[a.dest] = True

    # Index of the optional declared (or aliased, #1713 G1) as `name`, or -1.
    def _find_opt(self, str name) -> int64:
        auto i = 0
        for a in self._opts:
            if a.name == name or (a.alias != \"\" and a.alias == name) or name in a.negated:
                return i
            i = i + 1
        if name in self._help_spellings():
            return len(self._opts)
        return -1

    def _option_at(self, int64 index) -> Argument:
        if index < len(self._opts):
            return self._opts[index]
        auto names = self._help_spellings()
        auto alias = \"\"
        if len(names) > 1:
            alias = names[1]
        return Argument(name=names[0], alias=alias, dest=\"help\", metavar=\"\", optional=True, is_flag=False, store_val=False, kind=\"str\", default_raw=\"\", required=False, has_choices=False, choices=[], help=\"show this help message and exit\", hidden=False, mx_group=-1, group_title=\"\", action=\"help\", nargs=\"\", const_val=\"\", version=\"\", is_list=False, order=-1, has_default=False, metavar_override=\"\")

    def _abbrev_candidates(self, str name) -> list[str]:
        list[str] matches = []
        if not self._allow_abbrev or len(name) < 2:
            return matches
        auto double_prefix = self._prefix_chars.find(name[1:2]) >= 0
        for a in self._opts:
            for spelling in a._spellings():
                if spelling.startswith(name) or (not double_prefix and spelling == name[:2]):
                    matches.append(spelling)
        for spelling in self._help_spellings():
            if spelling.startswith(name) or (not double_prefix and spelling == name[:2]):
                matches.append(spelling)
        return matches

    # Exact option spellings win over abbreviations and short clusters.
    def _resolve_option(self, str name) -> int64:
        auto exact = self._find_opt(name)
        if exact >= 0:
            return exact
        auto matches = self._abbrev_candidates(name)
        if len(matches) > 1:
            return -2
        if len(matches) == 1 and matches[0] != name[:2]:
            return self._find_opt(matches[0])
        return -1

    def _option_parts(self, str token) -> list[ArgparseOptionToken]:
        list[ArgparseOptionToken] parts = []
        auto eq = token.find(\"=\")
        auto spelling = token
        if eq >= 0:
            spelling = token[:eq]
        auto index = self._resolve_option(spelling)
        if index != -1:
            auto part = ArgparseOptionToken(index=index, spelling=spelling)
            if eq >= 0:
                part.value = token[eq + 1:]
                part.attached = True
            parts.append(part)
            return parts
        auto lead = token[:1]
        if self._prefix_chars.find(token[1:2]) >= 0:
            parts.append(ArgparseOptionToken(index=-1, spelling=token))
            return parts
        auto offset = 1
        while offset < len(token):
            spelling = lead + token[offset:offset + 1]
            index = self._find_opt(spelling)
            if index < 0:
                parts.append(ArgparseOptionToken(index=-1, spelling=lead + token[offset:]))
                return parts
            auto part = ArgparseOptionToken(index=index, spelling=spelling)
            auto suffix = token[offset + 1:]
            if suffix.startswith(\"=\"):
                part.value = suffix[1:]
                part.attached = True
            elif suffix != \"\" and not self._is_zero_arity(self._option_at(index)):
                part.value = suffix
                part.attached = True
            parts.append(part)
            if part.attached:
                return parts
            offset = offset + 1
        return parts

    # Consume completed value words without validating their contents.
    def _completion_option(self, list[str] words, int64 i) -> (int64, str, bool):
        for part in self._option_parts(words[i]):
            if part.index < 0:
                return (i + 1, \"\", True)
            Argument a = self._option_at(part.index)
            if part.attached:
                if self._is_zero_arity(a) or __argparse_min_arity(a.nargs) > 1:
                    return (i + 1, \"\", True)
            elif not self._is_zero_arity(a):
                auto end = self._option_values_end(words, i + 1, a)
                auto got = end - i - 1
                if got < __argparse_min_arity(a.nargs):
                    if end == len(words):
                        return (end, a.name, False)
                    return (end, \"\", True)
                if end == len(words) and got == 0:
                    return (end, a.name, False)
                return (end, \"\", False)
        return (i + 1, \"\", False)

    # Index of the subcommand selected by `name`, matching primary names and
    # aliases (#1713 G11), or -1.
    def _find_sub(self, str name) -> int64:
        auto i = 0
        for nm in self._sub_names:
            if nm == name:
                return i
            i = i + 1
        auto j = 0
        for al in self._sub_alias_names:
            if al == name:
                return self._sub_alias_idx[j]
            j = j + 1
        return -1

    def _is_zero_arity(self, Argument a) -> bool:
        return __argparse_zero_action(a.action)

    # A single prefix is a value. Negative literals are values unless one
    # negative-number spelling was registered as an option.
    def _looks_option(self, str tok) -> bool:
        if len(tok) < 2 or self._prefix_chars.find(tok[:1]) < 0:
            return False
        if __argparse_is_negnum(tok):
            for a in self._opts:
                if __argparse_is_negnum(a.name) or __argparse_is_negnum(a.alias):
                    return True
            return False
        if tok.find(\" \") >= 0:
            auto eq = tok.find(\"=\")
            if eq >= 0:
                return self._resolve_option(tok[:eq]) != -1 or self._find_opt(tok[:2]) >= 0
            return self._find_opt(tok) >= 0 or self._find_opt(tok[:2]) >= 0
        return True

    # Reusing the same declaration, even under a different alias, is allowed.
    def _mx_mark(self, Argument a, list[int64] mx_seen):
        if a.mx_group >= 0:
            auto other = mx_seen[a.mx_group]
            if other >= 0 and other != a.order:
                for candidate in self._ordered_args():
                    if candidate.order == other:
                        self.error(\"argument \" + __argparse_label(a) + \": not allowed with argument \" + __argparse_label(candidate))
            mx_seen[a.mx_group] = a.order

    # Fire a zero-arity action onto the namespace (#1713 G4).
    def _bind_zero(self, Namespace ns, Argument a, str name):
        if a.action == \"boolean_optional\":
            if self._matched_spelling(a, name) in a.negated:
                ns._vals[a.dest] = \"false\"
            else:
                ns._vals[a.dest] = \"true\"
            ns._present[a.dest] = True
            return
        if a.action == \"store_true\":
            ns._vals[a.dest] = \"true\"
        elif a.action == \"store_false\":
            ns._vals[a.dest] = \"false\"
        elif a.action == \"store_const\":
            ns._vals[a.dest] = a.const_val
        elif a.action == \"append_const\":
            list[str] cur = []
            if a.dest in ns._lists:
                cur = ns._lists[a.dest]
            cur.append(a.const_val)
            ns._lists[a.dest] = cur
        elif a.action == \"count\":
            try:
                auto current = 0
                if a.dest in ns._vals:
                    current = int(ns._vals[a.dest])
                ns._vals[a.dest] = str(current + 1)
            except ValueError:
                self.error(\"argument \" + __argparse_label(a) + \": invalid count \" + repr(ns._vals[a.dest]))
        elif a.action == \"version\":
            ns._version = True
            # Make the version text readable as the destination's value so a
            # caller can `print(ns.get(...))` (no auto-print/exit, #1713 G19).
            ns._vals[a.dest] = __argparse_interp(a.version, a.default_raw, self.prog)
        elif a.action == \"help\":
            ns._help = True
            return
        ns._present[a.dest] = True

    # Validate and store one value (#1713 G2/G8/G10): list actions accumulate,
    # scalars overwrite. The last value is always mirrored into `_vals` so
    # `get`/`get_str` work even for a list binding.
    def _bind_value(self, Namespace ns, Argument a, str val):
        __argparse_check(a, val)
        if a.kind == \"bool\":
            val = __argparse_bool(val)
        if a.is_list:
            list[str] cur = []
            if a.dest in ns._lists:
                cur = ns._lists[a.dest]
            cur.append(val)
            ns._lists[a.dest] = cur
        ns._vals[a.dest] = val
        ns._present[a.dest] = True

    def _option_values_end(self, list[str] argv, int64 start, Argument a) -> int64:
        auto limit = __argparse_max_arity(a.nargs)
        auto end = start
        while end < len(argv) and (limit < 0 or end - start < limit):
            if argv[end] == \"--\" or (a.nargs != \"...\" and self._looks_option(argv[end])):
                return end
            end = end + 1
        return end

    def _take_values(self, Namespace ns, list[str] argv, int64 start, Argument a) -> int64:
        auto end = self._option_values_end(argv, start, a)
        if end - start < __argparse_min_arity(a.nargs):
            self.error(__argparse_arity_error(a.nargs, __argparse_label(a)))
        self._begin_values(ns, a)
        if start == end and a.nargs == \"?\":
            if a.has_const:
                self._bind_value(ns, a, a.const_val)
            else:
                ns._vals[a.dest] = \"\"
                ns._present[a.dest] = True
        for value in argv[start:end]:
            self._bind_value(ns, a, value)
        return end

    def _slot_count(self) -> int64:
        if self._has_sub:
            return len(self._pos) + 1
        return len(self._pos)

    def _is_sub_slot(self, int64 slot) -> bool:
        return self._has_sub and slot == self._sub_index

    def _is_remainder_slot(self, int64 slot) -> bool:
        return slot < self._slot_count() and not self._is_sub_slot(slot) and self._positional_at(slot).nargs == \"...\"

    def _positional_at(self, int64 slot) -> Argument:
        if self._has_sub and slot > self._sub_index:
            return self._pos[slot - 1]
        return self._pos[slot]

    def _slot_min(self, int64 slot) -> int64:
        if self._is_sub_slot(slot):
            return 1
        return __argparse_min_arity(self._positional_at(slot).nargs)

    def _slot_max(self, int64 slot) -> int64:
        if self._is_sub_slot(slot):
            return 1
        return __argparse_max_arity(self._positional_at(slot).nargs)

    # First find the largest prefix of declarations that can match this run.
    # Then distribute its surplus greedily, reserving every later minimum.
    def _positional_widths(self, int64 start, int64 available) -> list[int64]:
        list[int64] widths = []
        auto end = start
        auto surplus = available
        while end < self._slot_count():
            auto minimum = self._slot_min(end)
            if minimum > surplus:
                break
            surplus = surplus - minimum
            end = end + 1
        for slot in range(start, end):
            auto minimum = self._slot_min(slot)
            auto maximum = self._slot_max(slot)
            auto width = minimum + surplus
            if maximum >= 0 and width > maximum:
                width = maximum
            widths.append(width)
            surplus = surplus - (width - minimum)
        return widths

    # Keep an already-selected command stable while considering the next
    # cursor word. The hypothetical word must not push a command into a
    # preceding variable positional.
    def _completed_subcommand(self, list[str] words, list[int64] indices, int64 slot) -> bool:
        if not self._has_sub:
            return False
        auto used = 0
        for width in self._positional_widths(slot, len(indices)):
            if self._is_sub_slot(slot):
                return self._find_sub(words[indices[used]]) >= 0
            used = used + width
            slot = slot + 1
        return False

    # The separator is omitted from the positional run but its raw index is
    # preserved for forwarding the untouched tail to a selected child parser.
    def _positional_run(self, list[str] argv, int64 start, int64 stop, bool literal) -> (list[int64], int64, bool):
        list[int64] indices = []
        auto end = start
        while end < stop:
            auto token = argv[end]
            if not literal and token == \"--\":
                literal = True
            elif not literal and self._looks_option(token):
                break
            else:
                indices.append(end)
            end = end + 1
        return (indices, end, literal)

    # A subparser greedily takes the longest child argv that still leaves
    # the longest matchable prefix of subsequent parent positionals. A
    # matching run may end before an option, after which the parent resumes.
    def _subparser_end(self, list[str] argv, int64 start, int64 stop, bool literal) -> int64:
        auto first = self._sub_index + 1
        if first == self._slot_count():
            return stop
        auto best = 0
        auto boundary = stop
        auto cursor = start
        while cursor < stop:
            auto indices, end, next_literal = self._positional_run(argv, cursor, stop, literal)
            auto slots = len(self._positional_widths(first, len(indices)))
            if slots >= best:
                auto needed = 0
                for slot in range(first, first + slots):
                    needed = needed + self._slot_min(slot)
                if needed > 0:
                    boundary = indices[len(indices) - needed]
                    best = slots
            cursor = end + 1
            literal = next_literal
        return boundary

    def _matched_spelling(self, Argument a, str name) -> str:
        if name not in a._spellings():
            auto matches = self._abbrev_candidates(name)
            if len(matches) == 1:
                return matches[0]
        return name

    def _warn_deprecated(self, Argument a, str name, list[str] warned):
        if not a.deprecated:
            return
        auto spelling = name
        if a.optional:
            spelling = self._matched_spelling(a, name)
        if spelling not in warned:
            warned.append(spelling)
            auto kind = \"argument\"
            if a.optional:
                kind = \"option\"
            sys.write(sys.stderr(), self.prog + \": warning: \" + kind + \" \" + repr(spelling) + \" is deprecated\\n\")

    # Parse and completion share the same decomposition of an option token.
    def _consume_opt(self, Namespace ns, list[str] argv, int64 i, list[int64] mx_seen, list[str] extras, list[int64] seen_options, list[str] warned) -> int64:
        for part in self._option_parts(argv[i]):
            auto name = part.spelling
            if part.index == -2:
                self.error(\"ambiguous option: \" + argv[i] + \" could match \" + \", \".join(self._abbrev_candidates(name)))
            if part.index < 0:
                extras.append(name)
                return i + 1
            Argument a = self._option_at(part.index)
            seen_options.append(a.order)
            self._mx_mark(a, mx_seen)
            self._warn_deprecated(a, name, warned)
            if self._is_zero_arity(a):
                if part.attached:
                    self.error(\"argument \" + __argparse_label(a) + \": ignored explicit argument \" + repr(part.value))
                self._bind_zero(ns, a, name)
                if ns._help or ns._version:
                    return i + 1
            elif part.attached:
                if __argparse_min_arity(a.nargs) > 1:
                    self.error(__argparse_arity_error(a.nargs, __argparse_label(a)))
                self._begin_values(ns, a)
                self._bind_value(ns, a, part.value)
            else:
                return self._take_values(ns, argv, i + 1, a)
        return i + 1

    def _exclusive_state(self) -> list[int64]:
        list[int64] seen = []
        for required in self._mx_required:
            seen.append(-1)
        return seen

    def _bind_positionals(self, Namespace ns, Argument a, list[str] argv, list[int64] indices, list[int64] mx_seen, list[str] warned):
        if len(indices) > 0:
            self._mx_mark(a, mx_seen)
            self._warn_deprecated(a, a.name, warned)
            self._begin_values(ns, a)
            for index in indices:
                self._bind_value(ns, a, argv[index])

    # Bind a positional run at a time, interleaved with individual options.
    def _parse_into(self, Namespace ns, list[str] argv, list[str] extras):
        auto mx_seen = self._exclusive_state()
        list[int64] seen_options = []
        list[str] warned = []
        auto pos_i = 0
        auto i = 0
        auto stop = len(argv)
        auto literal = False
        while i < stop and not ns._help and not ns._version:
            auto token = argv[i]
            if not literal and token == \"--\" and not self._is_remainder_slot(pos_i):
                literal = True
                i = i + 1
            elif not literal and token != \"--\" and self._looks_option(token):
                i = self._consume_opt(ns, argv, i, mx_seen, extras, seen_options, warned)
            else:
                auto indices, end, next_literal = self._positional_run(argv, i, stop, literal)
                auto consumed = 0
                auto selected = False
                for width in self._positional_widths(pos_i, len(indices)):
                    if self._is_remainder_slot(pos_i):
                        Argument rest = self._positional_at(pos_i)
                        auto from_index = i
                        if consumed > 0:
                            from_index = indices[consumed - 1] + 1
                            if from_index < stop and not literal and argv[from_index] == \"--\":
                                from_index = from_index + 1
                        if from_index < stop:
                            self._mx_mark(rest, mx_seen)
                            self._warn_deprecated(rest, rest.name, warned)
                            self._begin_values(ns, rest)
                            for value in argv[from_index:]:
                                self._bind_value(ns, rest, value)
                        consumed = len(indices)
                        end = stop
                        pos_i = pos_i + 1
                        break
                    if width == 0 and consumed == len(indices) and end < stop:
                        break
                    if self._is_sub_slot(pos_i):
                        auto command_index = indices[consumed]
                        auto command = argv[command_index]
                        auto child_index = self._find_sub(command)
                        if child_index < 0:
                            self.error(__argparse_choice_error(self._sub_dest, command, self._sub_choices()))
                        ns._vals[self._sub_dest] = command
                        ns._present[self._sub_dest] = True
                        ArgumentParser child = self._sub_parsers[child_index]
                        auto child_start = command_index + 1
                        auto parent_literal = literal or \"--\" in argv[i:command_index]
                        auto child_end = self._subparser_end(argv, child_start, stop, parent_literal)
                        child._fill_defaults(ns)
                        child._parse_into(ns, child._expand_argument_files(argv[child_start:child_end], []), extras)
                        literal = parent_literal or \"--\" in argv[child_start:child_end]
                        i = child_end
                        pos_i = pos_i + 1
                        selected = True
                        break
                    Argument a = self._positional_at(pos_i)
                    self._bind_positionals(ns, a, argv, indices[consumed:consumed + width], mx_seen, warned)
                    consumed = consumed + width
                    pos_i = pos_i + 1
                if not selected:
                    for index in indices[consumed:]:
                        extras.append(argv[index])
                    i = end
                    literal = next_literal
        if not ns._help and not ns._version:
            self._check_required(pos_i, mx_seen, seen_options)
            self._validate_defaults(ns)

    # Keep the original indices of unknown options and leftover positionals
    # so parse_known_intermixed_args returns both in argv order.
    def _parse_intermixed(self, Namespace ns, list[str] argv) -> list[str]:
        auto mx_seen = self._exclusive_state()
        list[int64] seen_options = []
        list[str] warned = []
        list[str] extras = []
        list[int64] unknown = []
        list[int64] indices = []
        auto literal = False
        auto i = 0
        while i < len(argv) and not ns._help and not ns._version:
            auto token = argv[i]
            if not literal and token == \"--\":
                literal = True
                i = i + 1
            elif not literal and self._looks_option(token):
                auto extra_count = len(extras)
                auto next_i = self._consume_opt(ns, argv, i, mx_seen, extras, seen_options, warned)
                if len(extras) > extra_count:
                    unknown.append(i)
                i = next_i
            else:
                indices.append(i)
                i = i + 1
        if ns._help or ns._version:
            return extras
        auto slot = 0
        auto consumed = 0
        for width in self._positional_widths(0, len(indices)):
            Argument a = self._positional_at(slot)
            self._bind_positionals(ns, a, argv, indices[consumed:consumed + width], mx_seen, warned)
            consumed = consumed + width
            slot = slot + 1
        self._check_required(slot, mx_seen, seen_options)
        self._validate_defaults(ns)
        list[str] merged = []
        auto oi = 0
        for index in indices[consumed:]:
            while oi < len(unknown) and unknown[oi] < index:
                merged.append(extras[oi])
                oi = oi + 1
            merged.append(argv[index])
        for token in extras[oi:]:
            merged.append(token)
        return merged

    def _validate_defaults(self, Namespace ns):
        dict[str, bool] checked = {}
        for a in self._ordered_args():
            auto value = self._argument_default_value(a)
            if a.dest not in checked and value != argparse.SUPPRESS:
                checked[a.dest] = True
                if (a.has_default or a.dest in self._defaults) and not ns.has(a.dest) and a.dest in ns._vals and ns._vals[a.dest] == value:
                    if not a.optional and a.nargs in [\"?\", \"*\"]:
                        __argparse_check(a, value)
                    else:
                        __argparse_checked_value(a, value)

    # Report all required declarations in declaration order.
    def _check_required(self, int64 pos_consumed, list[int64] mx_seen, list[int64] seen_options):
        list[int64] missing_positionals = []
        for slot in range(pos_consumed, self._slot_count()):
            if not self._is_sub_slot(slot) and self._slot_min(slot) > 0:
                missing_positionals.append(self._positional_at(slot).order)
        list[str] missing = []
        auto missing_sub = self._has_sub and self._sub_required and pos_consumed <= self._sub_index
        auto sub_label = self._sub_dest
        if self._sub_metavar != \"\":
            sub_label = self._sub_metavar
        for a in self._ordered_args():
            if missing_sub and a.order >= self._sub_order:
                missing.append(sub_label)
                missing_sub = False
            if a.order in missing_positionals or (a.required and a.order not in seen_options):
                missing.append(__argparse_label(a))
        if missing_sub:
            missing.append(sub_label)
        if len(missing) > 0:
            self.error(\"the following arguments are required: \" + \", \".join(missing))
        for gi in range(len(self._mx_required)):
            if self._mx_required[gi] and mx_seen[gi] < 0:
                list[str] members = []
                for a in self._ordered_args():
                    if a.mx_group == gi and not a.hidden:
                        members.append(__argparse_label(a))
                self.error(\"one of the arguments \" + \" \".join(members) + \" is required\")

    # Render just the usage synopsis (#1710), with no trailing newline. This is
    # the single `usage:` line that `format_help` leads with, exposed on its own
    # so tooling can reuse the synopsis without depending on the help layout.
    # Mirrors Python's `ArgumentParser.format_usage()`; neither parses nor prints.
    def format_usage(self) -> str:
        if self._usage != \"\":
            return \"usage: \" + __argparse_interp(self._usage, \"\", self.prog)
        auto u = \"usage:\"
        if self.prog != \"\":
            u = u + \" \" + self.prog
        # The implicit -h is omitted when `add_help=False` (#1713 G14).
        auto implicit_help = self._help_spellings()
        if len(implicit_help) > 0:
            u = u + \" [\" + implicit_help[0] + \"]\"
        list[int64] rendered_groups = []
        for a in self._opts:
            u = u + self._usage_argument(a, rendered_groups)
        for slot in range(self._slot_count()):
            if self._is_sub_slot(slot):
                u = u + \" \" + self._sub_selector() + \" ...\"
            else:
                u = u + self._usage_argument(self._positional_at(slot), rendered_groups)
        return u

    def _usage_argument(self, Argument a, list[int64] rendered) -> str:
        if a.hidden:
            return \"\"
        if a.mx_group < 0:
            auto body = __argparse_usage_body(a, False)
            if a.optional and not a.required:
                return \" [\" + body + \"]\"
            return \" \" + body
        if a.mx_group in rendered:
            return \"\"
        rendered.append(a.mx_group)
        list[str] members = []
        for member in self._ordered_args():
            if member.mx_group == a.mx_group and not member.hidden:
                members.append(__argparse_usage_body(member, True))
        auto body = \" | \".join(members)
        if not self._mx_required[a.mx_group]:
            return \" [\" + body + \"]\"
        if len(members) > 1:
            return \" (\" + body + \")\"
        return \" \" + body

    def _sub_program(self) -> str:
        if self._sub_prefix != \"\":
            return self._sub_prefix
        auto prefix = self.prog
        for index in range(self._sub_index):
            Argument a = self._pos[index]
            if not a.hidden:
                prefix = prefix + \" \" + __argparse_nargs_disp(a.metavar, a.nargs)
        return prefix

    def _sub_selector(self) -> str:
        if self._sub_metavar != \"\":
            return self._sub_metavar
        return __argparse_choice_str(self._sub_choices())

    def _sub_aliases(self, int64 index) -> list[str]:
        list[str] aliases = []
        for offset in range(len(self._sub_alias_names)):
            if self._sub_alias_idx[offset] == index:
                aliases.append(self._sub_alias_names[offset])
        return aliases

    def _sub_choices(self) -> list[str]:
        list[str] names = []
        for index in range(len(self._sub_names)):
            names.append(self._sub_names[index])
            for alias in self._sub_aliases(index):
                names.append(alias)
        return names

    def _append_sub_help(self, list[str] lines):
        lines.append(__argparse_help_row(self._sub_selector(), self._format_text(self._sub_summary)))
        for index in range(len(self._sub_names)):
            auto help = self._sub_help[index]
            if help != \"\":
                auto label = self._sub_names[index]
                auto aliases = self._sub_aliases(index)
                if len(aliases) > 0:
                    label = label + \" (\" + \", \".join(aliases) + \")\"
                lines.append(\"  \" + __argparse_help_row(label, self._format_text(help)))

    # Render the usage + argument help (deterministic, for goldens/tooling).
    def format_help(self) -> str:
        list[str] lines = []
        auto prog = self.prog
        auto declared = self._ordered_args()
        # Lead with the shared synopsis so `format_usage` and `format_help`
        # never drift (#1710).
        lines.append(self.format_usage())
        auto description = self._format_text(__argparse_interp(self.description, \"\", prog))
        if description != \"\":
            lines.append(\"\")
            lines.append(description)
        # Count the visible positionals so a positionals-only section made up
        # entirely of hidden arguments emits no heading (#1702).
        auto vis_pos = 0
        for a in self._pos:
            if not a.hidden and a.group_title == \"\":
                vis_pos = vis_pos + 1
        if vis_pos > 0 or (self._has_sub and self._sub_title == \"\"):
            lines.append(\"\")
            lines.append(\"positional arguments:\")
            for slot in range(self._slot_count()):
                if self._is_sub_slot(slot):
                    if self._sub_title == \"\":
                        self._append_sub_help(lines)
                else:
                    Argument a = self._positional_at(slot)
                    if not a.hidden and a.group_title == \"\":
                        self._append_argument_help(lines, a)
        list[str] option_rows = []
        if len(self._help_spellings()) > 0:
            self._append_argument_help(option_rows, self._option_at(len(self._opts)))
        for a in self._opts:
            if a.group_title == \"\" and not a.hidden:
                self._append_argument_help(option_rows, a)
        if len(option_rows) > 0:
            lines.append(\"\")
            lines.append(\"options:\")
            for row in option_rows:
                lines.append(row)

        list[str] rendered = []
        for title in self._group_titles:
            if title != \"\" and title not in rendered:
                rendered.append(title)
                list[str] rows = []
                for a in declared:
                    if a.group_title == title and not a.hidden:
                        self._append_argument_help(rows, a)
                if len(rows) > 0:
                    lines.append(\"\")
                    lines.append(title + \":\")
                    auto description = self._format_text(__argparse_interp(self._group_description(title), \"\", prog))
                    if description != \"\":
                        lines.append(\"  \" + description)
                    for row in rows:
                        lines.append(row)
        # A titled subparsers block (#1713 G11) is its own section.
        if self._has_sub and self._sub_title != \"\":
            lines.append(\"\")
            lines.append(self._sub_title + \":\")
            auto description = self._format_text(__argparse_interp(self._sub_desc, \"\", prog))
            if description != \"\":
                lines.append(\"  \" + description)
            self._append_sub_help(lines)
        # The epilog closes the message (#1713 G15).
        auto epilog = self._format_text(__argparse_interp(self.epilog, \"\", prog))
        if epilog != \"\":
            lines.append(\"\")
            lines.append(epilog)
        auto out = \"\"
        auto first = True
        for ln in lines:
            if first:
                out = ln
                first = False
            else:
                out = out + \"\\n\" + ln
        return out

    def _append_argument_help(self, list[str] lines, Argument a):
        auto text = a.help
        if text == \"\" and a.action == \"version\":
            text = \"show program's version number and exit\"
        auto defval = self._argument_default_value(a)
        if defval == argparse.SUPPRESS:
            defval = \"None\"
        elif not a.has_default and a.dest not in self._defaults:
            defval = \"None\"
            if a.action == \"store_true\":
                defval = \"False\"
            elif a.action == \"store_false\":
                defval = \"True\"
        auto kind = a.kind
        if not a.explicit_type:
            kind = \"None\"
        auto metavar = a.metavar_override
        if metavar == \"\":
            metavar = \"None\"
        dict[str, str] fields = {
            \"prog\": self.prog, \"default\": defval, \"dest\": a.dest,
            \"type\": kind, \"metavar\": metavar, \"choices\": \", \".join(a.choices),
        }
        text = self._format_text(__argparse_interpolate(text, fields))
        auto label = a.metavar
        if a.optional:
            label = __argparse_opt_display(a)
        lines.append(__argparse_help_row(label, text))

    # Print `format_usage()` to stdout (#1713 G19 companion; mirrors CPython's
    # `print_usage`). No trailing synopsis state is changed.
    def print_usage(self, Optional[TextWriter] file=None):
        self._print_text(self.format_usage(), file)

    # The configured version string for the `version` action (#1713 G19), or \"\".
    def _version_text(self) -> str:
        for a in self._opts:
            if a.action == \"version\":
                return a.version
        return \"\"

    # Print `format_help()` to stdout.
    def print_help(self, Optional[TextWriter] file=None):
        self._print_text(self.format_help(), file)

    # `file` is any TextWriter (#1811): sys.stdout() / sys.stderr(), a File, a
    # StringIO, ... (CPython accepts any file object). `match`, not
    # `is_some()`, so the payload keeps its interface type in the prelude.
    def _print_text(self, str text, Optional[TextWriter] file):
        match file:
            case Optional.Some(w):
                w.write(text + \"\\n\")
                w.flush()
            case _:
                print(text)

# The backing constructor for `argparse.ArgumentParser(prog, description)` (its
# lowering emits a call to this; see crates/ir/src/lower/modules/argparse.rs).
def __argparse_new(str prog, str description, str usage) -> ArgumentParser:
    if prog == \"\":
        auto argv = sys.argv()
        if len(argv) > 0:
            prog = os.path_basename(argv[0])
        else:
            prog = \"zap\"
    return ArgumentParser(prog=prog, description=description, _usage=usage)

# zlib streaming constructors (#2104): build the prelude Compress / Decompress
# around a fresh native handle. zlib.compressobj()/zlib.decompressobj() lower to
# these (the argparse.ArgumentParser factory pattern); the per-call interior
# defaults are supplied by the seam binder / lowering, so these see a full
# argument list.
def __zlib_compressobj(int64 level, int64 method, int64 wbits, int64 memLevel, int64 strategy, bytes zdict) -> Compress:
    return Compress(_h=zlib._compressobj_new(level, method, wbits, memLevel, strategy, zdict))

def __zlib_decompressobj(int64 wbits, bytes zdict) -> Decompress:
    return Decompress(
        _h=zlib._decompressobj_new(wbits, zdict),
        unused_data=b\"\",
        unconsumed_tail=b\"\",
        eof=False,
    )

# Actions that take no following argv value.
def __argparse_zero_action(str action) -> bool:
    return action in [\"store_true\", \"store_false\", \"store_const\", \"append_const\", \"count\", \"help\", \"version\", \"boolean_optional\"]

def __argparse_min_arity(str nargs) -> int64:
    if nargs == \"?\" or nargs == \"*\" or nargs == \"...\":
        return 0
    if nargs == \"\" or nargs == \"+\":
        return 1
    return int(nargs)

def __argparse_max_arity(str nargs) -> int64:
    if nargs == \"?\" or nargs == \"\":
        return 1
    if nargs == \"+\" or nargs == \"*\" or nargs == \"...\":
        return -1
    return int(nargs)

def __argparse_arity_error(str nargs, str name) -> str:
    if nargs == \"+\":
        return \"argument \" + name + \": expected at least one argument\"
    if nargs == \"\":
        return \"argument \" + name + \": expected one argument\"
    return \"argument \" + name + \": expected \" + nargs + \" arguments\"

# Compute a destination from the unprefixed spelling.
def __argparse_dest(str name, str prefix_chars) -> str:
    auto s = name
    while len(s) > 0 and prefix_chars.find(s[:1]) >= 0:
        s = s[1:]
    return s.replace(\"-\", \"_\")

# Is `tok` a negative number (so it is a value, not an option, #1713 B1)?
# Matches CPython's `-\\d+` / `-\\d*\\.\\d+`: integers and decimals (e.g. \"-5\",
# \"-1.5\", \"-.5\") count, but exponent/hex forms do not, exactly as CPython
# declines to treat `-1e3` as a negative number for option disambiguation.
def __argparse_is_negnum(str tok) -> bool:
    if len(tok) < 2:
        return False
    if tok[:1] != \"-\":
        return False
    auto s = tok[1:]
    if s.isdigit():
        return True
    auto dot = s.find(\".\")
    if dot < 0:
        return False
    auto ip = s[:dot]
    auto fp = s[dot + 1:]
    if len(fp) == 0 or not fp.isdigit():
        return False
    if len(ip) == 0:
        return True
    return ip.isdigit()

# Zap boolean arguments accept explicit true/false spellings.
def __argparse_bool(str value) -> str:
    auto lowered = value.lower()
    if lowered != \"true\" and lowered != \"false\":
        raise ValueError(\"invalid bool value: \" + repr(value))
    return lowered

# Convert a value to the canonical form used for choice comparison (#1713 G10),
# so e.g. an int choice \"1\" matches the supplied \"01\".
def __argparse_canon(str kind, str v) -> str:
    if kind == \"int\":
        return str(int(v))
    elif kind == \"float\":
        return str(float(v))
    elif kind == \"bigint\":
        return str(bigint(v))
    elif kind == \"bool\":
        return __argparse_bool(v)
    return v

def __argparse_label(Argument a) -> str:
    if a.alias != \"\":
        return a.name + \"/\" + a.alias
    if not a.optional and a.metavar_override != \"\":
        return a.metavar_override
    return a.name

def __argparse_choice_error(str label, str value, list[str] choices) -> str:
    return \"argument \" + label + \": invalid choice: \" + repr(value) + \" (choose from \" + \", \".join(choices) + \")\"

# Validate and coerce a value for normalized choice comparison.
def __argparse_checked_value(Argument a, str value) -> str:
    try:
        if a.kind == \"complex\":
            complex(value)
        elif a.kind == \"char\" and len(value) != 1:
            raise ValueError(\"expected one character\")
        return __argparse_canon(a.kind, value)
    except ValueError:
        raise argparse.ArgumentError(\"argument \" + __argparse_label(a) + \": invalid \" + a.kind + \" value: \" + repr(value))
    except OverflowError:
        raise argparse.ArgumentError(\"argument \" + __argparse_label(a) + \": invalid \" + a.kind + \" value: \" + repr(value))

def __argparse_check(Argument a, str val):
    auto converted = __argparse_checked_value(a, val)
    if a.has_choices:
        for choice in a.choices:
            if __argparse_checked_value(a, choice) == converted:
                return
        raise argparse.ArgumentError(__argparse_choice_error(__argparse_label(a), converted, a.choices))

# A `{a,b,c}` choices string (#1713 G17).
def __argparse_choice_str(list[str] choices) -> str:
    auto s = \"{\"
    auto f = True
    for c in choices:
        if f:
            s = s + c
            f = False
        else:
            s = s + \",\" + c
    return s + \"}\"

# Expand a metavar for `nargs` in a usage/help slot (#1713 G2).
def __argparse_nargs_disp(str mv, str nargs) -> str:
    if nargs == \"?\":
        return \"[\" + mv + \"]\"
    elif nargs == \"*\":
        return \"[\" + mv + \" ...]\"
    elif nargs == \"+\":
        return mv + \" [\" + mv + \" ...]\"
    elif nargs == \"...\":
        return \"...\"
    elif len(nargs) > 0 and nargs.isdigit():
        auto need = int(nargs)
        auto s = \"\"
        auto c = 0
        while c < need:
            if c > 0:
                s = s + \" \"
            s = s + mv
            c = c + 1
        return s
    return mv

# One option's token in the usage line. A required optional is shown without
# brackets, as CPython does (#1713).
def __argparse_usage_body(Argument a, bool grouped) -> str:
    if not a.optional:
        if grouped and a.nargs == \"?\":
            return a.metavar
        return __argparse_nargs_disp(a.metavar, a.nargs)
    if a.action == \"boolean_optional\":
        return \" | \".join(a._spellings())
    if __argparse_zero_action(a.action):
        return a.name
    return a.name + \" \" + __argparse_nargs_disp(a.metavar, a.nargs)

def __argparse_opt_display(Argument a) -> str:
    auto head = \", \".join(a._spellings())
    if __argparse_zero_action(a.action):
        return head
    return head + \" \" + __argparse_nargs_disp(a.metavar, a.nargs)

# A two-column help row (\"  <head>  <help>\"), or just the head when no help.
def __argparse_help_row(str head, str help) -> str:
    if help == \"\":
        return \"  \" + head
    return \"  \" + head + \"  \" + help

# Interpolate known placeholders without interpreting inserted values.
def __argparse_interpolate(str text, dict[str, str] fields) -> str:
    auto out = \"\"
    auto offset = 0
    while offset < len(text):
        auto percent = text[offset:].find(\"%\")
        if percent < 0:
            return out + text[offset:]
        auto mark = offset + percent
        out = out + text[offset:mark]
        offset = mark + 1
        if text[offset:offset + 1] == \"%\":
            out = out + \"%\"
            offset = offset + 1
        elif text[offset:offset + 1] == \"(\":
            auto end = text[offset + 1:].find(\")s\")
            if end >= 0:
                auto close = offset + 1 + end
                auto field = text[offset + 1:close]
                if field in fields:
                    out = out + fields[field]
                    offset = close + 2
                    continue
            out = out + \"%\"
        else:
            out = out + \"%\"
    return out

def __argparse_interp(str text, str default, str prog) -> str:
    return __argparse_interpolate(text, {\"default\": default, \"prog\": prog})

# collections (#972, epic #966) — Python-`collections` conveniences, each a
# generic prelude struct over the built-in capability-typed `dict`/`list`
# (#812). Pure prelude Zap: no runtime C, no GC descriptor work (the element
# buffers are the existing collection intrinsics). The Pythonic module-qualified
# surface `collections.Counter[K]` / `collections.defaultdict[K, V]` /
# `collections.OrderedDict[K, V]` is front-end seam sugar (`zapc_syntax::seam`,
# I#996/D-0202) over the bare prelude free constructors below; the backing struct
# names are intentionally distinct (`CounterMap`/`DefaultDict`/`OrderedMap`) so
# the Python name `Counter` does not collide with the already-shipped lock-free
# `concurrent.Counter` (D-0078) — a user never spells the backing name.

# A fresh iterator over a snapshot of the mapping's keys.
struct CollectionKeyIterator[K]:
    list[K] entries
    int64 position

    def __next__(self) -> K:
        if self.position == len(self.entries):
            raise StopIteration(\"\")
        K key = self.entries[self.position]
        self.position += 1
        return key

# Counter[K] — a multiset / tally over `dict[K, int64]`. Missing keys read as 0.
# Iteration order of the underlying dict is unspecified and per-run seeded
# (D-0235), so `most_common`'s order among EQUAL counts is unspecified (a
# documented divergence from CPython's insertion-order tie-break) and
# `elements`/`keys` yield no defined order; counts and the count-descending
# ordering of `most_common` are fully deterministic.
struct CounterMap[K]:
    dict[K, int64] counts

    def __repr__(self) -> str:
        if len(self.counts) == 0:
            return \"Counter()\"
        str text = \"Counter({\"
        str separator = \"\"
        for key, count in self.most_common():
            text += separator + repr(key) + \": \" + repr(count)
            separator = \", \"
        return text + \"})\"

    # Counter[key] — the count of `key`, or 0 if absent (never raises).
    def __getitem__(self, K key) -> int64:
        return self.counts.get(key, 0)

    # Counter[key] = n — set the count directly.
    def __setitem__(self, K key, int64 n):
        self.counts[key] = n

    # `key in Counter` — membership; does NOT create the key.
    def __contains__(self, K key) -> bool:
        return key in self.counts

    # len(Counter) — the number of distinct keys (Python semantics).
    def __len__(self) -> int64:
        return len(self.counts)

    # get(key, default=0) is read-only; like `dict.get` its arguments are
    # positional-only (CPython rejects `get(key, default=...)`).
    def get(self, K key, int64 fallback = 0, /) -> int64:
        return self.counts.get(key, fallback)

    # add(key, n=1) — increment the count of `key` by `n` (Counter[key] += n).
    def add(self, K key, int64 n = 1):
        self.counts[key] = self.counts.get(key, 0) + n

    # subtract(key, n=1) — decrement by `n`. The count may go to zero or
    # negative and is KEPT (Python's Counter.subtract keeps non-positive counts;
    # only the `+`/`-` operators drop them).
    def subtract(self, K key, int64 n = 1):
        self.counts[key] = self.counts.get(key, 0) - n

    # update(items) — tally every element of the iterable into self (+1 each).
    def update(self, list[K] items = []):
        for it in items:
            self.counts[it] = self.counts.get(it, 0) + 1

    def update_counts(self, dict[K, int64] mapping):
        for key, count in mapping.items():
            self.add(key, count)

    # A mapping's (key, count) pairs (OrderedDict / defaultdict / ChainMap
    # values), added as counts like Python's update(mapping).
    def update_pairs(self, list[(K, int64)] pairs):
        for key, count in pairs:
            self.add(key, count)

    def subtract_pairs(self, list[(K, int64)] pairs):
        for key, count in pairs:
            self.subtract(key, count)

    def update_counter(self, CounterMap[K] other):
        self.update_counts(other.counts)

    def subtract_items(self, list[K] items = []):
        for key in items:
            self.subtract(key)

    def subtract_counts(self, dict[K, int64] mapping):
        for key, count in mapping.items():
            self.subtract(key, count)

    def subtract_counter(self, CounterMap[K] other):
        self.subtract_counts(other.counts)

    # total() — the sum of all counts (Python 3.10+ Counter.total()).
    def total(self) -> int64:
        int64 t = 0
        for k, v in self.counts.items():
            t = t + v
        return t

    # keys() — the distinct keys, in unspecified order (D-0235).
    def keys(self) -> list[K]:
        return self.counts.keys()

    def __iter__(self) -> CollectionKeyIterator[K]:
        return CollectionKeyIterator(entries=self.keys(), position=0)

    def items(self) -> list[(K, int64)]:
        return self.counts.items()

    def values(self) -> list[int64]:
        return self.counts.values()

    def __delitem__(self, K key):
        del self.counts[key]

    def pop(self, K key) -> int64:
        int64 value = self.counts[key]
        del self.counts[key]
        return value

    def setdefault(self, K key, int64 value) -> int64:
        if not (key in self.counts):
            self.counts[key] = value
        return self.counts[key]

    def copy(self) -> CounterMap[K]:
        return CounterMap(counts=self.counts.copy())

    def clear(self):
        self.counts = {}

    def __eq__(self, CounterMap[K] other) -> bool:
        for key, count in self.counts.items():
            if count != other.counts.get(key, 0):
                return False
        for key, count in other.counts.items():
            if count != self.counts.get(key, 0):
                return False
        return True

    # most_common(n) — the (key, count) pairs ordered by count DESCENDING; `n`
    # omitted returns all, and n <= 0 returns none. The ordering among EQUAL counts is
    # unspecified (D-0235). Sorted with a manual insertion sort by count so no
    # Ord capability is required of `K` (keys are only hashed/compared for
    # equality by the dict, never ordered).
    def most_common(self, Optional[int64] n = None) -> list[(K, int64)]:
        int64 limit = n.unwrap_or(9223372036854775807)
        list[(K, int64)] pairs = []
        if limit <= 0:
            return pairs
        for k, v in self.counts.items():
            pairs.append((k, v))
        int64 i = 1
        while i < len(pairs):
            (K, int64) cur = pairs[i]
            int64 j = i - 1
            while j >= 0 and pairs[j][1] < cur[1]:
                pairs[j + 1] = pairs[j]
                j = j - 1
            pairs[j + 1] = cur
            i = i + 1
        if limit >= len(pairs):
            return pairs
        list[(K, int64)] out = []
        int64 taken = 0
        while taken < limit and taken < len(pairs):
            out.append(pairs[taken])
            taken = taken + 1
        return out

    # elements() — each key repeated as many times as its count (counts <= 0 are
    # skipped, matching Python). Order is unspecified (D-0235).
    def elements(self) -> list[K]:
        list[K] out = []
        for k, v in self.counts.items():
            int64 c = 0
            while c < v:
                out.append(k)
                c = c + 1
        return out

    # self + other — add counts, keeping only strictly-positive results (Python).
    def __add__(self, CounterMap[K] other) -> CounterMap[K]:
        dict[K, int64] d = {}
        for k, v in self.counts.items():
            int64 count = v + other.counts.get(k, 0)
            if count > 0:
                d[k] = count
        for k, v in other.counts.items():
            if v > 0 and not (k in self.counts):
                d[k] = v
        return CounterMap(counts=d)

    # self - other — subtract counts, keeping only strictly-positive results.
    def __sub__(self, CounterMap[K] other) -> CounterMap[K]:
        dict[K, int64] d = {}
        for k, v in self.counts.items():
            int64 count = v - other.counts.get(k, 0)
            if count > 0:
                d[k] = count
        for k, v in other.counts.items():
            if v < 0 and not (k in self.counts):
                d[k] = 0 - v
        return CounterMap(counts=d)

    def __and__(self, CounterMap[K] other) -> CounterMap[K]:
        dict[K, int64] result = {}
        for key, count in self.counts.items():
            int64 combined = min(count, other.counts.get(key, 0))
            if combined > 0:
                result[key] = combined
        return CounterMap(counts=result)

    def __or__(self, CounterMap[K] other) -> CounterMap[K]:
        auto result = +self
        for key, count in other.counts.items():
            if count > result.counts.get(key, 0):
                result.counts[key] = count
        return result

    def __pos__(self) -> CounterMap[K]:
        dict[K, int64] result = {}
        for key, count in self.counts.items():
            if count > 0:
                result[key] = count
        return CounterMap(counts=result)

    def __neg__(self) -> CounterMap[K]:
        dict[K, int64] result = {}
        for key, count in self.counts.items():
            if count < 0:
                result[key] = 0 - count
        return CounterMap(counts=result)

    def __le__(self, CounterMap[K] other) -> bool:
        for key, count in self.counts.items():
            if count > other.counts.get(key, 0):
                return False
        for key, count in other.counts.items():
            if self.counts.get(key, 0) > count:
                return False
        return True

    def __lt__(self, CounterMap[K] other) -> bool:
        return self.__le__(other) and not self.__eq__(other)

    def __ge__(self, CounterMap[K] other) -> bool:
        return other.__le__(self)

    def __gt__(self, CounterMap[K] other) -> bool:
        return other.__lt__(self)

    def __iadd__(self, CounterMap[K] other) -> CounterMap[K]:
        auto result = self + other
        self.counts = result.counts
        return self

    def __isub__(self, CounterMap[K] other) -> CounterMap[K]:
        auto result = self - other
        self.counts = result.counts
        return self

    def __iand__(self, CounterMap[K] other) -> CounterMap[K]:
        auto result = self & other
        self.counts = result.counts
        return self

    def __ior__(self, CounterMap[K] other) -> CounterMap[K]:
        auto result = self | other
        self.counts = result.counts
        return self

# Build a Counter from an iterable (the `collections.Counter(items)` surface) or
# empty (`collections.Counter()` — `items` defaults to the empty list, element
# type taken from the binding's annotation).
def new_counter[K](list[K] items = []) -> CounterMap[K]:
    dict[K, int64] d = {}
    for it in items:
        d[it] = d.get(it, 0) + 1
    return CounterMap(counts=d)

# defaultdict[K, V] — a dict that auto-initializes a missing key from a
# zero-argument `factory` (`fn() -> V`) on first access, so the grouping idiom
# `d[key].append(x)` works without a prior membership check. `key in d` and
# `d.get(key, fallback)` are read-only and never create the key (Python).
struct DefaultDict[K, V]:
    dict[K, V] store
    fn() -> V factory

    def __repr__(self) -> str:
        return \"defaultdict(<factory>, \" + repr(self.store) + \")\"

    # d[key] — return the stored value, or create it from the factory, store it,
    # and return it (Python's __missing__ autovivification). The returned value
    # is the stored object, so `d[key].append(x)` mutates it in place.
    def __getitem__(self, K key) -> V:
        if key in self.store:
            return self.store[key]
        fn() -> V mk = self.factory
        V made = mk()
        self.store[key] = made
        return made

    # d[key] = value — store a value directly.
    def __setitem__(self, K key, V val):
        self.store[key] = val

    # `key in d` — membership; read-only, does NOT autovivify.
    def __contains__(self, K key) -> bool:
        return key in self.store

    # len(d) — the number of keys actually present.
    def __len__(self) -> int64:
        return len(self.store)

    # get(key, fallback) — read-only: the stored value or `fallback`, never
    # creating the key (Python's dict.get on a defaultdict).
    def get(self, K key, V fallback, /) -> V:
        return self.store.get(key, fallback)

    # keys() — the keys present, in unspecified order (D-0235).
    def keys(self) -> list[K]:
        return self.store.keys()

    def __iter__(self) -> CollectionKeyIterator[K]:
        return CollectionKeyIterator(entries=self.keys(), position=0)

    def items(self) -> list[(K, V)]:
        return self.store.items()

    def values(self) -> list[V]:
        return self.store.values()

    def get_optional(self, K key) -> Optional[V]:
        return self.store.get(key)

    def __delitem__(self, K key):
        V value = self.store[key]
        del self.store[key]

    def pop(self, K key) -> V:
        V value = self.store[key]
        del self.store[key]
        return value

    def setdefault(self, K key, V value) -> V:
        if not (key in self.store):
            self.store[key] = value
        return self.store[key]

    def update(self, dict[K, V] values):
        for key, value in values.items():
            self.store[key] = value

    def copy(self) -> DefaultDict[K, V]:
        return DefaultDict(store=self.store.copy(), factory=self.factory)

    def clear(self):
        self.store = {}

    # The entries as a plain dict, for `==` (#1753). Equality is expanded by
    # lowering where it is used, comparing these dicts, so an uncompared value
    # type needs no `__eq__`.
    def _mapping(self) -> dict[K, V]:
        return self.store

# Like CPython's `defaultdict(default_factory, mapping)`, both arguments are
# positional-only.
def new_defaultdict[K, V](fn() -> V factory, dict[K, V] base = {}, /) -> DefaultDict[K, V]:
    return DefaultDict(store=base.copy(), factory=factory)

# Both ends and each entry are reachable directly. The linked order uses slot
# indices, leaving key identity and lookup to the typed dictionaries.
struct OrderedLink[K]:
    K key
    int64 prev
    int64 next

struct OrderedMap[K, V]:
    dict[K, V] store
    dict[K, int64] positions
    dict[int64, OrderedLink[K]] links
    list[int64] available
    int64 head
    int64 tail

    def __repr__(self) -> str:
        if len(self.store) == 0:
            return \"OrderedDict()\"
        str text = \"OrderedDict({\"
        str separator = \"\"
        for key in self.keys():
            text += separator + repr(key) + \": \" + repr(self.store[key])
            separator = \", \"
        return text + \"})\"

    def __getitem__(self, K key) -> V:
        return self.store[key]

    def __setitem__(self, K key, V val):
        if not (key in self.positions):
            int64 index = len(self.links)
            if len(self.available) > 0:
                index = self.available.pop()
            OrderedLink[K] node = OrderedLink(key=key, prev=-1, next=-1)
            self.links[index] = node
            self.positions[key] = index
            self.link(index, True)
        self.store[key] = val

    def __contains__(self, K key) -> bool:
        return key in self.store

    def __len__(self) -> int64:
        return len(self.store)

    def get(self, K key, V fallback, /) -> V:
        return self.store.get(key, fallback)

    def keys(self) -> list[K]:
        list[K] out = []
        int64 index = self.head
        while index >= 0:
            OrderedLink[K] node = self.links[index]
            out.append(node.key)
            index = node.next
        return out

    def __reversed__(self) -> list[K]:
        list[K] out = []
        int64 index = self.tail
        while index >= 0:
            OrderedLink[K] node = self.links[index]
            out.append(node.key)
            index = node.prev
        return out

    def values(self) -> list[V]:
        list[V] out = []
        for key in self.keys():
            out.append(self.store[key])
        return out

    def items(self) -> list[(K, V)]:
        list[(K, V)] out = []
        for key in self.keys():
            out.append((key, self.store[key]))
        return out


    def __iter__(self) -> CollectionKeyIterator[K]:
        return CollectionKeyIterator(entries=self.keys(), position=0)

    def get_optional(self, K key) -> Optional[V]:
        return self.store.get(key)

    def __delitem__(self, K key):
        self.delete(key)

    def pop(self, K key) -> V:
        V value = self.store[key]
        self.delete(key)
        return value

    def setdefault(self, K key, V value) -> V:
        if not (key in self.store):
            self[key] = value
        return self.store[key]

    def update(self, dict[K, V] values):
        for key, value in values.items():
            self[key] = value

    def copy(self) -> OrderedMap[K, V]:
        return new_ordered_dict(self.items())

    def clear(self):
        self.store = {}
        self.positions = {}
        self.links = {}
        self.available = []
        self.head = -1
        self.tail = -1

    def unlink(self, int64 index):
        OrderedLink[K] node = self.links[index]
        if node.prev < 0:
            self.head = node.next
        else:
            OrderedLink[K] previous = self.links[node.prev]
            previous.next = node.next
        if node.next < 0:
            self.tail = node.prev
        else:
            OrderedLink[K] following = self.links[node.next]
            following.prev = node.prev

    def link(self, int64 index, bool last):
        OrderedLink[K] node = self.links[index]
        if self.head < 0:
            node.prev = -1
            node.next = -1
            self.head = index
            self.tail = index
        elif last:
            OrderedLink[K] tail = self.links[self.tail]
            tail.next = index
            node.prev = self.tail
            node.next = -1
            self.tail = index
        else:
            OrderedLink[K] head = self.links[self.head]
            head.prev = index
            node.prev = -1
            node.next = self.head
            self.head = index

    def delete(self, K key):
        int64 index = self.positions[key]
        self.unlink(index)
        del self.links[index]
        del self.positions[key]
        del self.store[key]
        self.available.append(index)

    def move_to_end(self, K key, bool last = True):
        int64 index = self.positions[key]
        if (last and index == self.tail) or (not last and index == self.head):
            return
        self.unlink(index)
        self.link(index, last)

    def popitem(self, bool last = True) -> (K, V):
        int64 index = self.head
        if last:
            index = self.tail
        if index < 0:
            raise KeyError(\"dictionary is empty\")
        K key = self.links[index].key
        V value = self.store[key]
        self.delete(key)
        return (key, value)

# The pairs are positional-only: in CPython a keyword argument would become an
# entry, so `OrderedDict(items=...)` is rejected rather than read differently.
def new_ordered_dict[K, V](list[(K, V)] items = [], /) -> OrderedMap[K, V]:
    dict[K, V] d = {}
    dict[K, int64] positions = {}
    dict[int64, OrderedLink[K]] links = {}
    list[int64] available = []
    OrderedMap[K, V] result = OrderedMap(store=d, positions=positions, links=links, available=available, head=-1, tail=-1)
    for key, value in items:
        result[key] = value
    return result

# ChainMap holds live references to its input dictionaries. Lookup walks from
# the first layer to the last; all mutations through the view target layer zero.
struct ChainMap[K, V]:
    list[dict[K, V]] maps

    def __getitem__(self, K key) -> V:
        for layer in self.maps:
            if key in layer:
                return layer[key]
        raise KeyError(repr(key))

    def __setitem__(self, K key, V value):
        self.maps[0][key] = value

    def __delitem__(self, K key):
        dict[K, V] first = self.maps[0]
        if not (key in first):
            raise KeyError(repr(key))
        del first[key]

    def __contains__(self, K key) -> bool:
        for layer in self.maps:
            if key in layer:
                return True
        return False

    def __len__(self) -> int64:
        return len(self.keys())

    def get(self, K key, V fallback, /) -> V:
        for layer in self.maps:
            if key in layer:
                return layer[key]
        return fallback

    def get_optional(self, K key) -> Optional[V]:
        for layer in self.maps:
            if key in layer:
                return layer.get(key)
        return None

    def keys(self) -> list[K]:
        # Python scans the layers from last to first when iterating keys.
        # Within each layer Zap's ordinary dict iteration order applies.
        set[K] seen = set[K]()
        list[K] keys = []
        for layer in reversed(self.maps):
            for key in layer:
                if not (key in seen):
                    seen.add(key)
                    keys.append(key)
        return keys

    def __iter__(self) -> CollectionKeyIterator[K]:
        return CollectionKeyIterator(entries=self.keys(), position=0)

    def items(self) -> list[(K, V)]:
        list[(K, V)] entries = []
        for key in self.keys():
            entries.append((key, self[key]))
        return entries

    def values(self) -> list[V]:
        list[V] entries = []
        for key in self.keys():
            entries.append(self[key])
        return entries

    # Every mutation below targets the first layer only, which stays the
    # caller's own dict (a live view, never a copy).
    def pop(self, K key) -> V:
        dict[K, V] first = self.maps[0]
        if not (key in first):
            raise KeyError(\"Key not found in the first mapping: \" + repr(key))
        V value = first[key]
        del first[key]
        return value

    def popitem(self) -> (K, V):
        dict[K, V] first = self.maps[0]
        for key in first.keys():
            V value = first[key]
            del first[key]
            return (key, value)
        raise KeyError(\"No keys found in the first mapping.\")

    def clear(self):
        dict[K, V] first = self.maps[0]
        for key in first.keys():
            del first[key]

    def setdefault(self, K key, V value) -> V:
        if not (key in self):
            self.maps[0][key] = value
        return self[key]

    def update(self, dict[K, V] values):
        dict[K, V] first = self.maps[0]
        for key, value in values.items():
            first[key] = value

    # A new view whose first layer is a shallow copy; the parents are shared,
    # as in CPython's `ChainMap.copy()`.
    def copy(self) -> ChainMap[K, V]:
        list[dict[K, V]] layers = [self.maps[0].copy()]
        int64 index = 1
        while index < len(self.maps):
            layers.append(self.maps[index])
            index += 1
        return ChainMap(maps=layers)

    # The flattened view as a fresh dict, for `==` (#1753): equality compares
    # the merged mappings like `Mapping.__eq__`, and is expanded by lowering
    # where it is used.
    def _mapping(self) -> dict[K, V]:
        dict[K, V] merged = {}
        for key in self.keys():
            merged[key] = self[key]
        return merged

    def __repr__(self) -> str:
        str text = \"ChainMap(\"
        str separator = \"\"
        for layer in self.maps:
            text += separator + repr(layer)
            separator = \", \"
        return text + \")\"

    # `m` is CPython's parameter name; the default is a fresh dict per call.
    def new_child(self, dict[K, V] m = {}) -> ChainMap[K, V]:
        list[dict[K, V]] layers = [m]
        layers.extend(self.maps)
        return ChainMap(maps=layers)

    def parents(self) -> ChainMap[K, V]:
        list[dict[K, V]] layers = self.maps[1:]
        if len(layers) == 0:
            dict[K, V] empty = {}
            layers.append(empty)
        return ChainMap(maps=layers)

def new_chain_map[K, V](dict[K, V]... maps) -> ChainMap[K, V]:
    if len(maps) == 0:
        dict[K, V] empty = {}
        maps.append(empty)
    return ChainMap(maps=maps)

";

/// The operator-capability interfaces (D-0047 / #1199): each binary operator is
/// backed by a structural dunder method, and these interfaces give the operator
/// a NAME so generic code can require it as a bound and name the result type —
/// `def scale_all[T: RMul[f64, T]](list[T] xs, f64 k) -> list[T]`. `self` is the
/// operand that owns the dunder: the LEFT operand for a forward interface, the
/// RIGHT operand for a reflected one (R-prefixed, #1180/#1198). `Out` is the
/// operator's result type and `R`/`L` is the other operand's type. Conformance
/// is implicit (a type that defines the dunder satisfies the interface), and
/// dispatch of a concrete `a OP b` is unchanged and stays structural
/// (#1192/#1194/#1202) — these interfaces add only the bound surface.
///
/// Unlike [`PRELUDE_SRC`] (needle-gated, since it carries value structs whose
/// injection would shift struct indices and add code), these are pure interface
/// declarations: they define no struct, carry no body, and emit no code unless
/// a program actually names one as a bound. So [`with_prelude`] prepends them
/// UNCONDITIONALLY — they are a true always-available part of the type surface,
/// like the compiler-registered `Equatable`/`Comparable` capabilities — and a
/// program that never bounds a type parameter by one is unaffected.
pub const OPERATOR_PRELUDE_SRC: &str = "\
interface Add[R, Out]:
    def __add__(self, R other) -> Out

interface Sub[R, Out]:
    def __sub__(self, R other) -> Out

interface Mul[R, Out]:
    def __mul__(self, R other) -> Out

interface TrueDiv[R, Out]:
    def __truediv__(self, R other) -> Out

interface FloorDiv[R, Out]:
    def __floordiv__(self, R other) -> Out

interface Mod[R, Out]:
    def __mod__(self, R other) -> Out

interface Pow[R, Out]:
    def __pow__(self, R other) -> Out

interface MatMul[R, Out]:
    def __matmul__(self, R other) -> Out

interface BitAnd[R, Out]:
    def __and__(self, R other) -> Out

interface BitOr[R, Out]:
    def __or__(self, R other) -> Out

interface BitXor[R, Out]:
    def __xor__(self, R other) -> Out

interface LShift[R, Out]:
    def __lshift__(self, R other) -> Out

interface RShift[R, Out]:
    def __rshift__(self, R other) -> Out

interface Eq[R]:
    def __eq__(self, R other) -> bool

interface Ord[R]:
    def __cmp__(self, R other) -> int64

interface RAdd[L, Out]:
    def __radd__(self, L other) -> Out

interface RSub[L, Out]:
    def __rsub__(self, L other) -> Out

interface RMul[L, Out]:
    def __rmul__(self, L other) -> Out

interface RTrueDiv[L, Out]:
    def __rtruediv__(self, L other) -> Out

interface RFloorDiv[L, Out]:
    def __rfloordiv__(self, L other) -> Out

interface RMod[L, Out]:
    def __rmod__(self, L other) -> Out

interface RPow[L, Out]:
    def __rpow__(self, L other) -> Out

interface RMatMul[L, Out]:
    def __rmatmul__(self, L other) -> Out

interface RBitAnd[L, Out]:
    def __rand__(self, L other) -> Out

interface RBitOr[L, Out]:
    def __ror__(self, L other) -> Out

interface RBitXor[L, Out]:
    def __rxor__(self, L other) -> Out

interface RLShift[L, Out]:
    def __rlshift__(self, L other) -> Out

interface RRShift[L, Out]:
    def __rrshift__(self, L other) -> Out

interface REq[L]:
    def __req__(self, L other) -> bool

interface RCmp[L]:
    def __rcmp__(self, L other) -> int64
";

/// Parse the built-in [`PRELUDE_SRC`] into AST items. The prelude is authored to
/// lex and parse cleanly; a failure here is a compiler bug. Callers (sema and
/// the lowerer) prepend these ahead of the user's items, skipping any whose name
/// the user has already defined (so a program may still declare its own type of
/// that name without a duplicate-definition error).
pub fn prelude_items() -> Vec<crate::ast::Item> {
    prelude_items_with_opts(true, true)
}

/// The type names the full prelude declares (computed once). A user type of one
/// of these names shadows the prelude's and drops every prelude item that
/// depends on it ([`with_prelude`], #689/#2473); the checker uses the set to
/// name that collision when a stdlib surface built on a dropped item is used.
pub fn prelude_type_names() -> &'static std::collections::HashSet<String> {
    static NAMES: std::sync::OnceLock<std::collections::HashSet<String>> =
        std::sync::OnceLock::new();
    NAMES.get_or_init(|| {
        prelude_items()
            .iter()
            .filter_map(item_type_name)
            .map(str::to_string)
            .collect()
    })
}

/// The pure-Zap `statistics` surface (#1824: NormalDist, LinearRegression, kde /
/// kde_random, and the Fraction/Decimal + weighted/grouped/ranked `__stats_*`
/// helpers). Kept in a separate un-escaped `.zap` source — like `gzip_file.zap`
/// — and concatenated after [`PRELUDE_SRC`] only when a `statistics` needle
/// matches ([`references_prelude`]), so a program that never touches the module
/// is byte-for-byte unchanged. It leans on the `Fraction`/`Decimal` value
/// structs and the `math`/`random`/`statistics` seams, all of which the full
/// prelude injection makes available.
pub const STATS_PRELUDE_SRC: &str = include_str!("stats_prelude.zap");

/// The `process` module's pure-Zap surface (epic #2058): `process_prelude.zap`
/// plus the instantiated templates — the run-family wrappers for each
/// (bytes | text) x (argv | shell) combination and the bytes `Popen` / text
/// `TextPopen` handles from `process_popen.zap`. The seam callee rewrite
/// (`seam::process_call_variant`) picks a variant from literal `text=` /
/// `shell=` arguments, so every variant declares the full CPython keyword
/// surface and the result type is static. Computed once.
pub fn process_prelude_src() -> &'static str {
    static SRC: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    SRC.get_or_init(build_process_prelude)
}

/// One run-family wrapper. `kind` selects the surface (`run` returns the
/// `CompletedProcess`, `output` its stdout, `call` its return code).
fn process_wrapper(name: &str, kind: &str, shell: bool, text: bool, check: bool) -> String {
    let t = if text { "str" } else { "bytes" };
    let arg = if shell { "str args" } else { "list[str] args" };
    let (argv, cmd) = if shell {
        ("__process_noargs()", "args")
    } else {
        ("args", "\"\"")
    };
    let input_decl = if kind == "call" {
        String::new()
    } else {
        format!("Optional[{t}] input=None, ")
    };
    let input_expr = match (kind, text) {
        ("call", _) => "None",
        (_, true) => "__process_encode(input, encoding)",
        _ => "input",
    };
    let stdout_decl = if kind == "output" {
        ""
    } else {
        "Optional[int64] stdout=None, "
    };
    let stdout_expr = if kind == "output" { "-1" } else { "stdout" };
    let capture_decl = if kind == "run" {
        "bool capture_output=False, "
    } else {
        ""
    };
    let capture_expr = if kind == "run" {
        "capture_output"
    } else {
        "False"
    };
    let check_lit = if check { "True" } else { "False" };
    let text_lit = if text { "True" } else { "False" };
    let shell_lit = if shell { "True" } else { "False" };
    let text_decl = if kind == "call" {
        String::new()
    } else {
        format!(
            ", bool text={text_lit}, Optional[str] encoding=None, Optional[str] errors=None, bool universal_newlines=False"
        )
    };
    let ret_ty = match kind {
        "run" => format!("CompletedProcess[{t}]"),
        "output" => t.to_string(),
        _ => "int64".to_string(),
    };
    let ret = match (kind, text) {
        ("run", true) => "__process_text_result(r, encoding, errors)".to_string(),
        ("run", false) => "r".to_string(),
        ("output", true) => "__process_decode(r.stdout, encoding, errors)".to_string(),
        ("output", false) => "r.stdout".to_string(),
        _ => "r.returncode".to_string(),
    };
    format!(
        "def {name}({arg}, *, {input_decl}Optional[int64] stdin=None, {stdout_decl}Optional[int64] stderr=None, {capture_decl}Optional[float64] timeout=None, bool check={check_lit}, Optional[dict[str, str]] env=None, str cwd=\"\", Optional[str] executable=None, list[int64] pass_fds=[], bool start_new_session=False, Optional[int64] process_group=None, bool merge_stderr=False, bool shell={shell_lit}{text_decl}) -> {ret_ty}:\n    auto r = __process_exec({argv}, {cmd}, {shell_lit}, {input_expr}, stdin, {stdout_expr}, stderr, {capture_expr}, timeout, check, env, cwd, executable, pass_fds, start_new_session, process_group, merge_stderr)\n    return {ret}\n\n\n"
    )
}

/// One `Popen` factory: spawn and wrap the handle in `Popen` / `TextPopen`.
fn process_popen_factory(name: &str, shell: bool, text: bool) -> String {
    let ty = if text { "TextPopen" } else { "Popen" };
    let pipe = if text { "TextPopenPipe" } else { "PopenPipe" };
    let arg = if shell { "str args" } else { "list[str] args" };
    let (argv, shown) = if shell {
        ("[\"/bin/sh\", \"-c\", args]", "[args]")
    } else {
        ("args", "args")
    };
    let text_lit = if text { "True" } else { "False" };
    let shell_lit = if shell { "True" } else { "False" };
    let enc_check = if text {
        "    if not __process_stream_encoding_ok(enc):\n        raise ValueError(\"process.Popen: text streams support UTF-8 and ASCII; use bytes for encoding '\" + enc + \"'\")\n"
    } else {
        ""
    };
    format!(
        "def {name}({arg}, *, Optional[int64] stdin=None, Optional[int64] stdout=None, Optional[int64] stderr=None, Optional[dict[str, str]] env=None, str cwd=\"\", Optional[str] executable=None, list[int64] pass_fds=[], bool start_new_session=False, Optional[int64] process_group=None, bool merge_stderr=False, bool shell={shell_lit}, bool text={text_lit}, Optional[str] encoding=None, Optional[str] errors=None, bool universal_newlines=False) -> {ty}:\n    auto enc = __process_encoding(encoding)\n    auto errs = __process_errors(errors)\n{enc_check}    auto se = __process_spec(stderr)\n    if merge_stderr:\n        if stderr.is_some():\n            raise ValueError(\"merge_stderr and stderr arguments may not both be used.\")\n        se = -2\n    dict[str, str] envd = {{}}\n    if env.is_some():\n        envd = env.unwrap()\n    str exe = \"\"\n    if executable.is_some():\n        exe = executable.unwrap()\n        if len(exe) == 0:\n            raise ValueError(\"executable must not be empty\")\n    int64 sflags = 0\n    if start_new_session:\n        sflags = 1\n    int64 pgid = -1\n    if process_group.is_some():\n        pgid = process_group.unwrap()\n        if pgid < 0:\n            raise ValueError(\"process_group must be a non-negative process group id\")\n    if start_new_session and pgid >= 0:\n        raise ValueError(\"start_new_session and process_group may not both be used.\")\n    list[str] argv = {argv}\n    auto h = process._popen_spawn(argv, envd, env.is_some(), cwd, __process_spec(stdin), __process_spec(stdout), se, exe, pass_fds, sflags, pgid, {text_lit})\n    return {ty}(_h=h, args={shown}, stdin={pipe}(_h=h, _which=0, _errors=errs), stdout={pipe}(_h=h, _which=1, _errors=errs), stderr={pipe}(_h=h, _which=2, _errors=errs), _encoding=enc, _errors=errs)\n\n\n"
    )
}

fn build_process_prelude() -> String {
    let base = include_str!("process_prelude.zap");
    let popen = include_str!("process_popen.zap");
    let read1 = "    # At most `size` bytes (65536 when negative) with at most one read from\n    # the pipe (CPython's read1).\n    def read1(self, int64 size = -1) -> bytes:\n        return process._popen_read1(self._h, self._which, size)\n";
    let bytes_extra = "\n    def read_stdout(self, int64 n = 65536) -> bytes:\n        return self.stdout.read1(n)\n\n    def read_stderr(self, int64 n = 65536) -> bytes:\n        return self.stderr.read1(n)\n";
    let mut templates = String::new();
    for text in [false, true] {
        let inst = popen
            .replace("@PIPE@", if text { "TextPopenPipe" } else { "PopenPipe" })
            .replace("@POPEN@", if text { "TextPopen" } else { "Popen" })
            .replace("@T@", if text { "str" } else { "bytes" })
            .replace("@EMPTY@", if text { "\"\"" } else { "b\"\"" })
            .replace("@UNIT@", if text { "characters" } else { "bytes" })
            .replace("@DECTAIL@", if text { ", self._errors" } else { "" })
            .replace("@DEC@", if text { "__process_stream_decode" } else { "" })
            .replace(
                "@DECALLTAIL@",
                if text {
                    ", self._encoding, self._errors"
                } else {
                    ""
                },
            )
            .replace("@DECALL@", if text { "__process_decode" } else { "" })
            .replace("@ENC@", if text { "bytes" } else { "" })
            .replace("@READ1@", if text { "" } else { read1 })
            .replace("@POPEN_EXTRA@", if text { "" } else { bytes_extra })
            .replace(
                "@TEXTDOC@",
                if text {
                    " in text mode (`text=True`): the streams read and write `str`, with universal newlines"
                } else {
                    ""
                },
            );
        templates.push_str(&inst);
    }
    let mut src = base.replace("@POPEN_TEMPLATE@", &templates);
    src.push_str("\n\n# An empty argv for the shell variants.\ndef __process_noargs() -> list[str]:\n    list[str] none = []\n    return none\n\n\n");
    for (stem, kind, check) in [
        ("run", "run", false),
        ("check_run", "run", true),
        ("check_output", "output", true),
        ("call", "call", false),
        ("check_call", "call", true),
    ] {
        for shell in [false, true] {
            for text in [false, true] {
                if kind == "call" && text {
                    continue;
                }
                let name = format!(
                    "__process_{stem}{}{}",
                    if shell { "_shell" } else { "" },
                    if text { "_text" } else { "" }
                );
                src.push_str(&process_wrapper(&name, kind, shell, text, check));
            }
        }
    }
    for shell in [false, true] {
        for text in [false, true] {
            let name = format!(
                "__process_popen{}{}",
                if shell { "_shell" } else { "" },
                if text { "_text" } else { "" }
            );
            src.push_str(&process_popen_factory(&name, shell, text));
        }
    }
    src
}

fn prelude_items_with_opts(gzip: bool, stats: bool) -> Vec<crate::ast::Item> {
    let mut source = PRELUDE_SRC.to_string();
    source.push('\n');
    source.push_str(process_prelude_src());
    if gzip {
        source.push('\n');
        source.push_str(include_str!("gzip_file.zap"));
    }
    if stats {
        source.push('\n');
        source.push_str(STATS_PRELUDE_SRC);
    }
    // The prelude-internal synchronization types are renamed to unspellable
    // `$Name`s at the token level (#2478), so a user type named `SyncMutex`
    // never resolves a `sync.Mutex` annotation inside the prelude.
    let (mut tokens, lerrs) = tokenize(&source);
    for t in &mut tokens {
        if let TokenKind::Ident(n) = &mut t.kind {
            if let Some(internal) = crate::seam::prelude_internal_type(n) {
                *n = internal.to_string();
            }
        }
    }
    let (mut module, perrs) = parse_with_source(tokens, &source);
    for item in &mut module.items {
        if let crate::ast::Item::Struct(s) = item {
            s.is_prelude = true;
        }
    }
    debug_assert!(
        perrs.is_empty() && lerrs.is_empty(),
        "built-in prelude must parse cleanly: {perrs:?} {lerrs:?}"
    );
    module.items
}

/// The library `@derive(Json)` codec (#1558): `JsonEncode` / `JsonDecode`
/// interfaces + their `@derivable` generators + element/DOM helpers. Kept in a
/// separate, un-escaped `.zap` source (the generators are string-literal heavy)
/// and injected only when a module routes a `@derive(Json)`
/// (`references_prelude_derivable`), so a program that does not derive Json is
/// byte-for-byte unchanged.
pub const JSON_DERIVE_SRC: &str = include_str!("json_derive.zap");

/// Computed attributes of a prelude value struct: a bare attribute access
/// `recv.<name>` (no parens) resolves to the zero-argument method named here,
/// giving CPython-style property spelling for compiler-known prelude wrappers.
/// Both the sema attribute path and the lowering attribute path consult this
/// generically for any prelude struct. The `Thread`/`Barrier` entries are the
/// synchronized threading accessors (#1412); the `Uuid` entries (#1956) are the
/// CPython `uuid.UUID` read-only attributes — each name maps to the identically
/// named `Uuid` method, so `u.hex` and `u.hex()` resolve to the same accessor.
/// (`bytes` is a Zap type keyword and so cannot be an attribute name; the raw
/// big-endian bytes stay `u.to_bytes()` — see the `Uuid` prelude comment.)
pub fn threading_property_getter(wrapper: &str, name: &str) -> Option<&'static str> {
    match (wrapper, name) {
        ("Thread", "ident") => Some("_get_ident"),
        ("Thread", "native_id") => Some("_get_native_id"),
        ("Thread", "daemon") => Some("_get_daemon"),
        ("Barrier", "parties") => Some("_get_parties"),
        ("Barrier", "n_waiting") => Some("_get_n_waiting"),
        ("Barrier", "broken") => Some("_get_broken"),
        ("GzipFile", "closed") => Some("_get_closed"),
        ("GzipFile", "mtime") => Some("_get_mtime"),
        ("GzipFile", "member_name") => Some("_get_member_name"),
        ("Uuid", "hex") => Some("hex"),
        ("Uuid", "urn") => Some("urn"),
        ("Uuid", "version") => Some("version"),
        ("Uuid", "variant") => Some("variant"),
        ("Uuid", "int") => Some("int"),
        ("Uuid", "bytes_le") => Some("bytes_le"),
        ("Uuid", "fields") => Some("fields"),
        ("Uuid", "time_low") => Some("time_low"),
        ("Uuid", "time_mid") => Some("time_mid"),
        ("Uuid", "time_hi_version") => Some("time_hi_version"),
        ("Uuid", "clock_seq_hi_variant") => Some("clock_seq_hi_variant"),
        ("Uuid", "clock_seq_low") => Some("clock_seq_low"),
        ("Uuid", "clock_seq") => Some("clock_seq"),
        ("Uuid", "node") => Some("node"),
        ("Uuid", "time") => Some("time"),
        _ => None,
    }
}

/// Parse the library `@derive(Json)` codec source ([`JSON_DERIVE_SRC`]) into AST
/// items. Must parse cleanly, like the other prelude sources.
pub fn json_derive_items() -> Vec<crate::ast::Item> {
    let (module, perrs, lerrs) = parse_str(JSON_DERIVE_SRC);
    debug_assert!(
        perrs.is_empty() && lerrs.is_empty(),
        "built-in json-derive prelude must parse cleanly: {perrs:?} {lerrs:?}"
    );
    module.items
}

/// Parse the always-available operator-capability interfaces
/// ([`OPERATOR_PRELUDE_SRC`], #1199). Like [`prelude_items`] this must parse
/// cleanly; [`with_prelude`] prepends them to every module (they add no struct
/// and emit no code, so this is byte-for-byte invisible to a program that names
/// none of them).
pub fn operator_prelude_items() -> Vec<crate::ast::Item> {
    let (module, perrs, lerrs) = parse_str(OPERATOR_PRELUDE_SRC);
    debug_assert!(
        perrs.is_empty() && lerrs.is_empty(),
        "operator prelude must parse cleanly: {perrs:?} {lerrs:?}"
    );
    module.items
}

/// The declared type name of a top-level item, if it introduces one.
fn item_type_name(item: &crate::ast::Item) -> Option<&str> {
    use crate::ast::Item;
    match item {
        Item::Struct(s) => Some(&s.name),
        Item::Enum(e) => Some(&e.name),
        Item::Interface(i) => Some(&i.name),
        Item::Annotation(a) => Some(&a.name),
        _ => None,
    }
}

/// The stable Zap discriminant for a named signal. Module aliases share the
/// canonical enum member, so formatting always uses its primary name.
pub fn signal_number(name: &str) -> Option<i64> {
    let name = match name {
        "SIGIOT" => "SIGABRT",
        "SIGCLD" => "SIGCHLD",
        "SIGPOLL" => "SIGIO",
        name => name,
    };
    PRELUDE_SRC
        .strip_prefix("enum Signal:\n")?
        .lines()
        .take_while(|line| !line.is_empty())
        .filter_map(|line| line.trim().split_once(" = "))
        .find_map(|(member, number)| (member == name).then(|| number.parse().ok()).flatten())
}

/// Signals which the scheduler, fault reporter or the operating system own.
pub fn signal_is_reserved(number: i64) -> bool {
    matches!(number, 4 | 7 | 8 | 9 | 11 | 19 | 23 | 27)
}

/// Does `module` reference any of the signals surface (ticket #77)? Used to
/// gate prelude injection so programs that never touch signals are byte-for-byte
/// unchanged (no extra `Signal`/`MemStats` type in the lowered module). The scan
/// is over the derived `Debug` of the AST with QUOTED needles, so each needle
/// matches a whole string-valued field (an identifier, type name, decorator name
/// or scope-option key) — `"gc"` matches `Name("gc")` but not `Name("gc_total")`.
/// A rare false positive (e.g. a string literal `"gc"`) only injects two unused
/// declarations, which emit no code; it never changes observable behaviour.
fn references_prelude(module: &Module) -> (bool, bool, bool) {
    const NEEDLES: &[&str] = &[
        "\"Signal\"",
        "\"MemStats\"",
        "\"signal\"",
        "\"gc\"",
        "\"runtime\"",
        "\"on_signal\"",
        "\"cancel_on\"",
        "\"grace\"",
        "\"DateTime\"",
        "\"ClockInfo\"",
        "\"StructTime\"",
        // The `datetime` timezone surface (#1045, D-0225): the `TimeZone` value
        // struct ships in the prelude (named/fixed zones for `astimezone`),
        // injected for any program that names the module or the struct.
        "\"TimeZone\"",
        // The `datetime` separate date/time-of-day types (#1046, D-0226): the
        // `Date` / `Time` value structs ship in the prelude, injected for any
        // program that names the module or either struct.
        "\"Date\"",
        "\"Time\"",
        // The reconciled `Duration` type (#1047, D-0227): a nanosecond value
        // struct shared by `time` and `datetime`, injected for any program that
        // names either module or the struct.
        "\"Duration\"",
        "\"time\"",
        "\"datetime\"",
        // The periodic `Ticker` handle (#1409): `time.ticker(d)` returns it and
        // its firing loop/`stop()` ship in the prelude. `"time"` already covers
        // `time.ticker(...)`; this also covers a direct `Ticker`-typed reference.
        "\"ticker\"",
        "\"Ticker\"",
        // The validated asymmetric-key metadata `crypto.key_info()` returns
        // (#643, D-0126): the `KeyInfo` value struct ships in the prelude,
        // injected for any program that names the method or the struct.
        "\"KeyInfo\"",
        "\"key_info\"",
        // The `uuid` module (#975, D-0232/D-0233): the `Uuid` value struct ships
        // in the prelude, injected for any program that names the module (so
        // `uuid.uuid4()` / `uuid.nanoid()` trigger it) or the struct directly.
        "\"uuid\"",
        "\"Uuid\"",
        // The `url.split` decomposition returns the `UrlParts` value struct
        // (#970, D-0209): injected for any program that names the `url` module
        // or the struct. Over-injection for a `url.quote`-only program is
        // harmless — the unused struct emits no code.
        "\"UrlParts\"",
        // url.defrag / url.parse result structs (#1968): injected for any program
        // naming the `url` module or the struct directly.
        "\"Defrag\"",
        "\"ParseResult\"",
        "\"url\"",
        // The `fs.stat` metadata value struct (#968, D-0211): injected for any
        // program that names the `fs` module or the struct. Over-injection for an
        // `fs.read_file`-only program is harmless (the unused struct emits no code).
        "\"Stat\"",
        "\"fs\"",
        // os.stat and os.scandir share these prelude return types.
        "\"stat\"",
        "\"scandir\"",
        // os system-query result structs (#1784): os.uname() -> UnameResult,
        // os.get_terminal_size() -> TerminalSize. Injected for any program that
        // names the query method or the struct directly.
        "\"UnameResult\"",
        "\"uname\"",
        "\"TerminalSize\"",
        "\"get_terminal_size\"",
        // The `fs.scandir` directory entry (#1032, D-0224): the `DirEntry` value
        // struct ships in the prelude, injected for any program that names the
        // struct (`fs` already covers `fs.scandir`/`fs.walk`/`fs.copytree`).
        "\"DirEntry\"",
        // The `fs.temp_file(...)` named temporary file returns the prelude
        // `TempFile` struct (#1077, D-0242): injected for any program that names
        // the struct directly (`fs` already covers `fs.temp_file`). Over-injection
        // for an `fs.read_file`-only program is harmless — the unused struct emits
        // no code.
        "\"TempFile\"",
        // The `fs.disk_usage(path)` value struct and the `fs.temp_dir(...)`
        // context-managed directory (#2034/#2035): injected for any program that
        // names the struct directly (`fs` already covers the functions).
        "\"DiskUsage\"",
        "\"TemporaryDirectory\"",
        // The `open()` built-in now returns the prelude `File` object (#1791), and
        // the unnamed / spooled temp-file constructors are prelude functions
        // (#2434). `open` is callable with no import, so inject PRELUDE_SRC for any
        // program that calls `open`, names `File`, or calls a temp-file
        // constructor. (`"fs"` / `"io"` already cover `fs.temp_file` / `io.open`;
        // matching the method name `"open"` only over-injects harmlessly.)
        "\"open\"",
        "\"File\"",
        "\"spooled_temp_file\"",
        "\"temporary_file\"",
        "\"SpooledTemporaryFile\"",
        // The `io.lines(reader)` / `fs.open_reader(path)` line iterator returns
        // the `LineReader` struct (#1031, D-0223): injected for any program that
        // names the `io` module, `open_reader`, or the struct (`fs` already
        // covers `fs.open_reader`). Over-injection for an `io.read`-only program
        // is harmless — the unused struct emits no code.
        "\"io\"",
        "\"open_reader\"",
        "\"LineReader\"",
        // The `io.writer(fd)` buffered file object returns the prelude `Writer`
        // struct (#1071, D-0240): injected for any program that names the `io`
        // module or the struct directly. Over-injection for an `io.read`-only
        // program is harmless — the unused struct emits no code.
        "\"Writer\"",
        // The stream objects (#1805, #1811, #1809): `sys.stdin()` returns a
        // `LineReader` and `sys.stdout()` / `sys.stderr()` a `StdStream`, so a
        // program that imports only `sys` still needs the prelude; likewise the
        // `io.StringIO` / `io.BytesIO` objects and the stream interfaces when
        // named directly.
        "\"stdin\"",
        "\"stdout\"",
        "\"stderr\"",
        "\"StdStream\"",
        "\"StringIO\"",
        "\"BytesIO\"",
        "\"TextWriter\"",
        "\"TextReader\"",
        "\"BinaryWriter\"",
        "\"BinaryReader\"",
        // The `zlib.compressobj()` / `zlib.decompressobj()` streaming objects
        // (#2104) return the prelude `Compress` / `Decompress` structs, built by
        // the `__zlib_compressobj` / `__zlib_decompressobj` factories. Injected
        // for any program that names a constructor or a struct directly; a
        // `zlib.compress`-only program names none of these, so it stays
        // prelude-free (the unused structs emit no code anyway).
        "\"compressobj\"",
        "\"decompressobj\"",
        "\"Compress\"",
        "\"Decompress\"",
        "\"JsonValue\"",
        "\"json\"",
        "\"Json\"",
        "\"JsonToken\"",
        "\"JsonScanner\"",
        "\"yaml\"",
        "\"Yaml\"",
        // The generic `Optional[T]` ships in the prelude (I#154, D-0064/D-0065);
        // inject it for any program that names it.
        "\"Optional\"",
        // The generic `Atomic[T]` sync primitive ships in the prelude (I#176).
        "\"Atomic\"",
        // The `threading` OS-thread compat surface (I#175): `Thread` and the
        // other primitive wrappers ship in the prelude, injected for any program
        // that names the module or a wrapper type.
        "\"sync\"",
        "\"threading\"",
        "\"Thread\"",
        "\"Lock\"",
        "\"RLock\"",
        "\"Event\"",
        "\"Semaphore\"",
        "\"Condition\"",
        // The `concurrent` module (I#184, D-0078): the lock-free `Counter` and
        // the MPSC `Queue[T]` (+ its `QNode[T]` and `new_queue` constructor)
        // ship in the prelude, injected for any program that names the module or
        // one of these types.
        "\"concurrent\"",
        "\"Counter\"",
        "\"Queue\"",
        "\"QNode\"",
        "\"new_queue\"",
        // The lock-free, resizable `ConcurrentMap[K, V]` (#184, D-0147): its
        // `MNode[K, V]` node and `new_concurrent_map` constructor ship in the
        // prelude, injected for any program that names one of them.
        "\"ConcurrentMap\"",
        "\"MNode\"",
        "\"new_concurrent_map\"",
        // ConcurrentSet[K] + the Treiber ConcurrentStack[T] (#184, D-0148),
        // injected for any program that names one of them.
        "\"ConcurrentSet\"",
        "\"new_concurrent_set\"",
        "\"ConcurrentStack\"",
        "\"CStackNode\"",
        "\"new_concurrent_stack\"",
        // The `xml` core DOM (I#351, D-0085): `XmlElement`/`XmlAttr` and the
        // `__xml_*` build/serialize helpers ship in the prelude, injected for any
        // program that names the module or one of these types.
        "\"xml\"",
        "\"XmlElement\"",
        "\"XmlAttr\"",
        // The scope-bound `arena` region allocator (#553, D-0158): the `@scoped`
        // `arena` struct ships in the prelude, injected for any program that names
        // it (`with arena(...) as a:`).
        "\"arena\"",
        // The FFI `pin` region (C FFI, FFI-3 / #543): the `Pin` handle struct
        // ships in the prelude, injected for any program that names `pin`
        // (`with pin(buf) as p:`) or the `Pin` type directly. Over-injection for
        // an unrelated local named `pin` is harmless: the unused struct emits no
        // code.
        "\"pin\"",
        "\"Pin\"",
        // The FFI atomic-leaf region (C FFI, FFI-4 / #544): the `Leaf` handle
        // struct ships in the prelude, injected for any program that names `leaf`
        // (`with leaf(n) as b:`) or the `Leaf` type directly.
        "\"leaf\"",
        "\"Leaf\"",
        // The FFI memory/lifetime surface (C FFI, FFI-4 / #544): the `Handle`
        // struct (returned by `ffi.root`) ships in the prelude, injected for any
        // program that names the `ffi` module or the `Handle` type directly.
        // Over-injection for an unrelated local named `ffi`/`Handle` is harmless:
        // the unused struct emits no code.
        "\"ffi\"",
        "\"Handle\"",
        // The FFI allocator-hook surface (C FFI, FFI-8 / #548): the `Allocator`
        // struct (returned by `ffi.allocator()`) ships in the prelude; `ffi`
        // already triggers it, this also covers a direct `Allocator` reference.
        "\"Allocator\"",
        // The FFI-11 experimental arena-backed C allocator (C FFI, #551): the
        // `CArena` struct (returned by `a.c_allocator()`) ships in the prelude;
        // `arena`/`ffi` already trigger it, this also covers a direct `CArena`
        // reference. An unused injection emits no code.
        "\"CArena\"",
        // The keep-alive `http.Client` (#990, D-0230): the `HttpClient` struct +
        // `__http_client` factory ship in the prelude, injected for any program
        // that names the `http` module (so `http.Client(...)` — which parses to
        // `Attr{ base: Name("http"), name: "Client" }` — triggers it) or the
        // struct directly. Over-injection for an `http.get`-only program is
        // harmless: the unused struct/factory emit no code.
        "\"http\"",
        "\"HttpClient\"",
        // The parsed `Cookie` value struct (#989, D-0231) returned by
        // `http.parse_set_cookie`; `http` already triggers it, this also covers a
        // direct `Cookie` reference.
        "\"Cookie\"",
        // The streaming subprocess handle `process.Popen(...)` (#976, D-0237): the
        // `Popen` struct + `__process_popen` factory ship in the prelude, injected
        // for any program that names the `process` module (so `process.Popen(...)`
        // and the blocking `process.run(...)` both trigger it) or the struct
        // directly. Over-injection for a `process.run`-only program is harmless:
        // the unused struct/factory emit no code.
        "\"process\"",
        "\"Popen\"",
        "\"TextPopen\"",
        // The `argparse.ArgumentParser(...)` object (#997, D-0238): the parser
        // value types (`ArgumentParser`, `Namespace`, `SubParsers`,
        // `ArgumentGroup`, `MutuallyExclusiveGroup`, the internal `Argument`) and
        // their `__argparse_*` helpers ship in the prelude, injected for any
        // program that names the `argparse` module (so `argparse.ArgumentParser`
        // triggers it — the flat `argparse.*` shim does too, harmlessly) or one
        // of the result/parser types directly. The flat singleton is unaffected
        // (it is C-backed, not prelude Zap); an unused injection emits no code.
        "\"argparse\"",
        "\"ArgumentParser\"",
        "\"Namespace\"",
        "\"SubParsers\"",
        "\"ArgumentGroup\"",
        "\"MutuallyExclusiveGroup\"",
        // The `decimal` module (#981, #981): the `Decimal` reference struct +
        // its `__dec_*` / `__decimal_*` helpers ship in the prelude, injected for
        // any program that names the module (`decimal.Decimal(...)`) or the struct.
        "\"decimal\"",
        "\"Decimal\"",
        // The `fractions` module (#982, epic #966): the `Fraction` reference
        // struct + its `__frac_*` / `__fraction_*` helpers ship in the prelude,
        // injected for any program that names the module (`fractions.Fraction(
        // ...)`) or the struct.
        "\"fractions\"",
        "\"Fraction\"",
        // The `collections` module (#972, epic #966): the generic conveniences
        // `Counter` (backing struct `CounterMap`), `defaultdict` (`DefaultDict`)
        // and `OrderedDict` (`OrderedMap`) + their `new_counter` /
        // `new_defaultdict` / `new_ordered_dict` constructors ship in the
        // prelude, injected for any program that names the module (so
        // `collections.defaultdict(...)` / `collections.OrderedDict(...)` trigger
        // it) or one of the surface / backing names directly. (`"Counter"` /
        // `"Queue"` above already trigger it for `collections.Counter`.)
        "\"collections\"",
        "\"defaultdict\"",
        "\"OrderedDict\"",
        "\"CounterMap\"",
        "\"DefaultDict\"",
        "\"OrderedMap\"",
        "\"new_counter\"",
        "\"new_defaultdict\"",
        "\"new_ordered_dict\"",
    ];
    let dbg = format!("{module:?}");
    let gzip = [
        "\"gzip\"",
        "\"GzipFile\"",
        "\"GzipTextFile\"",
        "\"GzipStream\"",
    ]
    .iter()
    .any(|needle| dbg.contains(needle));
    // The pure-Zap `statistics` surface (#1824): concatenated only for a program
    // that names the module (so `statistics.NormalDist`/`kde`/`kde_random` and
    // the Fraction/Decimal/weighted paths all trigger it) or a `NormalDist` /
    // `LinearRegression` type directly. Kept out of every other compile.
    let stats = ["\"statistics\"", "\"NormalDist\"", "\"LinearRegression\""]
        .iter()
        .any(|needle| dbg.contains(needle));
    (
        gzip || stats || NEEDLES.iter().any(|n| dbg.contains(n)),
        gzip,
        stats,
    )
}

/// Some built-in methods and exception attributes produce Optional without
/// an explicit source type. Inject its enum without pulling in the full prelude.
fn references_implicit_optional(module: &Module) -> bool {
    let ast = format!("{module:?}");
    [
        "get",
        "getenv",
        "errno",
        "strerror",
        "filename",
        "filename2",
    ]
    .iter()
    .any(|name| ast.contains(&format!("name: \"{name}\"")))
}

/// Does this prelude item mention any of the given (user-shadowed) prelude type
/// names? Used by [`with_prelude`] to drop a prelude helper function whose body
/// or signature names a prelude type the user has redefined (#689): the prelude's
/// own definition of that type is dropped in favor of the user's, so a helper
/// like `__concurrent_counter` (which builds `Counter(_cell=…)`) would otherwise
/// bind to the user's unrelated `Counter` and fail at lowering. The scan is over
/// the item's derived `Debug` with quoted needles, matching the style of
/// [`references_prelude`]; an empty `names` set never matches, so a program with
/// no such collision keeps the full prelude unchanged.
///
/// Only a *reference* counts (#2473): a bare name (`Expr::Name`, which is also
/// how a call or constructor names its callee), a type annotation
/// (`Type::Named`), or the head of a variant pattern (`Pattern::Variant`'s
/// `path`). An attribute name after a module qualifier (`sync.Condition()`), a
/// field or keyword name, and string-literal text are not references, so a user
/// type named `Condition` no longer drops a prelude helper that merely calls
/// `sync.Condition()`.
fn item_mentions_any(item: &crate::ast::Item, names: &std::collections::HashSet<String>) -> bool {
    if names.is_empty() {
        return false;
    }
    let dbg = format!("{item:?}");
    names.iter().any(|n| {
        dbg.contains(&format!("Name(\"{n}\""))
            || dbg.contains(&format!("Named {{ name: \"{n}\", args:"))
            || dbg.contains(&format!("path: [\"{n}\""))
    })
}

/// The names of the prelude items to drop for a program declaring the type
/// names `user_names` (#689/#2258/#2473): each prelude type the user shadows,
/// then — to a fixpoint — every prelude type or function that mentions an
/// already-dropped name. An empty seed (no collision) closes immediately.
fn prelude_drop_closure(
    prelude: &[crate::ast::Item],
    user_names: &std::collections::HashSet<&str>,
) -> std::collections::HashSet<String> {
    let mut shadowed: std::collections::HashSet<String> = prelude
        .iter()
        .filter_map(item_type_name)
        .filter(|n| user_names.contains(n))
        .map(|n| n.to_string())
        .collect();
    if shadowed.is_empty() {
        return shadowed;
    }
    loop {
        let mut grew = false;
        for it in prelude {
            if let Some(n) = prelude_item_drop_name(it) {
                if !shadowed.contains(n) && item_mentions_any(it, &shadowed) {
                    shadowed.insert(n.to_string());
                    grew = true;
                }
            }
        }
        if !grew {
            return shadowed;
        }
    }
}

/// The name a prelude item contributes to the shadow-drop closure (#2473): its
/// type name, or a free function's name — so a prelude function that calls a
/// dropped prelude function is dropped too, instead of surviving with a
/// dangling `ZAP3001: unknown name '<helper>'`.
fn prelude_item_drop_name(item: &crate::ast::Item) -> Option<&str> {
    match item {
        crate::ast::Item::Function(f) => Some(f.name.as_str()),
        other => item_type_name(other),
    }
}

/// The operator-capability interface names (#1199), kept in sync with
/// [`OPERATOR_PRELUDE_SRC`]. A type-parameter bound naming one of these is what
/// makes [`with_prelude`] inject those interfaces.
const OPERATOR_IFACE_NAMES: &[&str] = &[
    "Add",
    "Sub",
    "Mul",
    "TrueDiv",
    "FloorDiv",
    "Mod",
    "Pow",
    "MatMul",
    "BitAnd",
    "BitOr",
    "BitXor",
    "LShift",
    "RShift",
    "Eq",
    "Ord",
    "RAdd",
    "RSub",
    "RMul",
    "RTrueDiv",
    "RFloorDiv",
    "RMod",
    "RPow",
    "RMatMul",
    "RBitAnd",
    "RBitOr",
    "RBitXor",
    "RLShift",
    "RRShift",
    "REq",
    "RCmp",
];

/// Does any type-parameter bound in `generics` directly name an
/// operator-capability interface (`[T: RMul[f64, T]]`)?
fn generics_bound_by_operator_iface(generics: &[crate::ast::TypeParam]) -> bool {
    generics.iter().any(|tp| {
        matches!(&tp.bound,
            Some(crate::ast::Type::Named { name, .. })
                if OPERATOR_IFACE_NAMES.contains(&name.as_str()))
    })
}

/// Does `module` bound any type parameter (on a function, a generic method, a
/// struct, an enum, or a type alias) by an operator-capability interface
/// (#1199)? This is a PRECISE structural check of bound positions, so an
/// ordinary identifier that merely spells one of the names — an enum variant
/// `Add(...)`, a `@derive(Eq, Ord)`, a user type `Mul` — never triggers
/// injection; only a real bound does. Only then are the (otherwise unused and
/// index-shifting) operator interfaces prepended.
fn references_operator_iface(module: &Module) -> bool {
    use crate::ast::Item;
    module.items.iter().any(|it| match it {
        Item::Function(f) => generics_bound_by_operator_iface(&f.generics),
        Item::Struct(s) => {
            generics_bound_by_operator_iface(&s.generics)
                || s.methods
                    .iter()
                    .any(|m| generics_bound_by_operator_iface(&m.generics))
        }
        Item::Enum(e) => {
            generics_bound_by_operator_iface(&e.generics)
                || e.methods
                    .iter()
                    .any(|m| generics_bound_by_operator_iface(&m.generics))
        }
        Item::TypeAlias(a) => generics_bound_by_operator_iface(&a.generics),
        _ => false,
    })
}

/// Return `module` augmented with the built-in [`prelude_items`] when it uses the
/// signals surface (see [`references_prelude`]); otherwise return a plain clone.
/// A prelude item is skipped if the user already declares a type of that name, so
/// user code can still shadow `Signal`/`MemStats` without a duplicate-definition
/// error. Both the type checker and the lowerer apply this, so they agree on the
/// surface a program sees (ticket #77, D-0058).
///
/// When the heavier prelude surface is not referenced but the program uses a
/// `.get(...)` call (see [`references_implicit_optional`]), only the generic
/// `Optional[T]` enum is injected — just enough for an inline
/// `d.get(k).unwrap_or(...)` to resolve and monomorphize (#497) — keeping every
/// other program byte-for-byte unchanged.
/// The names of the prelude's `@derivable`-registered generator functions
/// (#1596). Empty until the prelude registers a library derive (the Json retire
/// #1558 is the first), so `references_prelude_derivable` below is inert — and
/// every current program stays byte-for-byte unchanged — until then.
fn prelude_derivable_generators() -> Vec<String> {
    prelude_items()
        .into_iter()
        .chain(json_derive_items())
        .filter_map(|it| match it {
            crate::ast::Item::Function(f) if f.decorators.iter().any(|d| d.name == "derivable") => {
                Some(f.name)
            }
            _ => None,
        })
        .collect()
}

/// Does `module` reference a prelude `@derivable` generator (#1596)? A routed
/// `@derive(<prelude trait>)` leaves a synthesized forwarding stub that calls the
/// generator by name (`derive_synth::expand_library_derives`, run pre-sema), so
/// the generator's body and its `interface` must be injected from the prelude for
/// sema and lowering — the same whole-prelude injection the needle surface uses.
fn references_prelude_derivable(module: &Module) -> bool {
    let gens = prelude_derivable_generators();
    if gens.is_empty() {
        return false;
    }
    let dbg = format!("{module:?}");
    gens.iter().any(|g| dbg.contains(&format!("\"{g}\"")))
}

pub fn with_prelude(module: &Module) -> Module {
    // A routed `@derive` to a prelude-registered `@derivable` (#1596) pulls in the
    // whole prelude, exactly like the needle surface, so the generator body and
    // its interface are present for sema/lowering. Inert while the prelude
    // registers no derivable (the default today).
    let wants_json_derive = references_prelude_derivable(module);
    let (references_prelude, gzip, stats) = references_prelude(module);
    let full = references_prelude || wants_json_derive;
    // `dict.get(key) -> Optional[V]` produces an `Optional` without the program
    // ever naming it. `references_implicit_optional` catches a parsed `.get(...)`
    // call (#497/#555); a `.get` that occurs only inside an f-string field is
    // hidden in the literal's text (re-parsed only at lowering), so also inject
    // for any program that uses a dict (#498). Either way only the generic
    // `Optional[T]` enum is added, and an unused injection emits no code.
    let optional_only =
        !full && (references_implicit_optional(module) || uses_implicit_optional_container(module));
    // The operator-capability interfaces (#1199) are injected only when a type
    // parameter is actually bounded by one (`[T: RMul[f64, T]]`). The trigger is
    // a PRECISE structural scan of bounds — not a Debug-substring needle — so a
    // plain identifier such as an enum variant `Add(...)` or a `@derive(Eq)`
    // never pulls them in. Lowering an interface materializes an itable layout
    // (a `structs` entry), so injecting them unconditionally would shift struct
    // indices for every program; gating keeps non-generic and operator-free
    // programs byte-for-byte unchanged.
    let operators = references_operator_iface(module);
    let user_names: std::collections::HashSet<&str> =
        module.items.iter().filter_map(item_type_name).collect();
    // A user type of the same name shadows an operator interface (dropped here,
    // like the rest of the prelude).
    let mut items: Vec<crate::ast::Item> = if operators {
        operator_prelude_items()
            .into_iter()
            .filter(|it| match item_type_name(it) {
                Some(n) => !user_names.contains(n),
                None => true,
            })
            .collect()
    } else {
        Vec::new()
    };
    // The needle-gated value-struct/function prelude is injected only when the
    // program references it (so struct indices and output stay byte-identical
    // otherwise, ticket #77).
    if !full && !optional_only {
        items.extend(module.items.iter().cloned());
        return Module {
            items,
            span: module.span,
        };
    }
    let prelude = prelude_items_with_opts(gzip, stats);
    // Prelude *type* names the user has redefined (#689). A user type of the same
    // name shadows the prelude's (handled by the `Some(n)` arm below), but a
    // prelude helper *function* that references the shadowed type — e.g.
    // `__concurrent_counter`, whose body builds `Counter(_cell=Atomic(start))` —
    // has no type name of its own, so it was injected unconditionally and then
    // bound its `._cell` field access to the user's unrelated `Counter`, failing
    // at lowering with `no field '_cell' on struct`. Collect the shadowed names
    // so those dependent helpers are dropped alongside the type.
    // The TRANSITIVE closure of prelude type names to drop (#689/#2258). The seed
    // is each prelude type the user redefined (shadowed). A prelude type that
    // references an already-dropped name in its definition is itself dropped, and
    // this repeats to a fixpoint — so dropping argparse's `Namespace` (shadowed by
    // a user `Namespace`) also drops `ArgumentParser` (which builds a `Namespace`
    // and reads its internal fields), and then every prelude helper that calls
    // `ArgumentParser`, rather than leaving a kept item that lowers against the
    // user's unrelated type (`no field '_vals'`) or calls a now-dropped function
    // (`call to unknown function 'ArgumentParser'`). An empty seed (no collision)
    // closes immediately, so every other program is byte-for-byte unchanged.
    let shadowed = prelude_drop_closure(&prelude, &user_names);
    // Append the needle-gated prelude after the always-on operator interfaces.
    items.extend(prelude.into_iter().filter(|it| {
        // In the `Optional`-only path, inject nothing but the `Optional[T]`
        // enum (it is self-contained — its methods reference only itself).
        if optional_only {
            return item_type_name(it) == Some("Optional") && !user_names.contains("Optional");
        }
        match item_type_name(it) {
            // A prelude type the user redefined is dropped (#689). So is a prelude
            // type that is NOT itself shadowed but references a shadowed prelude
            // type in its fields/methods (#2258): argparse's `ArgumentParser` builds
            // a `Namespace` and reads its internal `_vals`/`_present`/`_help`/`_lists`
            // fields, so when a user declares its own `Namespace` (common in a
            // generated AWS client) the kept parser's method bodies bound those
            // accesses to the user's unrelated type and failed at lowering with
            // `no field '_vals'`. Dropping such dependents alongside the shadowed
            // type keeps a program that collides with a prelude name compiling; an
            // empty `shadowed` set (no collision) leaves every other program
            // byte-for-byte unchanged.
            Some(n) => !user_names.contains(n) && !item_mentions_any(it, &shadowed),
            // A prelude helper with no type name of its own (a free
            // function) is kept unless it mentions a user-shadowed prelude
            // type (#689); `shadowed` empty → every program without such a
            // collision is byte-for-byte unchanged.
            None => !item_mentions_any(it, &shadowed),
        }
    }));
    // The library `@derive(Json)` codec (#1558) is injected only when a module
    // routes a `@derive(Json)` (its synthesized stubs reference the generators),
    // so a non-Json program never pays for it. A user type of the same name as
    // one of its interfaces still shadows it, like the rest of the prelude.
    if wants_json_derive {
        items.extend(
            json_derive_items()
                .into_iter()
                .filter(|it| match item_type_name(it) {
                    Some(n) => !user_names.contains(n),
                    None => true,
                }),
        );
    }
    items.extend(module.items.iter().cloned());
    Module {
        items,
        span: module.span,
    }
}

/// Recognize built-in container uses with optional-valued accessors, including
/// access inside an f-string field that is reparsed in later passes.
fn uses_implicit_optional_container(module: &Module) -> bool {
    let dbg = format!("{module:?}");
    dbg.contains("\"dict\"")
        || dbg.contains("Dict(")
        || dbg.contains("DictComp")
        || (dbg.contains("deque") && dbg.contains("maxlen"))
}

struct Parser {
    toks: Vec<Token>,
    pos: usize,
    errors: Vec<ParseError>,
    /// The original source, kept so a node can echo its exact spelling by span
    /// (power-assert, D-0054). Empty when the source was not supplied.
    src: String,
    /// Whether an `expr as T` cast (#1727) may be consumed at the current
    /// expression's top level. `true` normally; set `false` only while parsing
    /// the subject of a `with EXPR as NAME` / `case comptime … in ITER as BIND`
    /// head, where the trailing `as` binds a *name*, not a type, and is consumed
    /// by those parsers themselves. Reset to `true` on entry to every nested
    /// expression (`parse_expr`), so a parenthesized / call-argument cast inside
    /// such a head still parses — only the head's own top-level `as` is left for
    /// the binding. See [`Parser::parse_cast`].
    allow_as_cast: bool,
}

impl Parser {
    fn new(mut toks: Vec<Token>, src: &str) -> Parser {
        if toks.last().map(|t| &t.kind) != Some(&TokenKind::Eof) {
            let end = toks.last().map(|t| t.span.end).unwrap_or(0);
            toks.push(Token::new(TokenKind::Eof, Span::empty_at(end)));
        }
        Parser {
            toks,
            pos: 0,
            errors: Vec::new(),
            src: src.to_string(),
            allow_as_cast: true,
        }
    }

    /// The exact source text covered by `span`, or `""` when the source was not
    /// provided or the span is out of range.
    fn source_slice(&self, span: Span) -> &str {
        let (lo, hi) = (span.start as usize, span.end as usize);
        if lo <= hi
            && hi <= self.src.len()
            && self.src.is_char_boundary(lo)
            && self.src.is_char_boundary(hi)
        {
            &self.src[lo..hi]
        } else {
            ""
        }
    }

    // --- cursor ---

    fn peek(&self) -> &TokenKind {
        &self.toks[self.pos].kind
    }

    fn peek2(&self) -> &TokenKind {
        self.toks
            .get(self.pos + 1)
            .map(|t| &t.kind)
            .unwrap_or(&TokenKind::Eof)
    }

    fn peek_span(&self) -> Span {
        self.toks[self.pos].span
    }

    fn prev_end(&self) -> u32 {
        if self.pos == 0 {
            0
        } else {
            self.toks[self.pos - 1].span.end
        }
    }

    fn at_eof(&self) -> bool {
        matches!(self.peek(), TokenKind::Eof)
    }

    fn bump(&mut self) -> Token {
        let t = self.toks[self.pos].clone();
        if !self.at_eof() {
            self.pos += 1;
        }
        t
    }

    fn is(&self, k: &TokenKind) -> bool {
        self.peek() == k
    }

    fn is_kw(&self, kw: Keyword) -> bool {
        matches!(self.peek(), TokenKind::Keyword(k) if *k == kw)
    }

    fn eat(&mut self, k: &TokenKind) -> bool {
        if self.is(k) {
            self.bump();
            true
        } else {
            false
        }
    }

    fn eat_kw(&mut self, kw: Keyword) -> bool {
        if self.is_kw(kw) {
            self.bump();
            true
        } else {
            false
        }
    }

    fn expect(&mut self, k: &TokenKind, what: &str) {
        if !self.eat(k) {
            self.error_here(ErrorCode::ZAP2001, format!("expected {what}"));
        }
    }

    fn expect_kw(&mut self, kw: Keyword, what: &str) {
        if !self.eat_kw(kw) {
            self.error_here(ErrorCode::ZAP2001, format!("expected {what}"));
        }
    }

    /// The token `k` positions ahead of the cursor (`0` = current), for bounded
    /// lookahead; `Eof` past the end.
    fn peek_nth(&self, k: usize) -> &TokenKind {
        self.toks
            .get(self.pos + k)
            .map(|t| &t.kind)
            .unwrap_or(&TokenKind::Eof)
    }

    /// True when the current token is the identifier `word`. The soft
    /// (contextual) keywords `scope`/`select`/`match`/`case` (#1405/#1411, epic
    /// #1413) are lexed as ordinary identifiers; this recognizes one in its
    /// statement/clause slot, where the parser treats it as a keyword.
    fn is_soft_kw(&self, word: &str) -> bool {
        matches!(self.peek(), TokenKind::Ident(n) if n == word)
    }

    /// Consume a soft keyword the caller has confirmed is in its slot (via
    /// [`is_soft_kw`] or a slot predicate). Mirrors [`expect_kw`] diagnostics.
    fn expect_soft_kw(&mut self, word: &str) {
        if self.is_soft_kw(word) {
            self.bump();
        } else {
            self.error_here(ErrorCode::ZAP2001, format!("expected '{word}'"));
        }
    }

    fn error_here(&mut self, code: ErrorCode, message: impl Into<String>) {
        self.errors.push(ParseError {
            code,
            message: message.into(),
            span: self.peek_span(),
        });
    }

    /// Record an error at an explicit span (e.g. the offending value's span,
    /// which may already have been consumed).
    fn error_at(&mut self, span: Span, code: ErrorCode, message: impl Into<String>) {
        self.errors.push(ParseError {
            code,
            message: message.into(),
            span,
        });
    }

    fn span_from(&self, start: u32) -> Span {
        Span::new(start, self.prev_end())
    }

    fn ident_opt(&mut self) -> Option<(String, Span)> {
        if let TokenKind::Ident(name) = self.peek() {
            let name = name.clone();
            let span = self.peek_span();
            self.bump();
            Some((name, span))
        } else {
            None
        }
    }

    fn ident(&mut self, what: &str) -> String {
        match self.ident_opt() {
            Some((name, _)) => name,
            None => {
                self.error_here(ErrorCode::ZAP2001, format!("expected {what}"));
                "<error>".to_string()
            }
        }
    }

    /// A member name in a `.name` position or an `Enum.Variant` pattern path.
    /// Accepts an ordinary identifier, plus the `None` keyword — `None` doubles
    /// as the conventional empty-variant name of `Optional[T]` and similar sum
    /// types (I#154 Fork O), so `opt.None` / `case Optional.None:` must read it as
    /// a member rather than the null literal.
    fn member_name(&mut self, what: &str) -> String {
        if let TokenKind::Keyword(k) = self.peek() {
            // After a `.`, a member name is unambiguous, so ANY keyword is
            // accepted as the member/method name (#1782: `os.close`, where
            // `close` is the channel-close keyword and would otherwise fail to
            // parse). This generalises the earlier narrow allowance for `None`
            // and the built-in nominal type names (#1237: `ContextVar.set`). It
            // is scoped to the `.name` postfix / qualified-pattern positions, the
            // only callers of `member_name`; a bare keyword elsewhere is still a
            // keyword. See docs/GRAMMAR.ebnf (member-name production).
            let name = k.as_str().to_string();
            self.bump();
            name
        } else {
            self.ident(what)
        }
    }

    fn skip_newlines(&mut self) {
        while self.is(&TokenKind::Newline) {
            self.bump();
        }
    }

    // --- module / items ---

    fn parse_module(&mut self) -> Module {
        let start = self.peek_span().start;
        let mut items = Vec::new();
        self.skip_newlines();
        while !self.at_eof() {
            let before = self.pos;
            self.parse_top_level(&mut items);
            self.skip_newlines();
            if self.pos == before {
                // No progress: skip a token to avoid an infinite loop.
                self.error_here(ErrorCode::ZAP2002, "unexpected token at top level");
                self.bump();
                self.skip_newlines();
            }
        }
        Module {
            items,
            span: self.span_from(start),
        }
    }

    fn parse_top_level(&mut self, items: &mut Vec<Item>) {
        let decos = self.parse_decorators();
        match self.peek() {
            TokenKind::Keyword(Keyword::Def) => {
                items.push(Item::Function(self.parse_function(decos, false)))
            }
            TokenKind::Keyword(Keyword::Struct) => {
                items.push(Item::Struct(self.parse_struct(decos, false)))
            }
            // Contextual `value struct` modifier (D-0051): `value` is an
            // identifier, not a keyword, so only treat it as the value-type
            // modifier when it immediately precedes `struct`.
            TokenKind::Ident(n)
                if n == "value" && matches!(self.peek2(), TokenKind::Keyword(Keyword::Struct)) =>
            {
                self.bump(); // consume `value`
                items.push(Item::Struct(self.parse_struct(decos, true)))
            }
            TokenKind::Keyword(Keyword::Enum) => items.push(Item::Enum(self.parse_enum(decos))),
            // Transparent type alias `type Name = <type>` (#606, D-0105). `type`
            // is a SOFT keyword: it is not reserved today, so it is treated as
            // the alias introducer only at item start and only when immediately
            // followed by an identifier (the alias name). `type ident ident` is
            // not a valid statement, so this never shadows an existing use of
            // `type` as a plain identifier (`type = 5`, `type(x)`, `type.foo`).
            TokenKind::Ident(n) if n == "type" && matches!(self.peek2(), TokenKind::Ident(_)) => {
                if !decos.is_empty() {
                    self.error_here(ErrorCode::ZAP2003, "decorators must precede a declaration");
                }
                items.push(Item::TypeAlias(self.parse_type_alias()))
            }
            TokenKind::Keyword(Keyword::Interface) => {
                items.push(Item::Interface(self.parse_interface()))
            }
            TokenKind::Keyword(Keyword::Annotation) => {
                items.push(Item::Annotation(self.parse_annotation()))
            }
            TokenKind::Keyword(Keyword::Decorator) => {
                items.push(Item::Decorator(self.parse_decorator_def()))
            }
            TokenKind::Keyword(Keyword::Import) => {
                // Multi-import and grouped forms (D-0052) desugar to one
                // `Item::Import` per listed module, so each resolves exactly
                // like a standalone `import`.
                items.extend(self.parse_import().into_iter().map(Item::Import))
            }
            // `when` is a soft keyword (#1412): the conditional-compilation item
            // only when item-leading and followed by its `target.` predicate;
            // an ordinary identifier otherwise (it then falls to the `_` arm's
            // statement parser).
            TokenKind::Ident(n) if n == "when" && self.at_when_pred() => {
                if !decos.is_empty() {
                    self.error_here(ErrorCode::ZAP2003, "decorators must precede a declaration");
                }
                items.push(Item::Cfg(self.parse_cfg_items()))
            }
            // `extern "c":` / `link:` FFI blocks (FFI-1 / #541, epic #539).
            // `extern` and `link` are contextual (soft) keywords: block
            // introducers only in this item-leading slot (confirmed by the
            // `:`/ABI-string + block marker), ordinary identifiers everywhere
            // else. Neither block takes decorators (like `when`).
            TokenKind::Ident(n) if n == "extern" && self.at_extern_block() => {
                if !decos.is_empty() {
                    self.error_here(ErrorCode::ZAP2003, "decorators must precede a declaration");
                }
                items.push(Item::Extern(self.parse_extern_block()))
            }
            TokenKind::Ident(n) if n == "link" && self.at_link_block() => {
                if !decos.is_empty() {
                    self.error_here(ErrorCode::ZAP2003, "decorators must precede a declaration");
                }
                items.push(Item::Link(self.parse_link_block()))
            }
            _ => {
                if !decos.is_empty() {
                    self.error_here(ErrorCode::ZAP2003, "decorators must precede a declaration");
                }
                let mut stmts = Vec::new();
                self.parse_line(&mut stmts);
                items.extend(stmts.into_iter().map(Item::Stmt));
            }
        }
    }

    fn parse_decorators(&mut self) -> Vec<Decorator> {
        let mut v = Vec::new();
        while self.is(&TokenKind::At) {
            let start = self.peek_span().start;
            self.bump();
            let name = self.decorator_name();
            let args = if self.eat(&TokenKind::LParen) {
                self.parse_args()
            } else {
                Vec::new()
            };
            self.expect(&TokenKind::Newline, "newline after decorator");
            v.push(Decorator {
                name,
                args,
                span: self.span_from(start),
            });
        }
        v
    }

    fn dotted_name(&mut self) -> String {
        let mut name = self.ident("name");
        while self.is(&TokenKind::Dot) {
            self.bump();
            name.push('.');
            name.push_str(&self.ident("name"));
        }
        name
    }

    /// A (possibly dotted) decorator name. Identical to [`Self::dotted_name`]
    /// except the leading segment may be the `range` keyword: the built-in
    /// `@range(...)` field decorator (D-0036) collides with the `range` keyword,
    /// so it would otherwise fail to parse. Only this one keyword is accepted as
    /// a decorator name; every other keyword stays reserved.
    fn decorator_name(&mut self) -> String {
        let mut name = if self.is_kw(Keyword::Range) {
            self.bump();
            "range".to_string()
        } else {
            self.ident("name")
        };
        while self.is(&TokenKind::Dot) {
            self.bump();
            name.push('.');
            name.push_str(&self.ident("name"));
        }
        name
    }

    fn parse_generics(&mut self) -> Vec<TypeParam> {
        let mut v = Vec::new();
        if self.eat(&TokenKind::LBracket) {
            if !self.is(&TokenKind::RBracket) {
                loop {
                    let start = self.peek_span().start;
                    let name = self.ident("type parameter");
                    // Optional interface bound (`[T: Ordered]`, D-0017/I#154 Fork
                    // B). Parsed and carried so the grammar round-trips; bound
                    // enforcement is deferred to a later slice.
                    let bound = if self.eat(&TokenKind::Colon) {
                        Some(self.parse_type())
                    } else {
                        None
                    };
                    v.push(TypeParam {
                        name,
                        bound,
                        span: self.span_from(start),
                    });
                    if !self.eat(&TokenKind::Comma) {
                        break;
                    }
                }
            }
            self.expect(&TokenKind::RBracket, "']'");
        }
        v
    }

    fn parse_function(&mut self, decorators: Vec<Decorator>, method: bool) -> Function {
        let start = self.peek_span().start;
        self.expect_kw(Keyword::Def, "'def'");
        let name = if method && self.eat_kw(Keyword::Set) {
            "set".to_string()
        } else {
            self.ident("function name")
        };
        let generics = self.parse_generics();
        self.expect(&TokenKind::LParen, "'('");
        let params = self.parse_params();
        self.expect(&TokenKind::RParen, "')'");
        let ret = if self.eat(&TokenKind::Arrow) {
            Some(self.parse_type())
        } else {
            None
        };
        let body = self.parse_block();
        Function {
            decorators,
            name,
            generics,
            params,
            ret,
            body,
            span: self.span_from(start),
        }
    }

    fn parse_params(&mut self) -> Vec<Param> {
        let mut params = Vec::new();
        if self.is(&TokenKind::RParen) {
            return params;
        }
        // A bare `*` separator makes every following parameter keyword-only
        // (I#496, Python semantics). Track whether we have passed it and how
        // many parameters followed, so a trailing `*` with nothing after it is
        // reported rather than silently accepted.
        let mut keyword_only = false;
        let mut star_span: Option<Span> = None;
        let mut params_after_star = 0usize;
        // A bare `/` separator makes every *preceding* parameter positional-only
        // (#602, mirror of the `*` rule). It may appear at most once and must come
        // before any `*`.
        let mut positional_only_seen = false;
        loop {
            if self.is(&TokenKind::Slash) {
                let span = self.peek_span();
                self.bump();
                if positional_only_seen {
                    self.error_at(
                        span,
                        ErrorCode::ZAP2019,
                        "a `/` positional-only separator may appear at most once in a parameter list",
                    );
                } else if keyword_only {
                    self.error_at(
                        span,
                        ErrorCode::ZAP2019,
                        "a `/` positional-only separator must appear before the `*` keyword-only separator",
                    );
                } else if params.is_empty() {
                    self.error_at(
                        span,
                        ErrorCode::ZAP2019,
                        "a `/` positional-only separator must follow at least one parameter",
                    );
                } else {
                    for p in &mut params {
                        p.positional_only = true;
                    }
                }
                positional_only_seen = true;
                // The separator may end the list (`/)` or `/,)`) or be followed by
                // `, <param>...`; those following params stay positional-or-keyword.
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
                if self.is(&TokenKind::RParen) {
                    break; // trailing comma after `/`
                }
                continue;
            }
            if self.is(&TokenKind::Star) {
                let span = self.peek_span();
                self.bump();
                if keyword_only {
                    self.error_at(
                        span,
                        ErrorCode::ZAP2018,
                        "a `*` keyword-only separator may appear at most once in a parameter list",
                    );
                }
                keyword_only = true;
                star_span = Some(span);
                // The separator must be followed by `, <param>...`; anything
                // else (`*)` or `*,)`) leaves nothing to make keyword-only.
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
                if self.is(&TokenKind::RParen) {
                    break; // trailing comma after `*`
                }
                continue;
            }
            let mut p = self.parse_param();
            p.keyword_only = keyword_only;
            if keyword_only {
                params_after_star += 1;
            }
            params.push(p);
            if !self.eat(&TokenKind::Comma) {
                break;
            }
            if self.is(&TokenKind::RParen) {
                break; // trailing comma
            }
        }
        if let Some(span) = star_span {
            if params_after_star == 0 {
                self.error_at(
                    span,
                    ErrorCode::ZAP2018,
                    "a `*` keyword-only separator must be followed by at least one parameter",
                );
            }
        }
        params
    }

    fn parse_param(&mut self) -> Param {
        let start = self.peek_span().start;
        // Inline parameter decorators/annotations (I#458, D-0089): `@Inject` in
        // `def f(@Inject Svc dep)`. Unlike item-level decorators these sit inline
        // with the type/name, so no trailing newline is consumed. A *declared*
        // annotation/decorator here is reflectable metadata; anything else is
        // rejected downstream (sema ZAP5032 / IR deferral).
        let decorators = self.parse_inline_param_decorators();
        // `self` receiver (untyped).
        if matches!(self.peek(), TokenKind::Ident(n) if n == "self") {
            self.bump();
            return Param {
                decorators,
                ty: None,
                name: "self".to_string(),
                default: None,
                variadic: false,
                kwargs: false,
                keyword_only: false,
                positional_only: false,
                span: self.span_from(start),
            };
        }
        let ty = Some(self.parse_type());
        // A `TYPE... name` variadic (D-0038) collects extra *positional*
        // arguments; a `TYPE **name` keyword-collector (#601) collects extra
        // *keyword* arguments into a `dict[str, TYPE]`. The two markers are
        // mutually exclusive on one parameter.
        let variadic = self.eat(&TokenKind::Ellipsis);
        let kwargs = !variadic && self.eat(&TokenKind::StarStar);
        let name = self.ident("parameter name");
        let default = if self.eat(&TokenKind::Assign) {
            Some(self.parse_expr())
        } else {
            None
        };
        Param {
            decorators,
            ty,
            name,
            default,
            variadic,
            kwargs,
            keyword_only: false,
            positional_only: false,
            span: self.span_from(start),
        }
    }

    /// Parse zero or more inline parameter decorators `@name(args)` (I#458). No
    /// trailing newline is consumed — the decorators immediately precede the
    /// parameter's type.
    fn parse_inline_param_decorators(&mut self) -> Vec<Decorator> {
        let mut v = Vec::new();
        while self.is(&TokenKind::At) {
            let start = self.peek_span().start;
            self.bump();
            let name = self.decorator_name();
            let args = if self.eat(&TokenKind::LParen) {
                self.parse_args()
            } else {
                Vec::new()
            };
            v.push(Decorator {
                name,
                args,
                span: self.span_from(start),
            });
        }
        v
    }

    /// Parse a transparent type alias (#606, D-0105):
    /// `type IDENT [ generics ] "=" type`. The leading `type` soft keyword has
    /// already been confirmed (but not consumed) by the caller.
    fn parse_type_alias(&mut self) -> TypeAliasDef {
        let start = self.peek_span().start;
        self.bump(); // consume the `type` soft keyword
        let name = self.ident("type alias name");
        let generics = self.parse_generics();
        self.expect(&TokenKind::Assign, "'=' in type alias");
        let target = self.parse_type();
        // A type alias is a single-line declaration; terminate on the newline.
        if !self.at_eof() {
            self.expect(&TokenKind::Newline, "newline after type alias");
        }
        TypeAliasDef {
            name,
            generics,
            target,
            span: self.span_from(start),
        }
    }

    // --- C FFI: `extern`/`link` blocks (FFI-1 / #541, epic #539) ---

    /// `extern` opens a foreign-function block iff it is item-leading and
    /// followed by either an ABI string literal then `:` (`extern "c":`), or a
    /// bare `:` (`extern:`, a missing-ABI form we still recognize so it gets a
    /// precise diagnostic). Pure lookahead: `extern "<str>"` and `extern :` are
    /// never a valid identifier use of `extern`, so recognizing them steals no
    /// existing meaning — `extern = v`, `extern(x)`, `extern.attr`, a bare
    /// `extern`, a named arg `f(extern=1)` and a field `str extern` all stay
    /// identifier uses.
    fn at_extern_block(&self) -> bool {
        if !self.is_soft_kw("extern") {
            return false;
        }
        match self.peek_nth(1) {
            TokenKind::Colon => true,
            TokenKind::Str { .. } => matches!(self.peek_nth(2), TokenKind::Colon),
            _ => false,
        }
    }

    /// `link` opens a linkage block iff it is item-leading and immediately
    /// followed by `:`. Pure lookahead, mirroring `select`/`do`: no identifier
    /// use of `link` is statement-leading and `:`-terminated, so `link = v`,
    /// `link(x)`, `link.attr` and a bare `link` keep their identifier meaning.
    fn at_link_block(&self) -> bool {
        self.is_soft_kw("link") && matches!(self.peek_nth(1), TokenKind::Colon)
    }

    /// Parse an `extern "<abi>":` block (FFI-1 / #541). The leading `extern`
    /// soft keyword has been confirmed (but not consumed) by [`at_extern_block`].
    /// Only the `"c"` ABI is accepted; any other string, or a missing/non-string
    /// ABI, is diagnosed (`ZAP2022`) while still recording what was written so
    /// the source round-trips. Members are bodyless `def` declarations; a `def`
    /// with a body is rejected (`ZAP2023`); an empty block is rejected
    /// (`ZAP2025`).
    fn parse_extern_block(&mut self) -> ExternBlock {
        let start = self.peek_span().start;
        self.expect_soft_kw("extern");
        let (abi, abi_span) = if let TokenKind::Str { value, .. } = self.peek() {
            let span = self.peek_span();
            let value = value.clone();
            self.bump();
            (value, span)
        } else {
            // Missing (or non-string) ABI: anchor the diagnostic at the `:`/
            // offending token and carry an empty ABI.
            let span = self.peek_span();
            self.error_at(
                span,
                ErrorCode::ZAP2022,
                "an `extern` block requires an ABI string literal (only \"c\" is supported)",
            );
            (String::new(), span)
        };
        if !abi.is_empty() && abi != "c" {
            self.error_at(
                abi_span,
                ErrorCode::ZAP2022,
                format!("unsupported extern ABI {abi:?}; only \"c\" is supported"),
            );
        }
        self.expect(&TokenKind::Colon, "':'");
        self.expect(&TokenKind::Newline, "newline");
        let mut funcs = Vec::new();
        if self.eat(&TokenKind::Indent) {
            self.skip_newlines();
            while !self.is(&TokenKind::Dedent) && !self.at_eof() {
                let before = self.pos;
                if self.is_kw(Keyword::Def) {
                    funcs.push(self.parse_extern_fn());
                } else {
                    self.error_here(
                        ErrorCode::ZAP2008,
                        "an `extern` block may only contain bodyless `def` declarations",
                    );
                    self.bump();
                }
                self.skip_newlines();
                if self.pos == before {
                    self.bump();
                }
            }
            self.expect(&TokenKind::Dedent, "end of block");
        }
        let span = self.span_from(start);
        if funcs.is_empty() {
            self.error_at(
                span,
                ErrorCode::ZAP2025,
                "an `extern` block must declare at least one `def`",
            );
        }
        ExternBlock {
            abi,
            abi_span,
            funcs,
            span,
        }
    }

    /// Parse one bodyless foreign-function declaration inside an `extern` block
    /// (FFI-1 / #541): `def NAME(params) [ -> ret ]` with no body. Reuses the
    /// ordinary type-first [`Self::parse_params`] grammar. A trailing `:` (a
    /// body block) is rejected with `ZAP2023` and skipped for recovery.
    fn parse_extern_fn(&mut self) -> ExternFn {
        let start = self.peek_span().start;
        self.expect_kw(Keyword::Def, "'def'");
        let name = self.ident("function name");
        self.expect(&TokenKind::LParen, "'('");
        let params = self.parse_params();
        self.expect(&TokenKind::RParen, "')'");
        let ret = if self.eat(&TokenKind::Arrow) {
            Some(self.parse_type())
        } else {
            None
        };
        if self.is(&TokenKind::Colon) {
            self.error_here(
                ErrorCode::ZAP2023,
                "an `extern` function declaration must not have a body",
            );
            // Recover: consume and discard the stray block.
            let _ = self.parse_block();
        } else if !self.at_eof() && !self.is(&TokenKind::Dedent) {
            self.expect(&TokenKind::Newline, "newline after extern declaration");
        }
        ExternFn {
            name,
            params,
            ret,
            span: self.span_from(start),
        }
    }

    /// Parse a `link:` block of linkage directives (FFI-1 / #541). The leading
    /// `link` soft keyword has been confirmed by [`at_link_block`]. Each member
    /// is `system`/`static`/`source` (contextual keywords, local to this block)
    /// followed by a string argument; an unknown directive keyword or a
    /// non-string argument is diagnosed (`ZAP2024`), and an empty block is
    /// rejected (`ZAP2025`).
    fn parse_link_block(&mut self) -> LinkBlock {
        let start = self.peek_span().start;
        self.expect_soft_kw("link");
        self.expect(&TokenKind::Colon, "':'");
        self.expect(&TokenKind::Newline, "newline");
        let mut items = Vec::new();
        if self.eat(&TokenKind::Indent) {
            self.skip_newlines();
            while !self.is(&TokenKind::Dedent) && !self.at_eof() {
                let before = self.pos;
                let item_start = self.peek_span().start;
                // Optional target guard `when target.os == .linux:` / `when
                // target.arch == .x86_64:` (FFI-7a / #2322). Reuses the D-0079
                // conditional-compilation predicate surface, restricted to
                // os/arch (a `target.has(...)` feature guard is rejected here —
                // link directives gate on os/arch only).
                let cond = if self.is_soft_kw("when") {
                    self.bump(); // the `when`
                    let pred = self.parse_cfg_predicate();
                    self.expect(&TokenKind::Colon, "':' after a link `when` guard");
                    match pred {
                        CfgPredicate::HasFeature(_) => {
                            self.error_at(
                                self.span_from(item_start),
                                ErrorCode::ZAP2024,
                                "a link `when` guard tests `target.os` or `target.arch` only",
                            );
                            None
                        }
                        other => Some(other),
                    }
                } else {
                    None
                };
                let kind = match self.peek() {
                    TokenKind::Ident(n) if n == "system" => Some(LinkKind::System),
                    TokenKind::Ident(n) if n == "static" => Some(LinkKind::Static),
                    TokenKind::Ident(n) if n == "source" => Some(LinkKind::Source),
                    TokenKind::Ident(n) if n == "pkg_config" => Some(LinkKind::PkgConfig),
                    TokenKind::Ident(n) if n == "cflags_from_pkg_config" => {
                        Some(LinkKind::CflagsFromPkgConfig)
                    }
                    _ => None,
                };
                match kind {
                    Some(kind) => {
                        self.bump(); // the directive keyword
                        let value = if let TokenKind::Str { value, .. } = self.peek() {
                            let v = value.clone();
                            self.bump();
                            v
                        } else {
                            self.error_here(
                                ErrorCode::ZAP2024,
                                format!("`{}` requires a string argument", kind.as_str()),
                            );
                            String::new()
                        };
                        if !self.at_eof() && !self.is(&TokenKind::Dedent) {
                            self.expect(&TokenKind::Newline, "newline after link directive");
                        }
                        items.push(LinkItem {
                            kind,
                            value,
                            cond,
                            span: self.span_from(item_start),
                        });
                    }
                    None => {
                        self.error_here(
                            ErrorCode::ZAP2024,
                            "a `link` directive must be `system`, `static`, `source`, \
                             `pkg_config`, or `cflags_from_pkg_config`",
                        );
                        self.bump();
                    }
                }
                self.skip_newlines();
                if self.pos == before {
                    self.bump();
                }
            }
            self.expect(&TokenKind::Dedent, "end of block");
        }
        let span = self.span_from(start);
        if items.is_empty() {
            self.error_at(
                span,
                ErrorCode::ZAP2025,
                "a `link` block must declare at least one directive",
            );
        }
        LinkBlock { items, span }
    }

    fn parse_struct(&mut self, decorators: Vec<Decorator>, is_value: bool) -> StructDef {
        let start = self.peek_span().start;
        self.expect_kw(Keyword::Struct, "'struct'");
        let name = self.ident("struct name");
        let generics = self.parse_generics();
        let (fields, methods) = self.parse_struct_body();
        StructDef {
            decorators,
            name,
            generics,
            fields,
            methods,
            is_value,
            is_prelude: false,
            span: self.span_from(start),
        }
    }

    fn parse_struct_body(&mut self) -> (Vec<Field>, Vec<Function>) {
        let mut fields = Vec::new();
        let mut methods = Vec::new();
        self.expect(&TokenKind::Colon, "':'");
        self.expect(&TokenKind::Newline, "newline");
        self.expect(&TokenKind::Indent, "indented block");
        while !self.is(&TokenKind::Dedent) && !self.at_eof() {
            let before = self.pos;
            // A bare `pass` is the explicit spelling of an empty struct body
            // (#591), mirroring the empty-enum case; it declares no field.
            if matches!(self.peek(), TokenKind::Ident(name) if name == "pass")
                && matches!(
                    self.peek2(),
                    TokenKind::Newline | TokenKind::Dedent | TokenKind::Eof
                )
            {
                self.bump();
                self.expect(&TokenKind::Newline, "newline after 'pass'");
                continue;
            }
            let decos = self.parse_decorators();
            if self.is_kw(Keyword::Def) {
                methods.push(self.parse_function(decos, true));
            } else {
                let fstart = self.peek_span().start;
                let ty = self.parse_type();
                let fname = self.ident("field name");
                // C-style bitfield width (I#173, D-0068): `type IDENT : N`. The
                // colon never introduces a block on a field line (fields are
                // single-line), so it is unambiguously a bit-width annotation.
                let bits = if self.eat(&TokenKind::Colon) {
                    self.parse_bit_width()
                } else {
                    None
                };
                let default = if self.eat(&TokenKind::Assign) {
                    Some(self.parse_expr())
                } else {
                    None
                };
                self.expect(&TokenKind::Newline, "newline after field");
                fields.push(Field {
                    decorators: decos,
                    ty,
                    name: fname,
                    bits,
                    default,
                    span: self.span_from(fstart),
                });
            }
            if self.pos == before {
                self.error_here(ErrorCode::ZAP2004, "unexpected token in struct body");
                self.bump();
            }
        }
        self.expect(&TokenKind::Dedent, "end of block");
        (fields, methods)
    }

    /// Parse the bit width after a field's `:` (C-style bitfield, I#173). The
    /// width is a plain decimal integer literal; the fit-to-type and 1..=64
    /// range checks are sema's (D-0068), so this only rejects a non-decimal or
    /// out-of-`u32` literal.
    fn parse_bit_width(&mut self) -> Option<u32> {
        if let TokenKind::Int(s) = self.peek().clone() {
            self.bump();
            match s.replace('_', "").parse::<u32>() {
                Ok(n) => Some(n),
                Err(_) => {
                    self.error_here(
                        ErrorCode::ZAP2005,
                        "bitfield width must be a decimal integer",
                    );
                    None
                }
            }
        } else {
            self.error_here(
                ErrorCode::ZAP2006,
                "expected a bitfield width (an integer) after ':'",
            );
            None
        }
    }

    fn parse_enum(&mut self, decorators: Vec<Decorator>) -> EnumDef {
        let start = self.peek_span().start;
        self.expect_kw(Keyword::Enum, "'enum'");
        let name = self.ident("enum name");
        let generics = self.parse_generics();
        self.expect(&TokenKind::Colon, "':'");
        self.expect(&TokenKind::Newline, "newline");
        self.expect(&TokenKind::Indent, "indented block");
        let mut variants = Vec::new();
        let mut methods = Vec::new();
        while !self.is(&TokenKind::Dedent) && !self.at_eof() {
            let before = self.pos;
            // A pass-only body is the explicit spelling of an empty enum.
            if matches!(self.peek(), TokenKind::Ident(name) if name == "pass") {
                self.bump();
                self.expect(&TokenKind::Newline, "newline after 'pass'");
                continue;
            }
            // Methods on the enum (D-0046): a `def` (possibly decorated) in the
            // body, parsed exactly like a struct method.
            let decos = self.parse_decorators();
            if self.is_kw(Keyword::Def) {
                methods.push(self.parse_function(decos, true));
                if self.pos == before {
                    self.bump();
                }
                continue;
            }
            let vstart = self.peek_span().start;
            // `None` is a keyword (the null literal) but is also the conventional
            // empty-variant name for `Optional[T]` and similar sum types (I#154
            // Fork O); accept it here as a variant name.
            let vname = if self.is_kw(Keyword::None) {
                self.bump();
                "None".to_string()
            } else {
                self.ident("variant name")
            };
            // A data-carrying variant: `Circle(f64 r, f64 g, ...)` (D-0046).
            // Type-first named payload fields in parentheses.
            let mut fields = Vec::new();
            let mut value = None;
            if self.eat(&TokenKind::LParen) {
                if !self.is(&TokenKind::RParen) {
                    loop {
                        let fstart = self.peek_span().start;
                        let fty = self.parse_type();
                        let fname = self.ident("payload field name");
                        fields.push(VariantField {
                            ty: fty,
                            name: fname,
                            span: self.span_from(fstart),
                        });
                        if !self.eat(&TokenKind::Comma) {
                            break;
                        }
                    }
                }
                self.expect(&TokenKind::RParen, "')'");
            } else if self.eat(&TokenKind::Assign) {
                // A tier-1 constant with an explicit discriminant (`GREEN = 10`).
                value = Some(self.parse_expr());
            }
            self.expect(&TokenKind::Newline, "newline after variant");
            variants.push(EnumVariant {
                name: vname,
                value,
                fields,
                span: self.span_from(vstart),
            });
            if self.pos == before {
                self.bump();
            }
        }
        self.expect(&TokenKind::Dedent, "end of block");
        EnumDef {
            decorators,
            name,
            generics,
            variants,
            methods,
            span: self.span_from(start),
        }
    }

    fn parse_interface(&mut self) -> InterfaceDef {
        let start = self.peek_span().start;
        self.expect_kw(Keyword::Interface, "'interface'");
        let name = self.ident("interface name");
        let generics = self.parse_generics();
        self.expect(&TokenKind::Colon, "':'");
        // Optional refined-supertype list (D-0139/#806):
        // `interface Hashable: Equatable` or `interface X: A, B`. The `:` already
        // introduces the body block, so the supertype list is whatever types sit
        // between that `:` and the end-of-header NEWLINE; an immediate NEWLINE
        // (`interface Equatable:`) means no supertypes. This is unambiguous because
        // the body is INDENT-delimited, not `:`-delimited.
        let mut supertypes = Vec::new();
        if !self.is(&TokenKind::Newline) {
            supertypes.push(self.parse_type());
            while self.eat(&TokenKind::Comma) {
                supertypes.push(self.parse_type());
            }
        }
        self.expect(&TokenKind::Newline, "newline");
        self.expect(&TokenKind::Indent, "indented block");
        let mut methods = Vec::new();
        let mut assoc_types = Vec::new();
        while !self.is(&TokenKind::Dedent) && !self.at_eof() {
            let before = self.pos;
            // An associated-type declaration `type Name` (#1207). `type` is a
            // soft keyword (the alias form `type X = …` at module scope is an
            // `Ident("type")` followed by a name); here, inside an interface
            // body, a bare `type Name` declares an associated/output type the
            // conformer binds structurally.
            if matches!(self.peek(), TokenKind::Ident(n) if n == "type")
                && matches!(self.peek2(), TokenKind::Ident(_))
            {
                let tstart = self.peek_span().start;
                self.bump(); // `type`
                let aname = self.ident("associated type name");
                self.expect(&TokenKind::Newline, "newline after associated type");
                assoc_types.push(AssocType {
                    name: aname,
                    span: self.span_from(tstart),
                });
                continue;
            }
            let mstart = self.peek_span().start;
            self.expect_kw(Keyword::Def, "'def'");
            let mname = if self.eat_kw(Keyword::Set) {
                "set".to_string()
            } else {
                self.ident("method name")
            };
            self.expect(&TokenKind::LParen, "'('");
            let params = self.parse_params();
            self.expect(&TokenKind::RParen, "')'");
            let ret = if self.eat(&TokenKind::Arrow) {
                Some(self.parse_type())
            } else {
                None
            };
            self.expect(&TokenKind::Newline, "newline after method signature");
            methods.push(MethodSig {
                name: mname,
                params,
                ret,
                span: self.span_from(mstart),
            });
            if self.pos == before {
                self.bump();
            }
        }
        self.expect(&TokenKind::Dedent, "end of block");
        InterfaceDef {
            name,
            generics,
            assoc_types,
            supertypes,
            methods,
            span: self.span_from(start),
        }
    }

    fn parse_annotation(&mut self) -> AnnotationDef {
        let start = self.peek_span().start;
        self.expect_kw(Keyword::Annotation, "'annotation'");
        let name = self.ident("annotation name");
        let (fields, _methods) = self.parse_struct_body();
        AnnotationDef {
            name,
            fields,
            span: self.span_from(start),
        }
    }

    fn parse_decorator_def(&mut self) -> DecoratorDef {
        let start = self.peek_span().start;
        self.expect_kw(Keyword::Decorator, "'decorator'");
        let name = self.ident("decorator name");
        let params = if self.eat(&TokenKind::LParen) {
            let ps = self.parse_params();
            self.expect(&TokenKind::RParen, "')'");
            ps
        } else {
            Vec::new()
        };
        // The body is either `pass` (a declared-only metadata decorator, D-0087)
        // or a sequence of `before`/`after`/`wrap` member hooks (D-0036). Unlike
        // a struct body these hooks take untyped macro bindings, so they are not
        // parsed as ordinary `def`s — see `parse_decorator_member`.
        let body_start = self.peek_span().start;
        self.expect(&TokenKind::Colon, "':'");
        self.expect(&TokenKind::Newline, "newline");
        self.expect(&TokenKind::Indent, "indented block");
        let mut members = Vec::new();
        while !self.is(&TokenKind::Dedent) && !self.at_eof() {
            let before = self.pos;
            // A bare `pass` is the explicit spelling of an empty (declared-only)
            // decorator body, mirroring the empty-struct case (#591).
            if matches!(self.peek(), TokenKind::Ident(n) if n == "pass")
                && matches!(
                    self.peek2(),
                    TokenKind::Newline | TokenKind::Dedent | TokenKind::Eof
                )
            {
                self.bump();
                self.expect(&TokenKind::Newline, "newline after 'pass'");
                continue;
            }
            if self.is_kw(Keyword::Def) {
                members.push(self.parse_decorator_member());
            } else {
                self.error_here(
                    ErrorCode::ZAP2008,
                    "expected a `before`/`after`/`wrap` hook (a `def`) or `pass` in a decorator body",
                );
                self.bump();
            }
            if self.pos == before {
                self.bump();
            }
        }
        self.expect(&TokenKind::Dedent, "end of block");
        DecoratorDef {
            name,
            params,
            members,
            body_span: self.span_from(body_start),
            span: self.span_from(start),
        }
    }

    /// Parse one `before`/`after`/`wrap` member hook of a behavioral decorator.
    /// The hook's parameters are untyped macro bindings (`ctx`, `result`,
    /// `call`), not type-first Zap parameters, so they are read as plain names.
    ///
    /// A hook whose body is a nested `def` (the `wrap(call)` → `def inner(...)`
    /// form, #653) is parsed into its structural shape: the inner signature and
    /// the trailing `return inner` are captured in [`DecoratorMember::wrap`] and
    /// the inner function's body in [`DecoratorMember::body`]. This is confined
    /// to the decorator-body parser — it is *not* a general nested-`def`
    /// language feature. The shape (single `*args` forwarder, `return inner`
    /// trailer) is validated during decorator expansion, not here.
    fn parse_decorator_member(&mut self) -> DecoratorMember {
        let start = self.peek_span().start;
        self.expect_kw(Keyword::Def, "'def'");
        let name = self.ident("decorator hook name");
        self.expect(&TokenKind::LParen, "'('");
        let mut params = Vec::new();
        if !self.is(&TokenKind::RParen) {
            loop {
                // Tolerate `*name` / `**name` so a `wrap` inner-forwarding shape
                // (`def inner(*args)`) still parses its parameter name.
                let _ = self.eat(&TokenKind::Star) || self.eat(&TokenKind::StarStar);
                params.push(self.ident("decorator hook parameter"));
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
                if self.is(&TokenKind::RParen) {
                    break;
                }
            }
        }
        self.expect(&TokenKind::RParen, "')'");
        self.expect(&TokenKind::Colon, "':'");
        self.expect(&TokenKind::Newline, "newline");
        self.expect(&TokenKind::Indent, "indented block");
        // A nested-`def` body is the `wrap(call)` form (#653): parse the inner
        // `def inner(...)` signature + body, then the `return inner` trailer.
        if self.is_kw(Keyword::Def) {
            let (wrap, body) = self.parse_wrap_body();
            self.expect(&TokenKind::Dedent, "end of block");
            return DecoratorMember {
                name,
                params,
                body: Some(body),
                wrap: Some(wrap),
                span: self.span_from(start),
            };
        }
        let body_start = self.peek_span().start;
        let mut stmts = Vec::new();
        while !self.is(&TokenKind::Dedent) && !self.at_eof() {
            let before = self.pos;
            self.parse_line(&mut stmts);
            if self.pos == before {
                self.error_here(
                    ErrorCode::ZAP2008,
                    "unexpected token in decorator hook body",
                );
                self.bump();
            }
        }
        self.expect(&TokenKind::Dedent, "end of block");
        DecoratorMember {
            name,
            params,
            body: Some(Block {
                stmts,
                span: self.span_from(body_start),
            }),
            wrap: None,
            span: self.span_from(start),
        }
    }

    /// Parse the body of a `wrap(call)` hook (#653): a nested
    /// `def inner(...):` with its own indented body, followed by the remaining
    /// statements of the `wrap` body (expected to be `return inner`). The
    /// opening `Indent` of the `wrap` body has already been consumed; the
    /// closing `Dedent` is left for the caller. Returns the structural
    /// [`WrapForm`] (inner signature + trailer) and the inner function's body.
    fn parse_wrap_body(&mut self) -> (WrapForm, Block) {
        let wrap_start = self.peek_span().start;
        self.expect_kw(Keyword::Def, "'def'");
        let inner_name = self.ident("nested `inner` function name");
        self.expect(&TokenKind::LParen, "'('");
        let mut inner_params = Vec::new();
        if !self.is(&TokenKind::RParen) {
            loop {
                let p_start = self.peek_span().start;
                let variadic = self.eat(&TokenKind::Star);
                let kwargs = !variadic && self.eat(&TokenKind::StarStar);
                let p_name = self.ident("`inner` parameter");
                inner_params.push(WrapParam {
                    name: p_name,
                    variadic,
                    kwargs,
                    span: self.span_from(p_start),
                });
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
                if self.is(&TokenKind::RParen) {
                    break;
                }
            }
        }
        self.expect(&TokenKind::RParen, "')'");
        let inner_body = self.parse_block();
        // The statements following the nested `def` in the `wrap` body — the
        // `return inner` trailer. Parsed as ordinary statements and validated
        // during expansion.
        let mut trailer = Vec::new();
        while !self.is(&TokenKind::Dedent) && !self.at_eof() {
            let before = self.pos;
            self.parse_line(&mut trailer);
            if self.pos == before {
                self.error_here(
                    ErrorCode::ZAP2008,
                    "unexpected token in `wrap` body after `def inner(...)`",
                );
                self.bump();
            }
        }
        (
            WrapForm {
                inner_name,
                inner_params,
                trailer,
                span: self.span_from(wrap_start),
            },
            inner_body,
        )
    }

    /// Parse an `import` statement. Returns one [`Import`] per imported module
    /// so the multi-import and grouped forms (D-0052) desugar to a flat list of
    /// single imports. Forms (D-0028 / D-0052):
    ///
    /// ```text
    /// import python "numpy" as np      # CPython interop (D-0012), single only
    /// import a                         # single logical module
    /// import a as b
    /// import a, b.c, d as e            # comma list
    /// import (a, b.c, d as e,)         # grouped; trailing comma allowed
    /// ```
    fn parse_import(&mut self) -> Vec<Import> {
        let start = self.peek_span().start;
        self.expect_kw(Keyword::Import, "'import'");
        // CPython interop (D-0012) is a single-module form only; the list and
        // grouped forms (D-0052) apply to logical-name modules.
        //
        // `python` is a soft keyword (#1412): it introduces the interop form
        // only here, immediately after `import` AND immediately followed by the
        // module string literal. Otherwise it is an ordinary identifier — so
        // `import python` / `import python as p` import a logical module named
        // `python` (handled by the module-list parser below).
        if self.is_soft_kw("python") && matches!(self.peek2(), TokenKind::Str { .. }) {
            self.bump(); // the `python` identifier, the interop-form keyword here
            let module = self.string_lit();
            let alias = if self.eat_kw(Keyword::As) {
                Some(self.ident("alias"))
            } else {
                None
            };
            self.expect(&TokenKind::Newline, "newline");
            return vec![Import::Python {
                module,
                alias,
                span: self.span_from(start),
            }];
        }
        // Logical-name module import(s). The grouped form `import (...)` allows
        // newlines inside the parens (lexer implicit continuation) and a single
        // trailing comma; the bare comma-list form does not.
        let grouped = self.eat(&TokenKind::LParen);
        let mut imports = Vec::new();
        loop {
            imports.push(self.parse_import_item());
            if !self.eat(&TokenKind::Comma) {
                break;
            }
            // A trailing comma is permitted only in the grouped form.
            if grouped && self.is(&TokenKind::RParen) {
                break;
            }
        }
        if grouped {
            self.expect(&TokenKind::RParen, "')'");
        }
        self.expect(&TokenKind::Newline, "newline");
        imports
    }

    /// Parse a single `import_item` — `dotted_name [ "as" IDENT ]` (D-0052).
    fn parse_import_item(&mut self) -> Import {
        let start = self.peek_span().start;
        let path = self.dotted_name();
        let alias = if self.eat_kw(Keyword::As) {
            Some(self.ident("alias"))
        } else {
            None
        };
        Import::Module {
            path,
            alias,
            span: self.span_from(start),
        }
    }

    fn string_lit(&mut self) -> String {
        if let TokenKind::Str { value, .. } = self.peek() {
            let v = value.clone();
            self.bump();
            v
        } else {
            self.error_here(ErrorCode::ZAP2007, "expected a string literal");
            String::new()
        }
    }

    // --- blocks & statements ---

    fn parse_block(&mut self) -> Block {
        let start = self.peek_span().start;
        self.expect(&TokenKind::Colon, "':'");
        self.expect(&TokenKind::Newline, "newline");
        self.expect(&TokenKind::Indent, "indented block");
        let mut stmts = Vec::new();
        while !self.is(&TokenKind::Dedent) && !self.at_eof() {
            let before = self.pos;
            self.parse_line(&mut stmts);
            if self.pos == before {
                self.error_here(ErrorCode::ZAP2008, "unexpected token in block");
                self.bump();
            }
        }
        self.expect(&TokenKind::Dedent, "end of block");
        Block {
            stmts,
            span: self.span_from(start),
        }
    }

    /// Parse one logical line into `out`: a compound statement, or one or more
    /// `;`-separated simple statements terminated by a newline.
    fn parse_line(&mut self, out: &mut Vec<Stmt>) {
        // `comptime for …:` is a compound statement (E2/E3 surface, #1297). A
        // bare `comptime <expr>` is a simple (expression) statement, handled by
        // the expression parser's prefix, so only the `for` form is special here.
        if self.is_kw(Keyword::Comptime) && matches!(self.peek2(), TokenKind::Keyword(Keyword::For))
        {
            out.push(self.parse_comptime_for());
            return;
        }
        // Contextual (soft) keyword statements (#1405/#1411, epic #1413):
        // `scope`, `select`, `match`. Each is a keyword only when
        // statement-leading in its slot (trailing `:` + indented block);
        // otherwise it falls through below as an ordinary identifier. Checked
        // before `is_compound_start` so the statement form wins in its slot.
        if let Some(stmt) = self.try_soft_keyword_stmt() {
            out.push(stmt);
            return;
        }
        if self.is_compound_start() {
            out.push(self.parse_compound());
            return;
        }
        loop {
            out.push(self.parse_simple_stmt());
            if self.eat(&TokenKind::Semicolon) {
                if self.is(&TokenKind::Newline) || self.is(&TokenKind::Dedent) || self.at_eof() {
                    break;
                }
                continue;
            }
            break;
        }
        if !self.eat(&TokenKind::Newline) && !self.at_eof() && !self.is(&TokenKind::Dedent) {
            self.error_here(ErrorCode::ZAP2009, "expected newline after statement");
        }
    }

    fn is_compound_start(&self) -> bool {
        // The soft keywords `match`, `scope`, `select` (Tier 1) and `do`,
        // `unsafe`, `when` (Tier 2, #1412) are lexed as identifiers, so they are
        // NOT listed here — [`try_soft_keyword_stmt`] dispatches them (it runs
        // before this in `parse_line`).
        matches!(
            self.peek(),
            TokenKind::Keyword(
                Keyword::If | Keyword::While | Keyword::For | Keyword::Try | Keyword::With
            )
        )
    }

    fn parse_compound(&mut self) -> Stmt {
        match self.peek() {
            TokenKind::Keyword(Keyword::If) => self.parse_if(),
            TokenKind::Keyword(Keyword::While) => self.parse_while(),
            TokenKind::Keyword(Keyword::For) => self.parse_for(),
            TokenKind::Keyword(Keyword::Try) => self.parse_try(),
            TokenKind::Keyword(Keyword::With) => self.parse_with(),
            _ => unreachable!("parse_compound called on non-compound token"),
        }
    }

    /// Contextual-keyword statement dispatch (epic #1413; Tier 1 #1405/#1411,
    /// Tier 2 #1412).
    ///
    /// `scope`, `select`, `match`, `do`, `unsafe`, `when` are soft keywords: a
    /// keyword only when statement-leading in their slot, an ordinary
    /// identifier otherwise. (`spawn` is also a soft keyword but a *simple*
    /// statement, dispatched in [`parse_simple_stmt`]; `python` is softened in
    /// [`parse_import`].) Called at statement start (before
    /// [`is_compound_start`]); returns the parsed statement when the slot marker
    /// is present, else `None` so the word falls through to the
    /// expression/declaration parser as a plain identifier (so `match(x)`,
    /// `x = select`, `scope.foo`, `do = 1`, a named arg `f(when=1)`, a field
    /// `str unsafe`, etc. all keep their identifier meaning).
    ///
    /// The disambiguating marker is always a trailing `:` + indented block:
    /// `select`/`do`/`unsafe` require the `:` immediately; `scope` allows one
    /// balanced `(...)` first; `when` requires its `target.` predicate; `match`
    /// backtracks over a trial scrutinee parse — the same rule CPython uses for
    /// its soft `match`: resolve to the statement iff a clean subject expression
    /// is followed by `:` NEWLINE INDENT, else identifier. `case` is never
    /// dispatched here; it is recognized only inside a `match`/`select` body
    /// (see [`parse_match`]/[`parse_select`]).
    fn try_soft_keyword_stmt(&mut self) -> Option<Stmt> {
        enum Soft {
            Scope,
            Select,
            Match,
            Do,
            Unsafe,
            When,
        }
        let which = match self.peek() {
            TokenKind::Ident(n) if n == "scope" => Soft::Scope,
            TokenKind::Ident(n) if n == "select" => Soft::Select,
            TokenKind::Ident(n) if n == "match" => Soft::Match,
            TokenKind::Ident(n) if n == "do" => Soft::Do,
            TokenKind::Ident(n) if n == "unsafe" => Soft::Unsafe,
            TokenKind::Ident(n) if n == "when" => Soft::When,
            _ => return None,
        };
        match which {
            Soft::Scope => self.at_scope_stmt().then(|| self.parse_scope()),
            Soft::Select => self.at_select_stmt().then(|| self.parse_select()),
            Soft::Match => self.at_match_stmt().then(|| self.parse_match()),
            Soft::Do => self.at_block_stmt("do").then(|| self.parse_do_while()),
            Soft::Unsafe => self.at_block_stmt("unsafe").then(|| self.parse_unsafe()),
            Soft::When => self
                .at_when_pred()
                .then(|| Stmt::Cfg(self.parse_cfg_stmt())),
        }
    }

    /// A soft block-leading keyword `word` (`do`, `unsafe`) opens its statement
    /// iff it is immediately followed by `:` NEWLINE INDENT; otherwise it is an
    /// identifier. Pure lookahead — as with `select`, no identifier use of the
    /// word is statement-leading and `:`-and-block terminated, so the marker
    /// admits no false positive.
    fn at_block_stmt(&self, word: &str) -> bool {
        self.is_soft_kw(word)
            && matches!(self.peek_nth(1), TokenKind::Colon)
            && matches!(self.peek_nth(2), TokenKind::Newline)
            && matches!(self.peek_nth(3), TokenKind::Indent)
    }

    /// `when` opens the conditional-compilation statement/item (#1412) iff it is
    /// followed by its `target .` predicate head; otherwise it is an identifier.
    /// Pure lookahead: a `when` predicate always begins with the contextual word
    /// `target` then `.` (see [`parse_cfg_predicate`]), so `when = v`,
    /// `when(x)`, `when.attr` and a bare `when` stay identifier uses, and a
    /// member access `when.target` (`.` before `target`) is never mistaken for
    /// the predicate.
    fn at_when_pred(&self) -> bool {
        self.is_soft_kw("when")
            && matches!(self.peek_nth(1), TokenKind::Ident(n) if n == "target")
            && matches!(self.peek_nth(2), TokenKind::Dot)
    }

    /// `select` opens the channel-select statement iff it is immediately
    /// followed by `:` NEWLINE INDENT; otherwise it is an identifier. Pure
    /// lookahead — no identifier use of `select` is statement-leading and ends
    /// in `:` + block, so the marker admits no false positive.
    fn at_select_stmt(&self) -> bool {
        self.is_soft_kw("select")
            && matches!(self.peek_nth(1), TokenKind::Colon)
            && matches!(self.peek_nth(2), TokenKind::Newline)
            && matches!(self.peek_nth(3), TokenKind::Indent)
    }

    /// `scope` opens the structured-concurrency statement iff it is followed by
    /// an optional balanced `(...)` option list and then `:` NEWLINE INDENT;
    /// otherwise an identifier. Lookahead only: it scans a balanced paren group
    /// (parens nest; brackets/braces and string tokens never contribute a bare
    /// `)`), then checks the block marker. As with `select`, no identifier use
    /// of `scope` is statement-leading and `:`-and-block terminated, so there
    /// is no false positive.
    fn at_scope_stmt(&self) -> bool {
        if !self.is_soft_kw("scope") {
            return false;
        }
        let mut k = 1;
        if matches!(self.peek_nth(1), TokenKind::LParen) {
            let mut depth = 0usize;
            loop {
                match self.peek_nth(k) {
                    TokenKind::LParen => depth += 1,
                    TokenKind::RParen => depth -= 1,
                    TokenKind::Eof => return false,
                    _ => {}
                }
                k += 1;
                if depth == 0 {
                    break; // closed the group we entered
                }
            }
        }
        matches!(self.peek_nth(k), TokenKind::Colon)
            && matches!(self.peek_nth(k + 1), TokenKind::Newline)
            && matches!(self.peek_nth(k + 2), TokenKind::Indent)
    }

    /// `match` opens the runtime match statement iff a clean scrutinee
    /// expression is followed by `:` NEWLINE INDENT; otherwise it is an
    /// identifier. Bounded backtracking trial parse (CPython's soft-`match`
    /// disambiguation): a bare `match`, `match(x)`, `match = v`, `match.attr`,
    /// `match[i]`, `match + 1` all leave the trial parse without the `:`+block
    /// marker (or make it error), so they stay identifier uses.
    fn at_match_stmt(&mut self) -> bool {
        if !self.is_soft_kw("match") {
            return false;
        }
        let cp = (self.pos, self.errors.len());
        self.bump(); // the `match` identifier, tentatively the keyword
        self.parse_expr(); // trial scrutinee
        let ok = self.errors.len() == cp.1
            && matches!(self.peek(), TokenKind::Colon)
            && matches!(self.peek_nth(1), TokenKind::Newline)
            && matches!(self.peek_nth(2), TokenKind::Indent);
        self.restore(cp);
        ok
    }

    // --- conditional compilation (`when target.*`, I#139 / D-0079) ---

    /// `when target.*` in item position: each arm's body is a block of items
    /// (imports, declarations, bare statements). The dead arms are parsed so
    /// they must be well-formed, but cfg resolution ([`crate::cfg`]) keeps only
    /// the matching arm before any later phase runs.
    fn parse_cfg_items(&mut self) -> CfgItemBlock {
        let start = self.peek_span().start;
        self.expect_soft_kw("when");
        let mut arms = Vec::new();
        let pred = self.parse_cfg_predicate();
        let body = self.parse_item_block();
        arms.push(CfgItemArm {
            predicate: pred,
            body,
            span: self.span_from(start),
        });
        while self.is_kw(Keyword::Elif) {
            let arm_start = self.peek_span().start;
            self.bump();
            let pred = self.parse_cfg_predicate();
            let body = self.parse_item_block();
            arms.push(CfgItemArm {
                predicate: pred,
                body,
                span: self.span_from(arm_start),
            });
        }
        let (else_body, else_span) = if self.is_kw(Keyword::Else) {
            let es = self.peek_span();
            self.bump();
            (Some(self.parse_item_block()), Some(es))
        } else {
            (None, None)
        };
        CfgItemBlock {
            arms,
            else_body,
            else_span,
            span: self.span_from(start),
        }
    }

    /// `when target.*` in statement position: each arm's body is an ordinary
    /// statement block, reusing [`Self::parse_block`].
    fn parse_cfg_stmt(&mut self) -> CfgStmtBlock {
        let start = self.peek_span().start;
        self.expect_soft_kw("when");
        let mut arms = Vec::new();
        let pred = self.parse_cfg_predicate();
        let body = self.parse_block();
        arms.push(CfgStmtArm {
            predicate: pred,
            body,
            span: self.span_from(start),
        });
        while self.is_kw(Keyword::Elif) {
            let arm_start = self.peek_span().start;
            self.bump();
            let pred = self.parse_cfg_predicate();
            let body = self.parse_block();
            arms.push(CfgStmtArm {
                predicate: pred,
                body,
                span: self.span_from(arm_start),
            });
        }
        let (else_body, else_span) = if self.is_kw(Keyword::Else) {
            let es = self.peek_span();
            self.bump();
            (Some(self.parse_block()), Some(es))
        } else {
            (None, None)
        };
        CfgStmtBlock {
            arms,
            else_body,
            else_span,
            span: self.span_from(start),
        }
    }

    /// `: NEWLINE INDENT { item } DEDENT` — the item-list counterpart of
    /// [`Self::parse_block`], used by item-position `when` arms.
    fn parse_item_block(&mut self) -> Vec<Item> {
        self.expect(&TokenKind::Colon, "':'");
        self.expect(&TokenKind::Newline, "newline");
        self.expect(&TokenKind::Indent, "indented block");
        let mut items = Vec::new();
        self.skip_newlines();
        while !self.is(&TokenKind::Dedent) && !self.at_eof() {
            let before = self.pos;
            self.parse_top_level(&mut items);
            self.skip_newlines();
            if self.pos == before {
                self.error_here(ErrorCode::ZAP2008, "unexpected token in `when` block");
                self.bump();
                self.skip_newlines();
            }
        }
        self.expect(&TokenKind::Dedent, "end of block");
        items
    }

    /// Parse one atomic `when`/`elif` target predicate (D-0079 §4), one of:
    /// `target.arch == .<arch>`, `target.os == .<os>`, `target.has(.<feature>)`.
    fn parse_cfg_predicate(&mut self) -> CfgPredicate {
        let start = self.peek_span().start;
        // `target`
        match self.ident_opt() {
            Some((name, _)) if name == "target" => {}
            _ => {
                self.error_here(
                    ErrorCode::ZAP2015,
                    "a `when` predicate must start with `target`",
                );
                return CfgPredicate::Arch(CfgArch::X86_64);
            }
        }
        self.expect(&TokenKind::Dot, "'.' after `target`");
        let field = self.ident("`arch`, `os`, or `has`");
        match field.as_str() {
            "arch" => {
                self.expect(&TokenKind::EqEq, "'==' after `target.arch`");
                let (val, span) = self.parse_dot_name();
                match crate::cfg::arch_from_str(&val) {
                    Some(a) => CfgPredicate::Arch(a),
                    None => {
                        self.error_at(
                            span,
                            ErrorCode::ZAP2016,
                            format!(
                                "unknown target arch `.{val}` (expected `.x86_64` or `.aarch64`)"
                            ),
                        );
                        CfgPredicate::Arch(CfgArch::X86_64)
                    }
                }
            }
            "os" => {
                self.expect(&TokenKind::EqEq, "'==' after `target.os`");
                let (val, span) = self.parse_dot_name();
                match crate::cfg::os_from_str(&val) {
                    Some(o) => CfgPredicate::Os(o),
                    None => {
                        self.error_at(
                            span,
                            ErrorCode::ZAP2016,
                            format!(
                                "unknown target os `.{val}` (expected `.linux`, `.windows`, or `.macos`)"
                            ),
                        );
                        CfgPredicate::Os(CfgOs::Linux)
                    }
                }
            }
            "has" => {
                self.expect(&TokenKind::LParen, "'(' after `target.has`");
                let (val, _) = self.parse_dot_name();
                self.expect(&TokenKind::RParen, "')' to close `target.has(...)`");
                CfgPredicate::HasFeature(val)
            }
            _ => {
                self.error_at(
                    self.span_from(start),
                    ErrorCode::ZAP2015,
                    "a `when` predicate tests `target.arch`, `target.os`, or `target.has(...)`",
                );
                CfgPredicate::Arch(CfgArch::X86_64)
            }
        }
    }

    /// Parse a leading-dot enum-style name `.ident` and return the identifier
    /// plus its span.
    fn parse_dot_name(&mut self) -> (String, Span) {
        let start = self.peek_span().start;
        self.expect(&TokenKind::Dot, "'.' before a target value");
        let name = self.ident("a target value name");
        (name, self.span_from(start))
    }

    /// `scope [ ( opts ) ]: BLOCK` (D-0044/D-0045). The optional parenthesized
    /// `opts` configure the failure policy / deadline (`on_error=`, `timeout=`);
    /// the block owns every `spawn` lexically inside it.
    fn parse_scope(&mut self) -> Stmt {
        let start = self.peek_span().start;
        self.expect_soft_kw("scope");
        let opts = if self.eat(&TokenKind::LParen) {
            self.parse_args()
        } else {
            Vec::new()
        };
        let body = self.parse_block();
        Stmt::Scope {
            opts,
            body,
            span: self.span_from(start),
        }
    }

    /// `unsafe: <suite>` (I#139, D-0200). A block that permits the operations
    /// which are unsafe to call directly (a `@target_feature` function). No
    /// options, no new scope — just a body whose statements may make such calls.
    fn parse_unsafe(&mut self) -> Stmt {
        let start = self.peek_span().start;
        self.expect_soft_kw("unsafe");
        let body = self.parse_block();
        Stmt::Unsafe {
            body,
            span: self.span_from(start),
        }
    }

    fn parse_if(&mut self) -> Stmt {
        let start = self.peek_span().start;
        let mut branches = Vec::new();
        self.expect_kw(Keyword::If, "'if'");
        let cond = self.parse_expr();
        let body = self.parse_block();
        branches.push((cond, body));
        while self.is_kw(Keyword::Elif) {
            self.bump();
            let c = self.parse_expr();
            let b = self.parse_block();
            branches.push((c, b));
        }
        let else_block = if self.eat_kw(Keyword::Else) {
            Some(self.parse_block())
        } else {
            None
        };
        Stmt::If {
            branches,
            else_block,
            span: self.span_from(start),
        }
    }

    fn parse_while(&mut self) -> Stmt {
        let start = self.peek_span().start;
        self.expect_kw(Keyword::While, "'while'");
        let cond = self.parse_expr();
        let body = self.parse_block();
        Stmt::While {
            cond,
            body,
            span: self.span_from(start),
        }
    }

    fn parse_do_while(&mut self) -> Stmt {
        let start = self.peek_span().start;
        self.expect_soft_kw("do");
        let body = self.parse_block();
        self.expect_kw(Keyword::While, "'while'");
        let cond = self.parse_expr();
        if !self.eat(&TokenKind::Newline) && !self.at_eof() && !self.is(&TokenKind::Dedent) {
            self.error_here(ErrorCode::ZAP2009, "expected newline after 'do'-'while'");
        }
        Stmt::DoWhile {
            body,
            cond,
            span: self.span_from(start),
        }
    }

    fn parse_for(&mut self) -> Stmt {
        let start = self.peek_span().start;
        self.expect_kw(Keyword::For, "'for'");
        let target = self.parse_target();
        self.expect_kw(Keyword::In, "'in'");
        let iter = self.parse_expr();
        let body = self.parse_block();
        Stmt::For {
            target,
            iter,
            body,
            span: self.span_from(start),
        }
    }

    /// `comptime for <target> in <iter>:` — the compile-time-unrolled loop
    /// (E2/E3 surface, #1297). Same shape as [`Self::parse_for`], behind the
    /// `comptime` keyword, producing the distinct [`Stmt::ComptimeFor`].
    fn parse_comptime_for(&mut self) -> Stmt {
        let start = self.peek_span().start;
        self.expect_kw(Keyword::Comptime, "'comptime'");
        self.expect_kw(Keyword::For, "'for'");
        let target = self.parse_target();
        self.expect_kw(Keyword::In, "'in'");
        let iter = self.parse_expr();
        let body = self.parse_block();
        Stmt::ComptimeFor {
            target,
            iter,
            body,
            span: self.span_from(start),
        }
    }

    /// A for-loop / assignment target: a postfix expression, or a tuple of them.
    /// Does not consume binary operators (notably `in`).
    fn parse_target(&mut self) -> Expr {
        let start = self.peek_span().start;
        let first = self.parse_postfix();
        if self.is(&TokenKind::Comma) {
            let mut elems = vec![first];
            while self.eat(&TokenKind::Comma) {
                if self.is_kw(Keyword::In) || self.is(&TokenKind::Assign) {
                    break;
                }
                elems.push(self.parse_postfix());
            }
            Expr::Tuple(elems, self.span_from(start))
        } else {
            first
        }
    }

    fn parse_match(&mut self) -> Stmt {
        let start = self.peek_span().start;
        self.expect_soft_kw("match");
        let scrutinee = self.parse_expr();
        self.expect(&TokenKind::Colon, "':'");
        self.expect(&TokenKind::Newline, "newline");
        self.expect(&TokenKind::Indent, "indented block");
        let mut arms = Vec::new();
        while self.is_soft_kw("case") {
            let astart = self.peek_span().start;
            self.bump();
            // `case comptime <v> in <iter> [as <bind>]:` — a comptime-generated
            // set of variant arms (#1374). Otherwise an ordinary pattern arm.
            let (pattern, guard) = if self.is_kw(Keyword::Comptime) {
                (self.parse_comptime_variants_pattern(astart), None)
            } else {
                let pattern = self.parse_pattern();
                let guard = if self.eat_kw(Keyword::If) {
                    Some(self.parse_expr())
                } else {
                    None
                };
                (pattern, guard)
            };
            let body = self.parse_block();
            arms.push(MatchArm {
                pattern,
                guard,
                body,
                span: self.span_from(astart),
            });
        }
        self.expect(&TokenKind::Dedent, "end of match block");
        Stmt::Match {
            scrutinee,
            arms,
            span: self.span_from(start),
        }
    }

    /// `comptime <loop_var> in <iter> [as <bind>]` — the comptime-generated
    /// variant-arm pattern (#1374), after the `case` keyword. `iter` is an
    /// ordinary expression (a comptime `reflect.type_info(T).variants`); `as`
    /// binds the per-variant payload handle. Parsing stops before the arm's
    /// block, which [`parse_match`] then reads.
    fn parse_comptime_variants_pattern(&mut self, start: u32) -> Pattern {
        self.expect_kw(Keyword::Comptime, "'comptime'");
        let loop_var = match self.ident_opt() {
            Some((name, _)) => name,
            None => {
                self.error_here(
                    ErrorCode::ZAP2014,
                    "expected a loop variable after `case comptime`",
                );
                "<error>".to_string()
            }
        };
        self.expect_kw(Keyword::In, "'in'");
        // The trailing `as BIND` here binds the comptime per-variant handle, not
        // a cast (#1727), so the subject's top-level `as` is left for us.
        let iter = self.parse_expr_nocast();
        let bind = if self.eat_kw(Keyword::As) {
            Some(self.pattern_capture_name())
        } else {
            None
        };
        Pattern::ComptimeVariants {
            loop_var,
            iter: Box::new(iter),
            bind,
            span: self.span_from(start),
        }
    }

    /// `select: { case <select_op> block | default block }` (D-0031). CSP
    /// channel multiplexing; `default` (a contextual word, not a keyword) is the
    /// non-blocking fall-through. The at-least-one-case / at-most-one-default
    /// rules are enforced in sema, so the parser stays permissive.
    fn parse_select(&mut self) -> Stmt {
        let start = self.peek_span().start;
        self.expect_soft_kw("select");
        self.expect(&TokenKind::Colon, "':'");
        self.expect(&TokenKind::Newline, "newline");
        self.expect(&TokenKind::Indent, "indented block");
        let mut cases = Vec::new();
        loop {
            let cstart = self.peek_span().start;
            if self.is_soft_kw("case") {
                self.bump();
                let op = self.parse_select_op();
                let body = self.parse_block();
                cases.push(SelectCase {
                    op,
                    body,
                    span: self.span_from(cstart),
                });
            } else if matches!(self.peek(), TokenKind::Ident(n) if n == "default") {
                self.bump();
                let body = self.parse_block();
                cases.push(SelectCase {
                    op: SelectOp::Default,
                    body,
                    span: self.span_from(cstart),
                });
            } else {
                break;
            }
        }
        self.expect(&TokenKind::Dedent, "end of select block");
        Stmt::Select {
            cases,
            span: self.span_from(start),
        }
    }

    /// Parse one `select_op` after `case` (D-0031):
    ///   IDENT "=" "<-" postfix            (receive, binds IDENT)
    ///   IDENT "," IDENT "=" "<-" postfix  (comma-ok receive)
    ///   postfix "<-" expr                 (send)
    ///
    /// A receive begins with an IDENT immediately followed by `=` or `,`;
    /// anything else is a send, whose channel operand may itself start with an
    /// identifier (`ch <- v`), so the one-token lookahead is what disambiguates.
    fn parse_select_op(&mut self) -> SelectOp {
        if matches!(self.peek(), TokenKind::Ident(_))
            && matches!(self.peek2(), TokenKind::Assign | TokenKind::Comma)
        {
            let value = self.ident("receive target name");
            let ok = if self.eat(&TokenKind::Comma) {
                Some(self.ident("comma-ok target name"))
            } else {
                None
            };
            self.expect(&TokenKind::Assign, "'=' in receive case");
            self.expect(&TokenKind::LArrow, "'<-' in receive case");
            let chan = self.parse_postfix();
            return SelectOp::Recv { value, ok, chan };
        }
        let chan = self.parse_postfix();
        self.expect(&TokenKind::LArrow, "'<-' in send case");
        let value = self.parse_expr();
        SelectOp::Send { chan, value }
    }

    fn parse_try(&mut self) -> Stmt {
        let start = self.peek_span().start;
        self.expect_kw(Keyword::Try, "'try'");
        let body = self.parse_block();
        let mut excepts = Vec::new();
        while self.is_kw(Keyword::Except) {
            let estart = self.peek_span().start;
            self.bump();
            // `except*` (#605, D-0129): a group-handling clause. The `*` binds
            // tightly to `except` (Python spelling), with or without surrounding
            // whitespace (`except* E`, `except *E`). The all-`except` /
            // all-`except*` rule and the "a type is required" rule are enforced
            // in sema, not here, so the parser stays permissive.
            let is_star = self.eat(&TokenKind::Star);
            let ty = if self.is(&TokenKind::Colon) {
                None
            } else {
                Some(self.parse_type())
            };
            let binding = if self.eat_kw(Keyword::As) {
                Some(self.ident("binding name"))
            } else {
                None
            };
            let eb = self.parse_block();
            excepts.push(ExceptClause {
                ty,
                binding,
                body: eb,
                is_star,
                span: self.span_from(estart),
            });
        }
        let finally = if self.eat_kw(Keyword::Finally) {
            Some(self.parse_block())
        } else {
            None
        };
        Stmt::Try {
            body,
            excepts,
            finally,
            span: self.span_from(start),
        }
    }

    fn parse_with(&mut self) -> Stmt {
        let start = self.peek_span().start;
        self.expect_kw(Keyword::With, "'with'");
        let mut items = Vec::new();
        loop {
            let istart = self.peek_span().start;
            // The `with EXPR as NAME` alias binds a name, not a cast target
            // (#1727), so the subject's top-level `as` is left for us here.
            let expr = self.parse_expr_nocast();
            let alias = if self.eat_kw(Keyword::As) {
                Some(self.ident("binding name"))
            } else {
                None
            };
            items.push(WithItem {
                expr,
                alias,
                span: self.span_from(istart),
            });
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        let body = self.parse_block();
        Stmt::With {
            items,
            body,
            span: self.span_from(start),
        }
    }

    fn parse_simple_stmt(&mut self) -> Stmt {
        let start = self.peek_span().start;
        // `pass` is a contextual no-op statement (#591), not a reserved keyword,
        // so it stays usable as an identifier everywhere else. It is recognized
        // only when it stands alone as a statement: the bare word `pass`
        // immediately followed by a statement terminator. In any other position
        // (`pass = x`, `pass(...)`, `pass.foo`, `f(pass)`) it falls through and
        // parses as an ordinary identifier.
        if matches!(self.peek(), TokenKind::Ident(n) if n == "pass")
            && matches!(
                self.peek2(),
                TokenKind::Newline | TokenKind::Semicolon | TokenKind::Dedent | TokenKind::Eof
            )
        {
            self.bump();
            return Stmt::Pass(self.span_from(start));
        }
        // `del d[k]` / `del xs[i]` — element removal (#595). Like `pass`, `del`
        // is a contextual statement-position word, not a reserved keyword, so it
        // stays usable as an ordinary identifier everywhere else. It is taken as
        // the `del` statement only when the bare word `del` is immediately
        // followed by another identifier (`del d...`): that two-identifier start
        // is never a valid expression, assignment (`del = x`), call (`del(x)`),
        // index (`del[0]`) or attribute (`del.x`) on a binding named `del`, so
        // those uses are left untouched. The target must be a subscript; a
        // non-subscript target (binding deletion) is rejected below.
        if matches!(self.peek(), TokenKind::Ident(n) if n == "del")
            && matches!(self.peek2(), TokenKind::Ident(_))
        {
            self.bump();
            let target = self.parse_expr();
            if !matches!(target, Expr::Index { .. }) {
                self.error_at(
                    self.span_from(start),
                    ErrorCode::ZAP2013,
                    "`del` removes a collection element and requires a subscript \
                     target (`del d[k]` or `del xs[i]`); deleting a binding is not \
                     supported",
                );
            }
            return Stmt::Del {
                target,
                span: self.span_from(start),
            };
        }
        if self.eat_kw(Keyword::Return) {
            let value = if self.at_line_end() {
                None
            } else {
                // A bare comma-list is a tuple return (D-0049): `return a, b`
                // builds a tuple the caller destructures — there is no separate
                // multiple-return mechanism.
                let first = self.parse_expr();
                if self.is(&TokenKind::Comma) {
                    let mut elems = vec![first];
                    while self.eat(&TokenKind::Comma) {
                        if self.at_line_end() {
                            break; // trailing comma
                        }
                        elems.push(self.parse_expr());
                    }
                    Some(Expr::Tuple(elems, self.span_from(start)))
                } else {
                    Some(first)
                }
            };
            return Stmt::Return {
                value,
                span: self.span_from(start),
            };
        }
        if self.eat_kw(Keyword::Raise) {
            let value = if self.at_line_end() {
                None
            } else {
                Some(self.parse_expr())
            };
            // `raise <exc> from <cause>` (#604, D-0103). `from` is a contextual
            // word here (not a reserved keyword, like `pass`/`del`): it is the
            // cause clause only when it follows a raised value.
            let cause =
                if value.is_some() && matches!(self.peek(), TokenKind::Ident(n) if n == "from") {
                    self.bump();
                    Some(self.parse_expr())
                } else {
                    None
                };
            return Stmt::Raise {
                value,
                cause,
                span: self.span_from(start),
            };
        }
        if self.eat_kw(Keyword::Assert) {
            // `assert cond [, msg]` (D-0054). The condition's source span is
            // captured so power-assert can echo the exact expression text.
            let cond_start = self.peek_span().start;
            let cond = self.parse_expr();
            let cond_src = self.source_slice(Span::new(cond_start, self.prev_end()));
            let cond_src = cond_src.trim().to_string();
            let msg = if self.eat(&TokenKind::Comma) {
                Some(self.parse_expr())
            } else {
                None
            };
            return Stmt::Assert {
                cond,
                msg,
                cond_src,
                span: self.span_from(start),
            };
        }
        if self.eat_kw(Keyword::Break) {
            return Stmt::Break(self.span_from(start));
        }
        if self.eat_kw(Keyword::Continue) {
            return Stmt::Continue(self.span_from(start));
        }
        if self.is_soft_kw("spawn") {
            self.bump(); // the `spawn` identifier, the keyword at statement start
                         // `detached` is a contextual modifier (D-0044), not a reserved word:
                         // valid only immediately after `spawn` and only when it introduces a
                         // call (`spawn detached f(...)`). A bare `detached` identifier that is
                         // itself the callee (`spawn detached()`) stays an ordinary call.
            let detached = matches!(self.peek(), TokenKind::Ident(n) if n == "detached")
                && !matches!(self.peek2(), TokenKind::LParen);
            if detached {
                self.bump();
            }
            let call = self.parse_expr();
            return Stmt::Spawn {
                call,
                detached,
                span: self.span_from(start),
            };
        }
        if let Some(decl) = self.try_declaration(start) {
            return decl;
        }
        // assignment / aug-assignment / substitution / expression statement
        let target = self.parse_expr();
        // A bare `a := expr` statement is rejected (#600 non-goal): `:=` is the
        // walrus assignment-expression, valid only inside parentheses (as a
        // condition or comprehension filter), never as a declaration shorthand.
        // Steer to the declaration form and recover by consuming the RHS.
        if self.is(&TokenKind::ColonEq) {
            let name = match &target {
                Expr::Name(n, _) => n.clone(),
                _ => "name".to_string(),
            };
            self.error_at(
                self.peek_span(),
                ErrorCode::ZAP2020,
                format!(
                    "`:=` cannot declare a variable here; write `auto {name} = ...` \
                     (the walrus `:=` is only valid in a parenthesized condition or \
                     comprehension filter, e.g. `if (x := f()) > 0:`)"
                ),
            );
            self.bump(); // ':='
            let _ = self.parse_expr();
            return Stmt::Expr(target);
        }
        // Bare comma-list destructuring target (D-0049): `a, b = ...`,
        // `first, *rest = ...`. The first element was already parsed as an
        // expression; collect the rest as target elements (which may carry `*`).
        if self.is(&TokenKind::Comma) {
            let mut elems = vec![BindTarget::Elem(target)];
            while self.eat(&TokenKind::Comma) {
                if self.is(&TokenKind::Assign) || self.at_line_end() {
                    break; // trailing comma
                }
                elems.push(self.parse_target_elem());
            }
            let bt = BindTarget::Tuple(elems, self.span_from(start));
            if self.eat(&TokenKind::Assign) {
                let value = self.parse_rhs();
                return Stmt::AssignTuple {
                    target: bt,
                    value,
                    span: self.span_from(start),
                };
            }
            // Not an assignment: a bare tuple expression statement.
            return Stmt::Expr(bind_target_to_expr(bt));
        }
        if self.eat(&TokenKind::Assign) {
            // A parenthesized tuple on the left is a destructuring target
            // (`(x, y) = (y, x)`); anything else is an ordinary lvalue.
            if matches!(target, Expr::Tuple(..)) {
                let bt = expr_to_bind_target(target);
                let value = self.parse_rhs();
                return Stmt::AssignTuple {
                    target: bt,
                    value,
                    span: self.span_from(start),
                };
            }
            let value = self.parse_rhs();
            // Chained assignment `t0 = t1 = ... = value` (#594). The first `=`
            // has been consumed and `value` parsed; while another `=` follows,
            // the value parsed so far is actually the next target and a further
            // right-hand side is parsed. Python semantics: the final RHS is
            // evaluated once and bound to every target left to right.
            if self.eat(&TokenKind::Assign) {
                let mut targets = vec![target, value];
                let mut rhs = self.parse_rhs();
                while self.eat(&TokenKind::Assign) {
                    targets.push(rhs);
                    rhs = self.parse_rhs();
                }
                return Stmt::AssignChain {
                    targets,
                    value: rhs,
                    span: self.span_from(start),
                };
            }
            return Stmt::Assign {
                target,
                value,
                span: self.span_from(start),
            };
        }
        if let Some(op) = self.aug_assign_op() {
            self.bump();
            let value = self.parse_expr();
            return Stmt::AugAssign {
                target,
                op,
                value,
                span: self.span_from(start),
            };
        }
        if self.is(&TokenKind::SubstAssign) {
            self.bump();
            let sub = self.parse_subst_literal(target.clone());
            return Stmt::Assign {
                target,
                value: sub,
                span: self.span_from(start),
            };
        }
        Stmt::Expr(target)
    }

    fn at_line_end(&self) -> bool {
        matches!(
            self.peek(),
            TokenKind::Newline | TokenKind::Semicolon | TokenKind::Dedent | TokenKind::Eof
        )
    }

    fn aug_assign_op(&self) -> Option<BinOp> {
        Some(match self.peek() {
            TokenKind::PlusEq => BinOp::Add,
            TokenKind::MinusEq => BinOp::Sub,
            TokenKind::StarEq => BinOp::Mul,
            TokenKind::SlashEq => BinOp::Div,
            TokenKind::SlashSlashEq => BinOp::FloorDiv,
            TokenKind::PercentEq => BinOp::Mod,
            TokenKind::AtEq => BinOp::MatMul,
            TokenKind::StarStarEq => BinOp::Pow,
            TokenKind::AmpEq => BinOp::BitAnd,
            TokenKind::PipeEq => BinOp::BitOr,
            TokenKind::CaretEq => BinOp::BitXor,
            TokenKind::ShlEq => BinOp::Shl,
            TokenKind::ShrEq => BinOp::Shr,
            _ => return None,
        })
    }

    fn try_declaration(&mut self, start: u32) -> Option<Stmt> {
        let cp = (self.pos, self.errors.len());
        let is_const = self.eat_kw(Keyword::Const);
        // `auto bind_target = expr` — a single name stays a plain [`Stmt::Let`];
        // a tuple target (`auto (a, b) = t`, `auto first, *rest = xs`) becomes a
        // [`Stmt::LetTuple`] (D-0049).
        if self.eat_kw(Keyword::Auto) {
            let target = self.parse_bind_target();
            if self.eat(&TokenKind::Assign) {
                let value = self.parse_rhs();
                return Some(self.make_decl(is_const, None, target, value, start));
            }
            self.restore(cp);
            return None;
        }
        // `TYPE bind_target = expr`
        if self.looks_like_type_start() {
            let ty = self.parse_type();
            let target = self.parse_bind_target();
            // Commit only on a *clean* parse that reaches the declaration `=`.
            // A bare expression statement that merely starts like a type — e.g.
            // a call with keyword arguments, `xs.sort(reverse=True)` /
            // `f(x=1)` — makes the speculative type/target parse over-consume and
            // emit errors, and the kwarg's own `=` then looks like the
            // declaration's. Rolling back when errors were produced lets the
            // expression-statement parser (below) handle it instead (I#336).
            if self.errors.len() == cp.1 && self.eat(&TokenKind::Assign) {
                let value = self.parse_rhs();
                return Some(self.make_decl(is_const, Some(ty), target, value, start));
            }
        }
        self.restore(cp);
        None
    }

    /// Build a declaration from a parsed bind target: a single `name` target is
    /// a plain [`Stmt::Let`]; any tuple/rest target is a [`Stmt::LetTuple`].
    fn make_decl(
        &self,
        is_const: bool,
        ty: Option<Type>,
        target: BindTarget,
        value: Expr,
        start: u32,
    ) -> Stmt {
        let span = self.span_from(start);
        if let BindTarget::Elem(Expr::Name(name, _)) = &target {
            return Stmt::Let {
                is_const,
                ty,
                name: name.clone(),
                value,
                span,
            };
        }
        Stmt::LetTuple {
            is_const,
            ty,
            target,
            value,
            span,
        }
    }

    /// The right-hand side of a declaration or assignment. A bare comma-list is a
    /// tuple value (D-0049), mirroring the bare comma-list tuple return — so
    /// `a, b = b, a` and `auto t = 1, 2` build tuples. A parenthesized tuple is
    /// handled by the ordinary expression parser.
    fn parse_rhs(&mut self) -> Expr {
        let start = self.peek_span().start;
        let first = self.parse_expr();
        if self.is(&TokenKind::Comma) {
            let mut elems = vec![first];
            while self.eat(&TokenKind::Comma) {
                if self.at_line_end() {
                    break; // trailing comma
                }
                elems.push(self.parse_expr());
            }
            Expr::Tuple(elems, self.span_from(start))
        } else {
            first
        }
    }

    /// A `bind_target` (D-0049): a single target, or a comma-list / parenthesized
    /// tuple of target elements. Used after `auto`/`TYPE` in a declaration.
    fn parse_bind_target(&mut self) -> BindTarget {
        let start = self.peek_span().start;
        let first = self.parse_target_elem();
        if self.is(&TokenKind::Comma) {
            let mut elems = vec![first];
            while self.eat(&TokenKind::Comma) {
                if self.is(&TokenKind::Assign) || self.at_line_end() {
                    break; // trailing comma
                }
                elems.push(self.parse_target_elem());
            }
            BindTarget::Tuple(elems, self.span_from(start))
        } else {
            first
        }
    }

    /// A `target_elem` (D-0049): `[*] target`, or a parenthesized nested tuple.
    fn parse_target_elem(&mut self) -> BindTarget {
        let start = self.peek_span().start;
        if self.eat(&TokenKind::Star) {
            let inner = self.parse_target_elem();
            return BindTarget::Rest(Box::new(inner), self.span_from(start));
        }
        if self.is(&TokenKind::LParen) {
            self.bump(); // '('
            let mut elems = Vec::new();
            let mut saw_comma = false;
            if !self.is(&TokenKind::RParen) {
                loop {
                    elems.push(self.parse_target_elem());
                    if !self.eat(&TokenKind::Comma) {
                        break;
                    }
                    saw_comma = true;
                    if self.is(&TokenKind::RParen) {
                        break; // trailing comma
                    }
                }
            }
            self.expect(&TokenKind::RParen, "')'");
            // A single parenthesized target with no comma is just grouping;
            // `(x,)` (one element with a trailing comma) is a 1-tuple.
            if elems.len() == 1 && !saw_comma && !matches!(elems[0], BindTarget::Rest(..)) {
                return elems.into_iter().next().unwrap();
            }
            return BindTarget::Tuple(elems, self.span_from(start));
        }
        BindTarget::Elem(self.parse_postfix())
    }

    fn restore(&mut self, cp: (usize, usize)) {
        self.pos = cp.0;
        self.errors.truncate(cp.1);
    }

    fn looks_like_type_start(&self) -> bool {
        match self.peek() {
            // `None x = …` declares a local of the unit type (#2071); a bare
            // `None` expression statement is never followed by a name.
            TokenKind::Keyword(Keyword::None) => matches!(self.peek2(), TokenKind::Ident(_)),
            TokenKind::Keyword(k) => k.is_type(),
            TokenKind::Ident(_) => true,
            // A leading `(` MAY begin a tuple-typed declaration, `(T, U) name =
            // expr` (#1003): `tuple_type` is a `type` and `decl` accepts any type
            // in leading position. This is speculative — `try_declaration` parses
            // a type + bind target and commits only on a clean parse that reaches
            // `=`, so a parenthesized destructuring target (`(a, b) = t`) or a
            // grouped/tuple expression statement fails at the bind target (no
            // name before the `=`) and rolls back to the expression path.
            TokenKind::LParen => true,
            _ => false,
        }
    }

    // --- types ---

    fn parse_type(&mut self) -> Type {
        let start = self.peek_span().start;
        // Function value type `fn(T, U) -> R` (I#163, grammar `func_type`). `fn`
        // is a soft keyword, recognized only here in type position (and only when
        // followed by `(`), so it stays a usable identifier everywhere else.
        if matches!(self.peek(), TokenKind::Ident(n) if n == "fn")
            && *self.peek2() == TokenKind::LParen
        {
            self.bump(); // `fn`
            self.expect(&TokenKind::LParen, "'('");
            let mut params = Vec::new();
            if !self.is(&TokenKind::RParen) {
                loop {
                    params.push(self.parse_type());
                    if !self.eat(&TokenKind::Comma) {
                        break;
                    }
                    if self.is(&TokenKind::RParen) {
                        break;
                    }
                }
            }
            self.expect(&TokenKind::RParen, "')'");
            let ret = if self.eat(&TokenKind::Arrow) {
                Some(Box::new(self.parse_type()))
            } else {
                None
            };
            return Type::Func {
                params,
                ret,
                span: self.span_from(start),
            };
        }
        if self.eat(&TokenKind::LParen) {
            let mut elems = Vec::new();
            if !self.is(&TokenKind::RParen) {
                loop {
                    elems.push(self.parse_type());
                    if !self.eat(&TokenKind::Comma) {
                        break;
                    }
                    if self.is(&TokenKind::RParen) {
                        break;
                    }
                }
            }
            self.expect(&TokenKind::RParen, "')'");
            // A `->` immediately after a parenthesized type list makes it a
            // FUNCTION type `(A, B) -> R`, not a tuple — the `fn`-less spelling the
            // C FFI `cfn[(A, B) -> R]` surface uses (FFI-6 / #546, grammar
            // `func_type`). A tuple type is never followed by `->` anywhere else in
            // the grammar, so this is unambiguous and backward-compatible: without a
            // trailing `->` the `(...)` stays a `Type::Tuple` exactly as before.
            if self.is(&TokenKind::Arrow) {
                self.bump(); // `->`
                let ret = Some(Box::new(self.parse_type()));
                return Type::Func {
                    params: elems,
                    ret,
                    span: self.span_from(start),
                };
            }
            return Type::Tuple {
                elems,
                span: self.span_from(start),
            };
        }
        let (mut name, dotted_ok) = match self.peek() {
            // `None` in type position names the unit type (#2071): the result of
            // a function that returns nothing (`def f() -> None`, `fn() -> None`)
            // and the type a generic parameter binds to when it is instantiated
            // from such a function (`Future[None]`). `-> None` is the same as no
            // return annotation.
            TokenKind::Keyword(Keyword::None) => {
                self.bump();
                ("None".to_string(), false)
            }
            TokenKind::Keyword(k) if k.is_type() => {
                let s = k.as_str().to_string();
                self.bump();
                (s, false)
            }
            TokenKind::Ident(n) => {
                let s = n.clone();
                self.bump();
                (s, true)
            }
            _ => {
                self.error_here(ErrorCode::ZAP2010, "expected a type");
                ("<error>".to_string(), false)
            }
        };
        // A module-qualified type name, `mod.Type` (I#283/D-0081): an identifier
        // base may be followed by `.ident` segments. The qualifier is resolved to
        // the imported module's type during module linking. Keyword types
        // (`int64`, …) are never dotted.
        if dotted_ok {
            while self.is(&TokenKind::Dot) {
                self.bump();
                name.push('.');
                name.push_str(&self.ident("type name"));
            }
        }
        let mut args = Vec::new();
        // `tuple[T, ...]` (#2477): Python's spelling of the variadic tuple. The
        // `...` is accepted only as the second and last argument of `tuple`.
        let mut variadic_ellipsis = false;
        if self.eat(&TokenKind::LBracket) {
            if !self.is(&TokenKind::RBracket) {
                loop {
                    if self.is(&TokenKind::Ellipsis) {
                        let espan = self.peek_span();
                        self.bump();
                        if name == "tuple" && args.len() == 1 && !variadic_ellipsis {
                            variadic_ellipsis = true;
                        } else {
                            self.error_at(
                                espan,
                                ErrorCode::ZAP2010,
                                "`...` is only allowed as `tuple[T, ...]` (the variadic tuple)",
                            );
                        }
                    } else {
                        let before = self.pos;
                        args.push(self.parse_type());
                        if self.pos == before {
                            self.bump(); // ensure progress
                        }
                        if variadic_ellipsis {
                            let aspan = args.last().unwrap().span();
                            self.error_at(
                                aspan,
                                ErrorCode::ZAP2010,
                                "`tuple[T, ...]` takes no type argument after `...`",
                            );
                        }
                    }
                    if !self.eat(&TokenKind::Comma) {
                        break;
                    }
                }
            }
            self.expect(&TokenKind::RBracket, "']'");
        }
        // `tuple[A, B, ...]` with two or more type arguments is the FIXED
        // heterogeneous tuple `(A, B, ...)`, Python's meaning (#2477). Before
        // #2477 every argument after the first was silently dropped, so
        // `tuple[str, int64]` resolved to the variadic `tuple[str]` (#1461). The
        // one-argument `tuple[T]` (and its Python spelling `tuple[T, ...]`)
        // stays the variadic tuple. Desugared here, once, so sema, mono and IR
        // lowering all see the one `Type::Tuple` form.
        if name == "tuple" && args.len() >= 2 && !variadic_ellipsis {
            return Type::Tuple {
                elems: args,
                span: self.span_from(start),
            };
        }
        Type::Named {
            name,
            args,
            span: self.span_from(start),
        }
    }

    // --- expressions ---

    fn parse_expr(&mut self) -> Expr {
        self.parse_expr_impl(true)
    }

    /// Parse an expression whose **top-level** `as` is NOT a cast: the subject of
    /// a `with EXPR as NAME` / `case comptime … in ITER as BIND` head, where the
    /// trailing `as` binds a name and those parsers consume it. A cast nested in
    /// parentheses / call arguments still parses (every nested `parse_expr`
    /// re-enables casts). See [`Parser::parse_cast`] and the `allow_as_cast`
    /// field (#1727).
    fn parse_expr_nocast(&mut self) -> Expr {
        self.parse_expr_impl(false)
    }

    fn parse_expr_impl(&mut self, allow_cast: bool) -> Expr {
        if self.is_kw(Keyword::Lambda) {
            return self.parse_lambda();
        }
        let start = self.peek_span().start;
        // The cast operator (`expr as T`, #1727) is consumed down in
        // [`Parser::parse_cast`]; gate it for just this expression's own level by
        // toggling the flag around the operand parse, then restoring it so the
        // ternary branches and any enclosing context are unaffected.
        let prev = self.allow_as_cast;
        self.allow_as_cast = allow_cast;
        let value = self.parse_or_expr();
        self.allow_as_cast = prev;
        if self.eat_kw(Keyword::If) {
            let cond = self.parse_or_expr();
            self.expect_kw(Keyword::Else, "'else'");
            let els = self.parse_expr();
            return Expr::IfElse {
                cond: Box::new(cond),
                then: Box::new(value),
                els: Box::new(els),
                span: self.span_from(start),
            };
        }
        value
    }

    /// `operand [as TYPE]*` — the `Any` boundary cast (#1727, ADR
    /// `decisions/lang/1724-any-type.md`). It binds tighter than the binary
    /// operators (it wraps a single operand, so `a + x as T` is `a + (x as T)`
    /// and `x as T + 1` is `(x as T) + 1`) and looser than the unary prefixes
    /// (`parse_operand` consumes those first), matching Rust's `as`. Only
    /// consumed while [`Parser::allow_as_cast`] holds, so the `with`/`import`/
    /// pattern binding `as` is never stolen. The target is a full type
    /// ([`Parser::parse_type`]), so `x as list[int64]` / `x as (A, B)` parse.
    fn parse_cast(&mut self) -> Expr {
        let start = self.peek_span().start;
        let mut e = self.parse_operand();
        while self.allow_as_cast && self.is_kw(Keyword::As) {
            self.bump();
            let ty = self.parse_type();
            e = Expr::Cast {
                expr: Box::new(e),
                ty: Box::new(ty),
                span: self.span_from(start),
            };
        }
        e
    }

    fn parse_lambda(&mut self) -> Expr {
        let start = self.peek_span().start;
        self.expect_kw(Keyword::Lambda, "'lambda'");
        let mut params = Vec::new();
        if !self.is(&TokenKind::Colon) {
            loop {
                params.push(self.ident("lambda parameter"));
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
            }
        }
        self.expect(&TokenKind::Colon, "':'");
        let body = self.parse_expr();
        Expr::Lambda {
            params,
            body: Box::new(body),
            span: self.span_from(start),
        }
    }

    fn parse_or_expr(&mut self) -> Expr {
        let start = self.peek_span().start;
        let mut lhs = self.parse_and_expr();
        while self.is_kw(Keyword::Or) {
            self.bump();
            let rhs = self.parse_and_expr();
            lhs = Expr::Binary {
                op: BinOp::Or,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
                span: self.span_from(start),
            };
        }
        lhs
    }

    fn parse_and_expr(&mut self) -> Expr {
        let start = self.peek_span().start;
        let mut lhs = self.parse_not_expr();
        while self.is_kw(Keyword::And) {
            self.bump();
            let rhs = self.parse_not_expr();
            lhs = Expr::Binary {
                op: BinOp::And,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
                span: self.span_from(start),
            };
        }
        lhs
    }

    fn parse_not_expr(&mut self) -> Expr {
        // `comptime <expr>` — force compile-time evaluation of the operand
        // (E2/E3 surface, #1297). A prefix at this level, so it wraps the whole
        // following expression (`comptime f.index`, `comptime reflect.type_info(T)`,
        // `comptime len(info.fields)`). The `comptime for` statement form is
        // handled earlier in `parse_line`; `comptime.<builtin>` (e.g.
        // `comptime.error(...)`, #1256) is a qualified call, parsed as an atom,
        // so it is NOT treated as the prefix here.
        if self.is_kw(Keyword::Comptime) && !matches!(self.peek2(), TokenKind::Dot) {
            let start = self.peek_span().start;
            self.bump();
            let expr = self.parse_not_expr();
            return Expr::Comptime {
                expr: Box::new(expr),
                span: self.span_from(start),
            };
        }
        if self.is_kw(Keyword::Not) {
            let start = self.peek_span().start;
            self.bump();
            let expr = self.parse_not_expr();
            return Expr::Unary {
                op: UnOp::Not,
                expr: Box::new(expr),
                span: self.span_from(start),
            };
        }
        self.parse_bin(0)
    }

    /// Precedence-climbing over comparison/bitwise/shift/arithmetic operators
    /// and the regex-bind operators. `min_bp` is the minimum left binding power.
    ///
    /// Comparison operators are additionally *chained* rather than left-folded
    /// (see [`is_chain_cmp`] and [`Expr::Compare`]).
    fn parse_bin(&mut self, min_bp: u8) -> Expr {
        let start = self.peek_span().start;
        let mut lhs = self.parse_cast();
        loop {
            // Regex bind (`=~` / `!~`) at comparison precedence.
            if matches!(self.peek(), TokenKind::RegexBind | TokenKind::RegexNotBind) {
                if 30 < min_bp {
                    break;
                }
                let negated = matches!(self.peek(), TokenKind::RegexNotBind);
                self.bump();
                lhs = self.parse_regex_rhs(lhs, negated, start);
                continue;
            }
            // `not in` membership (#593): the two-token negated-membership
            // operator, at the same precedence as `in` (30). It type-checks
            // (operand rules of `in`, result `bool`) and lowers identically to
            // the negation of `in`. `not` stays a prefix operator and `in` an
            // infix operator in every other position. Unlike `in`, it does not
            // chain, so it is emitted as a lone `Binary` rather than joining an
            // `Expr::Compare` run.
            if self.is_kw(Keyword::Not) && matches!(self.peek2(), TokenKind::Keyword(Keyword::In)) {
                if 30 < min_bp {
                    break;
                }
                self.bump(); // `not`
                self.bump(); // `in`
                let rhs = self.parse_bin(31);
                lhs = Expr::Binary {
                    op: BinOp::NotIn,
                    lhs: Box::new(lhs),
                    rhs: Box::new(rhs),
                    span: self.span_from(start),
                };
                continue;
            }
            // Chained comparison (Python semantics, I#386): a run of two or more
            // comparison operators at the same level — `a < b < c`, `x is b == c`
            // — is NOT left-associative `(a < b) < c`; it desugars to `(a < b)
            // and (b < c)` with each operand evaluated once. Collect the whole
            // run here so the parser can emit a single [`Expr::Compare`]; a lone
            // comparison becomes an ordinary left-associative `Expr::Binary`.
            // The two-token `is`/`is not` identity operators (#611, D18) chain
            // like the others; [`peek_chain_cmp`] reports how many tokens each
            // consumes so `is not` is bumped as a unit.
            if let Some((bp, op, ntok)) = self.peek_chain_cmp() {
                if bp < min_bp {
                    break;
                }
                self.bump_n(ntok);
                let mut rest = vec![(op, self.parse_bin(bp + 1))];
                while let Some((bp2, op2, ntok2)) = self.peek_chain_cmp() {
                    self.bump_n(ntok2);
                    rest.push((op2, self.parse_bin(bp2 + 1)));
                }
                lhs = if rest.len() == 1 {
                    let (op1, rhs) = rest.pop().expect("one link");
                    Expr::Binary {
                        op: op1,
                        lhs: Box::new(lhs),
                        rhs: Box::new(rhs),
                        span: self.span_from(start),
                    }
                } else {
                    Expr::Compare {
                        first: Box::new(lhs),
                        rest,
                        span: self.span_from(start),
                    }
                };
                continue;
            }
            let Some((bp, op)) = self.bin_bp() else {
                break;
            };
            if bp < min_bp {
                break;
            }
            self.bump();
            let rhs = self.parse_bin(bp + 1);
            lhs = Expr::Binary {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
                span: self.span_from(start),
            };
        }
        lhs
    }

    /// Whether `op` is a single-token comparison operator that participates in
    /// Python-style comparison chaining (`<`, `<=`, `>`, `>=`, `==`, `!=`,
    /// `in`). The regex binds (`=~`/`!~`), `Send`, and the bitwise/arithmetic
    /// operators do not chain. `not in` (#593, [`BinOp::NotIn`]) is a standalone
    /// negated-membership comparison that does not chain. The identity
    /// operators `is`/`is not` (#611, D18) DO chain, but are two-token forms
    /// recognized by [`peek_chain_cmp`] rather than here.
    fn is_chain_cmp(op: BinOp) -> bool {
        matches!(
            op,
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge | BinOp::In
        )
    }

    /// Peek the next chaining comparison operator without consuming it,
    /// returning `(binding power, op, token count)`. This unifies the
    /// single-token comparison operators ([`is_chain_cmp`]) with the two-token
    /// `is` / `is not` identity operators (#611, D18): `is not` reports a token
    /// count of 2 so the caller bumps it as one operator. All comparison
    /// operators share precedence 30, so `x is b == c` chains uniformly.
    /// Returns `None` for `not in` (handled before this as a non-chaining
    /// operator) and for every non-comparison operator.
    fn peek_chain_cmp(&self) -> Option<(u8, BinOp, u8)> {
        if self.is_kw(Keyword::Is) {
            if matches!(self.peek2(), TokenKind::Keyword(Keyword::Not)) {
                return Some((30, BinOp::IsNot, 2));
            }
            return Some((30, BinOp::Is, 1));
        }
        match self.bin_bp() {
            Some((bp, op)) if Self::is_chain_cmp(op) => Some((bp, op, 1)),
            _ => None,
        }
    }

    /// Consume `n` tokens (used to bump a multi-token operator such as
    /// `is not` as a unit).
    fn bump_n(&mut self, n: u8) {
        for _ in 0..n {
            self.bump();
        }
    }

    fn bin_bp(&self) -> Option<(u8, BinOp)> {
        Some(match self.peek() {
            TokenKind::LArrow => (25, BinOp::Send),
            TokenKind::EqEq => (30, BinOp::Eq),
            TokenKind::Ne => (30, BinOp::Ne),
            TokenKind::Lt => (30, BinOp::Lt),
            TokenKind::Le => (30, BinOp::Le),
            TokenKind::Gt => (30, BinOp::Gt),
            TokenKind::Ge => (30, BinOp::Ge),
            TokenKind::Keyword(Keyword::In) => (30, BinOp::In),
            TokenKind::Pipe => (40, BinOp::BitOr),
            TokenKind::Caret => (50, BinOp::BitXor),
            TokenKind::Amp => (60, BinOp::BitAnd),
            TokenKind::Shl => (70, BinOp::Shl),
            TokenKind::Shr => (70, BinOp::Shr),
            TokenKind::Plus => (80, BinOp::Add),
            TokenKind::Minus => (80, BinOp::Sub),
            TokenKind::Star => (90, BinOp::Mul),
            TokenKind::Slash => (90, BinOp::Div),
            TokenKind::SlashSlash => (90, BinOp::FloorDiv),
            TokenKind::Percent => (90, BinOp::Mod),
            // `@` matrix multiply shares `*`'s precedence (PEP 465, #509).
            TokenKind::At => (90, BinOp::MatMul),
            _ => return None,
        })
    }

    fn parse_regex_rhs(&mut self, subject: Expr, negated: bool, start: u32) -> Expr {
        match self.peek().clone() {
            TokenKind::RegexMatch { pattern, flags } => {
                self.bump();
                Expr::RegexMatch {
                    subject: Box::new(subject),
                    pattern,
                    flags,
                    negated,
                    span: self.span_from(start),
                }
            }
            TokenKind::RegexSubst {
                pattern,
                replacement,
                flags,
            } if !negated => {
                self.bump();
                Expr::RegexSubst {
                    subject: Box::new(subject),
                    pattern,
                    replacement,
                    flags,
                    span: self.span_from(start),
                }
            }
            _ => {
                self.error_here(
                    ErrorCode::ZAP2011,
                    "expected a regex literal after '=~'/'!~'",
                );
                subject
            }
        }
    }

    fn parse_subst_literal(&mut self, subject: Expr) -> Expr {
        let start = self.peek_span().start;
        match self.peek().clone() {
            TokenKind::RegexSubst {
                pattern,
                replacement,
                flags,
            } => {
                self.bump();
                Expr::RegexSubst {
                    subject: Box::new(subject),
                    pattern,
                    replacement,
                    flags,
                    span: self.span_from(start),
                }
            }
            _ => {
                self.error_here(
                    ErrorCode::ZAP2012,
                    "expected a substitution literal after '~='",
                );
                subject
            }
        }
    }

    /// Unary (`u_expr`): prefix `-`/`+`/`~`, prefix `<-` (receive), `yield`,
    /// else a `power`.
    fn parse_operand(&mut self) -> Expr {
        let start = self.peek_span().start;
        match self.peek() {
            TokenKind::Minus => {
                self.bump();
                Expr::Unary {
                    op: UnOp::Neg,
                    expr: Box::new(self.parse_operand()),
                    span: self.span_from(start),
                }
            }
            TokenKind::Plus => {
                self.bump();
                Expr::Unary {
                    op: UnOp::Pos,
                    expr: Box::new(self.parse_operand()),
                    span: self.span_from(start),
                }
            }
            TokenKind::Tilde => {
                self.bump();
                Expr::Unary {
                    op: UnOp::BitNot,
                    expr: Box::new(self.parse_operand()),
                    span: self.span_from(start),
                }
            }
            TokenKind::LArrow => {
                self.bump();
                Expr::ChanRecv {
                    chan: Box::new(self.parse_operand()),
                    span: self.span_from(start),
                }
            }
            TokenKind::Keyword(Keyword::Yield) => {
                self.bump();
                let value = if self.at_line_end() || self.is(&TokenKind::RParen) {
                    None
                } else {
                    Some(Box::new(self.parse_expr()))
                };
                Expr::Yield {
                    value,
                    span: self.span_from(start),
                }
            }
            _ => self.parse_power(),
        }
    }

    fn parse_power(&mut self) -> Expr {
        let start = self.peek_span().start;
        let base = self.parse_postfix();
        if self.eat(&TokenKind::StarStar) {
            let exp = self.parse_operand(); // right-assoc, allows unary on RHS
            Expr::Binary {
                op: BinOp::Pow,
                lhs: Box::new(base),
                rhs: Box::new(exp),
                span: self.span_from(start),
            }
        } else {
            base
        }
    }

    fn parse_postfix(&mut self) -> Expr {
        let start = self.peek_span().start;
        let mut e = self.parse_atom();
        loop {
            match self.peek() {
                TokenKind::LParen => {
                    self.bump();
                    let args = self.parse_args();
                    e = Expr::Call {
                        callee: Box::new(e),
                        args,
                        span: self.span_from(start),
                    };
                }
                TokenKind::LBracket => {
                    e = self.parse_subscript(e, start);
                }
                TokenKind::Dot => {
                    self.bump();
                    let name = self.member_name("attribute name");
                    e = Expr::Attr {
                        base: Box::new(e),
                        name,
                        span: self.span_from(start),
                    };
                }
                _ => break,
            }
        }
        e
    }

    fn parse_args(&mut self) -> Vec<Arg> {
        let mut args = Vec::new();
        if self.eat(&TokenKind::RParen) {
            return args;
        }
        loop {
            let astart = self.peek_span().start;
            // Spread arguments (#597): `**expr` unpacks a `dict[str, V]` into
            // keyword arguments; `*expr` unpacks an iterable/list/tuple into
            // positional arguments. Checked before the keyword-argument form so a
            // leading `*`/`**` is never mistaken for a bare expression.
            let spread = if self.eat(&TokenKind::StarStar) {
                ArgSpread::Mapping
            } else if self.eat(&TokenKind::Star) {
                ArgSpread::Iterable
            } else {
                ArgSpread::None
            };
            // keyword argument: IDENT '=' (but not '=='). A spread argument is
            // never named.
            let name = if spread == ArgSpread::None
                && matches!(self.peek(), TokenKind::Ident(_))
                && matches!(self.peek2(), TokenKind::Assign)
            {
                let (n, _) = self.ident_opt().unwrap();
                self.bump(); // '='
                Some(n)
            } else {
                None
            };
            let value = self.parse_expr();
            // A bare generator expression as the SOLE call argument needs no
            // parentheses of its own (#596): `sum(x for x in xs)`. The call's
            // own parentheses bound it. It is only allowed as the one and only
            // argument — with any other argument it must be written with
            // explicit parentheses `f((x for x in xs), y)` — and never carries a
            // name or spread.
            if self.is_kw(Keyword::For)
                && args.is_empty()
                && spread == ArgSpread::None
                && name.is_none()
            {
                let clauses = self.parse_comp_clauses();
                let span = self.span_from(astart);
                args.push(Arg {
                    name: None,
                    value: Expr::GenExp {
                        elem: Box::new(value),
                        clauses,
                        span,
                    },
                    spread: ArgSpread::None,
                    span,
                });
                self.expect(&TokenKind::RParen, "')'");
                return args;
            }
            args.push(Arg {
                name,
                value,
                spread,
                span: self.span_from(astart),
            });
            if !self.eat(&TokenKind::Comma) {
                break;
            }
            if self.is(&TokenKind::RParen) {
                break;
            }
        }
        self.expect(&TokenKind::RParen, "')'");
        args
    }

    fn parse_subscript(&mut self, base: Expr, start: u32) -> Expr {
        self.expect(&TokenKind::LBracket, "'['");
        // Parse the first element, which may itself be a slice (`a[lo:hi:step]`)
        // or a plain index. A lone element that is a slice becomes the dedicated
        // `Slice` node (its 1-D / axis-0 lowering); a lone plain element is an
        // `Index`. A comma makes it a multi-axis subscript whose index is a
        // tuple, where each element may independently be a slice spec (`m[:, j]`,
        // `m[lo:hi, k]`) represented by `SliceSpec` (#502).
        let first = self.parse_index_elem(start);
        if self.is(&TokenKind::Comma) {
            let tstart = self.peek_span().start;
            let mut elems = vec![first];
            while self.eat(&TokenKind::Comma) {
                if self.is(&TokenKind::RBracket) {
                    break; // trailing comma
                }
                elems.push(self.parse_index_elem(self.peek_span().start));
            }
            self.expect(&TokenKind::RBracket, "']'");
            return Expr::Index {
                base: Box::new(base),
                index: Box::new(Expr::Tuple(elems, self.span_from(tstart))),
                span: self.span_from(start),
            };
        }
        self.expect(&TokenKind::RBracket, "']'");
        match first {
            // A lone slice spec attaches the base and becomes a `Slice` (the
            // existing 1-D / N-D axis-0 slice path).
            Expr::SliceSpec {
                lo, hi, step, span, ..
            } => Expr::Slice {
                base: Box::new(base),
                lo,
                hi,
                step,
                span,
            },
            index => Expr::Index {
                base: Box::new(base),
                index: Box::new(index),
                span: self.span_from(start),
            },
        }
    }

    /// Parse one element of a subscript: a plain expression, or a slice spec
    /// `[lo]:[hi][:step]` (#502). A slice spec is returned as a baseless
    /// `Expr::SliceSpec`; `parse_subscript` attaches the base for a lone slice.
    fn parse_index_elem(&mut self, start: u32) -> Expr {
        // A function type written as a generic type argument, `g[fn(A) -> B]`
        // (#1488). `fn(` begins the `func_type` grammar and can never start a
        // value index expression, so recognizing it here does not disturb
        // ordinary subscripting; it is parsed as a type and carried as a
        // `TypeArg` for `mono`'s `expr_to_type` to unwrap. (Other type forms —
        // names, generic instantiations, tuples — already round-trip through
        // ordinary expression parsing, so only the `fn` form needs this.)
        if matches!(self.peek(), TokenKind::Ident(n) if n == "fn")
            && *self.peek2() == TokenKind::LParen
        {
            let ty = self.parse_type();
            return Expr::TypeArg {
                ty: Box::new(ty),
                span: self.span_from(start),
            };
        }
        let lo = if self.is(&TokenKind::Colon)
            || self.is(&TokenKind::RBracket)
            || self.is(&TokenKind::Comma)
        {
            None
        } else {
            Some(Box::new(self.parse_expr()))
        };
        if !self.is(&TokenKind::Colon) {
            // No colon -> a plain index expression. (A missing expr here is an
            // empty subscript, reported by the caller's `]`/`,` handling.)
            return *lo.unwrap_or_else(|| {
                self.error_here(ErrorCode::ZAP2013, "expected an index expression");
                Box::new(Expr::None(self.peek_span()))
            });
        }
        self.bump(); // the first ':'
        let hi = if self.is(&TokenKind::Colon)
            || self.is(&TokenKind::RBracket)
            || self.is(&TokenKind::Comma)
        {
            None
        } else {
            Some(Box::new(self.parse_expr()))
        };
        let step = if self.eat(&TokenKind::Colon) {
            if self.is(&TokenKind::RBracket) || self.is(&TokenKind::Comma) {
                None
            } else {
                Some(Box::new(self.parse_expr()))
            }
        } else {
            None
        };
        Expr::SliceSpec {
            lo,
            hi,
            step,
            span: self.span_from(start),
        }
    }

    fn parse_atom(&mut self) -> Expr {
        let start = self.peek_span().start;
        let span = self.peek_span();
        // `comptime.<builtin>` (e.g. `comptime.error(...)`, #1256): the `comptime`
        // keyword used as a qualified-call namespace. Yield the `comptime` name so
        // the postfix loop attaches `.error(...)` as an ordinary `Attr`/`Call`,
        // preserving the merged #1256 surface now that `comptime` is a keyword.
        if self.is_kw(Keyword::Comptime) && matches!(self.peek2(), TokenKind::Dot) {
            self.bump();
            return Expr::Name("comptime".to_string(), span);
        }
        match self.peek().clone() {
            TokenKind::Int(s) => {
                self.bump();
                Expr::Int(s, span)
            }
            TokenKind::Float(s) => {
                self.bump();
                Expr::Float(s, span)
            }
            TokenKind::Imaginary(s) => {
                self.bump();
                Expr::Imaginary(s, span)
            }
            TokenKind::Str { value, flags } => {
                self.bump();
                Expr::Str {
                    value,
                    raw: flags.raw,
                    bytes: flags.bytes,
                    fstring: flags.fstring,
                    span,
                    fstring_fields: Vec::new(),
                }
            }
            TokenKind::Keyword(Keyword::True) => {
                self.bump();
                Expr::Bool(true, span)
            }
            TokenKind::Keyword(Keyword::False) => {
                self.bump();
                Expr::Bool(false, span)
            }
            TokenKind::Keyword(Keyword::None) => {
                self.bump();
                Expr::None(span)
            }
            TokenKind::Ident(name) => {
                self.bump();
                Expr::Name(name, span)
            }
            // Type/builtin keywords usable in value position (constructors,
            // conversions, built-in functions): list/dict/array/int64(...)/
            // range/channel/... (`close` is no longer reserved, #2525: it lexes
            // as an ordinary identifier naming the built-in function.)
            TokenKind::Keyword(k)
                if k.is_type() || k == Keyword::Range || k == Keyword::Channel =>
            {
                self.bump();
                Expr::Name(k.as_str().to_string(), span)
            }
            TokenKind::LParen => self.parse_paren_or_tuple(start),
            TokenKind::LBracket => self.parse_list(start),
            TokenKind::LBrace => self.parse_brace(start),
            _ => {
                self.error_here(ErrorCode::ZAP2014, "expected an expression");
                self.bump();
                Expr::None(span)
            }
        }
    }

    fn parse_paren_or_tuple(&mut self, start: u32) -> Expr {
        self.expect(&TokenKind::LParen, "'('");
        if self.eat(&TokenKind::RParen) {
            return Expr::Tuple(Vec::new(), self.span_from(start));
        }
        // `(name := expr)` — a named (walrus) assignment-expression (#600). The
        // walrus is only legal in a parenthesized position, so it is recognized
        // here at the head of a parenthesized group. The surrounding operators
        // apply to the whole named expression (`(n := len(xs)) > 10` parses as
        // `(n := len(xs))` then `> 10`, not `n := (len(xs) > 10)`).
        if matches!(self.peek(), TokenKind::Ident(_)) && *self.peek2() == TokenKind::ColonEq {
            let named = self.parse_named_expr();
            self.expect(&TokenKind::RParen, "')'");
            return named;
        }
        let first = match self.try_fn_type_tuple_elem() {
            Some(e) => e,
            None => self.parse_display_elem(),
        };
        // `(elem for CLAUSES)` — a bare generator expression (#596). A `for`
        // right after the first element (which must be plain, never a `*expr`
        // splat) makes this a lazy genexpr rather than a grouping paren or a
        // tuple. It shares the comprehension clause grammar (#599).
        if self.is_kw(Keyword::For) && !matches!(first, Expr::Starred { .. }) {
            let clauses = self.parse_comp_clauses();
            self.expect(&TokenKind::RParen, "')'");
            return Expr::GenExp {
                elem: Box::new(first),
                clauses,
                span: self.span_from(start),
            };
        }
        // A leading `*rest` forces a tuple display (#598): `(*rest)` cannot be a
        // grouping parenthesis.
        if self.is(&TokenKind::Comma) || matches!(first, Expr::Starred { .. }) {
            let mut elems = vec![first];
            while self.eat(&TokenKind::Comma) {
                if self.is(&TokenKind::RParen) {
                    break;
                }
                elems.push(match self.try_fn_type_tuple_elem() {
                    Some(e) => e,
                    None => self.parse_display_elem(),
                });
            }
            self.expect(&TokenKind::RParen, "')'");
            Expr::Tuple(elems, self.span_from(start))
        } else {
            self.expect(&TokenKind::RParen, "')'");
            first
        }
    }

    /// If the cursor is at the head of a function type (`fn(`), parse it as a
    /// type-argument expression (`Expr::TypeArg`) — #1502, extending #1488. A
    /// function type can appear as a *parenthesized-tuple element* in a generic
    /// type argument, `run[(fn(A) -> B, C)]`. `fn(` can never begin a value
    /// expression, so recognizing it here never shadows a value tuple element;
    /// the enclosing tuple is still an `Expr::Tuple`, which `mono`'s
    /// `expr_to_type` resolves to a `Type::Tuple` whose element is the
    /// `Type::Func`. Only applied to tuple elements (not shared list/set display
    /// elements), matching where a type argument can actually appear.
    fn try_fn_type_tuple_elem(&mut self) -> Option<Expr> {
        if matches!(self.peek(), TokenKind::Ident(n) if n == "fn")
            && *self.peek2() == TokenKind::LParen
        {
            let start = self.peek_span().start;
            let ty = self.parse_type();
            return Some(Expr::TypeArg {
                ty: Box::new(ty),
                span: self.span_from(start),
            });
        }
        None
    }

    /// Parse a named (walrus) assignment-expression `name := expr` (#600). The
    /// caller has already confirmed the `NAME :=` head (and consumes the
    /// surrounding parentheses). `value` is a full expression; because the
    /// walrus always lives inside parentheses, the closing `)` bounds it.
    fn parse_named_expr(&mut self) -> Expr {
        let start = self.peek_span().start;
        let name_span = self.peek_span();
        let name = match self.peek().clone() {
            TokenKind::Ident(n) => {
                self.bump();
                n
            }
            _ => {
                // Unreachable via the caller's guard, but recover defensively.
                self.error_here(ErrorCode::ZAP2001, "expected a name before `:=`");
                String::new()
            }
        };
        self.expect(&TokenKind::ColonEq, "':='");
        let value = self.parse_expr();
        Expr::Named {
            name,
            name_span,
            value: Box::new(value),
            span: self.span_from(start),
        }
    }

    fn parse_list(&mut self, start: u32) -> Expr {
        self.expect(&TokenKind::LBracket, "'['");
        if self.eat(&TokenKind::RBracket) {
            return Expr::List(Vec::new(), self.span_from(start));
        }
        let first = self.parse_display_elem();
        // A comprehension needs a plain first element; `[*xs for ...]` is not a
        // comprehension (#598/#599).
        if self.is_kw(Keyword::For) && !matches!(first, Expr::Starred { .. }) {
            let clauses = self.parse_comp_clauses();
            self.expect(&TokenKind::RBracket, "']'");
            return Expr::ListComp {
                elem: Box::new(first),
                clauses,
                span: self.span_from(start),
            };
        }
        let mut elems = vec![first];
        while self.eat(&TokenKind::Comma) {
            if self.is(&TokenKind::RBracket) {
                break;
            }
            elems.push(self.parse_display_elem());
        }
        self.expect(&TokenKind::RBracket, "']'");
        Expr::List(elems, self.span_from(start))
    }

    /// Parse one element of a list/set/tuple display, which may be a `*expr`
    /// splat (#598) that splices an iterable's elements in place.
    fn parse_display_elem(&mut self) -> Expr {
        if self.is(&TokenKind::Star) {
            let start = self.peek_span().start;
            self.bump(); // '*'
            let value = self.parse_expr();
            Expr::Starred {
                value: Box::new(value),
                span: self.span_from(start),
            }
        } else {
            self.parse_expr()
        }
    }

    /// A brace literal: a **dict** when it has `key: value` pairs, a **set** when
    /// it has comma-separated elements and no colon. Empty `{}` stays a dict
    /// (the conventional default; an empty set has no literal form yet).
    fn parse_brace(&mut self, start: u32) -> Expr {
        self.expect(&TokenKind::LBrace, "'{'");
        if self.eat(&TokenKind::RBrace) {
            return Expr::Dict(Vec::new(), self.span_from(start));
        }
        // `**expr` unambiguously begins a dict display: a merge entry (#598).
        if self.is(&TokenKind::StarStar) {
            let first = self.parse_dict_item();
            return self.parse_dict_items_rest(start, first);
        }
        // `*expr` unambiguously begins a set display: a splat element (#598).
        if self.is(&TokenKind::Star) {
            let first = self.parse_display_elem();
            return self.parse_set_rest(start, first);
        }
        let first = self.parse_expr();
        // A `:` after the first element means this is a dict; anything else
        // (`,`, `}`, or a `for`) means a set.
        if self.is(&TokenKind::Colon) {
            return self.parse_dict_rest(start, first);
        }
        self.parse_set_rest(start, first)
    }

    /// Parse one dict display entry: `**expr` (a merge, #598) or `key: value`.
    fn parse_dict_item(&mut self) -> DictItem {
        if self.eat(&TokenKind::StarStar) {
            DictItem::Spread(self.parse_expr())
        } else {
            let k = self.parse_expr();
            self.expect(&TokenKind::Colon, "':'");
            let v = self.parse_expr();
            DictItem::Pair(k, v)
        }
    }

    /// Finish a dict literal (or dict comprehension) whose first key is `first`.
    fn parse_dict_rest(&mut self, start: u32, first_key: Expr) -> Expr {
        self.expect(&TokenKind::Colon, "':'");
        let first_val = self.parse_expr();
        if self.is_kw(Keyword::For) {
            let clauses = self.parse_comp_clauses();
            self.expect(&TokenKind::RBrace, "'}'");
            return Expr::DictComp {
                key: Box::new(first_key),
                value: Box::new(first_val),
                clauses,
                span: self.span_from(start),
            };
        }
        self.parse_dict_items_rest(start, DictItem::Pair(first_key, first_val))
    }

    /// Finish a dict literal given its first entry; reads the remaining
    /// comma-separated entries (`key: value` or `**expr`).
    fn parse_dict_items_rest(&mut self, start: u32, first: DictItem) -> Expr {
        let mut items = vec![first];
        while self.eat(&TokenKind::Comma) {
            if self.is(&TokenKind::RBrace) {
                break;
            }
            items.push(self.parse_dict_item());
        }
        self.expect(&TokenKind::RBrace, "'}'");
        Expr::Dict(items, self.span_from(start))
    }

    /// Finish a set literal (or set comprehension) whose first element is `first`.
    fn parse_set_rest(&mut self, start: u32, first: Expr) -> Expr {
        // A comprehension needs a plain first element; `{*xs for ...}` is not a
        // comprehension (#598/#599).
        if self.is_kw(Keyword::For) && !matches!(first, Expr::Starred { .. }) {
            let clauses = self.parse_comp_clauses();
            self.expect(&TokenKind::RBrace, "'}'");
            return Expr::SetComp {
                elem: Box::new(first),
                clauses,
                span: self.span_from(start),
            };
        }
        let mut elems = vec![first];
        while self.eat(&TokenKind::Comma) {
            if self.is(&TokenKind::RBrace) {
                break;
            }
            elems.push(self.parse_display_elem());
        }
        self.expect(&TokenKind::RBrace, "'}'");
        Expr::Set(elems, self.span_from(start))
    }

    /// Parse the clause list of a comprehension: one or more `for TARGET in
    /// ITER` clauses, each optionally followed by one or more `if COND` filters
    /// (#599). The leading `for` must already be the next token. Iterables and
    /// filters are parsed without a trailing ternary (so `if` reads as a filter,
    /// not a conditional expression).
    fn parse_comp_clauses(&mut self) -> Vec<CompClause> {
        let mut clauses = Vec::new();
        while self.is_kw(Keyword::For) {
            let cstart = self.peek_span().start;
            self.expect_kw(Keyword::For, "'for'");
            let var = self.ident("comprehension variable");
            self.expect_kw(Keyword::In, "'in'");
            let iter = self.parse_or_expr();
            let mut ifs = Vec::new();
            while self.eat_kw(Keyword::If) {
                ifs.push(self.parse_or_expr());
            }
            clauses.push(CompClause {
                var,
                iter: Box::new(iter),
                ifs,
                span: self.span_from(cstart),
            });
        }
        clauses
    }

    // --- patterns (match-case) ---

    /// A full pattern: an or-pattern with an optional `as name` capture suffix
    /// (`pattern ::= or_pattern [ "as" IDENT ]`, D11/#603). The `as` binds the
    /// whole matched value and wraps the entire or-pattern, so `1 | 2 as n`
    /// parses as `(1 | 2) as n`.
    fn parse_pattern(&mut self) -> Pattern {
        let start = self.peek_span().start;
        let inner = self.parse_or_pattern();
        if self.eat_kw(Keyword::As) {
            let name = self.pattern_capture_name();
            Pattern::As {
                pattern: Box::new(inner),
                name,
                span: self.span_from(start),
            }
        } else {
            inner
        }
    }

    /// `closed_pattern ("|" closed_pattern)*` — the alternatives of an
    /// or-pattern, without the trailing `as` capture (that is handled one level
    /// up in [`parse_pattern`]).
    fn parse_or_pattern(&mut self) -> Pattern {
        let first = self.parse_closed_pattern();
        if self.is(&TokenKind::Pipe) {
            let start = self.peek_span().start;
            let mut alts = vec![first];
            while self.eat(&TokenKind::Pipe) {
                alts.push(self.parse_closed_pattern());
            }
            Pattern::Or(alts, self.span_from(start))
        } else {
            first
        }
    }

    /// The binding name after `as` in a pattern. It must be a single plain
    /// identifier: `_` (wildcard), a dotted/qualified name, or any other token
    /// is rejected with [`ErrorCode::ZAP2021`] (D11/#603).
    fn pattern_capture_name(&mut self) -> String {
        match self.ident_opt() {
            Some((name, _)) if name == "_" => {
                self.error_here(
                    ErrorCode::ZAP2021,
                    "`as` capture name cannot be `_`; drop the `as` to discard the value",
                );
                "<error>".to_string()
            }
            Some((name, _)) => {
                // A dotted name (`as a.b`) is not a binding target.
                if self.is(&TokenKind::Dot) {
                    self.error_here(
                        ErrorCode::ZAP2021,
                        "`as` capture must be a single plain name, not a dotted name",
                    );
                    while self.eat(&TokenKind::Dot) {
                        self.ident_opt();
                    }
                }
                name
            }
            None => {
                self.error_here(
                    ErrorCode::ZAP2021,
                    "expected a binding name after `as` in the pattern",
                );
                "<error>".to_string()
            }
        }
    }

    /// Speculatively parse a type-switch arm `case <type> <binding>:` (#2158).
    /// The head must look like a type (a type keyword such as `int64`/`list`, or
    /// an identifier); a type is then parsed and must be followed by a binding
    /// identifier (`_` to discard the value). On any other shape — a bare
    /// capture, a struct/variant pattern, an `as`-capture, a literal — the parser
    /// is rolled back (position and any speculative errors) and `None` is
    /// returned so the ordinary pattern grammar runs. Mirrors the
    /// checkpoint/rollback of `try_declaration`.
    fn try_type_pattern(&mut self, start: u32) -> Option<Pattern> {
        let head_is_type = match self.peek() {
            TokenKind::Keyword(k) => k.is_type(),
            TokenKind::Ident(_) => true,
            _ => false,
        };
        if !head_is_type {
            return None;
        }
        let cp = (self.pos, self.errors.len());
        let ty = self.parse_type();
        // A type pattern iff a binding identifier follows the type.
        if self.errors.len() == cp.1 {
            if let TokenKind::Ident(_) = self.peek() {
                let (bind, _) = self.ident_opt().expect("peeked an identifier");
                let binding = if bind == "_" { None } else { Some(bind) };
                return Some(Pattern::Type {
                    ty,
                    binding,
                    span: self.span_from(start),
                });
            }
        }
        // Not a type pattern — roll back for the ordinary grammar.
        self.pos = cp.0;
        self.errors.truncate(cp.1);
        None
    }

    fn parse_closed_pattern(&mut self) -> Pattern {
        let start = self.peek_span().start;
        // #2158: a type-switch arm `case <type> <binding>:` — a type followed by
        // a binding identifier (`_` to discard). Try it speculatively, since the
        // ordinary pattern grammar also starts with an identifier: parse a type
        // and require a trailing binding ident; on anything else roll the parser
        // back to the position below. This lets the type be any type the `as`
        // cast admits (`Circle c`, `int64 n`, `str _`, `list[int64] xs`,
        // `mod.Widget w`) while a bare name (`case Circle:` → capture), a struct
        // pattern (`case Circle(r):`) and an enum variant (`case Day.Mon:`) still
        // reach the grammar below, because none of them is followed by a bare
        // binding identifier.
        if let Some(p) = self.try_type_pattern(start) {
            return p;
        }
        let span = self.peek_span();
        match self.peek().clone() {
            TokenKind::Ident(name) if name == "_" => {
                self.bump();
                Pattern::Wildcard(span)
            }
            TokenKind::Ident(name) => {
                self.bump();
                // A dotted/qualified name: `Color.RED`, `Shape.Circle`, ...
                // (D-0018/D-0046). Enum members/variants are matched qualified.
                let mut path = vec![name.clone()];
                while self.eat(&TokenKind::Dot) {
                    path.push(self.member_name("qualified pattern name"));
                }
                // Struct / enum-variant pattern: `Path(pat_args)`. Arguments are
                // positional (`r`) or by name (`h=h`), developer's choice
                // (D-0040/D-0046).
                if self.is(&TokenKind::LParen) {
                    self.bump();
                    let mut args = Vec::new();
                    if !self.is(&TokenKind::RParen) {
                        loop {
                            args.push(self.parse_pat_arg());
                            if !self.eat(&TokenKind::Comma) {
                                break;
                            }
                        }
                    }
                    self.expect(&TokenKind::RParen, "')'");
                    Pattern::Struct {
                        path,
                        args: Some(args),
                        span: self.span_from(start),
                    }
                } else if path.len() == 1 {
                    // A bare name binds (capture, Python semantics, D-0040).
                    Pattern::Capture { name, span }
                } else {
                    // A qualified constant or payload-free variant with no
                    // parens: `Color.RED`, `Shape.Unit`.
                    Pattern::Struct {
                        path,
                        args: None,
                        span: self.span_from(start),
                    }
                }
            }
            TokenKind::Star => {
                self.bump();
                let name = self.ident_opt().map(|(n, _)| n);
                Pattern::Rest {
                    name,
                    span: self.span_from(start),
                }
            }
            TokenKind::LBracket => {
                self.bump();
                let mut pats = Vec::new();
                if !self.is(&TokenKind::RBracket) {
                    loop {
                        pats.push(self.parse_pattern());
                        if !self.eat(&TokenKind::Comma) {
                            break;
                        }
                    }
                }
                self.expect(&TokenKind::RBracket, "']'");
                Pattern::Sequence(pats, self.span_from(start))
            }
            TokenKind::LParen => {
                self.bump();
                let mut pats = Vec::new();
                if !self.is(&TokenKind::RParen) {
                    loop {
                        pats.push(self.parse_pattern());
                        if !self.eat(&TokenKind::Comma) {
                            break;
                        }
                    }
                }
                self.expect(&TokenKind::RParen, "')'");
                Pattern::Tuple(pats, self.span_from(start))
            }
            _ => {
                // Literal pattern (numbers, strings, True/False/None).
                let e = self.parse_operand();
                Pattern::Literal(e)
            }
        }
    }

    /// One argument of a struct/variant pattern: `IDENT "=" pattern` (by name)
    /// or `pattern` (positional, declaration order; D-0040/D-0046).
    fn parse_pat_arg(&mut self) -> PatArg {
        let start = self.peek_span().start;
        let named =
            matches!(self.peek(), TokenKind::Ident(_)) && matches!(self.peek2(), TokenKind::Assign);
        if named {
            let name = self.ident("field name");
            self.expect(&TokenKind::Assign, "'='");
            let pattern = self.parse_pattern();
            PatArg {
                name: Some(name),
                pattern,
                span: self.span_from(start),
            }
        } else {
            let pattern = self.parse_pattern();
            PatArg {
                name: None,
                pattern,
                span: self.span_from(start),
            }
        }
    }
}

/// Convert a parsed expression used as an assignment target into a
/// [`BindTarget`] (D-0049). A tuple expression destructures positionally; any
/// other expression is a single lvalue leaf. (`*rest` cannot appear in a parsed
/// expression, so parenthesized rest is only reachable via a declaration's
/// `parse_bind_target`.)
fn expr_to_bind_target(e: Expr) -> BindTarget {
    match e {
        Expr::Tuple(elems, span) => {
            BindTarget::Tuple(elems.into_iter().map(expr_to_bind_target).collect(), span)
        }
        other => BindTarget::Elem(other),
    }
}

/// Reconstruct a tuple expression from a bind target that turned out not to be
/// an assignment (a bare tuple expression statement, e.g. `a, b`).
fn bind_target_to_expr(bt: BindTarget) -> Expr {
    match bt {
        BindTarget::Elem(e) => e,
        BindTarget::Tuple(elems, span) => {
            Expr::Tuple(elems.into_iter().map(bind_target_to_expr).collect(), span)
        }
        // A `*rest` in expression position is not representable; fall back to the
        // inner expression (this only arises from malformed input).
        BindTarget::Rest(inner, _) => bind_target_to_expr(*inner),
    }
}

#[cfg(test)]
mod prelude_drop_tests_2473 {
    //! #2473: the prelude shadow-drop closure propagates through function
    //! names, and only a real reference (a name, a type annotation, a variant
    //! pattern head) counts as a mention — not an attribute name after a module
    //! qualifier, a field/keyword name, or string text.
    use super::{item_mentions_any, parse_str, prelude_drop_closure};
    use std::collections::HashSet;

    fn items(src: &str) -> Vec<crate::ast::Item> {
        let (m, perrs, lerrs) = parse_str(src);
        assert!(perrs.is_empty() && lerrs.is_empty(), "{perrs:?} {lerrs:?}");
        m.items
    }

    fn names(xs: &[&str]) -> HashSet<String> {
        xs.iter().map(|s| s.to_string()).collect()
    }

    const FAKE_PRELUDE: &str = "\
struct Cell:
    int64 v

def __make_cell() -> Cell:
    return Cell(1)

def __uses_maker() -> int64:
    auto c = __make_cell()
    return 1

def __uses_user() -> int64:
    return __uses_maker()

def __unrelated() -> int64:
    return 2

struct Holder:
    int64 n

    def build(self) -> int64:
        return __uses_user()
";

    #[test]
    fn closure_propagates_through_function_names() {
        let prelude = items(FAKE_PRELUDE);
        let user: HashSet<&str> = ["Cell"].into_iter().collect();
        let dropped = prelude_drop_closure(&prelude, &user);
        // `Cell` is shadowed; `__make_cell` names it; `__uses_maker` calls the
        // dropped `__make_cell`; `__uses_user` calls `__uses_maker`; `Holder`
        // calls `__uses_user` from a method. Only `__unrelated` survives.
        assert_eq!(
            dropped,
            names(&[
                "Cell",
                "__make_cell",
                "__uses_maker",
                "__uses_user",
                "Holder"
            ])
        );
    }

    #[test]
    fn no_collision_drops_nothing() {
        let prelude = items(FAKE_PRELUDE);
        let user: HashSet<&str> = ["Unrelated"].into_iter().collect();
        assert!(prelude_drop_closure(&prelude, &user).is_empty());
    }

    #[test]
    fn module_attribute_is_not_a_mention() {
        let it = items("def f() -> int64:\n    auto c = sync.Condition()\n    return 1\n");
        assert!(!item_mentions_any(&it[0], &names(&["Condition"])));
    }

    #[test]
    fn field_keyword_and_string_text_are_not_mentions() {
        let it = items(
            "def f(int64 Condition) -> str:\n    auto p = Point(Condition=1)\n    return \"Condition\"\n",
        );
        // `Condition` as a parameter name / keyword name / string text: the
        // parameter is a binding, so its uses are `Name`s — but this function
        // never *uses* it, so nothing here references a type `Condition`.
        assert!(!item_mentions_any(&it[0], &names(&["Condition"])));
    }

    #[test]
    fn names_annotations_and_variant_patterns_are_mentions() {
        let call = items("def f() -> int64:\n    auto c = Condition(1)\n    return 1\n");
        assert!(item_mentions_any(&call[0], &names(&["Condition"])));
        let ann = items("def f(Condition c) -> int64:\n    return 1\n");
        assert!(item_mentions_any(&ann[0], &names(&["Condition"])));
        let generic = items("def f(list[Condition] cs) -> int64:\n    return 1\n");
        assert!(item_mentions_any(&generic[0], &names(&["Condition"])));
        let pat = items(
            "def f(int64 x) -> int64:\n    match x:\n        case Shape.Unit:\n            return 1\n    return 0\n",
        );
        assert!(item_mentions_any(&pat[0], &names(&["Shape"])));
        let assoc = items("def f() -> int64:\n    return Holder.make()\n");
        assert!(item_mentions_any(&assoc[0], &names(&["Holder"])));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_ok(src: &str) -> Module {
        let (module, perrs, lerrs) = parse_str(src);
        assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
        assert!(perrs.is_empty(), "parse errors: {perrs:?}");
        module
    }

    #[test]
    fn prelude_derivable_hook_is_gated_to_json_deriving_programs() {
        // The prelude registers the Json codec's `@derivable` generators (#1558,
        // via `json_derive.zap`), so `prelude_derivable_generators()` is now
        // non-empty — but the #1596 hook still only fires for a program that
        // routes one of them. A program that does not derive Json (no reference to
        // a generator) leaves `references_prelude_derivable` false, so it gets no
        // extra prelude injection and stays byte-for-byte unchanged.
        let gens = prelude_derivable_generators();
        assert!(
            gens.iter().any(|g| g == "__derive_json_to")
                && gens.iter().any(|g| g == "__derive_json_from"),
            "the prelude Json codec generators must be registered: {gens:?}"
        );
        let m = parse_ok("@derive(Eq)\nstruct S:\n    int64 a\n\ndef main():\n    pass\n");
        assert!(
            !references_prelude_derivable(&m),
            "a non-Json-deriving program must not trigger the prelude derivable injection"
        );
    }

    #[test]
    fn empty_module() {
        let m = parse_ok("");
        assert!(m.items.is_empty());
    }

    #[test]
    fn unsafe_block_parses_to_unsafe_stmt() {
        // `unsafe:` is a compound statement with an ordinary suite body (D-0200).
        let m = parse_ok("def main():\n    unsafe:\n        print(1)\n        print(2)\n");
        let Item::Function(f) = &m.items[0] else {
            panic!("expected function");
        };
        match &f.body.stmts[0] {
            Stmt::Unsafe { body, .. } => assert_eq!(body.stmts.len(), 2),
            other => panic!("expected an unsafe statement, got {other:?}"),
        }
    }

    fn interface_of(m: &Module) -> &InterfaceDef {
        m.items
            .iter()
            .find_map(|i| match i {
                Item::Interface(x) => Some(x),
                _ => None,
            })
            .expect("an interface item")
    }

    fn supertype_names(i: &InterfaceDef) -> Vec<String> {
        i.supertypes
            .iter()
            .map(|t| match t {
                Type::Named { name, .. } => name.clone(),
                _ => "<non-named>".to_string(),
            })
            .collect()
    }

    #[test]
    fn interface_without_supertypes_parses_empty_list() {
        // A plain interface (the original form) carries no supertypes.
        let m = parse_ok("interface Equatable:\n    def eq(self) -> bool\n");
        let i = interface_of(&m);
        assert!(i.supertypes.is_empty());
        assert_eq!(i.methods.len(), 1);
    }

    #[test]
    fn interface_with_single_supertype_parses() {
        // `interface Hashable: Equatable` records one supertype and still parses
        // its method block (D-0139/#806).
        let m = parse_ok("interface Hashable: Equatable\n    def hash(self) -> int64\n");
        let i = interface_of(&m);
        assert_eq!(supertype_names(i), vec!["Equatable".to_string()]);
        assert_eq!(i.methods.len(), 1);
        assert_eq!(i.methods[0].name, "hash");
    }

    #[test]
    fn interface_with_multiple_supertypes_parses() {
        // A comma-separated supertype list is recorded in order.
        let m = parse_ok("interface C: A, B\n    def c(self) -> int64\n");
        let i = interface_of(&m);
        assert_eq!(supertype_names(i), vec!["A".to_string(), "B".to_string()]);
    }

    #[test]
    fn interface_associated_type_parses() {
        // `type Out` in an interface body declares an associated type (#1207);
        // the method block parses alongside it.
        let m =
            parse_ok("interface Producer[In]:\n    type Out\n    def make(self, In seed) -> Out\n");
        let i = interface_of(&m);
        assert_eq!(
            i.assoc_types
                .iter()
                .map(|a| a.name.clone())
                .collect::<Vec<_>>(),
            vec!["Out".to_string()]
        );
        assert_eq!(
            i.generics
                .iter()
                .map(|g| g.name.clone())
                .collect::<Vec<_>>(),
            vec!["In".to_string()]
        );
        assert_eq!(i.methods.len(), 1);
        assert_eq!(i.methods[0].name, "make");
    }

    #[test]
    fn interface_multiple_associated_types_parse_in_order() {
        // Several `type` lines are recorded in declaration order, interleaved
        // with methods.
        let m = parse_ok(
            "interface Two:\n    type A\n    def one(self) -> A\n    type B\n    def two(self) -> B\n",
        );
        let i = interface_of(&m);
        assert_eq!(
            i.assoc_types
                .iter()
                .map(|a| a.name.clone())
                .collect::<Vec<_>>(),
            vec!["A".to_string(), "B".to_string()]
        );
        assert_eq!(i.methods.len(), 2);
    }

    #[test]
    fn interface_without_associated_types_has_empty_list() {
        // Regression: a plain interface carries no associated types.
        let m = parse_ok("interface Shape:\n    def area(self) -> f64\n");
        assert!(interface_of(&m).assoc_types.is_empty());
    }

    #[test]
    fn interface_with_supertype_and_empty_body_parses() {
        // Refinement composes with a body that is only `pass`-free but present;
        // the header `:` + supertype + NEWLINE + INDENT block round-trips.
        let m = parse_ok(
            "interface A:\n    def a(self) -> int64\n\ninterface B: A\n    def b(self) -> int64\n",
        );
        // The second interface is the refining one.
        let b = m
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Interface(x) => Some(x),
                _ => None,
            })
            .find(|x| x.name == "B")
            .expect("interface B");
        assert_eq!(supertype_names(b), vec!["A".to_string()]);
    }

    #[test]
    fn wrap_decorator_member_parses_structure() {
        // The `wrap(call)` form (#653): the member captures the `call` macro
        // param, the nested `def inner(*args)` signature + body, and the
        // `return inner` trailer.
        let m = parse_ok(
            "decorator retry(int64 times):\n    def wrap(call):\n        def inner(*args):\n            return call(*args)\n        return inner\n",
        );
        let Item::Decorator(d) = &m.items[0] else {
            panic!("expected decorator");
        };
        assert_eq!(d.members.len(), 1);
        let mem = &d.members[0];
        assert_eq!(mem.name, "wrap");
        assert_eq!(mem.params, vec!["call".to_string()]);
        let w = mem.wrap.as_ref().expect("wrap form captured");
        assert_eq!(w.inner_name, "inner");
        assert_eq!(w.inner_params.len(), 1);
        assert_eq!(w.inner_params[0].name, "args");
        assert!(w.inner_params[0].variadic);
        assert!(!w.inner_params[0].kwargs);
        // The inner body (the `return call(*args)`) lives on `body`.
        assert_eq!(mem.body.as_ref().expect("inner body").stmts.len(), 1);
        // The trailer is exactly `return inner`.
        assert_eq!(w.trailer.len(), 1);
        assert!(matches!(
            &w.trailer[0],
            Stmt::Return { value: Some(Expr::Name(n, _)), .. } if n == "inner"
        ));
    }

    #[test]
    fn before_after_member_has_no_wrap_form() {
        let m = parse_ok("decorator traced:\n    def before(ctx):\n        print(ctx.name)\n");
        let Item::Decorator(d) = &m.items[0] else {
            panic!("expected decorator");
        };
        assert!(d.members[0].wrap.is_none(), "before/after has no wrap form");
        assert!(d.members[0].body.is_some());
    }

    #[test]
    fn fib_fixture_parses() {
        let src = include_str!("../../../tests/golden/fib.zap");
        let m = parse_ok(src);
        assert_eq!(m.items.len(), 2);
        match &m.items[0] {
            Item::Function(f) => {
                assert_eq!(f.name, "fib");
                assert_eq!(f.params.len(), 1);
                assert_eq!(f.params[0].name, "n");
                assert!(matches!(&f.ret, Some(Type::Named { name, .. }) if name == "int64"));
            }
            _ => panic!("expected function"),
        }
    }

    #[test]
    fn assert_captures_condition_source() {
        let m = parse_ok("def main():\n    assert x + 1 == y, \"msg\"\n");
        let Item::Function(f) = &m.items[0] else {
            panic!("expected function");
        };
        match &f.body.stmts[0] {
            Stmt::Assert { cond_src, msg, .. } => {
                assert_eq!(cond_src, "x + 1 == y");
                assert!(msg.is_some(), "message should be parsed");
            }
            other => panic!("expected an assert, got {other:?}"),
        }
    }

    #[test]
    fn assert_without_message_parses() {
        let m = parse_ok("def main():\n    assert ok\n");
        let Item::Function(f) = &m.items[0] else {
            panic!("expected function");
        };
        assert!(matches!(&f.body.stmts[0], Stmt::Assert { msg: None, .. }));
    }

    #[test]
    fn scope_block_and_spawn_detached_parse() {
        // `scope(...)` parses as a compound statement owning a `spawn`; the inner
        // `spawn` is not detached, while `spawn detached` sets the modifier and
        // `spawn detached()` (a call to a fn literally named `detached`) does not
        // (ticket #50, D-0044).
        let m = parse_ok(
            "def main():\n    scope(on_error=OnError.Wait):\n        spawn f()\n        spawn detached g()\n    spawn detached h()\n    spawn detached()\n",
        );
        let Item::Function(f) = &m.items[0] else {
            panic!("expected function");
        };
        let stmts = &f.body.stmts;
        match &stmts[0] {
            Stmt::Scope { opts, body, .. } => {
                assert_eq!(opts.len(), 1);
                assert_eq!(opts[0].name.as_deref(), Some("on_error"));
                assert!(matches!(
                    &body.stmts[0],
                    Stmt::Spawn {
                        detached: false,
                        ..
                    }
                ));
                assert!(matches!(&body.stmts[1], Stmt::Spawn { detached: true, .. }));
            }
            other => panic!("expected a scope statement, got {other:?}"),
        }
        assert!(matches!(&stmts[1], Stmt::Spawn { detached: true, .. }));
        // `spawn detached()` — `detached` is the callee, not the modifier.
        assert!(matches!(
            &stmts[2],
            Stmt::Spawn {
                detached: false,
                ..
            }
        ));
    }

    #[test]
    fn loop_sum_fixture_parses() {
        let src = include_str!("../../../tests/golden/loop_sum.zap");
        let m = parse_ok(src);
        assert_eq!(m.items.len(), 1);
        match &m.items[0] {
            Item::Function(f) => {
                assert_eq!(f.name, "main");
                // auto total = 0 ; for ...: ... ; print(total)
                assert!(f.body.stmts.len() >= 3);
                assert!(matches!(f.body.stmts[0], Stmt::Let { .. }));
                assert!(matches!(f.body.stmts[1], Stmt::For { .. }));
            }
            _ => panic!("expected function"),
        }
    }

    #[test]
    fn declaration_forms() {
        let m = parse_ok("int64 count = 0\nauto name = \"zap\"\nconst f64 PI = 3.14\n");
        assert_eq!(m.items.len(), 3);
        assert!(matches!(
            &m.items[0],
            Item::Stmt(Stmt::Let {
                ty: Some(_),
                is_const: false,
                ..
            })
        ));
        assert!(matches!(
            &m.items[1],
            Item::Stmt(Stmt::Let { ty: None, .. })
        ));
        assert!(matches!(
            &m.items[2],
            Item::Stmt(Stmt::Let { is_const: true, .. })
        ));
    }

    #[test]
    fn assignment_vs_declaration() {
        // `x = 1` is an assignment, not a declaration.
        let m = parse_ok("x = 1\nx.y = 2\narr[0] = 3\n");
        assert!(matches!(&m.items[0], Item::Stmt(Stmt::Assign { .. })));
        assert!(matches!(&m.items[1], Item::Stmt(Stmt::Assign { .. })));
        assert!(matches!(&m.items[2], Item::Stmt(Stmt::Assign { .. })));
    }

    #[test]
    fn precedence_mul_over_add() {
        // 1 + 2 * 3  ->  1 + (2 * 3)
        let m = parse_ok("x = 1 + 2 * 3\n");
        let Item::Stmt(Stmt::Assign { value, .. }) = &m.items[0] else {
            panic!("assign");
        };
        let Expr::Binary { op, rhs, .. } = value else {
            panic!("binary");
        };
        assert_eq!(*op, BinOp::Add);
        assert!(matches!(rhs.as_ref(), Expr::Binary { op: BinOp::Mul, .. }));
    }

    #[test]
    fn chained_comparison_builds_compare_node() {
        // `a < b < c` is a Python-chained comparison, NOT left-associative
        // `(a < b) < c` (I#386): the parser emits a single `Compare`.
        let m = parse_ok("x = a < b < c\n");
        let Item::Stmt(Stmt::Assign { value, .. }) = &m.items[0] else {
            panic!("assign");
        };
        let Expr::Compare { first, rest, .. } = value else {
            panic!("expected Compare, got {value:?}");
        };
        assert!(matches!(first.as_ref(), Expr::Name(n, _) if n == "a"));
        assert_eq!(rest.len(), 2);
        assert_eq!(rest[0].0, BinOp::Lt);
        assert_eq!(rest[1].0, BinOp::Lt);
        assert!(matches!(&rest[0].1, Expr::Name(n, _) if n == "b"));
        assert!(matches!(&rest[1].1, Expr::Name(n, _) if n == "c"));
    }

    #[test]
    fn chained_comparison_mixed_ops_and_length() {
        // A four-operand chain with mixed operators: `1 < a <= b == c`.
        let m = parse_ok("x = 1 < a <= b == c\n");
        let Item::Stmt(Stmt::Assign { value, .. }) = &m.items[0] else {
            panic!("assign");
        };
        let Expr::Compare { rest, .. } = value else {
            panic!("expected Compare, got {value:?}");
        };
        let ops: Vec<BinOp> = rest.iter().map(|(op, _)| *op).collect();
        assert_eq!(ops, vec![BinOp::Lt, BinOp::Le, BinOp::Eq]);
    }

    #[test]
    fn single_comparison_stays_binary() {
        // A lone comparison is unchanged — still an `Expr::Binary`.
        let m = parse_ok("x = a < b\n");
        let Item::Stmt(Stmt::Assign { value, .. }) = &m.items[0] else {
            panic!("assign");
        };
        assert!(matches!(value, Expr::Binary { op: BinOp::Lt, .. }));
    }

    #[test]
    fn parenthesized_comparison_is_not_chained() {
        // Explicit parens defeat chaining: `(a < b) < c` really does compare a
        // bool against `c`, so it is nested `Binary`, not a `Compare`.
        let m = parse_ok("x = (a < b) < c\n");
        let Item::Stmt(Stmt::Assign { value, .. }) = &m.items[0] else {
            panic!("assign");
        };
        let Expr::Binary { op, lhs, .. } = value else {
            panic!("expected Binary, got {value:?}");
        };
        assert_eq!(*op, BinOp::Lt);
        assert!(matches!(lhs.as_ref(), Expr::Binary { op: BinOp::Lt, .. }));
    }

    #[test]
    fn is_operator_parses_as_binary() {
        // `a is b` is a lone comparison -> `Expr::Binary` with `BinOp::Is`.
        let m = parse_ok("x = a is b\n");
        let Item::Stmt(Stmt::Assign { value, .. }) = &m.items[0] else {
            panic!("assign");
        };
        let Expr::Binary { op, lhs, rhs, .. } = value else {
            panic!("expected Binary, got {value:?}");
        };
        assert_eq!(*op, BinOp::Is);
        assert!(matches!(lhs.as_ref(), Expr::Name(n, _) if n == "a"));
        assert!(matches!(rhs.as_ref(), Expr::Name(n, _) if n == "b"));
    }

    #[test]
    fn is_not_operator_parses_as_one_binary() {
        // The two-token `is not` is a single `BinOp::IsNot`, not `is` applied to
        // a `not`-prefixed operand. `x is not None` -> `IsNot(x, None)`.
        let m = parse_ok("x = v is not None\n");
        let Item::Stmt(Stmt::Assign { value, .. }) = &m.items[0] else {
            panic!("assign");
        };
        let Expr::Binary { op, lhs, rhs, .. } = value else {
            panic!("expected Binary, got {value:?}");
        };
        assert_eq!(*op, BinOp::IsNot);
        assert!(matches!(lhs.as_ref(), Expr::Name(n, _) if n == "v"));
        assert!(matches!(rhs.as_ref(), Expr::None(_)));
    }

    #[test]
    fn is_chains_like_other_comparisons() {
        // `a is b is c` is a Python-chained comparison (I#386), NOT the
        // left-associative `(a is b) is c`: the parser emits a single `Compare`
        // with two `Is` links.
        let m = parse_ok("x = a is b is c\n");
        let Item::Stmt(Stmt::Assign { value, .. }) = &m.items[0] else {
            panic!("assign");
        };
        let Expr::Compare { first, rest, .. } = value else {
            panic!("expected Compare, got {value:?}");
        };
        assert!(matches!(first.as_ref(), Expr::Name(n, _) if n == "a"));
        assert_eq!(rest.len(), 2);
        assert_eq!(rest[0].0, BinOp::Is);
        assert_eq!(rest[1].0, BinOp::Is);
    }

    #[test]
    fn is_mixes_in_a_comparison_chain() {
        // `is`/`is not` share the comparison precedence level, so they chain
        // alongside `==` etc.: `a is b == c` and `x is not None == y` each build
        // one `Compare` carrying the identity and equality links in order.
        let m = parse_ok("r = a is b == c\n");
        let Item::Stmt(Stmt::Assign { value, .. }) = &m.items[0] else {
            panic!("assign");
        };
        let Expr::Compare { rest, .. } = value else {
            panic!("expected Compare, got {value:?}");
        };
        let ops: Vec<BinOp> = rest.iter().map(|(op, _)| *op).collect();
        assert_eq!(ops, vec![BinOp::Is, BinOp::Eq]);

        let m = parse_ok("r = x is not None == y\n");
        let Item::Stmt(Stmt::Assign { value, .. }) = &m.items[0] else {
            panic!("assign");
        };
        let Expr::Compare { rest, .. } = value else {
            panic!("expected Compare, got {value:?}");
        };
        let ops: Vec<BinOp> = rest.iter().map(|(op, _)| *op).collect();
        assert_eq!(ops, vec![BinOp::IsNot, BinOp::Eq]);
    }

    #[test]
    fn is_binds_at_comparison_precedence() {
        // `is` sits at comparison precedence, below `+`: `a + b is c` parses as
        // `(a + b) is c`, i.e. the left operand of `is` is the whole `a + b`.
        let m = parse_ok("r = a + b is c\n");
        let Item::Stmt(Stmt::Assign { value, .. }) = &m.items[0] else {
            panic!("assign");
        };
        let Expr::Binary { op, lhs, .. } = value else {
            panic!("expected Binary, got {value:?}");
        };
        assert_eq!(*op, BinOp::Is);
        assert!(matches!(lhs.as_ref(), Expr::Binary { op: BinOp::Add, .. }));
    }

    #[test]
    fn power_is_right_associative() {
        // 2 ** 3 ** 2 -> 2 ** (3 ** 2)
        let m = parse_ok("x = 2 ** 3 ** 2\n");
        let Item::Stmt(Stmt::Assign { value, .. }) = &m.items[0] else {
            panic!();
        };
        let Expr::Binary { op, rhs, .. } = value else {
            panic!();
        };
        assert_eq!(*op, BinOp::Pow);
        assert!(matches!(rhs.as_ref(), Expr::Binary { op: BinOp::Pow, .. }));
    }

    #[test]
    fn aug_assign_and_call() {
        let m = parse_ok("total += f(x, y=2)\n");
        let Item::Stmt(Stmt::AugAssign { op, value, .. }) = &m.items[0] else {
            panic!("aug assign");
        };
        assert_eq!(*op, BinOp::Add);
        let Expr::Call { args, .. } = value else {
            panic!("call");
        };
        assert_eq!(args.len(), 2);
        assert_eq!(args[1].name.as_deref(), Some("y"));
    }

    #[test]
    fn comprehension_filter_not_ternary() {
        let m = parse_ok("xs = [x * x for x in range(10) if x > 1]\n");
        let Item::Stmt(Stmt::Assign { value, .. }) = &m.items[0] else {
            panic!();
        };
        assert!(matches!(
            value,
            Expr::ListComp { clauses, .. } if clauses.len() == 1 && clauses[0].ifs.len() == 1
        ));
    }

    #[test]
    fn comprehension_multiple_for_and_if_clauses() {
        // Two `for` clauses with a trailing filter (#599).
        let m = parse_ok("xs = [x * y for x in a for y in b if x != y]\n");
        let Item::Stmt(Stmt::Assign { value, .. }) = &m.items[0] else {
            panic!();
        };
        let Expr::ListComp { clauses, .. } = value else {
            panic!("expected a list comprehension");
        };
        assert_eq!(clauses.len(), 2);
        assert_eq!(clauses[0].var, "x");
        assert!(clauses[0].ifs.is_empty());
        assert_eq!(clauses[1].var, "y");
        assert_eq!(clauses[1].ifs.len(), 1);

        // A filter on the first clause, then a second `for`: the `if` attaches
        // to the clause it follows.
        let m = parse_ok("xs = [x for x in a if x > 0 for y in b]\n");
        let Item::Stmt(Stmt::Assign { value, .. }) = &m.items[0] else {
            panic!();
        };
        let Expr::ListComp { clauses, .. } = value else {
            panic!("expected a list comprehension");
        };
        assert_eq!(clauses.len(), 2);
        assert_eq!(clauses[0].ifs.len(), 1);
        assert!(clauses[1].ifs.is_empty());
    }

    #[test]
    fn genexpr_parses() {
        // A bare generator expression `(x for x in xs)` (#596) — distinct from a
        // parenthesized group and a tuple.
        let m = parse_ok("xs = (x * x for x in a)\n");
        let Item::Stmt(Stmt::Assign { value, .. }) = &m.items[0] else {
            panic!();
        };
        let Expr::GenExp { elem, clauses, .. } = value else {
            panic!("expected a generator expression, got {value:?}");
        };
        assert!(matches!(elem.as_ref(), Expr::Binary { .. }));
        assert_eq!(clauses.len(), 1);
        assert_eq!(clauses[0].var, "x");
        assert!(clauses[0].ifs.is_empty());
    }

    #[test]
    fn genexpr_multi_clause_parses() {
        // Multiple `for`/`if` clauses in a genexpr, same grammar as a
        // comprehension (#596 pairs with #599).
        let m = parse_ok("xs = (x for x in a if x > 0 for y in b)\n");
        let Item::Stmt(Stmt::Assign { value, .. }) = &m.items[0] else {
            panic!();
        };
        let Expr::GenExp { clauses, .. } = value else {
            panic!("expected a generator expression");
        };
        assert_eq!(clauses.len(), 2);
        assert_eq!(clauses[0].var, "x");
        assert_eq!(clauses[0].ifs.len(), 1);
        assert_eq!(clauses[1].var, "y");
        assert!(clauses[1].ifs.is_empty());
    }

    #[test]
    fn paren_group_is_not_a_genexpr() {
        // A parenthesized expression with no `for` stays a grouping paren.
        let m = parse_ok("xs = (a + b)\n");
        let Item::Stmt(Stmt::Assign { value, .. }) = &m.items[0] else {
            panic!();
        };
        assert!(
            matches!(value, Expr::Binary { .. }),
            "a plain parenthesized expression must not become a genexpr, got {value:?}"
        );
    }

    #[test]
    fn paren_tuple_is_not_a_genexpr() {
        // A comma-separated parenthesized list stays a tuple.
        let m = parse_ok("xs = (a, b)\n");
        let Item::Stmt(Stmt::Assign { value, .. }) = &m.items[0] else {
            panic!();
        };
        assert!(
            matches!(value, Expr::Tuple(elems, _) if elems.len() == 2),
            "a parenthesized tuple must not become a genexpr, got {value:?}"
        );
    }

    #[test]
    fn genexpr_as_sole_call_argument_needs_no_parens() {
        // `sum(x for x in a)` — the call's own parentheses bound the genexpr
        // (#596). The single argument is itself a `GenExp`.
        let m = parse_ok("xs = sum(x * x for x in a)\n");
        let Item::Stmt(Stmt::Assign { value, .. }) = &m.items[0] else {
            panic!();
        };
        let Expr::Call { args, .. } = value else {
            panic!("expected a call");
        };
        assert_eq!(args.len(), 1);
        assert!(
            matches!(&args[0].value, Expr::GenExp { clauses, .. } if clauses.len() == 1),
            "the sole call argument must parse as a genexpr, got {:?}",
            args[0].value
        );
    }

    #[test]
    fn named_expr_parses_in_condition_and_comprehension() {
        // `while` condition: `(line := read()) != ""` is `Binary(Ne, Named, Str)`.
        let m = parse_ok("def main():\n    while (line := read()) != \"\":\n        print(line)\n");
        let Item::Function(f) = &m.items[0] else {
            panic!("expected function");
        };
        let Stmt::While { cond, .. } = &f.body.stmts[0] else {
            panic!("expected while");
        };
        let Expr::Binary {
            op: BinOp::Ne, lhs, ..
        } = cond
        else {
            panic!("expected `!=` at the condition top");
        };
        let Expr::Named { name, value, .. } = lhs.as_ref() else {
            panic!("expected a walrus on the left of `!=`");
        };
        assert_eq!(name, "line");
        assert!(matches!(value.as_ref(), Expr::Call { .. }));

        // `if` condition: `(n := len(xs)) > 10`.
        let m = parse_ok("def main():\n    if (n := len(xs)) > 10:\n        print(n)\n");
        let Item::Function(f) = &m.items[0] else {
            panic!("expected function");
        };
        let Stmt::If { branches, .. } = &f.body.stmts[0] else {
            panic!("expected if");
        };
        let Expr::Binary {
            op: BinOp::Gt, lhs, ..
        } = &branches[0].0
        else {
            panic!("expected `>` at the condition top");
        };
        assert!(matches!(lhs.as_ref(), Expr::Named { name, .. } if name == "n"));

        // Comprehension filter: `[y for x in xs if (y := f(x)) > 0]`.
        let m = parse_ok("ys = [y for x in xs if (y := f(x)) > 0]\n");
        let Item::Stmt(Stmt::Assign { value, .. }) = &m.items[0] else {
            panic!("expected assignment");
        };
        let Expr::ListComp { clauses, .. } = value else {
            panic!("expected a list comprehension");
        };
        assert_eq!(clauses[0].ifs.len(), 1);
        let Expr::Binary { lhs, .. } = &clauses[0].ifs[0] else {
            panic!("expected a comparison filter");
        };
        assert!(matches!(lhs.as_ref(), Expr::Named { name, .. } if name == "y"));

        // A bare parenthesized named expression is a valid expression statement.
        let m = parse_ok("def main():\n    (total := 0)\n");
        let Item::Function(f) = &m.items[0] else {
            panic!("expected function");
        };
        assert!(matches!(&f.body.stmts[0], Stmt::Expr(Expr::Named { .. })));
    }

    #[test]
    fn bare_walrus_statement_is_rejected_steering_to_auto() {
        // `a := 10` as a bare statement is not a declaration shorthand (#600
        // non-goal); it is rejected with ZAP2020, which steers to `auto`.
        let (_, perrs, lerrs) = parse_str("def main():\n    a := 10\n");
        assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
        assert!(
            perrs.iter().any(|e| e.code == ErrorCode::ZAP2020),
            "expected ZAP2020 (steer to `auto`), got {perrs:?}"
        );
        assert!(
            perrs
                .iter()
                .any(|e| e.code == ErrorCode::ZAP2020 && e.message.contains("auto a =")),
            "diagnostic should suggest `auto a = ...`, got {perrs:?}"
        );
    }

    #[test]
    fn starred_display_elements_parse() {
        // `*expr` in a list display (#598).
        let m = parse_ok("xs = [1, *a, 2, *b]\n");
        let Item::Stmt(Stmt::Assign { value, .. }) = &m.items[0] else {
            panic!();
        };
        let Expr::List(elems, _) = value else {
            panic!("expected a list display");
        };
        assert_eq!(elems.len(), 4);
        assert!(matches!(elems[1], Expr::Starred { .. }));
        assert!(matches!(elems[3], Expr::Starred { .. }));

        // `*expr` in a set display, and `(x, *rest)` in a tuple display.
        let m = parse_ok("s = {*a, *b}\n");
        let Item::Stmt(Stmt::Assign { value, .. }) = &m.items[0] else {
            panic!();
        };
        assert!(
            matches!(value, Expr::Set(e, _) if e.len() == 2 && e.iter().all(|x| matches!(x, Expr::Starred { .. })))
        );

        let m = parse_ok("t = (x, *rest)\n");
        let Item::Stmt(Stmt::Assign { value, .. }) = &m.items[0] else {
            panic!();
        };
        assert!(
            matches!(value, Expr::Tuple(e, _) if e.len() == 2 && matches!(e[1], Expr::Starred { .. }))
        );
    }

    #[test]
    fn dict_display_double_star_merge_parses() {
        // `**expr` merges in a dict display (#598), mixed with pairs.
        let m = parse_ok("d = {\"a\": 1, **other, \"b\": 2}\n");
        let Item::Stmt(Stmt::Assign { value, .. }) = &m.items[0] else {
            panic!();
        };
        let Expr::Dict(items, _) = value else {
            panic!("expected a dict display");
        };
        assert_eq!(items.len(), 3);
        assert!(matches!(items[0], DictItem::Pair(..)));
        assert!(matches!(items[1], DictItem::Spread(_)));
        assert!(matches!(items[2], DictItem::Pair(..)));

        // A brace starting with `**` is a dict, not a set.
        let m = parse_ok("d = {**other}\n");
        let Item::Stmt(Stmt::Assign { value, .. }) = &m.items[0] else {
            panic!();
        };
        assert!(
            matches!(value, Expr::Dict(items, _) if items.len() == 1 && matches!(items[0], DictItem::Spread(_)))
        );
    }

    #[test]
    fn brace_literal_set_vs_dict() {
        // Comma-separated, no colon -> set.
        let m = parse_ok("s = {1, 2, 3}\n");
        let Item::Stmt(Stmt::Assign { value, .. }) = &m.items[0] else {
            panic!();
        };
        assert!(matches!(value, Expr::Set(elems, _) if elems.len() == 3));
        // Key: value pairs -> dict.
        let m = parse_ok("d = {1: 2, 3: 4}\n");
        let Item::Stmt(Stmt::Assign { value, .. }) = &m.items[0] else {
            panic!();
        };
        assert!(matches!(value, Expr::Dict(items, _) if items.len() == 2));
        // Empty braces stay a dict.
        let m = parse_ok("e = {}\n");
        let Item::Stmt(Stmt::Assign { value, .. }) = &m.items[0] else {
            panic!();
        };
        assert!(matches!(value, Expr::Dict(items, _) if items.is_empty()));
        // A `for` with no colon -> set comprehension.
        let m = parse_ok("g = {x for x in range(3)}\n");
        let Item::Stmt(Stmt::Assign { value, .. }) = &m.items[0] else {
            panic!();
        };
        assert!(matches!(value, Expr::SetComp { .. }));
    }

    #[test]
    fn ternary_expression() {
        let m = parse_ok("y = a if c else b\n");
        let Item::Stmt(Stmt::Assign { value, .. }) = &m.items[0] else {
            panic!();
        };
        assert!(matches!(value, Expr::IfElse { .. }));
    }

    #[test]
    fn if_elif_else() {
        let src = "def f(int64 x):\n    if x > 0:\n        return 1\n    elif x == 0:\n        return 0\n    else:\n        return -1\n";
        let m = parse_ok(src);
        let Item::Function(f) = &m.items[0] else {
            panic!();
        };
        let Stmt::If {
            branches,
            else_block,
            ..
        } = &f.body.stmts[0]
        else {
            panic!("if");
        };
        assert_eq!(branches.len(), 2);
        assert!(else_block.is_some());
    }

    #[test]
    fn do_while_and_match() {
        let src = "def f():\n    do:\n        step()\n    while go\n    match x:\n        case 0:\n            a()\n        case _:\n            b()\n";
        let m = parse_ok(src);
        let Item::Function(f) = &m.items[0] else {
            panic!();
        };
        assert!(matches!(f.body.stmts[0], Stmt::DoWhile { .. }));
        let Stmt::Match { arms, .. } = &f.body.stmts[1] else {
            panic!("match");
        };
        assert_eq!(arms.len(), 2);
        assert!(matches!(arms[1].pattern, Pattern::Wildcard(_)));
    }

    #[test]
    fn struct_with_fields_and_method() {
        let src = "struct Point:\n    f64 x\n    f64 y\n    def norm(self) -> f64:\n        return self.x\n";
        let m = parse_ok(src);
        let Item::Struct(s) = &m.items[0] else {
            panic!("struct");
        };
        assert_eq!(s.name, "Point");
        assert_eq!(s.fields.len(), 2);
        assert_eq!(s.methods.len(), 1);
        assert_eq!(s.methods[0].params[0].name, "self");
        assert!(!s.is_value, "a plain struct is a reference type (D-0023)");
    }

    #[test]
    fn value_struct_modifier_parses() {
        // The contextual `value` modifier (D-0051) sets the flag; `value` stays a
        // usable identifier elsewhere.
        let m = parse_ok("value struct Vec2:\n    f64 x\n    f64 y\n");
        let Item::Struct(s) = &m.items[0] else {
            panic!("struct");
        };
        assert_eq!(s.name, "Vec2");
        assert!(s.is_value, "`value struct` should set is_value");

        // `value` not immediately before `struct` is an ordinary identifier.
        let m2 = parse_ok("def f():\n    auto value = 3\n    print(value)\n");
        assert!(matches!(&m2.items[0], Item::Function(_)));
    }

    #[test]
    fn bitfield_width_parses() {
        // A C-style bit width `: N` after the field name (I#173, D-0068) is
        // captured in `Field::bits`; a width-less field stays `None`.
        let m =
            parse_ok("value struct Flags:\n    int64 kind : 3\n    int64 level : 5\n    bool on\n");
        let Item::Struct(s) = &m.items[0] else {
            panic!("struct");
        };
        assert_eq!(s.fields[0].bits, Some(3));
        assert_eq!(s.fields[1].bits, Some(5));
        assert_eq!(s.fields[2].bits, None);
    }

    #[test]
    fn value_struct_with_decorator_parses() {
        // Decorators precede the `value` modifier (`decorators [ "value" ]
        // "struct"`, grammar).
        let m = parse_ok("@derive(Eq)\nvalue struct Key:\n    int64 a\n");
        let Item::Struct(s) = &m.items[0] else {
            panic!("struct");
        };
        assert!(s.is_value);
        assert_eq!(s.decorators.len(), 1);
    }

    #[test]
    fn generic_declarations_parse_with_params_and_bounds() {
        // Type params on struct/enum/fn, and an optional interface bound that is
        // parsed and carried now (I#154 Fork B); enforcement is deferred.
        let m = parse_ok(
            "struct Box[T]:\n    T value\nenum Optional[T]:\n    Some(T value)\n    None\n\
             def max_of[T: Ordered, U](T a, U b) -> T:\n    return a\n",
        );
        let Item::Struct(s) = &m.items[0] else {
            panic!("struct");
        };
        assert_eq!(s.generics.len(), 1);
        assert_eq!(s.generics[0].name, "T");
        assert!(s.generics[0].bound.is_none());
        let Item::Enum(e) = &m.items[1] else {
            panic!("enum");
        };
        assert_eq!(e.generics.len(), 1);
        assert_eq!(e.generics[0].name, "T");
        assert_eq!(e.variants.len(), 2);
        let Item::Function(f) = &m.items[2] else {
            panic!("fn");
        };
        assert_eq!(f.generics.len(), 2);
        assert_eq!(f.generics[0].name, "T");
        // `T: Ordered` carries the bound.
        assert!(
            matches!(&f.generics[0].bound, Some(Type::Named { name, .. }) if name == "Ordered")
        );
        assert!(f.generics[1].bound.is_none());
    }

    #[test]
    fn type_alias_plain_parses() {
        // `type Name = <type>` (#606): a transparent alias item with no generics.
        let m = parse_ok("type Row = (int64, str)\n");
        let Item::TypeAlias(a) = &m.items[0] else {
            panic!("expected a type alias, got {:?}", m.items[0]);
        };
        assert_eq!(a.name, "Row");
        assert!(a.generics.is_empty());
        assert!(matches!(&a.target, Type::Tuple { elems, .. } if elems.len() == 2));
    }

    #[test]
    fn type_alias_generic_parses() {
        // The generic form `type Name[T] = <type>` (#606) carries the type
        // parameters, which the target may reference.
        let m = parse_ok("type Pair[T] = (T, T)\n");
        let Item::TypeAlias(a) = &m.items[0] else {
            panic!("expected a type alias");
        };
        assert_eq!(a.name, "Pair");
        assert_eq!(a.generics.len(), 1);
        assert_eq!(a.generics[0].name, "T");
        assert!(matches!(&a.target, Type::Tuple { elems, .. } if elems.len() == 2));
    }

    #[test]
    fn type_alias_to_named_and_collection_parse() {
        // The target may be a plain named type, or a built-in collection whose
        // element is itself an alias-eligible named type.
        let m =
            parse_ok("type Id = int64\ntype Ids = list[int64]\ntype Table = dict[str, int64]\n");
        assert_eq!(m.items.len(), 3);
        for (i, name) in [(0, "Id"), (1, "Ids"), (2, "Table")] {
            let Item::TypeAlias(a) = &m.items[i] else {
                panic!("expected a type alias at {i}");
            };
            assert_eq!(a.name, name);
        }
    }

    #[test]
    fn type_alias_to_func_type_parses() {
        // A function-value type (I#163) is a valid alias target.
        let m = parse_ok("type Pred = fn(int64) -> bool\n");
        let Item::TypeAlias(a) = &m.items[0] else {
            panic!("expected a type alias");
        };
        assert!(matches!(&a.target, Type::Func { .. }));
    }

    #[test]
    fn type_is_still_a_usable_identifier() {
        // `type` is a SOFT keyword recognized only at item start when followed by
        // an identifier; every other use stays a plain identifier (no alias).
        let m = parse_ok("def f():\n    auto type = 3\n    print(type)\n    type = type + 1\n");
        assert!(matches!(&m.items[0], Item::Function(_)));
        assert!(
            !m.items.iter().any(|it| matches!(it, Item::TypeAlias(_))),
            "`type` as a local identifier must not parse as an alias"
        );
    }

    #[test]
    fn call_site_type_args_parse_as_postfix_subscript() {
        // `Pair[int64, str](1, "x")`: the callee is a postfix `[...]` with a
        // comma-separated element list, produced as a uniform tuple-index node and
        // classified downstream (I#154 Fork S).
        let m = parse_ok("def main():\n    auto p = Pair[int64, str](1, \"x\")\n");
        let Item::Function(f) = &m.items[0] else {
            panic!("fn");
        };
        let Stmt::Let { value, .. } = &f.body.stmts[0] else {
            panic!("let");
        };
        let Expr::Call { callee, .. } = value else {
            panic!("call");
        };
        let Expr::Index { base, index, .. } = callee.as_ref() else {
            panic!("expected postfix subscript callee");
        };
        assert!(matches!(base.as_ref(), Expr::Name(n, _) if n == "Pair"));
        let Expr::Tuple(elems, _) = index.as_ref() else {
            panic!("multi-arg index is a tuple node");
        };
        assert_eq!(elems.len(), 2);
    }

    #[test]
    fn enum_and_import() {
        let m = parse_ok(
            "enum Color:\n    RED\n    GREEN = 10\n    BLUE\nimport python \"numpy\" as np\n",
        );
        let Item::Enum(e) = &m.items[0] else {
            panic!("enum");
        };
        assert_eq!(e.variants.len(), 3);
        assert!(e.variants[1].value.is_some());
        assert!(e.variants.iter().all(|v| v.fields.is_empty()));
        assert!(matches!(&m.items[1], Item::Import(Import::Python { .. })));
    }

    #[test]
    fn pass_declares_an_empty_enum() {
        let m = parse_ok("enum Empty:\n    pass\n");
        let Item::Enum(e) = &m.items[0] else {
            panic!("enum");
        };
        assert!(e.variants.is_empty());
    }

    #[test]
    fn pass_is_a_no_op_statement(/* #591 */) {
        // `pass` is accepted anywhere a statement is expected and parses to a
        // single `Stmt::Pass` — a function body, every branch of a compound
        // statement, and `scope`.
        let src = "\
def demo(int64 n):
    if n > 0:
        pass
    else:
        pass
    for i in range(n):
        pass
    while False:
        pass
    try:
        pass
    except ValueError as e:
        pass
    finally:
        pass
    scope:
        pass
";
        let m = parse_ok(src);
        let Item::Function(f) = &m.items[0] else {
            panic!("fn");
        };
        // if / for / while / try / scope
        let Stmt::If {
            branches,
            else_block,
            ..
        } = &f.body.stmts[0]
        else {
            panic!("if");
        };
        assert!(matches!(branches[0].1.stmts[0], Stmt::Pass(_)));
        assert!(matches!(
            else_block.as_ref().unwrap().stmts[0],
            Stmt::Pass(_)
        ));
        let Stmt::For { body, .. } = &f.body.stmts[1] else {
            panic!("for");
        };
        assert!(matches!(body.stmts[0], Stmt::Pass(_)));
        let Stmt::While { body, .. } = &f.body.stmts[2] else {
            panic!("while");
        };
        assert!(matches!(body.stmts[0], Stmt::Pass(_)));
        let Stmt::Try {
            body,
            excepts,
            finally,
            ..
        } = &f.body.stmts[3]
        else {
            panic!("try");
        };
        assert!(matches!(body.stmts[0], Stmt::Pass(_)));
        assert!(matches!(excepts[0].body.stmts[0], Stmt::Pass(_)));
        assert!(matches!(finally.as_ref().unwrap().stmts[0], Stmt::Pass(_)));
        let Stmt::Scope { body, .. } = &f.body.stmts[4] else {
            panic!("scope");
        };
        assert!(matches!(body.stmts[0], Stmt::Pass(_)));
    }

    #[test]
    fn parses_except_star_clauses() {
        // `except*` (#605, D-0129): the `*` sets `is_star`, the type and `as`
        // binding parse as usual, and plain `except` stays `is_star == false`.
        // Both spacings (`except* E` and `except *E`) are accepted.
        let src = "\
def main():
    try:
        pass
    except* TimeoutError as t:
        pass
    except *ValueError as v:
        pass
";
        let m = parse_ok(src);
        let Item::Function(f) = &m.items[0] else {
            panic!("fn");
        };
        let Stmt::Try { excepts, .. } = &f.body.stmts[0] else {
            panic!("try");
        };
        assert_eq!(excepts.len(), 2);
        assert!(excepts[0].is_star);
        assert_eq!(excepts[0].binding.as_deref(), Some("t"));
        assert!(excepts[1].is_star);
        assert_eq!(excepts[1].binding.as_deref(), Some("v"));

        // A plain `except` clause is not starred.
        let plain =
            parse_ok("def main():\n    try:\n        pass\n    except ValueError:\n        pass\n");
        let Item::Function(pf) = &plain.items[0] else {
            panic!("fn");
        };
        let Stmt::Try { excepts, .. } = &pf.body.stmts[0] else {
            panic!("try");
        };
        assert!(!excepts[0].is_star);
    }

    #[test]
    fn pass_declares_an_empty_struct(/* #591 */) {
        let m = parse_ok("struct Empty:\n    pass\n");
        let Item::Struct(s) = &m.items[0] else {
            panic!("struct");
        };
        assert!(s.fields.is_empty());
        assert!(s.methods.is_empty());
    }

    #[test]
    fn pass_stays_an_identifier_outside_statement_position(/* #591 */) {
        // `pass` is a contextual statement-position word, not a reserved
        // keyword, so it remains usable as an ordinary identifier.
        let m = parse_ok("def main():\n    int64 pass = 5\n    pass = pass + 1\n");
        let Item::Function(f) = &m.items[0] else {
            panic!("fn");
        };
        assert!(matches!(&f.body.stmts[0], Stmt::Let { name, .. } if name == "pass"));
        // `pass = pass + 1` is an assignment, not a no-op statement.
        assert!(matches!(&f.body.stmts[1], Stmt::Assign { .. }));
    }

    #[test]
    fn chained_assignment_parses(/* #594 */) {
        // `a = b = c = 5` -> a single `AssignChain` with the three targets in
        // order and one shared right-hand side (evaluated once at lowering).
        let m = parse_ok("def main():\n    a = b = c = 5\n");
        let Item::Function(f) = &m.items[0] else {
            panic!("fn");
        };
        let Stmt::AssignChain { targets, value, .. } = &f.body.stmts[0] else {
            panic!("expected AssignChain, got {:?}", f.body.stmts[0]);
        };
        assert_eq!(targets.len(), 3);
        assert!(matches!(&targets[0], Expr::Name(n, _) if n == "a"));
        assert!(matches!(&targets[1], Expr::Name(n, _) if n == "b"));
        assert!(matches!(&targets[2], Expr::Name(n, _) if n == "c"));
        assert!(matches!(value, Expr::Int(n, _) if n == "5"));
    }

    #[test]
    fn chained_assignment_allows_subscript_targets(/* #594 */) {
        let m = parse_ok("def main():\n    xs[0] = d[\"k\"] = y = 9\n");
        let Item::Function(f) = &m.items[0] else {
            panic!("fn");
        };
        let Stmt::AssignChain { targets, .. } = &f.body.stmts[0] else {
            panic!("expected AssignChain");
        };
        assert_eq!(targets.len(), 3);
        assert!(matches!(&targets[0], Expr::Index { .. }));
        assert!(matches!(&targets[1], Expr::Index { .. }));
        assert!(matches!(&targets[2], Expr::Name(n, _) if n == "y"));
    }

    #[test]
    fn single_assignment_is_not_a_chain(/* #594 */) {
        // A lone `=` still parses to a plain `Assign`, not an `AssignChain`.
        let m = parse_ok("def main():\n    a = 5\n");
        let Item::Function(f) = &m.items[0] else {
            panic!("fn");
        };
        assert!(matches!(&f.body.stmts[0], Stmt::Assign { .. }));
    }

    #[test]
    fn del_element_parses(/* #595 */) {
        // `del d[k]` / `del xs[i]` parse to `Stmt::Del` holding the subscript.
        let m = parse_ok("def main():\n    del xs[1]\n    del d[\"k\"]\n");
        let Item::Function(f) = &m.items[0] else {
            panic!("fn");
        };
        let Stmt::Del { target, .. } = &f.body.stmts[0] else {
            panic!("expected Del, got {:?}", f.body.stmts[0]);
        };
        assert!(matches!(target, Expr::Index { .. }));
        assert!(
            matches!(&f.body.stmts[1], Stmt::Del { target, .. } if matches!(target, Expr::Index { .. }))
        );
    }

    #[test]
    fn del_stays_an_identifier_outside_statement_position(/* #595 */) {
        // `del` is a contextual statement-position word, not a reserved keyword:
        // it stays usable as an ordinary identifier (binding, assignment, call,
        // subscript base).
        let m = parse_ok(
            "def main():\n    int64 del = 5\n    del = del + 1\n    list[int64] xs = [1]\n    del[0] = xs\n",
        );
        let Item::Function(f) = &m.items[0] else {
            panic!("fn");
        };
        assert!(matches!(&f.body.stmts[0], Stmt::Let { name, .. } if name == "del"));
        assert!(matches!(&f.body.stmts[1], Stmt::Assign { .. }));
    }

    #[test]
    fn del_on_a_non_subscript_target_is_rejected(/* #595 */) {
        // Binding deletion (`del name`) is out of scope: the element form
        // requires a subscript target.
        let (_m, perrs, _lerrs) = parse_str("def main():\n    int64 x = 3\n    del x\n");
        assert!(
            perrs.iter().any(|e| e.code == ErrorCode::ZAP2013),
            "expected ZAP2013 for non-subscript del target, got {perrs:?}"
        );
    }

    #[test]
    fn not_in_parses_as_first_class_operator(/* #593 */) {
        // `x not in xs` is a first-class `Binary` with `BinOp::NotIn`.
        let m = parse_ok("def main():\n    bool b = 5 not in xs\n");
        let Item::Function(f) = &m.items[0] else {
            panic!("fn");
        };
        let Stmt::Let { value, .. } = &f.body.stmts[0] else {
            panic!("let");
        };
        let Expr::Binary { op, .. } = value else {
            panic!("expected a binary `not in`, got {value:?}");
        };
        assert_eq!(*op, BinOp::NotIn);
    }

    #[test]
    fn not_in_mirrors_in_precedence(/* #593 */) {
        // `not in` binds at the same (comparison) precedence as `in`, below the
        // arithmetic operators: `x + 1 not in xs` groups as `(x + 1) not in xs`.
        let m = parse_ok("def main():\n    bool b = x + 1 not in xs\n");
        let Item::Function(f) = &m.items[0] else {
            panic!("fn");
        };
        let Stmt::Let { value, .. } = &f.body.stmts[0] else {
            panic!("let");
        };
        let Expr::Binary { op, lhs, .. } = value else {
            panic!("expected `not in` binary");
        };
        assert_eq!(*op, BinOp::NotIn);
        // The left operand is the whole `x + 1`, not just `1`.
        assert!(matches!(lhs.as_ref(), Expr::Binary { op: BinOp::Add, .. }));
    }

    #[test]
    fn unary_not_and_in_still_parse(/* #593 */) {
        // The `not in` handling must not disturb the standalone prefix `not`
        // nor the infix `in` operator.
        parse_ok("def main():\n    bool a = not done\n    bool b = 3 in xs\n");
    }

    /// Collect every `(path, alias)` from the module's logical-name imports,
    /// in source order.
    fn module_imports(m: &Module) -> Vec<(String, Option<String>)> {
        m.items
            .iter()
            .filter_map(|it| match it {
                Item::Import(Import::Module { path, alias, .. }) => {
                    Some((path.clone(), alias.clone()))
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn import_single_and_aliased_and_dotted() {
        // The pre-existing single forms (D-0028) still parse to one import each.
        let m = parse_ok("import a\nimport b as c\nimport p.q.r\n");
        assert_eq!(
            module_imports(&m),
            vec![
                ("a".into(), None),
                ("b".into(), Some("c".into())),
                ("p.q.r".into(), None),
            ]
        );
    }

    #[test]
    fn import_comma_list_desugars_to_many() {
        // `import a, b.c, d as e` (D-0052) desugars to one import per module.
        let m = parse_ok("import a, b.c, d as e\n");
        assert_eq!(
            module_imports(&m),
            vec![
                ("a".into(), None),
                ("b.c".into(), None),
                ("d".into(), Some("e".into())),
            ]
        );
    }

    #[test]
    fn import_grouped_single_line() {
        // Grouped form on one line, with a per-item alias (D-0052).
        let m = parse_ok("import (numpy as np, boto, a.b)\n");
        assert_eq!(
            module_imports(&m),
            vec![
                ("numpy".into(), Some("np".into())),
                ("boto".into(), None),
                ("a.b".into(), None),
            ]
        );
    }

    #[test]
    fn import_grouped_multiline_trailing_comma() {
        // Grouped, spanning lines (lexer implicit continuation), with a trailing
        // comma — the only form where a trailing comma is allowed (D-0052).
        let m = parse_ok("import (\n    math,\n    random as rng,\n    time,\n)\n");
        assert_eq!(
            module_imports(&m),
            vec![
                ("math".into(), None),
                ("random".into(), Some("rng".into())),
                ("time".into(), None),
            ]
        );
    }

    #[test]
    fn import_bare_trailing_comma_is_an_error() {
        // A trailing comma is rejected in the bare comma-list form (only the
        // grouped form permits it), matching Python.
        let (_m, perrs, lerrs) = parse_str("import a, b,\n");
        assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
        assert!(
            !perrs.is_empty(),
            "a bare trailing comma should be a parse error"
        );
    }

    #[test]
    fn tier3_enum_variants_and_methods() {
        // Data-carrying variants with type-first named payload fields, a
        // payload-free variant, and a method in the body (D-0046).
        let src = "enum Shape:\n    Circle(f64 r)\n    Rect(f64 w, f64 h)\n    Unit\n\
                   \x20   def kind(self) -> int64:\n        return 0\n";
        let m = parse_ok(src);
        let Item::Enum(e) = &m.items[0] else {
            panic!("enum");
        };
        assert_eq!(e.variants.len(), 3);
        assert_eq!(e.variants[0].fields.len(), 1);
        assert_eq!(e.variants[0].fields[0].name, "r");
        assert_eq!(e.variants[1].fields.len(), 2);
        assert!(e.variants[2].fields.is_empty());
        assert_eq!(e.methods.len(), 1);
        assert_eq!(e.methods[0].name, "kind");
    }

    #[test]
    fn qualified_and_positional_patterns() {
        // `Color.RED` (dotted constant), `Shape.Circle(r)` (positional), and
        // `Shape.Rect(w=w, h=h)` (named) all parse (D-0040/D-0046).
        let src = "def f(Shape s):\n    match s:\n\
                   \x20       case Shape.Circle(r):\n            a()\n\
                   \x20       case Shape.Rect(w=w, h=h):\n            b()\n\
                   \x20       case Color.RED:\n            c()\n";
        let m = parse_ok(src);
        let Item::Function(f) = &m.items[0] else {
            panic!();
        };
        let Stmt::Match { arms, .. } = &f.body.stmts[0] else {
            panic!("match");
        };
        assert_eq!(arms.len(), 3);
        // Positional: one arg, no name.
        let Pattern::Struct { path, args, .. } = &arms[0].pattern else {
            panic!("variant pattern");
        };
        assert_eq!(path, &["Shape".to_string(), "Circle".to_string()]);
        let args = args.as_ref().expect("has parens");
        assert_eq!(args.len(), 1);
        assert!(args[0].name.is_none());
        // Named: both args carry field names.
        let Pattern::Struct { args, .. } = &arms[1].pattern else {
            panic!("variant pattern");
        };
        let args = args.as_ref().unwrap();
        assert_eq!(args[0].name.as_deref(), Some("w"));
        assert_eq!(args[1].name.as_deref(), Some("h"));
        // Bare qualified constant: no parens.
        let Pattern::Struct { path, args, .. } = &arms[2].pattern else {
            panic!("qualified constant pattern");
        };
        assert_eq!(path, &["Color".to_string(), "RED".to_string()]);
        assert!(args.is_none());
    }

    #[test]
    fn as_pattern_capture_parses() {
        // `pattern ::= or_pattern [ "as" IDENT ]` (D11, #603): the `as` binds
        // the whole matched value and wraps the entire or-pattern, so
        // `1 | 2 | 3 as n` parses as `(1 | 2 | 3) as n`, and `[x, y] as pair`
        // wraps the sequence (the inner captures are still present).
        let src = "def f(int64 v, list[int64] xs):\n    match v:\n\
                   \x20       case 1 | 2 | 3 as n:\n            a()\n\
                   \x20       case other as rest:\n            b()\n    match xs:\n\
                   \x20       case [x, y] as pair:\n            c()\n";
        let m = parse_ok(src);
        let Item::Function(f) = &m.items[0] else {
            panic!();
        };
        // First match: the `as` wraps an or-pattern.
        let Stmt::Match { arms, .. } = &f.body.stmts[0] else {
            panic!("match");
        };
        let Pattern::As { pattern, name, .. } = &arms[0].pattern else {
            panic!("expected an `as` capture over the or-pattern");
        };
        assert_eq!(name, "n");
        assert!(
            matches!(pattern.as_ref(), Pattern::Or(alts, _) if alts.len() == 3),
            "the `as` must wrap the full 3-alternative or-pattern"
        );
        // `other as rest`: a bare capture wrapped by `as` (both names bind).
        let Pattern::As { pattern, name, .. } = &arms[1].pattern else {
            panic!("expected an `as` capture over a bare capture");
        };
        assert_eq!(name, "rest");
        assert!(matches!(pattern.as_ref(), Pattern::Capture { name, .. } if name == "other"));
        // Second match: the `as` wraps a sequence pattern, inner captures kept.
        let Stmt::Match { arms, .. } = &f.body.stmts[1] else {
            panic!("second match");
        };
        let Pattern::As { pattern, name, .. } = &arms[0].pattern else {
            panic!("expected an `as` capture over the sequence");
        };
        assert_eq!(name, "pair");
        assert!(
            matches!(pattern.as_ref(), Pattern::Sequence(ps, _) if ps.len() == 2),
            "the `as` must wrap the 2-element sequence pattern"
        );
    }

    #[test]
    fn nested_as_pattern_parses() {
        // The `as` suffix is available at every sub-pattern position, so a
        // nested capture inside a sequence element parses (`[x as a, y]`).
        let src = "def f(list[int64] xs):\n    match xs:\n\
                   \x20       case [x as a, y]:\n            a()\n";
        let m = parse_ok(src);
        let Item::Function(f) = &m.items[0] else {
            panic!();
        };
        let Stmt::Match { arms, .. } = &f.body.stmts[0] else {
            panic!("match");
        };
        let Pattern::Sequence(ps, _) = &arms[0].pattern else {
            panic!("sequence");
        };
        let Pattern::As { pattern, name, .. } = &ps[0] else {
            panic!("nested `as` in the first element");
        };
        assert_eq!(name, "a");
        assert!(matches!(pattern.as_ref(), Pattern::Capture { name, .. } if name == "x"));
        assert!(matches!(&ps[1], Pattern::Capture { name, .. } if name == "y"));
    }

    #[test]
    fn as_pattern_rejects_bad_capture_name() {
        // `as _` is not a binding (ZAP2021): use the pattern without `as`.
        let (_m, perrs, _l) =
            parse_str("def f(int64 v):\n    match v:\n        case 1 as _:\n            a()\n");
        assert!(
            perrs.iter().any(|e| e.code == ErrorCode::ZAP2021),
            "expected ZAP2021 for `as _`, got {perrs:?}"
        );
        // `as` followed by a non-identifier (a literal) is also rejected.
        let (_m, perrs, _l) =
            parse_str("def f(int64 v):\n    match v:\n        case 1 as 2:\n            a()\n");
        assert!(
            perrs.iter().any(|e| e.code == ErrorCode::ZAP2021),
            "expected ZAP2021 for `as <non-ident>`, got {perrs:?}"
        );
        // A dotted capture target `as a.b` is rejected.
        let (_m, perrs, _l) =
            parse_str("def f(int64 v):\n    match v:\n        case 1 as a.b:\n            a()\n");
        assert!(
            perrs.iter().any(|e| e.code == ErrorCode::ZAP2021),
            "expected ZAP2021 for a dotted `as` target, got {perrs:?}"
        );
    }

    #[test]
    fn decorated_function() {
        let m = parse_ok("@cache\n@retry(times=3)\ndef fetch(str url) -> str:\n    return url\n");
        let Item::Function(f) = &m.items[0] else {
            panic!();
        };
        assert_eq!(f.decorators.len(), 2);
        assert_eq!(f.decorators[0].name, "cache");
        assert_eq!(f.decorators[1].name, "retry");
        assert_eq!(f.decorators[1].args.len(), 1);
    }

    #[test]
    fn regex_match_and_subst_exprs() {
        let m = parse_ok("def f(str s):\n    if s =~ m/foo/i:\n        s ~= s/a/b/g\n");
        let Item::Function(f) = &m.items[0] else {
            panic!();
        };
        let Stmt::If { branches, .. } = &f.body.stmts[0] else {
            panic!("if");
        };
        assert!(matches!(
            branches[0].0,
            Expr::RegexMatch { negated: false, .. }
        ));
        assert!(matches!(branches[0].1.stmts[0], Stmt::Assign { .. }));
    }

    #[test]
    fn variadic_and_default_params() {
        let m = parse_ok("def g(int64 a, int64 b = 2, int64... rest) -> int64:\n    return a\n");
        let Item::Function(f) = &m.items[0] else {
            panic!();
        };
        assert_eq!(f.params.len(), 3);
        assert!(f.params[1].default.is_some());
        assert!(f.params[2].variadic);
    }

    #[test]
    fn kwargs_collector_param_parses() {
        // `V **name` is a trailing keyword-collector parameter (#601): it is not
        // variadic, it carries the `kwargs` flag, and its declared type is the
        // dict value type `V`.
        let m = parse_ok("def f(int64 a, str **opts) -> int64:\n    return a\n");
        let Item::Function(f) = &m.items[0] else {
            panic!();
        };
        assert_eq!(f.params.len(), 2);
        assert!(!f.params[0].kwargs);
        assert!(f.params[1].kwargs);
        assert!(!f.params[1].variadic);
        assert_eq!(f.params[1].name, "opts");
    }

    #[test]
    fn starred_call_arguments_parse() {
        // `*expr` / `**expr` spread arguments (#597) carry a spread kind and no
        // name; ordinary and keyword arguments keep `ArgSpread::None`.
        let m = parse_ok("def main():\n    f(a, *xs, k=1, **d)\n");
        let Item::Function(f) = &m.items[0] else {
            panic!();
        };
        let Stmt::Expr(Expr::Call { args, .. }) = &f.body.stmts[0] else {
            panic!("expected a call expression statement");
        };
        assert_eq!(args.len(), 4);
        assert_eq!(args[0].spread, ArgSpread::None);
        assert!(args[0].name.is_none());
        assert_eq!(args[1].spread, ArgSpread::Iterable);
        assert!(args[1].name.is_none());
        assert_eq!(args[2].spread, ArgSpread::None);
        assert_eq!(args[2].name.as_deref(), Some("k"));
        assert_eq!(args[3].spread, ArgSpread::Mapping);
        assert!(args[3].name.is_none());
    }

    #[test]
    fn keyword_only_separator_flags_following_params() {
        // `*` makes every following parameter keyword-only (I#496); params before
        // it stay positional-or-keyword. The `*` is a separator, not a parameter,
        // so it does not appear in `params`.
        let m = parse_ok("def f(int64 a, *, int64 b = 1, int64 c) -> int64:\n    return a\n");
        let Item::Function(f) = &m.items[0] else {
            panic!();
        };
        assert_eq!(f.params.len(), 3);
        assert!(!f.params[0].keyword_only);
        assert!(f.params[1].keyword_only);
        assert!(f.params[1].default.is_some());
        assert!(f.params[2].keyword_only);
    }

    #[test]
    fn keyword_only_separator_with_no_leading_positional() {
        let m = parse_ok("def f(*, int64 b):\n    return\n");
        let Item::Function(f) = &m.items[0] else {
            panic!();
        };
        assert_eq!(f.params.len(), 1);
        assert!(f.params[0].keyword_only);
    }

    #[test]
    fn bare_star_with_nothing_after_is_rejected() {
        let (_m, perrs, lerrs) = parse_str("def f(int64 a, *):\n    return\n");
        assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
        assert!(
            perrs.iter().any(|e| e.code == ErrorCode::ZAP2018),
            "expected ZAP2018, got {perrs:?}"
        );
    }

    #[test]
    fn duplicate_star_is_rejected() {
        let (_m, perrs, _l) = parse_str("def f(int64 a, *, *, int64 b):\n    return\n");
        assert!(
            perrs.iter().any(|e| e.code == ErrorCode::ZAP2018),
            "expected ZAP2018, got {perrs:?}"
        );
    }

    #[test]
    fn positional_only_separator_flags_preceding_params() {
        // `/` makes every preceding parameter positional-only (#602); params after
        // it stay positional-or-keyword. The `/` is a separator, not a parameter,
        // so it does not appear in `params`.
        let m = parse_ok("def f(int64 x, int64 y, /, int64 z) -> int64:\n    return x\n");
        let Item::Function(f) = &m.items[0] else {
            panic!();
        };
        assert_eq!(f.params.len(), 3);
        assert!(f.params[0].positional_only);
        assert!(f.params[1].positional_only);
        assert!(!f.params[2].positional_only);
    }

    #[test]
    fn positional_only_and_keyword_only_separators_combine() {
        // `/` before `*`: `x` positional-only, `z` positional-or-keyword, `w`
        // keyword-only.
        let m = parse_ok("def f(int64 x, /, int64 z, *, int64 w):\n    return\n");
        let Item::Function(f) = &m.items[0] else {
            panic!();
        };
        assert_eq!(f.params.len(), 3);
        assert!(f.params[0].positional_only && !f.params[0].keyword_only);
        assert!(!f.params[1].positional_only && !f.params[1].keyword_only);
        assert!(!f.params[2].positional_only && f.params[2].keyword_only);
    }

    #[test]
    fn trailing_positional_only_separator_is_allowed() {
        // Every parameter positional-only: `def f(a, b, /)`.
        let m = parse_ok("def f(int64 a, int64 b, /):\n    return\n");
        let Item::Function(f) = &m.items[0] else {
            panic!();
        };
        assert_eq!(f.params.len(), 2);
        assert!(f.params[0].positional_only);
        assert!(f.params[1].positional_only);
    }

    #[test]
    fn bare_slash_with_no_leading_param_is_rejected() {
        let (_m, perrs, lerrs) = parse_str("def f(/, int64 a):\n    return\n");
        assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
        assert!(
            perrs.iter().any(|e| e.code == ErrorCode::ZAP2019),
            "expected ZAP2019, got {perrs:?}"
        );
    }

    #[test]
    fn duplicate_slash_is_rejected() {
        let (_m, perrs, _l) = parse_str("def f(int64 a, /, int64 b, /, int64 c):\n    return\n");
        assert!(
            perrs.iter().any(|e| e.code == ErrorCode::ZAP2019),
            "expected ZAP2019, got {perrs:?}"
        );
    }

    #[test]
    fn slash_after_star_is_rejected() {
        let (_m, perrs, _l) = parse_str("def f(int64 a, *, int64 b, /, int64 c):\n    return\n");
        assert!(
            perrs.iter().any(|e| e.code == ErrorCode::ZAP2019),
            "expected ZAP2019, got {perrs:?}"
        );
    }

    #[test]
    fn errors_are_recovered_not_panicked() {
        // Missing ')' — should produce errors, not panic.
        let (_m, perrs, _l) = parse_str("def f(:\n    return 1\n");
        assert!(!perrs.is_empty());
    }

    #[test]
    fn bare_statement_call_with_keyword_args_parses() {
        // A call used as a statement (not a declaration RHS) must still parse
        // keyword arguments. The speculative `TYPE name = ...` declaration probe
        // used to over-consume `xs.sort(reverse=True)` / `f(x=1)` and mistake the
        // kwarg's `=` for the declaration's, corrupting the parse (I#336).
        let (m, perrs, lerrs) =
            parse_str("def f():\n    xs.sort(key=g, reverse=True)\n    h(x=1)\n");
        assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
        assert!(perrs.is_empty(), "parse errors: {perrs:?}");
        let Item::Function(f) = &m.items[0] else {
            panic!("expected a function");
        };
        // `xs.sort(key=g, reverse=True)` — a method call with two keyword args.
        let Stmt::Expr(Expr::Call { callee, args, .. }) = &f.body.stmts[0] else {
            panic!(
                "expected an expression-statement call, got {:?}",
                f.body.stmts[0]
            );
        };
        assert!(matches!(callee.as_ref(), Expr::Attr { name, .. } if name == "sort"));
        assert_eq!(args.len(), 2);
        assert_eq!(args[0].name.as_deref(), Some("key"));
        assert_eq!(args[1].name.as_deref(), Some("reverse"));
        // `h(x=1)` — a plain function call statement with a keyword arg.
        let Stmt::Expr(Expr::Call { args, .. }) = &f.body.stmts[1] else {
            panic!("expected a call statement, got {:?}", f.body.stmts[1]);
        };
        assert_eq!(args[0].name.as_deref(), Some("x"));
    }

    // --- tuples (ticket #54, D-0049) ---

    fn body(src: &str) -> Vec<Stmt> {
        let m = parse_ok(src);
        let Item::Function(f) = &m.items[0] else {
            panic!("expected a function");
        };
        f.body.stmts.clone()
    }

    #[test]
    fn single_name_decl_stays_plain_let() {
        // A non-destructuring `auto x = ...` is still a plain `Let`, not a tuple.
        let s = body("def f():\n    auto x = 1\n");
        assert!(matches!(&s[0], Stmt::Let { name, .. } if name == "x"));
    }

    #[test]
    fn parenthesized_tuple_decl_is_let_tuple() {
        let s = body("def f():\n    auto (a, b, c) = t\n");
        let Stmt::LetTuple { target, .. } = &s[0] else {
            panic!("expected LetTuple, got {:?}", s[0]);
        };
        let BindTarget::Tuple(elems, _) = target else {
            panic!("expected a tuple target");
        };
        assert_eq!(elems.len(), 3);
        assert!(matches!(&elems[0], BindTarget::Elem(Expr::Name(n, _)) if n == "a"));
    }

    #[test]
    fn bare_comma_decl_is_let_tuple() {
        // `auto a, b = ...` (no parentheses) also destructures.
        let s = body("def f():\n    auto a, b = t\n");
        assert!(matches!(&s[0], Stmt::LetTuple { .. }));
    }

    #[test]
    fn rest_target_parses() {
        let s = body("def f():\n    auto (first, *rest) = xs\n");
        let Stmt::LetTuple { target, .. } = &s[0] else {
            panic!("expected LetTuple");
        };
        let BindTarget::Tuple(elems, _) = target else {
            panic!("tuple target");
        };
        assert_eq!(elems.len(), 2);
        assert!(matches!(&elems[1], BindTarget::Rest(..)));
    }

    #[test]
    fn swap_assignment_is_assign_tuple() {
        let s = body("def f():\n    (x, y) = (y, x)\n");
        assert!(matches!(&s[0], Stmt::AssignTuple { .. }));
    }

    #[test]
    fn single_lvalue_assignment_stays_plain_assign() {
        let s = body("def f():\n    x = 1\n");
        assert!(matches!(&s[0], Stmt::Assign { .. }));
    }

    #[test]
    fn tuple_typed_decl_parses_as_typed_let() {
        // `(T, U) name = expr` (#1003): the leading `(...)` is a tuple TYPE, not
        // a destructuring target; a single-name binding makes it a plain `Let`.
        let s = body("def f():\n    (int64, str) t = (1, \"a\")\n");
        let Stmt::Let {
            ty: Some(ty), name, ..
        } = &s[0]
        else {
            panic!("expected a typed Let, got {:?}", s[0]);
        };
        assert_eq!(name, "t");
        assert!(matches!(ty, Type::Tuple { elems, .. } if elems.len() == 2));
    }

    #[test]
    fn const_tuple_typed_decl_parses() {
        let s = body("def f():\n    const (int64, f64) p = (1, 2.0)\n");
        assert!(matches!(
            &s[0],
            Stmt::Let {
                is_const: true,
                ty: Some(Type::Tuple { .. }),
                ..
            }
        ));
    }

    #[test]
    fn nested_tuple_typed_decl_parses() {
        let s = body("def f():\n    ((int64, int64), str) q = ((1, 2), \"a\")\n");
        let Stmt::Let {
            ty: Some(Type::Tuple { elems, .. }),
            ..
        } = &s[0]
        else {
            panic!("expected a typed Let with a tuple type, got {:?}", s[0]);
        };
        assert!(matches!(&elems[0], Type::Tuple { .. }));
    }

    #[test]
    fn tuple_typed_decl_does_not_break_destructuring_or_grouping() {
        // Regression (#1003): the speculative tuple-type attempt must roll back
        // for a parenthesized destructuring target and a grouped expression.
        let s = body("def f():\n    (x, y) = (y, x)\n");
        assert!(matches!(&s[0], Stmt::AssignTuple { .. }));
        let s = body("def f():\n    (a + b)\n");
        assert!(matches!(&s[0], Stmt::Expr(_)));
    }

    #[test]
    fn bare_comma_both_sides_swap() {
        // `a, b = b, a` — both the target and the value are bare comma-lists.
        let s = body("def f():\n    a, b = b, a\n");
        let Stmt::AssignTuple { value, .. } = &s[0] else {
            panic!("expected AssignTuple, got {:?}", s[0]);
        };
        assert!(matches!(value, Expr::Tuple(elems, _) if elems.len() == 2));
    }

    #[test]
    fn return_comma_list_is_a_tuple() {
        let s = body("def f():\n    return a, b\n");
        let Stmt::Return { value: Some(e), .. } = &s[0] else {
            panic!("expected return");
        };
        assert!(matches!(e, Expr::Tuple(elems, _) if elems.len() == 2));
    }

    #[test]
    fn one_tuple_needs_trailing_comma() {
        // `(x)` is grouping (a single `Let`); `(x,)` is a 1-tuple target.
        let s = body("def f():\n    auto (x) = t\n");
        assert!(matches!(&s[0], Stmt::Let { name, .. } if name == "x"));
        let s = body("def f():\n    auto (x,) = t\n");
        let Stmt::LetTuple { target, .. } = &s[0] else {
            panic!("expected LetTuple for a 1-tuple target");
        };
        assert!(matches!(target, BindTarget::Tuple(elems, _) if elems.len() == 1));
    }

    // --- prelude injection (ticket #77, #281, #497) ---

    /// The names of the top-level types `with_prelude` leaves in the module.
    fn type_names(m: &Module) -> Vec<String> {
        m.items
            .iter()
            .filter_map(|it| item_type_name(it).map(str::to_string))
            .collect()
    }

    #[test]
    fn plain_program_gets_no_prelude() {
        // A program that touches no prelude surface is byte-for-byte unchanged:
        // nothing is injected (ticket #77, D-0058).
        let m = with_prelude(&parse_ok("def main():\n    print(1)\n"));
        assert!(
            !type_names(&m).iter().any(|n| n == "Optional"),
            "no prelude type should be injected: {:?}",
            type_names(&m)
        );
    }

    #[test]
    fn inline_dict_get_injects_only_optional() {
        // `d.get(k)` returns the prelude `Optional[V]` (#281) even when the
        // program never spells `Optional`, so an inline `d.get(k).unwrap_or(...)`
        // must still get the enum injected (#497) — but ONLY that enum, so a
        // program using `.get` and nothing else stays lean (no `Signal`,
        // `DateTime`, `Thread`, … dragged in).
        let m = with_prelude(&parse_ok(
            "def main():\n    dict[str, str] d = {\"k\": \"v\"}\n    print(d.get(\"k\").unwrap_or(\"x\"))\n",
        ));
        let names = type_names(&m);
        assert!(
            names.iter().any(|n| n == "Optional"),
            "`.get` must pull in the prelude `Optional[T]`: {names:?}"
        );
        for heavy in ["Signal", "MemStats", "DateTime", "Thread", "Atomic"] {
            assert!(
                !names.iter().any(|n| n == heavy),
                "the `Optional`-only path must not inject {heavy}: {names:?}"
            );
        }
    }

    #[test]
    fn naming_optional_injects_full_prelude() {
        // Spelling `Optional` (the annotated-local form) takes the full-prelude
        // path, unchanged by #497: the heavier surface rides along as before.
        let m = with_prelude(&parse_ok(
            "def main():\n    Optional[int64] x = Optional.Some(1)\n    print(x.unwrap_or(0))\n",
        ));
        let names = type_names(&m);
        assert!(names.iter().any(|n| n == "Optional"), "{names:?}");
        assert!(
            names.iter().any(|n| n == "DateTime"),
            "the full prelude should ride along when a needle fires: {names:?}"
        );
    }

    /// Names of the top-level functions `with_prelude` leaves in the module.
    fn fn_names(m: &Module) -> Vec<String> {
        m.items
            .iter()
            .filter_map(|it| match it {
                crate::ast::Item::Function(f) => Some(f.name.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn user_struct_shadowing_counter_drops_dependent_prelude_helper() {
        // #689: a user type named `Counter` fires the `"Counter"` needle, pulling
        // in the `concurrent` prelude. The prelude `struct Counter` is shadowed
        // out by the user's (the `Some(n)` filter arm), but the concrete helper
        // `__concurrent_counter` — which builds `Counter(_cell=Atomic(start))` —
        // would otherwise survive and bind `._cell` to the user's unrelated
        // `Counter`, failing at lowering (`no field '_cell' on struct`). It must
        // be dropped alongside the shadowed type.
        let m = with_prelude(&parse_ok(
            "struct Counter:\n    int64 n\ndef main():\n    Counter c = Counter(5)\n    print(c.n)\n",
        ));
        let fns = fn_names(&m);
        assert!(
            !fns.iter().any(|n| n == "__concurrent_counter"),
            "the helper that references the shadowed prelude Counter must be dropped: {fns:?}"
        );
        // Exactly one `Counter` type remains — the user's (field `n`, not `_cell`).
        let counters: Vec<_> = m
            .items
            .iter()
            .filter_map(|it| match it {
                crate::ast::Item::Struct(s) if s.name == "Counter" => Some(s),
                _ => None,
            })
            .collect();
        assert_eq!(counters.len(), 1, "only the user's Counter should remain");
        assert_eq!(counters[0].fields[0].name, "n");
    }

    #[test]
    fn concurrent_helper_kept_without_a_user_collision() {
        // Without a user `Counter`, the concrete `__concurrent_counter` helper
        // (and the prelude `Counter` struct) must still be injected so that
        // `concurrent.Counter(...)` lowers — the drop in #689 is scoped strictly
        // to a shadowing collision.
        let m = with_prelude(&parse_ok(
            "import concurrent\ndef main():\n    auto c = concurrent.Counter(5)\n    print(c.get())\n",
        ));
        assert!(
            fn_names(&m).iter().any(|n| n == "__concurrent_counter"),
            "the helper must be present when the user does not shadow Counter"
        );
        assert!(
            type_names(&m).iter().any(|n| n == "Counter"),
            "the prelude Counter struct must be present without a collision"
        );
    }

    #[test]
    fn select_all_case_forms_parse() {
        // The three `select_op` forms + `default` (D-0031, #1002).
        let src = "def f():\n    select:\n\
                   \x20       case v = <-ch:\n            a()\n\
                   \x20       case x, ok = <-done:\n            b()\n\
                   \x20       case out <- 1:\n            c()\n\
                   \x20       default:\n            d()\n";
        let m = parse_ok(src);
        let Item::Function(f) = &m.items[0] else {
            panic!("fn");
        };
        let Stmt::Select { cases, .. } = &f.body.stmts[0] else {
            panic!("select");
        };
        assert_eq!(cases.len(), 4);
        let SelectOp::Recv { value, ok, .. } = &cases[0].op else {
            panic!("receive");
        };
        assert_eq!(value, "v");
        assert!(ok.is_none());
        let SelectOp::Recv { value, ok, .. } = &cases[1].op else {
            panic!("comma-ok receive");
        };
        assert_eq!(value, "x");
        assert_eq!(ok.as_deref(), Some("ok"));
        assert!(matches!(&cases[2].op, SelectOp::Send { .. }));
        assert!(matches!(&cases[3].op, SelectOp::Default));
    }

    #[test]
    fn select_send_channel_starting_with_ident_is_not_a_receive() {
        // `ch <- 1`: the one-token lookahead must route a bare-identifier channel
        // to the send form, not mis-read it as a receive target.
        let m = parse_ok("def f():\n    select:\n        case ch <- 1:\n            a()\n");
        let Item::Function(f) = &m.items[0] else {
            panic!("fn");
        };
        let Stmt::Select { cases, .. } = &f.body.stmts[0] else {
            panic!("select");
        };
        assert_eq!(cases.len(), 1);
        assert!(matches!(&cases[0].op, SelectOp::Send { .. }));
    }

    // ----------------------------------------------------------------------
    // Soft (contextual) keywords: `scope` (#1405), `select`/`match`/`case`
    // (#1411), epic #1413. Each is a keyword ONLY in its statement/clause slot
    // and an ordinary identifier everywhere else. These tests are a walled
    // garden: every program below exercises BOTH meanings in ONE module —
    // struct field, parameter, named-argument label, attribute read, and
    // general expression (variable / call target) alongside the statement form.
    // ----------------------------------------------------------------------

    /// Helper: the single top-level function's statements.
    fn fn_stmts<'m>(m: &'m Module, name: &str) -> &'m [Stmt] {
        let f = m
            .items
            .iter()
            .find_map(|i| match i {
                Item::Function(f) if f.name == name => Some(f),
                _ => None,
            })
            .expect("function");
        &f.body.stmts
    }

    fn only_struct(m: &Module) -> &StructDef {
        m.items
            .iter()
            .find_map(|i| match i {
                Item::Struct(s) => Some(s),
                _ => None,
            })
            .expect("a struct item")
    }

    #[test]
    fn scope_soft_keyword_both_meanings_coexist() {
        // #1405: `scope` as field + param + named arg + attribute + variable,
        // alongside the structured-concurrency statement (with and without an
        // option list).
        let src = "\
struct Token:
    str scope

def authorize(str scope) -> str:
    return scope

def main():
    auto t = Token(scope=\"read\")
    print(t.scope)
    auto scope = authorize(scope=\"x\")
    print(scope)
    scope:
        spawn f()
    scope(on_error=w):
        spawn g()
";
        let m = parse_ok(src);
        // field
        assert_eq!(only_struct(&m).fields[0].name, "scope");
        // param
        let auth = fn_stmts(&m, "authorize");
        assert!(matches!(&auth[0], Stmt::Return { .. }));
        // body
        let st = fn_stmts(&m, "main");
        // `auto t = Token(scope="read")` — named-argument label
        let Stmt::Let { value, .. } = &st[0] else {
            panic!("let t");
        };
        let Expr::Call { args, .. } = value else {
            panic!("call Token(...)");
        };
        assert_eq!(args[0].name.as_deref(), Some("scope"));
        // `print(t.scope)` — attribute read
        let Stmt::Expr(Expr::Call { args, .. }) = &st[1] else {
            panic!("print(t.scope)");
        };
        assert!(matches!(&args[0].value, Expr::Attr { name, .. } if name == "scope"));
        // `auto scope = ...` — variable binding named `scope`
        assert!(matches!(&st[2], Stmt::Let { name, .. } if name == "scope"));
        // `print(scope)` — `scope` as a general expression
        let Stmt::Expr(Expr::Call { args, .. }) = &st[3] else {
            panic!("print(scope)");
        };
        assert!(matches!(&args[0].value, Expr::Name(n, _) if n == "scope"));
        // the two statement forms, unchanged
        assert!(matches!(&st[4], Stmt::Scope { opts, .. } if opts.is_empty()));
        assert!(matches!(&st[5], Stmt::Scope { opts, .. } if opts.len() == 1));
    }

    #[test]
    fn scope_call_without_block_stays_an_identifier_call() {
        // `scope(x)` as a statement with NO trailing `:`+block is a call on a
        // function named `scope`, not the scope statement.
        let m = parse_ok("def main():\n    scope(x)\n");
        let s = fn_stmts(&m, "main");
        let Stmt::Expr(Expr::Call { callee, .. }) = &s[0] else {
            panic!("expected a call statement, got {:?}", s[0]);
        };
        assert!(matches!(&**callee, Expr::Name(n, _) if n == "scope"));
    }

    #[test]
    fn select_soft_keyword_both_meanings_coexist() {
        // #1411: `select` as field + param + named arg + attribute + call
        // target, alongside the channel-select statement.
        let src = "\
struct Query:
    str select

def run(str select) -> str:
    return select

def main():
    auto q = Query(select=\"id\")
    print(q.select)
    auto select = run(select=\"x\")
    select()
    select:
        case v = <-ch:
            use(v)
        default:
            idle()
";
        let m = parse_ok(src);
        assert_eq!(only_struct(&m).fields[0].name, "select");
        let st = fn_stmts(&m, "main");
        // named arg
        let Stmt::Let { value, .. } = &st[0] else {
            panic!("let q");
        };
        let Expr::Call { args, .. } = value else {
            panic!("Query(...)");
        };
        assert_eq!(args[0].name.as_deref(), Some("select"));
        // attribute read
        let Stmt::Expr(Expr::Call { args, .. }) = &st[1] else {
            panic!("print(q.select)");
        };
        assert!(matches!(&args[0].value, Expr::Attr { name, .. } if name == "select"));
        // variable
        assert!(matches!(&st[2], Stmt::Let { name, .. } if name == "select"));
        // `select()` call target (no `:` → identifier)
        let Stmt::Expr(Expr::Call { callee, .. }) = &st[3] else {
            panic!("select() call, got {:?}", st[3]);
        };
        assert!(matches!(&**callee, Expr::Name(n, _) if n == "select"));
        // statement form unchanged
        assert!(matches!(&st[4], Stmt::Select { cases, .. } if cases.len() == 2));
    }

    #[test]
    fn match_soft_keyword_both_meanings_coexist() {
        // #1411: `match` as field + param + named arg + attribute + call target
        // + variable, alongside the runtime match statement. The bounded
        // backtrack keeps a statement-leading call `match(...)` an identifier.
        let src = "\
struct Query:
    str match

def run(str match) -> str:
    return match

def main():
    auto q = Query(match=\"exact\")
    print(q.match)
    auto match = run(match=\"x\")
    auto r = match(q.match)
    match(q.match)
    match q.match:
        case \"exact\":
            ok()
        case _:
            no()
";
        let m = parse_ok(src);
        assert_eq!(only_struct(&m).fields[0].name, "match");
        // param
        let run = fn_stmts(&m, "run");
        assert!(matches!(&run[0], Stmt::Return { .. }));
        let st = fn_stmts(&m, "main");
        // named arg
        let Stmt::Let { value, .. } = &st[0] else {
            panic!("let q");
        };
        let Expr::Call { args, .. } = value else {
            panic!("Query(...)");
        };
        assert_eq!(args[0].name.as_deref(), Some("match"));
        // attribute read
        let Stmt::Expr(Expr::Call { args, .. }) = &st[1] else {
            panic!("print(q.match)");
        };
        assert!(matches!(&args[0].value, Expr::Attr { name, .. } if name == "match"));
        // variable
        assert!(matches!(&st[2], Stmt::Let { name, .. } if name == "match"));
        // `auto r = match(q.match)` — call target in RHS expression position
        let Stmt::Let { value, .. } = &st[3] else {
            panic!("let r");
        };
        assert!(
            matches!(value, Expr::Call { callee, .. } if matches!(&**callee, Expr::Name(n,_) if n == "match"))
        );
        // statement-leading `match(q.match)` with NO `:` → a call, not a match
        let Stmt::Expr(Expr::Call { callee, .. }) = &st[4] else {
            panic!("match(...) call, got {:?}", st[4]);
        };
        assert!(matches!(&**callee, Expr::Name(n, _) if n == "match"));
        // the match statement itself
        assert!(matches!(&st[5], Stmt::Match { arms, .. } if arms.len() == 2));
    }

    #[test]
    fn match_statement_subject_may_be_the_soft_keyword_itself() {
        // `match match:` — the subject is a variable literally named `match`.
        let m = parse_ok(
            "def main():\n    auto match = 1\n    match match:\n        case 1:\n            ok()\n",
        );
        let st = fn_stmts(&m, "main");
        let Stmt::Match {
            scrutinee, arms, ..
        } = &st[1]
        else {
            panic!("match stmt, got {:?}", st[1]);
        };
        assert!(matches!(scrutinee, Expr::Name(n, _) if n == "match"));
        assert_eq!(arms.len(), 1);
    }

    #[test]
    fn bare_match_name_is_an_expression_statement() {
        // A statement that is just `match` (no subject, no `:`) is the
        // identifier used as an expression, never a malformed match statement.
        let m = parse_ok("def main():\n    auto match = 1\n    match\n");
        let st = fn_stmts(&m, "main");
        assert!(matches!(&st[1], Stmt::Expr(Expr::Name(n, _)) if n == "match"));
    }

    #[test]
    fn match_assignment_and_member_access_stay_identifier_uses() {
        // `match = v` (assignment target) and `match.attr` (member access),
        // both statement-leading, must parse as identifier uses of `match`.
        let m =
            parse_ok("def main():\n    auto match = 1\n    match = 2\n    match.bit_length()\n");
        let st = fn_stmts(&m, "main");
        let Stmt::Assign { target, .. } = &st[1] else {
            panic!("assign, got {:?}", st[1]);
        };
        assert!(matches!(target, Expr::Name(n, _) if n == "match"));
        let Stmt::Expr(Expr::Call { callee, .. }) = &st[2] else {
            panic!("member call, got {:?}", st[2]);
        };
        assert!(matches!(&**callee, Expr::Attr { base, name, .. }
            if name == "bit_length" && matches!(&**base, Expr::Name(n,_) if n == "match")));
    }

    #[test]
    fn case_soft_keyword_both_meanings_coexist() {
        // #1411: `case` as field + param + named arg + attribute + variable,
        // and `case` as an ordinary identifier INSIDE a match arm body, while
        // the `case PATTERN:` arm headers keep their keyword meaning.
        let src = "\
struct Query:
    str case

def run(str case) -> str:
    return case

def main():
    auto q = Query(case=\"a\")
    print(q.case)
    auto case = run(case=\"x\")
    case = case
    match q.case:
        case \"a\":
            use(case)
        case _:
            no()
";
        let m = parse_ok(src);
        assert_eq!(only_struct(&m).fields[0].name, "case");
        let st = fn_stmts(&m, "main");
        // named arg
        let Stmt::Let { value, .. } = &st[0] else {
            panic!("let q");
        };
        let Expr::Call { args, .. } = value else {
            panic!("Query(...)");
        };
        assert_eq!(args[0].name.as_deref(), Some("case"));
        // attribute read
        let Stmt::Expr(Expr::Call { args, .. }) = &st[1] else {
            panic!("print(q.case)");
        };
        assert!(matches!(&args[0].value, Expr::Attr { name, .. } if name == "case"));
        // variable + assignment where `case` is both target and value
        assert!(matches!(&st[2], Stmt::Let { name, .. } if name == "case"));
        let Stmt::Assign { target, value, .. } = &st[3] else {
            panic!("case = case, got {:?}", st[3]);
        };
        assert!(matches!(target, Expr::Name(n, _) if n == "case"));
        assert!(matches!(value, Expr::Name(n, _) if n == "case"));
        // the match statement with two case arms; the first arm's body uses
        // `case` as an identifier.
        let Stmt::Match { arms, .. } = &st[4] else {
            panic!("match stmt, got {:?}", st[4]);
        };
        assert_eq!(arms.len(), 2);
        let Stmt::Expr(Expr::Call { args, .. }) = &arms[0].body.stmts[0] else {
            panic!("use(case)");
        };
        assert!(matches!(&args[0].value, Expr::Name(n, _) if n == "case"));
    }

    #[test]
    fn soft_keywords_as_select_receive_targets_and_sends() {
        // The soft keywords are also valid identifiers deep inside a `select`
        // body: receive targets and channel/send operands.
        let src = "\
def main():
    select:
        case match = <-ch:
            use(match)
        case scope, select = <-done:
            use2(scope, select)
        case out <- case:
            done()
";
        let m = parse_ok(src);
        let st = fn_stmts(&m, "main");
        let Stmt::Select { cases, .. } = &st[0] else {
            panic!("select");
        };
        assert_eq!(cases.len(), 3);
        let SelectOp::Recv { value, .. } = &cases[0].op else {
            panic!("recv");
        };
        assert_eq!(value, "match");
        let SelectOp::Recv { value, ok, .. } = &cases[1].op else {
            panic!("comma-ok recv");
        };
        assert_eq!(value, "scope");
        assert_eq!(ok.as_deref(), Some("select"));
        assert!(matches!(&cases[2].op, SelectOp::Send { .. }));
    }

    #[test]
    fn soft_keyword_statements_are_unchanged_when_nested() {
        // Strictly-widening sanity: a nested `match` inside a `scope` inside a
        // `select` arm still parses to the same statement nodes.
        let src = "\
def main():
    scope:
        select:
            case v = <-ch:
                match v:
                    case 0:
                        a()
                    case _:
                        b()
";
        let m = parse_ok(src);
        let st = fn_stmts(&m, "main");
        let Stmt::Scope { body, .. } = &st[0] else {
            panic!("scope");
        };
        let Stmt::Select { cases, .. } = &body.stmts[0] else {
            panic!("select");
        };
        assert!(matches!(&cases[0].body.stmts[0], Stmt::Match { .. }));
    }

    // ----------------------------------------------------------------------
    // Tier 2 soft (contextual) keywords: `spawn`, `when`, `do`, `unsafe`,
    // `python` (#1412, epic #1413). Same walled-garden contract as Tier 1 —
    // both meanings in one program per keyword.
    // ----------------------------------------------------------------------

    fn imports(m: &Module) -> Vec<&Import> {
        m.items
            .iter()
            .filter_map(|i| match i {
                Item::Import(im) => Some(im),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn do_soft_keyword_both_meanings_coexist() {
        let src = "\
struct Job:
    str do

def run(str do) -> str:
    return do

def main():
    auto j = Job(do=\"build\")
    print(j.do)
    auto do = run(do=\"x\")
    print(do)
    do:
        step()
    while go
";
        let m = parse_ok(src);
        assert_eq!(only_struct(&m).fields[0].name, "do");
        let st = fn_stmts(&m, "main");
        let Stmt::Let { value, .. } = &st[0] else {
            panic!("let j");
        };
        let Expr::Call { args, .. } = value else {
            panic!("Job(...)");
        };
        assert_eq!(args[0].name.as_deref(), Some("do")); // named arg
        let Stmt::Expr(Expr::Call { args, .. }) = &st[1] else {
            panic!("print(j.do)");
        };
        assert!(matches!(&args[0].value, Expr::Attr { name, .. } if name == "do")); // attr
        assert!(matches!(&st[2], Stmt::Let { name, .. } if name == "do")); // variable
        assert!(matches!(&st[4], Stmt::DoWhile { .. })); // statement form
    }

    #[test]
    fn unsafe_soft_keyword_both_meanings_coexist() {
        let src = "\
struct Cfg:
    bool unsafe

def run(bool unsafe) -> bool:
    return unsafe

def main():
    auto c = Cfg(unsafe=True)
    print(c.unsafe)
    auto unsafe = c.unsafe
    print(unsafe)
    unsafe:
        lowlevel()
";
        let m = parse_ok(src);
        assert_eq!(only_struct(&m).fields[0].name, "unsafe");
        let st = fn_stmts(&m, "main");
        let Stmt::Let { value, .. } = &st[0] else {
            panic!("let c");
        };
        let Expr::Call { args, .. } = value else {
            panic!("Cfg(...)");
        };
        assert_eq!(args[0].name.as_deref(), Some("unsafe"));
        let Stmt::Expr(Expr::Call { args, .. }) = &st[1] else {
            panic!("print(c.unsafe)");
        };
        assert!(matches!(&args[0].value, Expr::Attr { name, .. } if name == "unsafe"));
        assert!(matches!(&st[2], Stmt::Let { name, .. } if name == "unsafe"));
        assert!(matches!(&st[4], Stmt::Unsafe { .. }));
    }

    #[test]
    fn spawn_soft_keyword_both_meanings_coexist() {
        let src = "\
struct Job:
    str spawn

def run(str spawn) -> str:
    return spawn

def main():
    auto j = Job(spawn=\"w\")
    print(j.spawn)
    auto spawn = j.spawn
    print(spawn)
    spawn worker()
";
        let m = parse_ok(src);
        assert_eq!(only_struct(&m).fields[0].name, "spawn");
        let st = fn_stmts(&m, "main");
        let Stmt::Let { value, .. } = &st[0] else {
            panic!("let j");
        };
        let Expr::Call { args, .. } = value else {
            panic!("Job(...)");
        };
        assert_eq!(args[0].name.as_deref(), Some("spawn"));
        let Stmt::Expr(Expr::Call { args, .. }) = &st[1] else {
            panic!("print(j.spawn)");
        };
        assert!(matches!(&args[0].value, Expr::Attr { name, .. } if name == "spawn"));
        assert!(matches!(&st[2], Stmt::Let { name, .. } if name == "spawn"));
        // `print(spawn)` — `spawn` as a general expression (an argument value)
        let Stmt::Expr(Expr::Call { args, .. }) = &st[3] else {
            panic!("print(spawn)");
        };
        assert!(matches!(&args[0].value, Expr::Name(n, _) if n == "spawn"));
        // statement-leading `spawn worker()` — the spawn statement
        assert!(matches!(
            &st[4],
            Stmt::Spawn {
                detached: false,
                ..
            }
        ));
    }

    #[test]
    fn spawn_statement_wins_at_statement_start_but_is_an_identifier_elsewhere() {
        // Per #1412, `spawn` has no `:` marker: prefer the keyword at statement
        // start, identifier elsewhere (RHS value, named-arg label).
        let m = parse_ok("def main():\n    auto x = spawn\n    use(spawn=x)\n    spawn worker()\n");
        let st = fn_stmts(&m, "main");
        // `auto x = spawn` — `spawn` is an ordinary name on the RHS
        let Stmt::Let { value, .. } = &st[0] else {
            panic!("let x");
        };
        assert!(matches!(value, Expr::Name(n, _) if n == "spawn"));
        // `use(spawn=x)` — a named-argument label `spawn`
        let Stmt::Expr(Expr::Call { args, .. }) = &st[1] else {
            panic!("use(spawn=x)");
        };
        assert_eq!(args[0].name.as_deref(), Some("spawn"));
        // statement-leading `spawn worker()` — the keyword
        assert!(matches!(&st[2], Stmt::Spawn { .. }));
    }

    #[test]
    fn when_soft_keyword_both_meanings_coexist() {
        let src = "\
struct Rule:
    str when

def run(str when) -> str:
    return when

def main():
    auto r = Rule(when=\"always\")
    print(r.when)
    auto when = r.when
    print(when)
    when target.os == .linux:
        a()
    else:
        b()
";
        let m = parse_ok(src);
        assert_eq!(only_struct(&m).fields[0].name, "when");
        let st = fn_stmts(&m, "main");
        let Stmt::Let { value, .. } = &st[0] else {
            panic!("let r");
        };
        let Expr::Call { args, .. } = value else {
            panic!("Rule(...)");
        };
        assert_eq!(args[0].name.as_deref(), Some("when"));
        let Stmt::Expr(Expr::Call { args, .. }) = &st[1] else {
            panic!("print(r.when)");
        };
        assert!(matches!(&args[0].value, Expr::Attr { name, .. } if name == "when"));
        assert!(matches!(&st[2], Stmt::Let { name, .. } if name == "when"));
        assert!(matches!(&st[4], Stmt::Cfg(_))); // conditional-compilation statement
    }

    #[test]
    fn when_item_level_conditional_compilation_still_parses() {
        // `when target.*:` at ITEM level stays the conditional-compilation item.
        let m = parse_ok("when target.os == .linux:\n    import a\nelse:\n    import b\n");
        assert!(
            m.items.iter().any(|i| matches!(i, Item::Cfg(_))),
            "expected a top-level cfg item"
        );
    }

    #[test]
    fn when_without_its_predicate_stays_an_identifier() {
        // `when = v`, `when(x)`, `when.attr`, and a member access `when.target`
        // are all identifier uses — only `when target.` opens the cfg.
        let m = parse_ok(
            "def main():\n    auto when = 1\n    when = 2\n    when(x)\n    when.target\n",
        );
        let st = fn_stmts(&m, "main");
        let Stmt::Assign { target, .. } = &st[1] else {
            panic!("when = 2, got {:?}", st[1]);
        };
        assert!(matches!(target, Expr::Name(n, _) if n == "when"));
        let Stmt::Expr(Expr::Call { callee, .. }) = &st[2] else {
            panic!("when(x)");
        };
        assert!(matches!(&**callee, Expr::Name(n, _) if n == "when"));
        let Stmt::Expr(Expr::Attr { base, name, .. }) = &st[3] else {
            panic!("when.target");
        };
        assert_eq!(name, "target");
        assert!(matches!(&**base, Expr::Name(n, _) if n == "when"));
    }

    #[test]
    fn do_and_unsafe_calls_without_block_stay_identifier_calls() {
        // Statement-leading `do(x)` / `unsafe(x)` with no `:`+block are calls on
        // variables named `do` / `unsafe`, not the block statements.
        let m = parse_ok("def main():\n    do(x)\n    unsafe(y)\n");
        let st = fn_stmts(&m, "main");
        let Stmt::Expr(Expr::Call { callee, .. }) = &st[0] else {
            panic!("do(x), got {:?}", st[0]);
        };
        assert!(matches!(&**callee, Expr::Name(n, _) if n == "do"));
        let Stmt::Expr(Expr::Call { callee, .. }) = &st[1] else {
            panic!("unsafe(y), got {:?}", st[1]);
        };
        assert!(matches!(&**callee, Expr::Name(n, _) if n == "unsafe"));
    }

    #[test]
    fn python_soft_keyword_both_meanings_coexist() {
        // `import python "mod"` is the CPython-interop form; `import python`
        // imports a logical module named `python`; and `python` is a plain
        // identifier as field / param / named arg / attribute / variable.
        let src = "\
import python \"numpy\" as np
import python

struct Shim:
    str python

def run(str python) -> str:
    return python

def main():
    auto s = Shim(python=\"3.12\")
    print(s.python)
    auto python = s.python
    print(python)
";
        let m = parse_ok(src);
        let ims = imports(&m);
        assert!(
            matches!(&ims[0], Import::Python { module, alias, .. }
                if module == "numpy" && alias.as_deref() == Some("np")),
            "first import should be the python-interop form"
        );
        assert!(
            matches!(&ims[1], Import::Module { path, alias, .. }
                if path == "python" && alias.is_none()),
            "second import should be a module literally named `python`"
        );
        assert_eq!(only_struct(&m).fields[0].name, "python");
        let st = fn_stmts(&m, "main");
        let Stmt::Let { value, .. } = &st[0] else {
            panic!("let s");
        };
        let Expr::Call { args, .. } = value else {
            panic!("Shim(...)");
        };
        assert_eq!(args[0].name.as_deref(), Some("python"));
        let Stmt::Expr(Expr::Call { args, .. }) = &st[1] else {
            panic!("print(s.python)");
        };
        assert!(matches!(&args[0].value, Expr::Attr { name, .. } if name == "python"));
        assert!(matches!(&st[2], Stmt::Let { name, .. } if name == "python"));
    }

    #[test]
    fn tier2_soft_keywords_coexist_in_one_program() {
        // All five Tier-2 words as identifiers (fields + params) and their
        // statement forms together, proving no cross-interference.
        let src = "\
struct Bag:
    str spawn
    str do
    bool unsafe
    str when
    str python

def tags(str spawn, str do, bool unsafe, str when, str python) -> str:
    return spawn

def main():
    auto b = Bag(spawn=\"s\", do=\"d\", unsafe=False, when=\"w\", python=\"p\")
    print(tags(spawn=b.spawn, do=b.do, unsafe=b.unsafe, when=b.when, python=b.python))
    auto n = 0
    do:
        n = n + 1
    while go
    unsafe:
        lowlevel()
    spawn worker()
    when target.os == .linux:
        a()
";
        let m = parse_ok(src);
        let s = only_struct(&m);
        let names: Vec<&str> = s.fields.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["spawn", "do", "unsafe", "when", "python"]);
        let st = fn_stmts(&m, "main");
        // st[0] = `auto b = ...`, st[1] = `print(tags(...))`, st[2] = `auto n = 0`
        assert!(matches!(&st[3], Stmt::DoWhile { .. }));
        assert!(matches!(&st[4], Stmt::Unsafe { .. }));
        assert!(matches!(&st[5], Stmt::Spawn { .. }));
        assert!(matches!(&st[6], Stmt::Cfg(_)));
    }

    // ----------------------------------------------------------------------
    // C FFI: `extern`/`link` surface syntax (FFI-1 / #541, epic #539).
    //
    // Walled-garden intent documentation: the positive block proves the full
    // §3 surface parses into the expected AST; each negative asserts its own
    // diagnostic code; and the soft-keyword block proves `extern`/`link`/
    // `system`/`static`/`source` stay ordinary identifiers everywhere else
    // (the strictly-widening contextual-keyword contract, epic #1413).
    // ----------------------------------------------------------------------

    fn only_extern(m: &Module) -> &ExternBlock {
        m.items
            .iter()
            .find_map(|i| match i {
                Item::Extern(e) => Some(e),
                _ => None,
            })
            .expect("an extern block")
    }

    fn only_link(m: &Module) -> &LinkBlock {
        m.items
            .iter()
            .find_map(|i| match i {
                Item::Link(l) => Some(l),
                _ => None,
            })
            .expect("a link block")
    }

    fn codes(src: &str) -> Vec<ErrorCode> {
        let (_m, perrs, lerrs) = parse_str(src);
        assert!(lerrs.is_empty(), "unexpected lex errors: {lerrs:?}");
        perrs.iter().map(|e| e.code).collect()
    }

    #[test]
    fn extern_and_link_blocks_parse_together() {
        // Both blocks in one module; multiple extern defs; a void and a
        // non-void return; a zero-arg and a multi-arg signature; a generic type
        // argument `cptr[T]`; and all three link forms.
        let src = "\
extern \"c\":
    def sum_of_squares(int64 n) -> int64
    def PQconnectdb(cstr dsn) -> cptr[PGconn]
    def PQstatus(cptr[PGconn] conn) -> int32
    def PQfinish(cptr[PGconn] conn) -> void
    def now() -> int64
    def init()

link:
    system \"pq\"
    static \"pq\"
    source \"csrc/shim.c\"
";
        let m = parse_ok(src);

        let e = only_extern(&m);
        assert_eq!(e.abi, "c");
        assert_eq!(e.funcs.len(), 6);

        // zero-arg, non-void
        assert_eq!(e.funcs[0].name, "sum_of_squares");
        assert_eq!(e.funcs[0].params.len(), 1);
        assert!(matches!(&e.funcs[0].ret, Some(Type::Named { name, .. }) if name == "int64"));

        // generic type-arg return `cptr[PGconn]`
        let Some(Type::Named { name, args, .. }) = &e.funcs[1].ret else {
            panic!("expected a named return type");
        };
        assert_eq!(name, "cptr");
        assert_eq!(args.len(), 1);
        assert!(matches!(&args[0], Type::Named { name, .. } if name == "PGconn"));

        // generic type-arg param `cptr[PGconn]`, void return
        assert_eq!(e.funcs[3].name, "PQfinish");
        let Some(Type::Named { name, args, .. }) = &e.funcs[3].params[0].ty else {
            panic!("param type");
        };
        assert_eq!((name.as_str(), args.len()), ("cptr", 1));
        assert!(matches!(&e.funcs[3].ret, Some(Type::Named { name, .. }) if name == "void"));

        // zero-arg, non-void (`now`) and zero-arg, no-return (`init`)
        assert!(e.funcs[4].params.is_empty());
        assert!(e.funcs[5].ret.is_none());

        let l = only_link(&m);
        assert_eq!(l.items.len(), 3);
        assert_eq!(l.items[0].kind, LinkKind::System);
        assert_eq!(l.items[0].value, "pq");
        assert_eq!(l.items[1].kind, LinkKind::Static);
        assert_eq!(l.items[2].kind, LinkKind::Source);
        assert_eq!(l.items[2].value, "csrc/shim.c");
    }

    #[test]
    fn extern_block_with_single_multi_arg_signature() {
        let src = "\
extern \"c\":
    def write(int32 fd, cptr[cvoid] buf, c_size len) -> c_size
";
        let m = parse_ok(src);
        let e = only_extern(&m);
        assert_eq!(e.funcs.len(), 1);
        assert_eq!(e.funcs[0].params.len(), 3);
        let names: Vec<&str> = e.funcs[0].params.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["fd", "buf", "len"]);
    }

    #[test]
    fn link_forms_parse_separately() {
        for (src, kind, value) in [
            ("link:\n    system \"ssl\"\n", LinkKind::System, "ssl"),
            ("link:\n    static \"z\"\n", LinkKind::Static, "z"),
            (
                "link:\n    source \"vendor/a.c\"\n",
                LinkKind::Source,
                "vendor/a.c",
            ),
        ] {
            let m = parse_ok(src);
            let l = only_link(&m);
            assert_eq!(l.items.len(), 1);
            assert_eq!(l.items[0].kind, kind);
            assert_eq!(l.items[0].value, value);
            assert!(l.items[0].cond.is_none(), "unguarded directive has no cond");
        }
    }

    #[test]
    fn link_pkg_config_directives_parse() {
        // FFI-7a (#2322): the two probe directive keywords parse to their kinds.
        for (src, kind, value) in [
            (
                "link:\n    pkg_config \"libpq\"\n",
                LinkKind::PkgConfig,
                "libpq",
            ),
            (
                "link:\n    cflags_from_pkg_config \"zlib\"\n",
                LinkKind::CflagsFromPkgConfig,
                "zlib",
            ),
        ] {
            let m = parse_ok(src);
            let l = only_link(&m);
            assert_eq!(l.items.len(), 1);
            assert_eq!(l.items[0].kind, kind);
            assert_eq!(l.items[0].value, value);
        }
    }

    #[test]
    fn link_when_guard_parses_os_and_arch() {
        // FFI-7a (#2322): a `when target.os/arch == .<v>:` guard attaches a cond.
        let m = parse_ok(
            "link:\n    \
             when target.os == .linux: system \"rt\"\n    \
             when target.arch == .x86_64: source \"csrc/sse.c\"\n    \
             system \"always\"\n",
        );
        let l = only_link(&m);
        assert_eq!(l.items.len(), 3);
        assert_eq!(l.items[0].cond, Some(CfgPredicate::Os(CfgOs::Linux)));
        assert_eq!(l.items[0].kind, LinkKind::System);
        assert_eq!(l.items[1].cond, Some(CfgPredicate::Arch(CfgArch::X86_64)));
        assert_eq!(l.items[1].kind, LinkKind::Source);
        assert!(l.items[2].cond.is_none());
    }

    #[test]
    fn link_when_guard_unknown_os_is_rejected() {
        // An unknown os value reuses the cfg-predicate diagnostic (ZAP2016).
        assert!(codes("link:\n    when target.os == .plan9: system \"x\"\n")
            .contains(&ErrorCode::ZAP2016));
    }

    #[test]
    fn link_when_guard_feature_is_rejected() {
        // A `target.has(...)` feature guard is not allowed on a link directive
        // (os/arch only) — ZAP2024.
        assert!(codes("link:\n    when target.has(.avx2): system \"x\"\n")
            .contains(&ErrorCode::ZAP2024));
    }

    #[test]
    fn repr_c_struct_parses_via_decorator_machinery() {
        // `@repr(c)` must PARSE on a struct through the existing decorator
        // machinery (FFI-2 / #542 attaches its C-layout meaning; FFI-1 only
        // proves it parses, with no validation).
        let src = "\
@repr(c)
struct Timespec:
    int64 tv_sec
    int64 tv_nsec
";
        let m = parse_ok(src);
        let Item::Struct(s) = &m.items[0] else {
            panic!("expected a struct");
        };
        assert_eq!(s.decorators.len(), 1);
        assert_eq!(s.decorators[0].name, "repr");
        assert_eq!(s.decorators[0].args.len(), 1);
        assert_eq!(s.fields.len(), 2);
    }

    #[test]
    fn extern_unknown_abi_is_rejected() {
        // Only "c" is accepted in FFI-1; every other ABI string is reserved.
        assert!(codes("extern \"rust\":\n    def f() -> void\n").contains(&ErrorCode::ZAP2022));
    }

    #[test]
    fn extern_missing_abi_is_rejected() {
        // A bare `extern:` (no ABI string) is still recognized as the block so
        // it gets the precise missing-ABI diagnostic rather than a generic one.
        assert!(codes("extern:\n    def f() -> void\n").contains(&ErrorCode::ZAP2022));
    }

    #[test]
    fn extern_non_string_abi_is_rejected() {
        // A non-string ABI is not a valid extern block; it must not be accepted.
        let (m, perrs, _l) = parse_str("extern 5:\n    def f() -> void\n");
        assert!(!perrs.is_empty(), "a non-string ABI must be a parse error");
        assert!(
            !m.items.iter().any(|i| matches!(i, Item::Extern(_))),
            "`extern 5:` must not parse as an extern block"
        );
    }

    #[test]
    fn extern_fn_with_body_is_rejected() {
        let src = "\
extern \"c\":
    def f() -> void:
        pass
";
        assert!(codes(src).contains(&ErrorCode::ZAP2023));
    }

    #[test]
    fn link_unknown_directive_is_rejected() {
        assert!(codes("link:\n    dynamic \"pq\"\n").contains(&ErrorCode::ZAP2024));
    }

    #[test]
    fn link_non_string_argument_is_rejected() {
        assert!(codes("link:\n    system pq\n").contains(&ErrorCode::ZAP2024));
    }

    #[test]
    fn empty_extern_block_is_rejected() {
        assert!(codes("extern \"c\":\n    pass\n").contains(&ErrorCode::ZAP2025));
    }

    #[test]
    fn empty_link_block_is_rejected() {
        assert!(codes("link:\n    pass\n").contains(&ErrorCode::ZAP2025));
    }

    #[test]
    fn extern_and_link_are_usable_as_plain_identifiers() {
        // Strictly-widening contract: `extern`/`link`/`system`/`static`/
        // `source` stay ordinary identifiers everywhere outside the block slot
        // — struct fields, params, named-arg labels, member reads, assignment
        // targets and general expressions.
        let src = "\
struct S:
    int64 extern
    int64 link
    int64 system
    int64 static
    int64 source

def main():
    auto extern = 1
    auto link = extern + 1
    auto system = f(static=link, source=2)
    print(extern.bit_length())
";
        let m = parse_ok(src);
        // No FFI blocks were produced — every word stayed an identifier.
        assert!(!m
            .items
            .iter()
            .any(|i| matches!(i, Item::Extern(_) | Item::Link(_))));
        let Item::Struct(s) = &m.items[0] else {
            panic!("expected a struct");
        };
        let names: Vec<&str> = s.fields.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["extern", "link", "system", "static", "source"]);
        // `extern`/`link` as declared locals and in expressions.
        let st = fn_stmts(&m, "main");
        assert!(matches!(&st[0], Stmt::Let { name, .. } if name == "extern"));
        assert!(matches!(&st[1], Stmt::Let { name, .. } if name == "link"));
    }

    #[test]
    fn link_directive_words_are_identifiers_outside_a_link_block() {
        // `system`/`static`/`source` are contextual only *inside* a `link`
        // block; as a leading statement word they are ordinary identifiers.
        let m = parse_ok("def main():\n    auto system = 1\n    static(system)\n");
        let st = fn_stmts(&m, "main");
        assert!(matches!(&st[0], Stmt::Let { name, .. } if name == "system"));
        assert!(matches!(&st[1], Stmt::Expr(_)));
    }
}
