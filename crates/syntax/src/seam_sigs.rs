//! Seam calling-convention signature registry (#998, D-0204).
//!
//! Built-in (seam) module functions are hand-written check/lower pairs in
//! `zapc_sema::modules` and `zapc_ir::lower::modules` that read their arguments
//! **positionally**. Without a declared parameter list there is nowhere to bind
//! a keyword, no default to fill by name, and no name to validate — so a
//! misspelled keyword on a stdlib call was silently accepted and keyword
//! reordering bound by position (the #998 footgun).
//!
//! This module is the **single source of truth** for the declared parameter
//! names of seam methods, consumed by both facets:
//!
//!   * `zapc_sema::modules::bind_seam_args` — binds keywords by name, fills
//!     omitted trailing optionals, rejects an unknown keyword (`ZAP4023`, the
//!     same a user function emits), and hands the per-method checker the
//!     arguments normalized to declared positional order; and
//!   * `zapc_ir::lower::modules::reorder_seam_args` — the pure lowering twin
//!     that reorders the same call so the emitted runtime call gets the
//!     arguments in the right slots.
//!
//! It is kept in its **own file**, separate from the per-module check/lower
//! code and from [`crate::seam`] (which handles module-qualified generic
//! *construction*, D-0202): the per-module `.rs` files stay pure type/arity
//! logic, and this table is a flat, reviewable list of signatures. Adding
//! keyword/default support to a seam method is a single row here — the central
//! dispatch does the binding, so the per-method `check`/`lower` bodies are
//! untouched (they keep doing arity + type checks on the normalized args).
//!
//! **Convention for the rows.** List parameters in positional order. Trailing
//! optional parameters can be omitted. Register defaults for interior optional
//! parameters in SEAM_METHOD_DEFAULTS. A
//! method with **no** row keeps the legacy positional-only behavior (names
//! ignored), so migration is incremental and the eventual global default of
//! *"an un-listed method rejects keywords"* can be turned on once every
//! keyword-taking method has a row.
//!
//! **Authoring rule (D-0213): every NEW seam function with ≥1 argument gets a
//! row here — single-argument functions included.** Zap's call syntax is
//! Pythonic and some callers prefer named arguments (`fs.read_file(path=…)`), so
//! the whole stdlib surface is kept uniformly keyword-capable; a one-line row is
//! cheap. Only a **zero-argument** function has no row (nothing to name, e.g.
//! `fs.mkdtemp`, `time.monotonic`). Builtins (`print`, `input`, …) are not seam
//! functions and never appear here. This rule is forward-going; it does not force
//! an immediate back-fill of pre-D-0204 modules, but no new single-argument seam
//! function should ship rowless again.

/// `(module, method, declared positional parameter names)`. The module name is
/// the seam registry name as dispatched (`"zlib"`, `"gzip"`, `"http"`, …), i.e.
/// the same `module` string the sema/lowering dispatch receives.
pub const SEAM_METHOD_SIGS: &[(&str, &str, &[&str])] = &[
    ("sync", "Semaphore", &["value"]),
    // ---- fft (NumPy calling convention, #2141) ----
    ("fft", "fft", &["a", "n", "axis", "norm"]),
    ("fft", "ifft", &["a", "n", "axis", "norm"]),
    ("fft", "rfft", &["a", "n", "axis", "norm"]),
    ("fft", "fft2", &["a", "s", "axes", "norm"]),
    ("fft", "ifft2", &["a", "s", "axes", "norm"]),
    ("fft", "fftn", &["a", "s", "axes", "norm"]),
    ("fft", "ifftn", &["a", "s", "axes", "norm"]),
    ("fft", "irfft", &["a", "n", "axis", "norm"]),
    ("fft", "hfft", &["a", "n", "axis", "norm"]),
    ("fft", "ihfft", &["a", "n", "axis", "norm"]),
    ("fft", "rfft2", &["a", "s", "axes", "norm"]),
    ("fft", "irfft2", &["a", "s", "axes", "norm"]),
    ("fft", "rfftn", &["a", "s", "axes", "norm"]),
    ("fft", "irfftn", &["a", "s", "axes", "norm"]),
    ("fft", "fftshift", &["x", "axes"]),
    ("fft", "ifftshift", &["x", "axes"]),
    ("fft", "fftfreq", &["n", "d"]),
    ("fft", "rfftfreq", &["n", "d"]),
    // ---- zlib (tickets #106, #2100): CPython 3.15 compression surface ----
    // `compress(data, level=-1, wbits=MAX_WBITS)`,
    // `decompress(data, wbits=MAX_WBITS, bufsize=DEF_BUF_SIZE)`,
    // `crc32(data, value=0)`, `adler32(data, value=1)`,
    // `crc32_combine`/`adler32_combine(a, b, len2)` (all three positional in
    // Python but kept keyword-capable here, D-0213), and the streaming object
    // constructors `compressobj`/`decompressobj`. Interior optionals carry
    // SeamDefaults below so a keyword skipping them (e.g. `compress(data,
    // wbits=-15)`) binds. `gzip` keeps its own two-arg signatures (gzip parity
    // is epic #2091, out of scope for #2100).
    ("zlib", "compress", &["data", "level", "wbits"]),
    ("zlib", "decompress", &["data", "wbits", "bufsize"]),
    // #2441: bz2 / lzma one-shot. `compresslevel` / `preset` are trailing
    // optionals (no SeamDefault needed, like zlib.compress's `wbits`), so
    // `bz2.compress(data)` and `bz2.compress(data, compresslevel=1)` both bind.
    ("bz2", "compress", &["data", "compresslevel"]),
    ("bz2", "decompress", &["data"]),
    ("lzma", "compress", &["data", "preset"]),
    ("lzma", "decompress", &["data"]),
    ("zlib", "crc32", &["data", "value"]),
    ("zlib", "adler32", &["data", "value"]),
    ("zlib", "crc32_combine", &["crc1", "crc2", "len2"]),
    ("zlib", "adler32_combine", &["adler1", "adler2", "len2"]),
    (
        "zlib",
        "compressobj",
        &["level", "method", "wbits", "memLevel", "strategy", "zdict"],
    ),
    ("zlib", "decompressobj", &["wbits", "zdict"]),
    ("gzip", "compress", &["data", "compresslevel", "mtime"]),
    (
        "gzip",
        "GzipFile",
        &["filename", "mode", "compresslevel", "fileobj", "mtime"],
    ),
    ("gzip", "decompress", &["data"]),
    (
        "gzip",
        "open",
        &[
            "filename",
            "mode",
            "compresslevel",
            "encoding",
            "errors",
            "newline",
        ],
    ),
    // ---- http (ticket #104): client verbs take an optional trailing headers ----
    // dict[str,str] (#280) and an optional per-request total-deadline `timeout`
    // in milliseconds (#986, D-0229). `headers` is an *interior* optional (a
    // later `timeout` may be supplied without it, e.g. `http.get(url,
    // timeout=5000)`): it carries a `SeamDefault::EmptyDict` in
    // `SEAM_METHOD_DEFAULTS` so the binder fills the hole with `{}` instead of
    // rejecting it. `timeout` is the trailing optional (0 / omitted = unbounded).
    ("http", "get", &["url", "headers", "timeout"]),
    ("http", "post", &["url", "body", "headers", "timeout"]),
    (
        "http",
        "request",
        &["method", "url", "body", "headers", "timeout"],
    ),
    // Method verbs (#2002): `put`/`patch` mirror `post` (a body before the
    // optional headers/timeout); `delete`/`head`/`options` mirror `get`
    // (bodiless). All route through the shared `request` runtime path.
    ("http", "put", &["url", "body", "headers", "timeout"]),
    ("http", "patch", &["url", "body", "headers", "timeout"]),
    ("http", "delete", &["url", "headers", "timeout"]),
    ("http", "head", &["url", "headers", "timeout"]),
    ("http", "options", &["url", "headers", "timeout"]),
    ("http", "status", &["resp"]),
    ("http", "body", &["resp"]),
    ("http", "body_bytes", &["resp"]),
    ("http", "header", &["resp", "name"]),
    // multi-value / Optional header access (#1999): `header_opt` returns
    // Optional[str] (absent vs empty); `header_all` lists every value of a
    // repeated field. Positional (a handle + the field name).
    ("http", "header_opt", &["resp", "name"]),
    ("http", "header_all", &["resp", "name"]),
    // redirect-following result accessors (#987). Single-argument, rowed for a
    // uniform keyword-capable surface (D-0213).
    ("http", "final_url", &["resp"]),
    ("http", "redirects", &["resp"]),
    // client response header enumeration + Set-Cookie parsing (#989). Single-arg,
    // rowed for a uniform keyword-capable surface (D-0213).
    ("http", "headers", &["resp"]),
    ("http", "parse_set_cookie", &["value"]),
    ("http", "url", &["host", "port", "path"]),
    ("http", "read_request", &["conn"]),
    ("http", "method", &["req"]),
    ("http", "path", &["req"]),
    ("http", "req_header", &["req", "name"]),
    // server-side multi-value / Optional request header access (#1999), the
    // twins of `header_opt` / `header_all`.
    ("http", "req_header_opt", &["req", "name"]),
    ("http", "req_header_all", &["req", "name"]),
    ("http", "req_headers", &["req"]),
    ("http", "req_body", &["req"]),
    ("http", "req_body_bytes", &["req"]),
    ("http", "req_version", &["req"]),
    ("http", "respond", &["conn", "status", "body", "headers"]),
    // request Cookie-header parsing (#1998): "k=v; k2=v2" -> list[(str, str)].
    ("http", "parse_cookie", &["value"]),
    // peer / client address of a connection (#2003): "ip:port".
    ("http", "peer_address", &["conn"]),
    // Streaming / incremental server responses (#2374): begin_response writes the
    // head (headers optional: dict or list-of-pairs), write_chunk streams a piece,
    // end_response finishes, keep_alive(req) drives a keep-alive accept loop.
    ("http", "begin_response", &["conn", "status", "headers"]),
    ("http", "write_chunk", &["writer", "piece"]),
    ("http", "end_response", &["writer"]),
    ("http", "keep_alive", &["req"]),
    // send_error(conn, status, message) (#2373): a framed plain-text error reply.
    // `message` is a trailing optional (left absent when omitted; lowering
    // supplies an empty one), so no SEAM_METHOD_DEFAULTS row is needed.
    ("http", "send_error", &["conn", "status", "message"]),
    // Set-Cookie builder (#2376): `name`/`value` are the one required pair; the
    // attributes are keyword-bound with defaults (SEAM_METHOD_DEFAULTS below), so
    // `http.set_cookie("sid", "abc", path="/", max_age=3600, secure=True)` binds.
    (
        "http",
        "set_cookie",
        &[
            "name",
            "value",
            "domain",
            "path",
            "expires",
            "max_age",
            "secure",
            "http_only",
            "same_site",
        ],
    ),
    // streaming body reader / writer + incremental server body read (#2366).
    // `stream` mirrors `request`'s shape (headers/timeout optional); the readers
    // are single-handle; `request_from` sends a chunked upload pulled from an io
    // reader; `close_reader` releases an abandoned stream backend.
    (
        "http",
        "stream",
        &["method", "url", "body", "headers", "timeout"],
    ),
    (
        "http",
        "request_from",
        &["method", "url", "body_reader", "headers", "timeout"],
    ),
    ("http", "body_reader", &["resp"]),
    ("http", "read_request_stream", &["conn"]),
    ("http", "req_body_reader", &["req"]),
    ("http", "close_reader", &["reader"]),
    // ---- datetime (ticket #99/#338): timestamp conversions + format/parse ----
    ("datetime", "from_timestamp", &["timestamp"]),
    ("datetime", "from_timestamp_local", &["timestamp"]),
    ("datetime", "to_timestamp", &["dt"]),
    ("datetime", "to_timestamp_float", &["dt"]),
    // `format(dt)` is ISO-8601; `format(dt, fmt)` is the strftime overload — so
    // `fmt` is the trailing optional.
    ("datetime", "format", &["dt", "fmt"]),
    ("datetime", "strftime", &["dt", "fmt"]),
    ("datetime", "parse", &["s"]),
    ("datetime", "strptime", &["s", "fmt"]),
    // Arithmetic / comparisons / field helpers (#974, D-0221).
    ("datetime", "add", &["dt", "delta"]),
    ("datetime", "diff", &["a", "b"]),
    ("datetime", "before", &["a", "b"]),
    ("datetime", "after", &["a", "b"]),
    ("datetime", "equal", &["a", "b"]),
    ("datetime", "weekday", &["dt"]),
    ("datetime", "isoweekday", &["dt"]),
    ("datetime", "day_of_year", &["dt"]),
    // ---- datetime timezones (#1045, D-0225) ----
    ("datetime", "zone", &["name"]),
    // `fixed_offset` is NOT listed: it takes an optional `name=` (#1752) and
    // binds bespoke in the sema facet.
    ("datetime", "astimezone", &["dt", "tz"]),
    // `isoformat` is NOT listed: it takes an optional `sep=` / `timespec=`
    // (#1749) and binds bespoke in the sema facet (like `replace`/`resolve`).
    ("datetime", "rfc3339", &["dt"]),
    ("datetime", "rfc3339_parse", &["s"]),
    ("datetime", "parse_date", &["s"]),
    ("datetime", "parse_time", &["s"]),
    // #1751 name-parity constructors / calendar methods (fixed arity).
    ("datetime", "utcfromtimestamp", &["timestamp"]),
    ("datetime", "date_from_timestamp", &["timestamp"]),
    ("datetime", "to_ordinal", &["x"]),
    ("datetime", "from_ordinal", &["n"]),
    ("datetime", "isocalendar", &["x"]),
    ("datetime", "from_isocalendar", &["year", "week", "weekday"]),
    // ---- datetime named-zone retention + civil resolution (#1149, #1361) ----
    // NOTE: `resolve` is intentionally NOT listed — its trailing `fold` and
    // keyword-only `nanosecond=` (#1361) are optional selectors, which the
    // trailing-only seam binder (D-0204) rejects, so `resolve` binds its own
    // arguments (like `replace`).
    ("datetime", "is_ambiguous", &["dt"]),
    ("datetime", "is_imaginary", &["dt"]),
    ("datetime", "resolve_imaginary", &["dt"]),
    // ---- datetime date/time types (#1046, D-0226) ----
    // NOTE: `replace` is intentionally NOT listed — its fields are all-optional,
    // any-subset keywords (interior holes), which the trailing-only seam binder
    // (D-0204) rejects, so `replace` binds its keywords itself.
    ("datetime", "date", &["year", "month", "day"]),
    // `time` / `datetime` are NOT listed: they take optional civil fields plus a
    // keyword sub-second (microsecond=/nanosecond=, #1751) and bind bespoke in
    // the sema facet (like `replace`).
    ("datetime", "to_date", &["dt"]),
    ("datetime", "to_time", &["dt"]),
    ("datetime", "combine", &["date", "time"]),
    // Date field helpers (#1055).
    ("datetime", "date_weekday", &["d"]),
    ("datetime", "date_isoweekday", &["d"]),
    ("datetime", "date_day_of_year", &["d"]),
    // ---- random: the module forms and the distinct NumPy handle overloads ----
    ("random", "Random", &["seed"]),
    ("random", "SystemRandom", &[]),
    ("random", "seed", &["a"]),
    ("random", "getstate", &[]),
    ("random", "setstate", &["state"]),
    ("random", "random", &[]),
    ("random", "uniform", &["a", "b"]),
    ("random", "randrange", &["start", "stop", "step"]),
    // Python exposes getrandbits(k) as positional-only.
    ("random", "getrandbits", &[]),
    ("random", "randbytes", &["n"]),
    ("random", "randint", &["a", "b"]),
    ("random", "choice", &["seq"]),
    ("random", "sample", &["population", "k", "counts"]),
    (
        "random",
        "choices",
        &["population", "weights", "cum_weights", "k"],
    ),
    ("random", "shuffle", &["x"]),
    ("random", "default_rng", &["seed"]),
    ("random", "triangular", &["low", "high", "mode"]),
    ("random", "gauss", &["mu", "sigma"]),
    ("random", "normalvariate", &["mu", "sigma"]),
    ("random", "lognormvariate", &["mu", "sigma"]),
    ("random", "expovariate", &["lambd"]),
    ("random", "gammavariate", &["alpha", "beta"]),
    ("random", "betavariate", &["alpha", "beta"]),
    ("random", "paretovariate", &["alpha"]),
    ("random", "weibullvariate", &["alpha", "beta"]),
    ("random", "vonmisesvariate", &["mu", "kappa"]),
    ("random", "binomialvariate", &["n", "p"]),
    ("random.Generator", "random", &["g"]),
    ("random.Generator", "uniform", &["g", "low", "high"]),
    ("random.Generator", "standard_normal", &["g"]),
    ("random.Generator", "normal", &["g", "loc", "scale"]),
    ("random.Generator", "standard_exponential", &["g"]),
    ("random.Generator", "exponential", &["g", "scale"]),
    ("random.Generator", "standard_gamma", &["g", "shape"]),
    ("random.Generator", "gamma", &["g", "shape", "scale"]),
    ("random.Generator", "beta", &["g", "a", "b"]),
    ("random.Generator", "integers", &["g", "low", "high"]),
    ("random.Generator", "poisson", &["g", "lam"]),
    ("random.Generator", "binomial", &["g", "n", "p"]),
    ("random.Generator", "choice", &["g", "a"]),
    ("random.Generator", "shuffle", &["g", "x"]),
    ("random.Generator", "permutation", &["g", "x"]),
    // ---- base64 / hex / hash (tickets #337/#106): single data argument ----
    ("base64", "encode", &["data"]),
    ("base64", "encode_nopad", &["data"]),
    ("base64", "urlsafe_encode", &["data"]),
    ("base64", "urlsafe_encode_nopad", &["data"]),
    ("base64", "decode", &["data"]),
    ("base64", "urlsafe_decode", &["data"]),
    ("base64", "b64encode", &["s", "altchars"]),
    ("base64", "b64decode", &["s", "altchars", "validate"]),
    ("base64", "standard_b64encode", &["s"]),
    ("base64", "standard_b64decode", &["s"]),
    ("base64", "urlsafe_b64encode", &["s"]),
    ("base64", "urlsafe_b64decode", &["s"]),
    ("base64", "encodebytes", &["s"]),
    ("base64", "decodebytes", &["s"]),
    ("base64", "b16encode", &["s"]),
    ("base64", "b16decode", &["s", "casefold"]),
    ("base64", "b32encode", &["s"]),
    ("base64", "b32decode", &["s", "casefold", "map01"]),
    ("base64", "b32hexencode", &["s"]),
    ("base64", "b32hexdecode", &["s", "casefold"]),
    (
        "base64",
        "a85encode",
        &["b", "foldspaces", "wrapcol", "pad", "adobe"],
    ),
    (
        "base64",
        "a85decode",
        &["b", "foldspaces", "adobe", "ignorechars"],
    ),
    ("base64", "b85encode", &["b", "pad"]),
    ("base64", "b85decode", &["b"]),
    ("base64", "z85encode", &["b"]),
    ("base64", "z85decode", &["b"]),
    ("hex", "encode", &["data", "sep", "bytes_per_sep"]),
    ("crypto", "hex", &["data", "sep", "bytes_per_sep"]),
    ("hex", "decode", &["data"]),
    ("bytes", "hex", &["sep", "bytes_per_sep"]),
    ("bytearray", "hex", &["sep", "bytes_per_sep"]),
    ("bytesview", "hex", &["sep", "bytes_per_sep"]),
    ("hash", "crc32c", &["data"]),
    // ---- json / yaml (tickets #100/#149): serialize / deserialize ----
    // Only the public surface; the `_`-prefixed lexer/encoder helpers are
    // internal and keep the legacy positional path.
    // `parse_float` (#1806) is a trailing optional: `"float"` (default, lossy
    // float64) or `"decimal"` (exact Decimal). The binder fills it when omitted,
    // so `json.loads(s)` stays a one-argument call.
    ("json", "loads", &["s", "parse_float"]),
    ("json", "load", &["fp", "parse_float"]),
    (
        "json",
        "dump",
        // CPython's names (#2520): the value is `obj`.
        &[
            "obj",
            "fp",
            "indent",
            "separators",
            "sort_keys",
            "ensure_ascii",
        ],
    ),
    ("json", "raw_decode", &["s", "idx", "parse_float"]),
    ("json", "scan", &["s"]),
    (
        "json",
        "dumps",
        &["obj", "indent", "separators", "sort_keys", "ensure_ascii"],
    ),
    ("yaml", "load", &["s"]),
    ("yaml", "dump", &["v"]),
    // ---- logging (ticket #101): level-tagged record emitters ----
    ("logging", "warn", &["msg", "exc_info", "extra"]),
    ("logging", "fatal", &["msg", "exc_info", "extra"]),
    ("logging", "setLevel", &["level"]),
    ("logging", "disable", &["level"]),
    ("logging", "getEffectiveLevel", &[]),
    ("logging", "isEnabledFor", &["level"]),
    ("logging", "is_enabled_for", &["level"]),
    ("logging", "getLevelName", &["level"]),
    ("logging", "addLevelName", &["level", "levelName"]),
    ("logging", "getLevelNamesMapping", &[]),
    ("logging", "debug", &["msg", "exc_info", "extra"]),
    ("logging", "info", &["msg", "exc_info", "extra"]),
    ("logging", "warning", &["msg", "exc_info", "extra"]),
    ("logging", "error", &["msg", "exc_info", "extra"]),
    ("logging", "critical", &["msg", "exc_info", "extra"]),
    ("logging", "log", &["level", "msg", "exc_info", "extra"]),
    ("logging", "exception", &["msg", "exc_info", "extra"]),
    ("logging", "getLogger", &["name"]),
    ("logging.Logger", "getName", &[]),
    ("logging.Logger", "getParent", &[]),
    ("logging.Logger", "getChild", &["suffix"]),
    ("logging.Logger", "getChildren", &[]),
    ("logging.Logger", "setPropagate", &["enabled"]),
    ("logging.Logger", "setDisabled", &["disabled"]),
    ("logging.Logger", "getPropagate", &[]),
    ("logging.Logger", "getDisabled", &[]),
    ("logging", "StreamHandler", &["stream"]),
    ("logging", "FileHandler", &["filename", "mode"]),
    (
        "logging",
        "RotatingFileHandler",
        &["filename", "mode", "maxBytes", "backupCount"],
    ),
    ("logging", "NullHandler", &[]),
    ("logging", "getHandlerByName", &["name"]),
    ("logging", "getHandlerNames", &[]),
    ("logging.Logger", "addHandler", &["handler"]),
    ("logging.Logger", "removeHandler", &["handler"]),
    ("logging.Logger", "hasHandlers", &[]),
    ("logging.Handler", "setLevel", &["level"]),
    ("logging.Handler", "setFormat", &["fmt"]),
    ("logging.Handler", "setName", &["name"]),
    ("logging.Handler", "getName", &[]),
    ("logging.Handler", "setTerminator", &["terminator"]),
    ("logging.Handler", "getTerminator", &[]),
    ("logging.Handler", "isClosed", &[]),
    ("logging.Handler", "flush", &[]),
    ("logging.Handler", "close", &[]),
    (
        "logging",
        "Formatter",
        &["fmt", "datefmt", "style", "utc", "fields", "render"],
    ),
    ("logging", "Handler", &["emit"]),
    (
        "logging",
        "LogRecord",
        &["name", "level", "msg", "pathname", "lineno", "funcName"],
    ),
    (
        "logging",
        "Filter",
        &["name", "replacement", "predicate", "transform"],
    ),
    ("logging", "setUtc", &["utc"]),
    ("logging.Formatter", "format", &["record"]),
    ("logging.Formatter", "formatTime", &["record"]),
    ("logging.Formatter", "formatException", &["record"]),
    ("logging.Formatter", "usesTime", &[]),
    ("logging.Formatter", "setUtc", &["utc"]),
    ("logging.Filter", "filter", &["record"]),
    ("logging.LogRecord", "getMessage", &[]),
    ("logging.LogRecord", "getName", &[]),
    ("logging.LogRecord", "getLevel", &[]),
    ("logging.LogRecord", "getField", &["name"]),
    ("logging.LogRecord", "withMessage", &["message"]),
    ("logging.Logger", "addFilter", &["filter"]),
    ("logging.Logger", "removeFilter", &["filter"]),
    ("logging.Handler", "addFilter", &["filter"]),
    ("logging.Handler", "removeFilter", &["filter"]),
    ("logging.Handler", "setFormatter", &["formatter"]),
    (
        "logging",
        "basicConfig",
        &[
            "level", "format", "datefmt", "filename", "filemode", "stream", "handlers", "force",
            "style",
        ],
    ),
    ("logging", "shutdown", &[]),
    ("logging", "set_level", &["level"]),
    ("logging", "set_stream", &["stream"]),
    ("logging", "set_format", &["fmt", "fields"]),
    ("crypto", "md5", &["data"]),
    ("crypto", "sha1", &["data"]),
    ("crypto", "sha224", &["data"]),
    ("crypto", "sha256", &["data"]),
    ("crypto", "sha384", &["data"]),
    ("crypto", "sha512", &["data"]),
    ("crypto", "sha3_224", &["data"]),
    ("crypto", "sha3_384", &["data"]),
    ("crypto", "shake_128", &["data", "length"]),
    ("crypto", "shake_256", &["data", "length"]),
    ("crypto", "sha3_256", &["data"]),
    ("crypto", "sha3_512", &["data"]),
    ("crypto", "blake2b", &["data"]),
    ("crypto", "blake2s", &["data"]),
    ("crypto", "md5_new", &["data"]),
    ("crypto", "sha1_new", &["data"]),
    ("crypto", "sha224_new", &["data"]),
    ("crypto", "sha256_new", &["data"]),
    ("crypto", "sha384_new", &["data"]),
    ("crypto", "sha512_new", &["data"]),
    // Scoped constructors all take optional data. See scoped_hash_evp_name.
    ("Hash", "update", &["data"]),
    ("crypto", "new", &["name", "data"]),
    ("crypto", "file_digest", &["path", "digest"]),
    ("crypto", "update", &["h", "data"]),
    ("crypto", "digest", &["h"]),
    ("crypto", "hexdigest", &["h"]),
    // ---- crypto (tickets #105/#762): KDFs + AEAD + constant-time compare ----
    // Parameter names and the trailing optionals are taken verbatim from each
    // function's own signature (its arity-error message), so they match the
    // documented surface; `dklen`/`salt`/`info`/`aad` are the trailing optionals.
    (
        "crypto",
        "pbkdf2_hmac",
        &["hash_name", "password", "salt", "iterations", "dklen"],
    ),
    (
        "crypto",
        "scrypt",
        &["password", "salt", "n", "r", "p", "dklen", "maxmem"],
    ),
    (
        "crypto",
        "hkdf",
        &["hash_name", "ikm", "length", "salt", "info"],
    ),
    // HKDF expand-only (#1949): `info` is the trailing optional.
    (
        "crypto",
        "hkdf_expand",
        &["hash_name", "prk", "length", "info"],
    ),
    // AEAD key generation (#1950).
    ("crypto", "aesgcm_generate_key", &["bit_length"]),
    ("crypto", "chacha20poly1305_generate_key", &[]),
    ("crypto", "constant_time_eq", &["a", "b"]),
    (
        "crypto",
        "aes256gcm_encrypt",
        &["key", "nonce", "data", "aad"],
    ),
    (
        "crypto",
        "aes256gcm_decrypt",
        &["key", "nonce", "data", "aad"],
    ),
    (
        "crypto",
        "chacha20poly1305_encrypt",
        &["key", "nonce", "data", "aad"],
    ),
    (
        "crypto",
        "chacha20poly1305_decrypt",
        &["key", "nonce", "data", "aad"],
    ),
    // Streaming HMAC (#766); the handle parameter `h` is the opaque context
    // `hmac_new` returns (#1942). Rows added so the context argument can be bound
    // by keyword and a misspelled keyword is rejected (D-0213), and so a forged
    // value passed by keyword still reorders into the handle slot and is
    // type-checked against the opaque handle type.
    ("crypto", "hmac_new", &["hash_name", "key"]),
    ("crypto", "hmac_update", &["h", "data"]),
    ("crypto", "hmac_hexdigest", &["h"]),
    ("crypto", "hmac_digest", &["h"]),
    // ---- the `hmac` module (#1947): Python-parity surface. `hmac.new(key,
    // msg=None, digestmod)` keeps Python's argument order; `msg` is an interior
    // optional (SeamDefault::Str("") below) so `hmac.new(key, digestmod="...")`
    // binds with an empty initial message. `digestmod` has no default — an
    // omitted digestmod is rejected by the checker (Python requires it). The
    // handle methods are the `Hmac` pseudo-type rows (like `Hash`). ----
    ("hmac", "new", &["key", "msg", "digestmod"]),
    ("hmac", "digest", &["key", "msg", "digest"]),
    ("hmac", "compare_digest", &["a", "b"]),
    ("Hmac", "update", &["data"]),
    // ---- the `secrets` module (#1948): Python names. `token_*` take an
    // optional `nbytes` (SeamDefault::None → the 32-byte default); `randbelow`'s
    // parameter is Python's `exclusive_upper_bound`; `randbits` takes `k`. ----
    ("secrets", "token_bytes", &["nbytes"]),
    ("secrets", "token_hex", &["nbytes"]),
    ("secrets", "token_urlsafe", &["nbytes"]),
    ("secrets", "randbits", &["k"]),
    ("secrets", "randbelow", &["exclusive_upper_bound"]),
    ("secrets", "choice", &["seq"]),
    // ---- crypto (#1941): keyword-binding rows for the remaining functions.
    // Every one previously kept the positional-only path, so a keyword name was
    // silently discarded and arguments bound by position — a swap of two
    // same-typed arguments (key/msg, pem/data/sig, the eight RSA CRT components)
    // was accepted without error. With a row the names bind, reorder, and an
    // unknown keyword is ZAP4023. Parameter names follow each function's own
    // arity-error message and the Python `hmac`/`secrets`/`cryptography` names:
    // `nbytes` (secrets), `exclusive_upper_bound` (secrets.randbelow). The
    // `hex`/`unhex`/`b64url_*` data/decode parameter is spelled `data` to match
    // the existing `hex.encode`/`hex.decode` rows (one consistent name across the
    // hex-codec surface).
    ("crypto", "hmac_sha256", &["key", "msg"]),
    ("crypto", "hmac_sha512", &["key", "msg"]),
    ("crypto", "hmac_sha256_raw", &["key", "msg"]),
    ("crypto", "random_bytes", &["nbytes"]),
    ("crypto", "token_hex", &["nbytes"]),
    ("crypto", "token_urlsafe", &["nbytes"]),
    ("crypto", "randbelow", &["exclusive_upper_bound"]),
    ("crypto", "choice", &["seq"]),
    ("crypto", "unhex", &["data"]),
    ("crypto", "b64url_encode", &["data"]),
    ("crypto", "b64url_decode", &["data"]),
    ("crypto", "key_info", &["pem"]),
    ("crypto", "rsa_sha1_sign", &["pem_key", "data"]),
    ("crypto", "rsa_sha256_sign", &["pem_key", "data"]),
    ("crypto", "rsa_sha384_sign", &["pem_key", "data"]),
    ("crypto", "rsa_sha512_sign", &["pem_key", "data"]),
    (
        "crypto",
        "rsa_pss_sha256_sign",
        &["pem_key", "data", "salt_length"],
    ),
    (
        "crypto",
        "rsa_pss_sha384_sign",
        &["pem_key", "data", "salt_length"],
    ),
    (
        "crypto",
        "rsa_pss_sha512_sign",
        &["pem_key", "data", "salt_length"],
    ),
    (
        "crypto",
        "rsa_sha256_verify",
        &["pem_pubkey", "data", "sig"],
    ),
    (
        "crypto",
        "rsa_sha384_verify",
        &["pem_pubkey", "data", "sig"],
    ),
    (
        "crypto",
        "rsa_sha512_verify",
        &["pem_pubkey", "data", "sig"],
    ),
    (
        "crypto",
        "rsa_pss_sha256_verify",
        &["pem_pubkey", "data", "sig"],
    ),
    (
        "crypto",
        "rsa_pss_sha384_verify",
        &["pem_pubkey", "data", "sig"],
    ),
    (
        "crypto",
        "rsa_pss_sha512_verify",
        &["pem_pubkey", "data", "sig"],
    ),
    ("crypto", "p256_sha256_sign", &["private_pem", "msg"]),
    ("crypto", "p384_sha384_sign", &["private_pem", "msg"]),
    ("crypto", "p521_sha512_sign", &["private_pem", "msg"]),
    ("crypto", "ed25519_sign", &["private_pem", "msg"]),
    (
        "crypto",
        "p256_sha256_verify",
        &["public_pem", "msg", "sig"],
    ),
    (
        "crypto",
        "p384_sha384_verify",
        &["public_pem", "msg", "sig"],
    ),
    (
        "crypto",
        "p521_sha512_verify",
        &["public_pem", "msg", "sig"],
    ),
    ("crypto", "ed25519_verify", &["public_pem", "msg", "sig"]),
    ("crypto", "rsa_public_key_pem", &["n", "e"]),
    ("crypto", "p256_public_key_pem", &["x", "y"]),
    ("crypto", "p384_public_key_pem", &["x", "y"]),
    ("crypto", "p521_public_key_pem", &["x", "y"]),
    ("crypto", "ed25519_public_key_pem", &["x"]),
    (
        "crypto",
        "rsa_private_key_pem",
        &["n", "e", "d", "p", "q", "dp", "dq", "qi"],
    ),
    ("crypto", "p256_private_key_pem", &["d"]),
    ("crypto", "ed25519_private_key_pem", &["d"]),
    // ---- asymmetric key management (#1951) ----
    ("crypto", "rsa_generate", &["bits"]),
    ("crypto", "ec_generate", &["curve"]),
    ("crypto", "ed25519_generate", &[]),
    ("crypto", "ed448_generate", &[]),
    ("crypto", "public_key_pem", &["private_pem"]),
    ("crypto", "load_pem_private_key", &["data", "password"]),
    ("crypto", "load_der_private_key", &["data", "password"]),
    ("crypto", "load_der_public_key", &["data"]),
    (
        "crypto",
        "encrypt_pem_private_key",
        &["private_pem", "password"],
    ),
    ("crypto", "rsa_public_numbers", &["pem"]),
    ("crypto", "rsa_private_numbers", &["pem"]),
    ("crypto", "ec_public_numbers", &["pem"]),
    ("crypto", "ec_private_value", &["pem"]),
    ("crypto", "ed_public_bytes", &["pem"]),
    ("crypto", "ed_private_bytes", &["pem"]),
    ("crypto", "p384_private_key_pem", &["d"]),
    ("crypto", "p521_private_key_pem", &["d"]),
    ("crypto", "rsa_sha1_verify", &["pem_pubkey", "data", "sig"]),
    // ---- signature interop (#1952) ----
    ("crypto", "rsa_sha224_sign", &["pem_key", "data"]),
    (
        "crypto",
        "rsa_sha224_verify",
        &["pem_pubkey", "data", "sig"],
    ),
    (
        "crypto",
        "rsa_pss_sha224_sign",
        &["pem_key", "data", "salt_length"],
    ),
    (
        "crypto",
        "rsa_pss_sha224_verify",
        &["pem_pubkey", "data", "sig"],
    ),
    ("crypto", "secp256k1_public_key_pem", &["x", "y"]),
    ("crypto", "secp256k1_private_key_pem", &["d"]),
    ("crypto", "secp256k1_sha256_sign", &["private_pem", "msg"]),
    (
        "crypto",
        "secp256k1_sha256_verify",
        &["public_pem", "msg", "sig"],
    ),
    ("crypto", "ed448_sign", &["private_pem", "msg"]),
    ("crypto", "ed448_verify", &["public_pem", "msg", "sig"]),
    ("crypto", "ed448_public_key_pem", &["x"]),
    ("crypto", "ed448_private_key_pem", &["d"]),
    ("crypto", "ecdsa_rs_to_der", &["sig", "curve"]),
    ("crypto", "ecdsa_der_to_rs", &["sig", "curve"]),
    // ---- os (ticket #97): environment + filesystem path helpers ----
    // (getpid/getcwd take no args, so no row.) These keyword names are newly
    // introduced (the seam checker used positional arity only) — reviewable.
    ("os", "strerror", &["code"]),
    ("os", "getenv", &["key", "default"]),
    ("os", "putenv", &["key", "value"]),
    ("os", "unsetenv", &["key"]),
    ("os", "hasenv", &["name"]),
    ("os", "setenv", &["name", "value"]),
    ("os", "chdir", &["path"]),
    ("os", "mkdir", &["path", "mode"]),
    ("os", "makedirs", &["name", "mode", "exist_ok"]),
    ("os", "rename", &["src", "dst"]),
    ("os", "replace", &["src", "dst"]),
    ("os", "renames", &["old", "new"]),
    ("os", "removedirs", &["name"]),
    ("os", "unlink", &["path"]),
    ("os", "stat", &["path", "follow_symlinks"]),
    ("os", "lstat", &["path"]),
    ("os", "scandir", &["path"]),
    ("os", "walk", &["top", "topdown", "followlinks"]),
    ("os", "remove", &["path"]),
    ("os", "rmdir", &["path"]),
    ("os", "listdir", &["path"]),
    // os.path_join is variadic (#2028, posixpath.join): positional-only, so no
    // keyword row (extra positional args are not capped by the binder).
    ("os", "path_exists", &["path"]),
    ("os", "path_basename", &["path"]),
    ("os", "path_dirname", &["path"]),
    // Tuple-returning decomposition (#1030, D-0219).
    ("os", "path_split", &["path"]),
    ("os", "path_splitext", &["path"]),
    // filesystem gaps (#968, D-0211); environ/sep take no args, so no row.
    ("os", "path_isabs", &["path"]),
    ("os", "path_expanduser", &["path"]),
    ("os", "path_normpath", &["path"]),
    ("os", "path_abspath", &["path"]),
    ("os", "path_realpath", &["path", "strict"]),
    ("os", "path_relpath", &["path", "start"]),
    // os.path additions (#2029).
    ("os", "path_isdir", &["path"]),
    ("os", "path_isfile", &["path"]),
    ("os", "path_islink", &["path"]),
    ("os", "path_lexists", &["path"]),
    ("os", "path_getsize", &["path"]),
    ("os", "path_getmtime", &["path"]),
    ("os", "path_getatime", &["path"]),
    ("os", "path_getctime", &["path"]),
    ("os", "path_samefile", &["path1", "path2"]),
    ("os", "path_commonprefix", &["list"]),
    ("os", "path_commonpath", &["paths"]),
    ("os", "path_expandvars", &["path"]),
    ("os", "path_normcase", &["s"]),
    ("os", "path_splitdrive", &["path"]),
    ("os", "path_splitroot", &["path"]),
    // system queries (#1784): cpu_count/process_cpu_count/uname/urandom are
    // zero-arg or positional-only in CPython, so no row. get_terminal_size takes
    // a named optional `fd`.
    ("os", "get_terminal_size", &["fd"]),
    // file-descriptor operations (#1782): read/write/close/lseek/dup/dup2/fsync/
    // ftruncate/isatty/pread/pwrite are positional-only in CPython (os.read(fd,
    // n, /)), so no rows. os.open names its optional `mode`.
    ("os", "open", &["path", "flags", "mode"]),
    // ---- fs (ticket #97): file read/write + stat ----
    // (mkdtemp takes no args, so no row.)
    // #2433: read_file routes text through the shared io decode path — universal
    // newlines by default plus keyword-only encoding / errors / newline.
    (
        "fs",
        "read_file",
        &["path", "encoding", "errors", "newline"],
    ),
    ("fs", "write_file", &["path", "data"]),
    ("fs", "exists", &["path"]),
    ("fs", "is_dir", &["path"]),
    ("fs", "is_file", &["path"]),
    ("fs", "size", &["path"]),
    ("fs", "listdir", &["path"]),
    // filesystem gaps (#968, D-0211).
    ("fs", "stat", &["path", "follow_symlinks"]),
    ("fs", "lstat", &["path"]),
    ("fs", "mtime", &["path"]),
    ("fs", "rename", &["src", "dst"]),
    ("fs", "move", &["src", "dst"]),
    ("fs", "copy", &["src", "dst"]),
    // shutil copy variants (#2021): copyfile (contents only), copy2 (mode +
    // times), copymode / copystat (metadata only). All positional (src, dst).
    ("fs", "copyfile", &["src", "dst"]),
    ("fs", "copy2", &["src", "dst"]),
    ("fs", "copymode", &["src", "dst"]),
    ("fs", "copystat", &["src", "dst"]),
    ("fs", "makedirs", &["path", "mode", "exist_ok"]),
    // rmtree's `ignore_errors` is an optional trailing bool kwarg (#2023); it
    // carries a SeamDefault::Bool(false) below for a keyword-with-a-hole call.
    ("fs", "rmtree", &["path", "ignore_errors"]),
    ("fs", "read_bytes", &["path"]),
    ("fs", "write_bytes", &["path", "data"]),
    ("fs", "append", &["path", "data"]),
    // Line-oriented input (#969, D-0212): whole-file read split into lines.
    ("fs", "lines", &["path"]),
    ("fs", "open_reader", &["path"]),
    ("fs", "scandir", &["path"]),
    ("fs", "walk", &["root", "topdown", "followlinks"]),
    // copytree's three trailing bool kwargs (#2021), each with a
    // SeamDefault::Bool(false) below so an interior hole (e.g.
    // `fs.copytree(a, b, dirs_exist_ok=True)`) fills by name.
    (
        "fs",
        "copytree",
        &[
            "src",
            "dst",
            "symlinks",
            "ignore_dangling_symlinks",
            "dirs_exist_ok",
        ],
    ),
    // Path matching (#1033, D-0216; code-point rewrite #2025, glob #2027).
    ("fs", "fnmatch", &["name", "pattern"]),
    ("fs", "fnmatchcase", &["name", "pattern"]),
    ("fs", "filter", &["names", "pattern"]),
    ("fs", "translate", &["pattern"]),
    ("fs", "escape", &["pathname"]),
    // glob's argument order follows CPython glob.glob; root_dir / include_hidden
    // carry SeamDefaults below so a keyword-with-a-hole call binds.
    ("fs", "glob", &["pattern", "root_dir", "include_hidden"]),
    // Tempfile (#979, D-0239). `mkstemp`'s three args are all optional str
    // kwargs; `prefix`/`suffix` carry a `SeamDefault::Str` below so an interior
    // hole (e.g. `fs.mkstemp(dir=…)`) fills by name. `gettempdir` takes no args
    // (no row). `write_atomic`'s two args are required.
    ("fs", "mkstemp", &["prefix", "suffix", "dir"]),
    ("fs", "write_atomic", &["path", "data"]),
    // mkdtemp / temp_dir (#2035): same three optional str kwargs as mkstemp;
    // prefix/suffix carry a `SeamDefault::Str` below, dir is trailing (resolved
    // to the temp dir at runtime when absent).
    ("fs", "mkdtemp", &["prefix", "suffix", "dir"]),
    ("fs", "temp_dir", &["prefix", "suffix", "dir"]),
    // which (#2034): cmd is positional; `mode` (int) and `path` (str) are optional
    // kwargs. `mode` carries a `SeamDefault::Int` below so `fs.which(cmd,
    // path=…)` fills the interior hole; `path` is trailing. disk_usage has a
    // single `path` arg (a row so `fs.disk_usage(path=…)` is accepted).
    ("fs", "which", &["cmd", "mode", "path"]),
    ("fs", "disk_usage", &["path"]),
    // temp_file (#1077): four optional args (all recommended keyword). Each of
    // prefix/suffix/dir/delete carries a `SeamDefault` below so an interior hole
    // (e.g. `fs.temp_file(delete=False)`) fills by name. `_unlink_quiet` is the
    // internal 1-arg close helper — positional, so no row.
    // #2434: a 5th `binary` selects the raw-bytes surface + makes the temp file
    // readable/seekable (binary read+write), matching NamedTemporaryFile.
    (
        "fs",
        "temp_file",
        &["prefix", "suffix", "dir", "delete", "binary"],
    ),
    // #2434: fs.temporary_file([binary]) -> File — unnamed auto-deleted temp file.
    ("fs", "temporary_file", &["binary"]),
    // ---- time (ticket #99): sleeps + Duration constructors/accessors ----
    // (monotonic/monotonic_ns/time/time_ns take no args, so no row.)
    ("time", "sleep", &["seconds"]),
    ("time", "sleep_ns", &["ns"]),
    ("time", "sleep_for", &["d"]),
    ("time", "after", &["d"]),
    ("time", "ticker", &["d"]),
    ("time", "format", &["d"]),
    ("time", "since", &["start"]),
    ("time", "seconds", &["n"]),
    ("time", "millis", &["n"]),
    ("time", "micros", &["n"]),
    ("time", "nanos", &["n"]),
    ("time", "to_seconds", &["d"]),
    ("time", "to_millis", &["d"]),
    ("time", "to_micros", &["d"]),
    // ---- process (ticket #97) ----
    // `cmd` is the positional argv (list[str]); every other option is a keyword
    // mirroring Python `subprocess.run(..., env=, cwd=, timeout=, input=,
    // capture_output=)` (#976, D-0237). `check_run` (Python `check=True`) and the
    // explicit shell form `run_shell` (whose `cmd` is a `str`) share the option
    // set. Interior holes fill from SEAM_METHOD_DEFAULTS; `merge_stderr` is the
    // only trailing-optional with no default row (left absent when omitted).
    (
        "process",
        "run",
        &[
            "cmd",
            "env",
            "cwd",
            "timeout",
            "input",
            "capture_output",
            "merge_stderr",
        ],
    ),
    (
        "process",
        "check_run",
        &[
            "cmd",
            "env",
            "cwd",
            "timeout",
            "input",
            "capture_output",
            "merge_stderr",
        ],
    ),
    (
        "process",
        "run_shell",
        &[
            "cmd",
            "env",
            "cwd",
            "timeout",
            "input",
            "capture_output",
            "merge_stderr",
        ],
    ),
    // ---- sys (ticket #97): the single-argument verbs (argv/platform/*_fd/
    // cpu_source/cpu_sve_vl take no args, so no row) ----
    // The status is trailing optional (omitted or None defaults to zero).
    ("sys", "exit", &["code"]),
    ("sys", "cpu_has", &["name"]),
    // Standard-stream write (#1035, D-0217); stdin/stdout/stderr take no args.
    ("sys", "write", &["stream", "data"]),
    ("sys", "flush", &["stream"]),
    // Hidden line input (#1684): sys.getpass([prompt]) -> str. The single prompt
    // is a trailing optional (default "Password: ", filled by the lowerer when
    // omitted), rowed for a uniform keyword-capable surface (`sys.getpass(prompt=...)`).
    ("sys", "getpass", &["prompt"]),
    // ---- url (ticket #335): percent-encoding + query builders ----
    ("url", "quote", &["s", "safe"]),
    ("url", "quote_path", &["s"]),
    ("url", "quote_plus", &["s", "safe"]),
    ("url", "unquote_to_bytes", &["s"]),
    // `unquote`/`unquote_plus` take an optional trailing `errors` ("strict" |
    // "replace", default "replace") controlling UTF-8 handling of the decoded
    // octets (#1242). It is a trailing optional — omitting it (the common case)
    // binds nothing and keeps the one-arg default (replace) decode. Recommended
    // to be keyword-only pending maintainer review (Python `unquote(string,
    // encoding, errors)` style); the seam registry has no keyword-only marker
    // yet, so it is positional-or-keyword for now.
    ("url", "unquote", &["s", "errors"]),
    ("url", "unquote_plus", &["s", "errors"]),
    ("url", "encode_query", &["d", "plus", "safe"]),
    ("url", "canonical_query", &["d"]),
    // url parse / build (#970, D-0209). `join` is the one that materially
    // benefits from keywords — two same-typed `str` args, so `url.join(base=...,
    // ref=...)` reads clearly and guards against an accidental swap; the rest
    // are single-argument and rowed only for a uniform keyword-capable surface.
    ("url", "split", &["s", "scheme", "allow_fragments"]),
    ("url", "build", &["parts"]),
    (
        "url",
        "parse_query",
        &[
            "q",
            "keep_blank_values",
            "strict_parsing",
            "max_num_fields",
            "separator",
            "errors",
        ],
    ),
    (
        "url",
        "parse_query_first",
        &[
            "q",
            "keep_blank_values",
            "strict_parsing",
            "max_num_fields",
            "separator",
            "errors",
        ],
    ),
    (
        "url",
        "parse_qsl",
        &[
            "q",
            "keep_blank_values",
            "strict_parsing",
            "max_num_fields",
            "separator",
            "errors",
        ],
    ),
    ("url", "encode_query_multi", &["d"]),
    ("url", "join", &["base", "ref", "allow_fragments"]),
    ("url", "defrag", &["s"]),
    ("url", "parse", &["s", "scheme", "allow_fragments"]),
    ("url", "unparse", &["parts"]),
    // ---- uuid (ticket #975, D-0232/D-0233; Python-parity #1958) ----
    // uuid4/uuid7/nil/max/namespace_*/getnode take no args, so no row. `nanoid`
    // stays positional (its 0/1/2-arg forms bind different parameters, which the
    // positional binder cannot express). `uuid3`/`uuid5` use CPython's keyword
    // names `namespace`/`name`. The time-based generators and the constructors
    // mirror CPython's keyword surface; their omittable interior parameters carry
    // an `Omitted` default (see SEAM_METHOD_DEFAULTS) so a later keyword binds.
    // CPython's `UUID(bytes=...)` keyword collides with the `bytes` type keyword,
    // so the byte sources are `from_bytes`/`from_bytes_le`/`from_int`/
    // `from_fields` (see the module docs for the recorded decision).
    ("uuid", "uuid3", &["namespace", "name"]),
    ("uuid", "uuid5", &["namespace", "name"]),
    ("uuid", "uuid1", &["node", "clock_seq"]),
    ("uuid", "uuid6", &["node", "clock_seq"]),
    ("uuid", "uuid8", &["a", "b", "c"]),
    ("uuid", "parse", &["s"]),
    ("uuid", "UUID", &["hex", "version"]),
    ("uuid", "from_bytes", &["data", "version"]),
    ("uuid", "from_bytes_le", &["bytes_le", "version"]),
    ("uuid", "from_int", &["value", "version"]),
    (
        "uuid",
        "from_fields",
        &[
            "time_low",
            "time_mid",
            "time_hi_version",
            "clock_seq_hi_variant",
            "clock_seq_low",
            "node",
            "version",
        ],
    ),
    // ---- io (ticket #97): raw fd I/O ----
    // #1793: `mode` is optional (defaults to "r", padded in the lowering).
    ("io", "open", &["path", "mode"]),
    // #1792: raw-descriptor positioning (the io spelling of os.lseek /
    // os.ftruncate). `whence` is optional (io.SEEK_SET, padded in the lowering).
    ("io", "seek", &["fd", "offset", "whence"]),
    ("io", "tell", &["fd"]),
    ("io", "truncate", &["fd", "size"]),
    ("io", "read", &["fd", "n"]),
    ("io", "write", &["fd", "data"]),
    ("io", "close_fd", &["fd"]),
    // Terminal detection (#1685): io.isatty(fd) -> bool. Single fd, rowed for a
    // uniform keyword-capable surface (`io.isatty(fd=...)`).
    ("io", "isatty", &["fd"]),
    // Buffered line-oriented input (#969, D-0212). `readn` materially benefits
    // from keywords (`io.readn(reader=r, n=8)`); the single-argument reader
    // verbs are rowed only for a uniform keyword-capable surface. The reader
    // handle parameter is named `reader`. (`input` is a global builtin, not a
    // seam function, so it has no row — like `print`.)
    ("io", "reader", &["fd"]),
    ("io", "readline", &["reader"]),
    ("io", "readall", &["reader"]),
    ("io", "readn", &["reader", "n"]),
    ("io", "lines", &["reader"]),
    // #1071, D-0240: io.writer(fd) -> Writer. The flat `_writer_*` delegates are
    // internal (called only by the prelude `Writer`), so — like the threading
    // `_*` delegates — they get no row and stay positional.
    ("io", "writer", &["fd"]),
    // #1809: in-memory streams, CPython's io.StringIO(initial_value="",
    // newline="\n") and io.BytesIO(initial_bytes=b""). Trailing optionals are
    // padded in the lowering; StringIO's interior `initial_value` has a default
    // below so `io.StringIO(newline=None)` binds.
    ("io", "StringIO", &["initial_value", "newline"]),
    ("io", "BytesIO", &["initial_bytes"]),
    // ---- signal (ticket #77): subscribe to a Signal ----
    ("signal", "notify", &["sig"]),
    // ---- math (ticket #98): scalar transcendentals + 2/3-arg forms ----
    // The 1-arg funcs each take `x` (a scalar, or element-wise over an array —
    // same arity/param, so one row covers both). gc/runtime take no args.
    ("math", "sqrt", &["x"]),
    ("math", "exp", &["x"]),
    // log(x) or log(x, base) (#1775): `base` is an optional trailing argument
    // (Python's is positional-only; the keyword is a Zap convenience, as for the
    // other rows).
    ("math", "log", &["x", "base"]),
    ("math", "log2", &["x"]),
    ("math", "log10", &["x"]),
    ("math", "sin", &["x"]),
    ("math", "cos", &["x"]),
    ("math", "tan", &["x"]),
    ("math", "asin", &["x"]),
    ("math", "acos", &["x"]),
    ("math", "atan", &["x"]),
    ("math", "floor", &["x"]),
    ("math", "ceil", &["x"]),
    ("math", "round", &["x"]),
    ("math", "trunc", &["x"]),
    ("math", "fabs", &["x"]),
    ("math", "isnan", &["x"]),
    ("math", "isinf", &["x"]),
    ("math", "pow", &["x", "y"]),
    ("math", "atan2", &["y", "x"]), // Python order: atan2(y, x)
    ("math", "fmod", &["x", "y"]),
    ("math", "fma", &["x", "y", "z"]),
    // `hypot(*coordinates)`, `gcd(*integers)`, `lcm(*integers)` are variadic and
    // positional-only (CPython), so they have NO seam row — a row would mis-
    // describe the signature and admit keyword calls the sema facet rejects.
    // ---- math (#973, D-0234): everyday scalar additions ----
    // Unary f64 -> f64 (angles, hyperbolics, accurate variants, special funcs).
    ("math", "degrees", &["x"]),
    ("math", "radians", &["x"]),
    ("math", "sinh", &["x"]),
    ("math", "cosh", &["x"]),
    ("math", "tanh", &["x"]),
    ("math", "asinh", &["x"]),
    ("math", "acosh", &["x"]),
    ("math", "atanh", &["x"]),
    ("math", "expm1", &["x"]),
    ("math", "log1p", &["x"]),
    ("math", "exp2", &["x"]),
    ("math", "cbrt", &["x"]),
    ("math", "gamma", &["x"]),
    ("math", "lgamma", &["x"]),
    ("math", "erf", &["x"]),
    ("math", "erfc", &["x"]),
    ("math", "isfinite", &["x"]),
    ("math", "modf", &["x"]),
    ("math", "frexp", &["x"]),
    // ---- math (#1775): new unary / classify / sign surface ----
    ("math", "ulp", &["x"]),
    ("math", "isnormal", &["x"]),
    ("math", "issubnormal", &["x"]),
    ("math", "signbit", &["x"]),
    // Binary / compose forms.
    ("math", "copysign", &["x", "y"]),
    // nextafter(x, y) or nextafter(x, y, steps) (#1775): `steps` optional trailing.
    ("math", "nextafter", &["x", "y", "steps"]),
    ("math", "remainder", &["x", "y"]),
    ("math", "fmax", &["x", "y"]),
    ("math", "fmin", &["x", "y"]),
    ("math", "ldexp", &["x", "i"]),
    // isclose(a, b, rel_tol=1e-9, abs_tol=0.0): the tolerances are optional
    // keyword args with defaults (see `SEAM_METHOD_DEFAULTS`).
    ("math", "isclose", &["a", "b", "rel_tol", "abs_tol"]),
    // Integer math (int -> int). `gcd`/`lcm` are variadic + positional-only
    // (no row, see the note above). `perm`'s `k` is an optional trailing arg.
    ("math", "factorial", &["n"]),
    ("math", "comb", &["n", "k"]),
    ("math", "perm", &["n", "k"]),
    ("math", "isqrt", &["n"]),
    // List reductions. prod(iterable, start=1): `start` is a keyword-only
    // trailing argument (filled in lowering).
    ("math", "prod", &["xs", "start"]),
    ("math", "fsum", &["xs"]),
    ("math", "dist", &["p", "q"]),
    ("math", "sumprod", &["p", "q"]),
    // ---- statistics (#980, D-0243): descriptive stats over a scalar list ----
    // Means + order statistics take one list; the iterable arg is named `data`.
    ("statistics", "mean", &["data"]),
    // `fmean` / `harmonic_mean` take an optional trailing `weights` list (#1828).
    ("statistics", "fmean", &["data", "weights"]),
    ("statistics", "geometric_mean", &["data"]),
    ("statistics", "harmonic_mean", &["data", "weights"]),
    ("statistics", "median", &["data"]),
    // `median_grouped(data, interval=1.0)` (#1828); `interval` is trailing.
    ("statistics", "median_grouped", &["data", "interval"]),
    ("statistics", "median_low", &["data"]),
    ("statistics", "median_high", &["data"]),
    ("statistics", "mode", &["data"]),
    ("statistics", "multimode", &["data"]),
    // Spread with an optional trailing centre (`xbar`/`mu`), left absent when
    // omitted (filled in lowering) — no interior hole, so no default row.
    ("statistics", "variance", &["data", "xbar"]),
    ("statistics", "pvariance", &["data", "mu"]),
    ("statistics", "stdev", &["data", "xbar"]),
    ("statistics", "pstdev", &["data", "mu"]),
    // quantiles(data, n=4, method='exclusive'): `n` sits before the trailing
    // `method`, so it carries a SeamDefault::Int(4) below for `quantiles(data,
    // method='inclusive')`. `method` is trailing (defaulted in lowering).
    ("statistics", "quantiles", &["data", "n", "method"]),
    // Two-list relationships; `proportional` is a trailing optional.
    ("statistics", "covariance", &["x", "y"]),
    // `correlation(x, y, *, method='linear')` (#1828); `method` is trailing.
    ("statistics", "correlation", &["x", "y", "method"]),
    (
        "statistics",
        "linear_regression",
        &["x", "y", "proportional"],
    ),
    // NormalDist / kde / kde_random (#1829/#1830). `mu` carries a SeamDefault
    // below (it precedes `sigma`); `kernel` carries one in `kde`/`kde_random`
    // (it precedes `cumulative`/`seed`). The other optionals are trailing and
    // filled in lowering.
    ("statistics", "NormalDist", &["mu", "sigma"]),
    ("statistics", "kde", &["data", "h", "kernel", "cumulative"]),
    ("statistics", "kde_random", &["data", "h", "kernel", "seed"]),
    // ---- Decimal constructors (#981, #1856) ----
    // Omitting value constructs zero. Both names bind keywords; the
    // Decimal.from_float associated spelling uses this same seam.
    // Instance method keywords come from the declared prelude signatures.
    ("decimal", "Decimal", &["value"]),
    ("decimal", "from_float", &["f"]),
    // ---- fractions (#982): exact rational Fraction constructor ----
    // `Fraction(numerator, denominator)` — `denominator` is the trailing
    // optional (omitted for the single-argument `Fraction(int)` / `Fraction(str)`
    // forms), so `fractions.Fraction(numerator=3, denominator=4)` and
    // `fractions.Fraction(numerator="3/4")` both bind by name. All `Fraction`
    // arithmetic / `limit_denominator` / `to_float` / comparison surface is
    // prelude-struct methods (kwargs via method_param_info, I#481), not seam
    // functions, so they carry no rows here.
    ("fractions", "Fraction", &["numerator", "denominator"]),
    ("fractions", "from_float", &["f"]),
    ("fractions", "from_decimal", &["dec"]),
    // ---- net (ticket #104): plaintext TCP over opaque socket handles ----
    // The two bounded dials use `deadline_ns` for the absolute monotonic-ns
    // budget (#1158, settling the name #559/#1138 reserved).
    (
        "net",
        "listen",
        &["host", "port", "backlog", "reuse_port", "dualstack"],
    ),
    (
        "net",
        "connect",
        &["host", "port", "timeout_ms", "source_host", "source_port"],
    ),
    ("net", "connect_ip_deadline", &["ip", "port", "deadline_ns"]),
    ("net", "connect_deadline", &["host", "port", "deadline_ns"]),
    ("net", "accept", &["listener"]),
    ("net", "recv", &["conn", "n", "peek"]),
    ("net", "send", &["conn", "data"]),
    ("net", "reader", &["conn"]),
    ("net", "readline", &["r"]),
    ("net", "read_exact", &["r", "n"]),
    ("net", "port", &["listener"]),
    ("net", "getpeername", &["sock"]),
    ("net", "getsockname", &["sock"]),
    ("net", "set_deadline_ns", &["conn", "ns"]),
    ("net", "set_timeout", &["sock", "ms"]),
    ("net", "get_timeout", &["sock"]),
    ("net", "set_read_timeout", &["conn", "ms"]),
    ("net", "set_read_deadline", &["conn", "ms"]),
    ("net", "close_conn", &["conn"]),
    ("net", "close_listener", &["listener"]),
    ("net", "shutdown", &["sock", "how"]),
    // UDP datagram sockets (#991, epic #985). The 0-arg constructors
    // (udp_socket / udp_socket6) carry no params, so they need no kwargs row.
    ("net", "udp_bind", &["sock", "host", "port"]),
    ("net", "udp_connect", &["sock", "host", "port"]),
    ("net", "sendto", &["sock", "data", "host", "port"]),
    ("net", "recvfrom", &["sock", "n"]),
    // DNS resolution surface (#992, epic #985).
    ("net", "lookup_host", &["name"]),
    ("net", "lookup_ipv4", &["name"]),
    ("net", "lookup_ipv6", &["name"]),
    ("net", "lookup_addr", &["ip"]),
    // resolver & host helpers (#1995)
    ("net", "getaddrinfo", &["host", "port"]),
    ("net", "getnameinfo", &["ip", "port"]),
    ("net", "getservbyname", &["name"]),
    ("net", "getservbyport", &["port"]),
    // IP presentation <-> wire conversion (#1261). `family` is the selector, the
    // canonical keyword-bindable param.
    ("net", "inet_pton", &["family", "text"]),
    ("net", "inet_ntop", &["family", "packed"]),
    // Unix domain sockets (#993, epic #985). The 0-arg unixgram_socket carries
    // no params, so it needs no kwargs row.
    ("net", "listen_unix", &["path"]),
    ("net", "connect_unix", &["path"]),
    ("net", "unixgram_bind", &["sock", "path"]),
    ("net", "sendto_unix", &["sock", "data", "path"]),
    ("net", "recvfrom_unix", &["sock", "n"]),
    ("net", "peer_cred", &["sock"]),
    // Descriptors: socketpair / fileno / adopt-from-fd / fd passing (#1996).
    ("net", "socketpair", &[]),
    ("net", "fileno", &["sock"]),
    ("net", "socket_from_fd", &["fd"]),
    ("net", "listener_from_fd", &["fd"]),
    ("net", "send_fds", &["sock", "data", "fds"]),
    ("net", "recv_fds", &["sock", "bufsize", "maxfds"]),
    // Zero-copy / buffer I/O: recv_into / recvfrom_into / sendfile (#2395).
    ("net", "recv_into", &["conn", "buf", "nbytes"]),
    ("net", "recvfrom_into", &["sock", "buf"]),
    ("net", "sendfile", &["conn", "path"]),
    // Socket options (#994, epic #985).
    ("net", "set_reuseaddr", &["sock", "on"]),
    ("net", "set_reuseport", &["sock", "on"]),
    ("net", "set_nodelay", &["sock", "on"]),
    ("net", "set_keepalive", &["sock", "on"]),
    ("net", "set_recv_buffer", &["sock", "nbytes"]),
    ("net", "set_send_buffer", &["sock", "nbytes"]),
    ("net", "get_nodelay", &["sock"]),
    ("net", "get_keepalive", &["sock"]),
    ("net", "get_recv_buffer", &["sock"]),
    ("net", "get_send_buffer", &["sock"]),
    // more socket options (#1993)
    ("net", "set_broadcast", &["sock", "on"]),
    ("net", "get_broadcast", &["sock"]),
    ("net", "set_linger", &["sock", "seconds"]),
    ("net", "get_linger", &["sock"]),
    ("net", "set_v6only", &["sock", "on"]),
    ("net", "get_v6only", &["sock"]),
    ("net", "set_ttl", &["sock", "hops"]),
    ("net", "get_ttl", &["sock"]),
    ("net", "get_reuseaddr", &["sock"]),
    ("net", "get_reuseport", &["sock"]),
    // TCP keepalive interval tuning (#1141, follow-up to #994).
    ("net", "set_keepalive_idle", &["sock", "seconds"]),
    ("net", "set_keepalive_interval", &["sock", "seconds"]),
    ("net", "set_keepalive_count", &["sock", "count"]),
    ("net", "get_keepalive_idle", &["sock"]),
    ("net", "get_keepalive_interval", &["sock"]),
    ("net", "get_keepalive_count", &["sock"]),
    // UDP multicast (#1142, follow-up to #991/#994).
    ("net", "join_multicast", &["sock", "group", "iface"]),
    ("net", "leave_multicast", &["sock", "group"]),
    ("net", "set_multicast_ttl", &["sock", "hops"]),
    ("net", "set_multicast_loopback", &["sock", "on"]),
    ("net", "set_multicast_if", &["sock", "iface"]),
    ("net", "get_multicast_ttl", &["sock"]),
    ("net", "get_multicast_loopback", &["sock"]),
    // ---- linalg (tickets #926-#928): LAPACK-backed linear algebra (NumPy names) ----
    ("linalg", "solve", &["a", "b"]),
    ("linalg", "inv", &["a"]),
    ("linalg", "det", &["a"]),
    // Decomposition options (#2144): cholesky upper; svd full_matrices/compute_uv/
    // hermitian; eigh/eigvalsh UPLO.
    ("linalg", "cholesky", &["a", "upper"]),
    ("linalg", "qr", &["a"]),
    (
        "linalg",
        "svd",
        &["a", "full_matrices", "compute_uv", "hermitian"],
    ),
    ("linalg", "eigvals", &["a"]),
    ("linalg", "eig", &["a"]),
    ("linalg", "eigh", &["a", "UPLO"]),
    ("linalg", "eigvalsh", &["a", "UPLO"]),
    ("linalg", "lstsq", &["a", "b", "rcond"]),
    ("linalg", "pinv", &["a", "rcond", "rtol", "hermitian"]),
    // #2148: slogdet / svdvals / matrix_rank / cond / trace / diagonal.
    ("linalg", "slogdet", &["a"]),
    ("linalg", "svdvals", &["x"]),
    ("linalg", "matrix_rank", &["A", "tol", "hermitian", "rtol"]),
    ("linalg", "cond", &["x", "p"]),
    ("linalg", "trace", &["x", "offset"]),
    ("linalg", "diagonal", &["x", "offset"]),
    // #2150 products / tensor ops (NumPy names). `einsum` is variadic and stays
    // positional (no row).
    ("linalg", "matmul", &["x1", "x2"]),
    ("linalg", "outer", &["x1", "x2"]),
    ("linalg", "cross", &["x1", "x2", "axis"]),
    ("linalg", "kron", &["a", "b"]),
    ("linalg", "vdot", &["a", "b"]),
    ("linalg", "inner", &["a", "b"]),
    ("linalg", "vecdot", &["x1", "x2", "axis"]),
    ("linalg", "tensordot", &["a", "b", "axes"]),
    ("linalg", "multi_dot", &["arrays"]),
    ("linalg", "matrix_transpose", &["x"]),
    ("linalg", "tensorsolve", &["a", "b"]),
    ("linalg", "tensorinv", &["a", "ind"]),
    ("linalg", "matrix_power", &["a", "n"]),
    // norm(x, ord, axis, keepdims); vector_norm(x, axis, keepdims, ord);
    // matrix_norm(x, ord, keepdims) (#2146).
    ("linalg", "norm", &["x", "ord", "axis", "keepdims"]),
    ("linalg", "vector_norm", &["x", "axis", "keepdims", "ord"]),
    ("linalg", "matrix_norm", &["x", "ord", "keepdims"]),
    // ---- tls (tickets #147/#488/#560): client/server TLS; ctx/capath/keyfile ----
    // optional trailing (Python `ssl` names; host/port/conn/n/data as in `net`).
    // #2010: `connect` gains an optional `timeout=` (ms, 0 = none) bounding the
    // TCP connect + TLS handshake; `ctx` stays an optional interior positional
    // (SeamDefault::None below) so `connect(host, port, timeout=5000)` binds with
    // no context.
    ("tls", "connect", &["host", "port", "ctx", "timeout"]),
    ("tls", "connect_insecure", &["host", "port"]),
    // Context constructors + trust loaders (#2022/#2024): `purpose` selects the
    // client/server role; the CA sources and the key `password` are optional.
    (
        "tls",
        "create_default_context",
        &["purpose", "cafile", "capath", "cadata"],
    ),
    ("tls", "SSLContext", &["purpose"]),
    (
        "tls",
        "load_verify_locations",
        &["ctx", "cafile", "capath", "cadata"],
    ),
    (
        "tls",
        "load_cert_chain",
        &["ctx", "certfile", "keyfile", "password"],
    ),
    ("tls", "listen", &["host", "port", "cert_path", "key_path"]),
    // #2020 context-configuration setters/getters.
    ("tls", "set_minimum_version", &["ctx", "version"]),
    ("tls", "set_maximum_version", &["ctx", "version"]),
    ("tls", "set_ciphers", &["ctx", "ciphers"]),
    ("tls", "set_ciphersuites", &["ctx", "ciphersuites"]),
    ("tls", "get_ciphers", &["ctx"]),
    ("tls", "set_alpn_protocols", &["ctx", "protocols"]),
    ("tls", "set_check_hostname", &["ctx", "check"]),
    ("tls", "set_verify_mode", &["ctx", "mode"]),
    ("tls", "get_verify_mode", &["ctx"]),
    ("tls", "set_verify_flags", &["ctx", "flags"]),
    ("tls", "set_options", &["ctx", "options"]),
    ("tls", "set_session_reuse", &["ctx", "on"]),
    ("tls", "selected_alpn_protocol", &["conn"]),
    // #2019 peer / connection inspection (all take a tls.Conn) + module helpers.
    ("tls", "getpeercert", &["conn"]),
    ("tls", "getpeercert_der", &["conn"]),
    ("tls", "version", &["conn"]),
    ("tls", "cipher", &["conn"]),
    ("tls", "session_reused", &["conn"]),
    ("tls", "server_hostname", &["conn"]),
    ("tls", "get_verified_chain", &["conn"]),
    (
        "tls",
        "get_server_certificate",
        &["host", "port", "timeout"],
    ),
    ("tls", "DER_cert_to_PEM_cert", &["der"]),
    ("tls", "PEM_cert_to_DER_cert", &["pem"]),
    ("tls", "cert_time_to_seconds", &["s"]),
    // #2026 connection upgrade.
    (
        "tls",
        "wrap_socket",
        &["sock", "server_hostname", "ctx", "server_side", "timeout"],
    ),
    ("tls", "unwrap", &["conn"]),
    // #2026 wrap_bio / SSLObject (TLS over a memory transport).
    ("tls", "membio", &[]),
    ("tls", "membio_write", &["bio", "data"]),
    ("tls", "membio_read", &["bio", "n"]),
    ("tls", "membio_pending", &["bio"]),
    ("tls", "membio_write_eof", &["bio"]),
    (
        "tls",
        "wrap_bio",
        &[
            "incoming",
            "outgoing",
            "server_side",
            "server_hostname",
            "ctx",
        ],
    ),
    ("tls", "obj_do_handshake", &["o"]),
    ("tls", "obj_read", &["o", "n"]),
    ("tls", "obj_write", &["o", "data"]),
    ("tls", "obj_unwrap", &["o"]),
    // #2022 default trust + introspection.
    ("tls", "set_default_verify_paths", &["ctx"]),
    ("tls", "load_default_certs", &["ctx"]),
    ("tls", "get_ca_certs", &["ctx"]),
    ("tls", "cert_store_stats", &["ctx"]),
    // #2024 per-name SNI certificate table.
    (
        "tls",
        "set_sni_cert",
        &["ctx", "servername", "certfile", "keyfile"],
    ),
    // #2010: `accept` gains an optional `handshake_timeout=` (ms, 0 = a safe
    // default) bounding the deferred server handshake.
    ("tls", "accept", &["listener", "handshake_timeout"]),
    ("tls", "recv", &["conn", "n"]),
    ("tls", "send", &["conn", "data"]),
    // ---- argparse (ticket #101): global singleton parser; `default` trailing ----
    // Interior defaults let callers pass description or usage without prog.
    (
        "argparse",
        "ArgumentParser",
        &["prog", "description", "usage"],
    ),
    ("argparse", "set_prog", &["prog"]),
    ("argparse", "set_description", &["description"]),
    ("argparse", "add_flag", &["name"]),
    ("argparse", "add_positional", &["name"]),
    ("argparse", "add_option", &["name", "default"]),
    ("argparse", "add_int", &["name", "default"]),
    ("argparse", "parse", &["argv"]),
    ("argparse", "get", &["name"]),
    ("argparse", "get_int", &["name"]),
    ("argparse", "get_flag", &["name"]),
    // ---- xml (ticket #351): DOM parse / serialize / construct ----
    ("xml", "parse", &["s"]),
    ("xml", "fromstring", &["text"]),
    ("xml", "XML", &["text"]),
    ("xml", "fromstringlist", &["sequence"]),
    ("xml", "parse_file", &["source"]),
    ("xml", "load", &["source"]),
    (
        "xml",
        "write",
        &[
            "element",
            "file",
            "encoding",
            "method",
            "xml_declaration",
            "short_empty_elements",
            "default_namespace",
        ],
    ),
    ("xml", "XMLPullParser", &["events", "retain_tree"]),
    ("xml", "iterparse", &["source", "events", "retain_tree"]),
    (
        "xml",
        "dumps",
        &["e", "xml_declaration", "short_empty_elements", "method"],
    ),
    (
        "xml",
        "tostring",
        &[
            "element",
            "encoding",
            "method",
            "xml_declaration",
            "short_empty_elements",
            "default_namespace",
        ],
    ),
    (
        "xml",
        "tostringlist",
        &[
            "element",
            "encoding",
            "method",
            "xml_declaration",
            "short_empty_elements",
            "default_namespace",
        ],
    ),
    ("xml", "dump", &["elem"]),
    ("xml", "indent", &["tree", "space", "level"]),
    ("xml", "escape", &["data", "entities"]),
    ("xml", "unescape", &["data", "entities"]),
    ("xml", "quoteattr", &["data", "entities"]),
    ("xml", "comment", &["text"]),
    ("xml", "Comment", &["text"]),
    ("xml", "processing_instruction", &["target", "text"]),
    ("xml", "ProcessingInstruction", &["target", "text"]),
    ("xml", "PI", &["target", "text"]),
    ("xml", "element", &["name", "attrib"]),
    ("xml", "Element", &["name", "attrib"]),
    ("xml", "subelement", &["parent", "name", "attrib"]),
    ("xml", "SubElement", &["parent", "name", "attrib"]),
    ("xml", "iselement", &["element"]),
    // ---- concurrent (ticket #184): lock-free Counter; `start` optional ----
    ("concurrent", "Counter", &["start"]),
    ("threading", "Thread", &["target", "daemon", "name"]),
    ("threading", "Semaphore", &["value"]),
    ("threading", "BoundedSemaphore", &["value"]),
    ("threading", "Barrier", &["parties", "action", "timeout"]),
    ("threading", "Timer", &["interval", "function"]),
    ("threading", "_local_key", &["key"]),
    ("threading", "_local_clear", &["key"]),
    ("threading", "Condition", &["lock"]),
    ("threading", "_lock_locked", &["lock"]),
    ("threading", "_rlock_locked", &["lock"]),
    ("threading", "_rlock_timeout", &["lock", "timeout"]),
    ("threading", "_sem_release", &["semaphore", "n"]),
    (
        "threading",
        "_cond_acquire_timeout",
        &["condition", "timeout"],
    ),
    ("threading", "_cond_wait_timeout", &["condition", "timeout"]),
    ("threading", "_validate_timeout", &["timeout"]),
    ("threading", "_await_entry", &["thread"]),
    ("threading", "_enter", &["handle", "thread"]),
    ("threading", "_ident", &["thread"]),
    ("threading", "_native_id", &["thread"]),
    ("threading", "_daemon", &["thread"]),
    ("threading", "_set_daemon", &["thread", "daemon"]),
    ("threading", "_install_main", &["handle", "thread"]),
    // ---- bisect (ticket #102): binary search over a sorted list (Python names) ----
    ("bisect", "bisect_left", &["a", "x", "lo", "hi", "key"]),
    ("bisect", "bisect_right", &["a", "x", "lo", "hi", "key"]),
    ("bisect", "insort_left", &["a", "x", "lo", "hi", "key"]),
    ("bisect", "insort_right", &["a", "x", "lo", "hi", "key"]),
    ("bisect", "bisect", &["a", "x", "lo", "hi", "key"]),
    ("bisect", "insort", &["a", "x", "lo", "hi", "key"]),
    // ---- heap (ticket #978): top-K helpers (Python heapq.nlargest/nsmallest) ----
    // `n` and `iterable` are naturally positional (count then sequence, the
    // Python order); `key` is the trailing optional selector, usually passed as
    // `key=`. All three are keyword-capable (D-0213).
    ("heap", "nlargest", &["n", "iterable", "key"]),
    ("heap", "nsmallest", &["n", "iterable", "key"]),
    ("heap", "merge", &["key", "reverse"]),
];

/// A default value a seam parameter takes when it is an *interior* optional —
/// omitted while a later parameter is supplied (#986). Without a default, such a
/// hole is rejected (the #998 footgun guard); with one, the binder and its
/// lowering twin synthesize the value so the per-method facet, which reads
/// positionally, still finds every slot filled. Kept tiny and explicit (one
/// variant per shape actually needed) rather than a general expression default:
/// the only consumer today is `http`'s interior `headers` dict.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeamDefault {
    /// An absent value for an optional parameter.
    None,
    /// Absence when the API has no source-level value for the default.
    Omitted,
    /// An empty `dict` display (`{}`): the default for an omitted `headers` map,
    /// which the runtime treats as "no caller headers".
    EmptyDict,
    /// A `float` literal, carried as its raw source lexeme (e.g. `"1e-9"`) so it
    /// types + lowers exactly like the literal a caller would have written. The
    /// default for `math.isclose`'s interior `rel_tol` (#973, D-0234).
    Float(&'static str),
    /// An `int` literal, carried as its raw source lexeme (e.g. `"4"`) so it
    /// types + lowers exactly like the literal a caller would have written. The
    /// default for `statistics.quantiles`'s interior `n` (#980, D-0243).
    Int(&'static str),
    /// A `str` literal, carried as its raw (un-escaped) UTF-8 contents. Lowers
    /// exactly like a plain string literal a caller would have written. The
    /// default for `process.run`'s interior `cwd` / `input` (#976, D-0237).
    Str(&'static str),
    /// A `bool` literal (`True` / `False`). The default for `process.run`'s
    /// interior `capture_output` / `merge_stderr` (#976, D-0237).
    Bool(bool),
}

/// The stable semantic value of a `tls.<CONST>` policy constant (epic #2031,
/// #2020/#2022/#2024), or `None` if `name` is not one. These are flat module
/// `int64` constants (`tls.CERT_REQUIRED`, `tls.TLS1_3`, …) — Zap's own stable
/// values, translated to the OpenSSL constants by the runtime so the ABI never
/// depends on version-variable `SSL_OP_*` / `X509_V_FLAG_*` macros. Shared by the
/// `zapc_sema` constant facet (which needs only the type) and the `zapc_ir`
/// constant lowering (which needs the value) so the two cannot drift. See
/// `PYTHON_DIFFERENCES.md` for the divergence from Python's `ssl.TLSVersion` /
/// `ssl.Purpose` enum classes.
/// Integer value of a `crypto` module constant, or `None` if `name` is not one.
/// RSA-PSS salt-length selectors (#1952): the stable Zap-level codes mapped by
/// the runtime to the OpenSSL RSA_PSS_SALTLEN_* sentinels (DIGEST is the JOSE
/// signing default, so `PSS_SALT_DIGEST` is 0).
pub fn crypto_const_value(name: &str) -> Option<i64> {
    Some(match name {
        "PSS_SALT_DIGEST" => 0,
        "PSS_SALT_MAX" => 1,
        _ => return None,
    })
}

pub fn tls_const_value(name: &str) -> Option<i64> {
    Some(match name {
        // Peer-verification mode (Python ssl.CERT_* numeric values).
        "CERT_NONE" => 0,
        "CERT_OPTIONAL" => 1,
        "CERT_REQUIRED" => 2,
        // Protocol version floor/ceiling. These equal the TLS wire version numbers
        // (TLS1_VERSION = 0x0301 = 769, …) and pass straight to
        // SSL_CTX_set_min/max_proto_version, which take exactly these.
        "TLS1" => 769,
        "TLS1_1" => 770,
        "TLS1_2" => 771,
        "TLS1_3" => 772,
        // Context purpose = the client/server role (Python ssl.Purpose).
        "PURPOSE_SERVER_AUTH" => 0,
        "PURPOSE_CLIENT_AUTH" => 1,
        // verify_flags bits (-> X509_V_FLAG_* in C).
        "VERIFY_DEFAULT" => 0,
        "VERIFY_CRL_CHECK_LEAF" => 1,
        "VERIFY_CRL_CHECK_CHAIN" => 2,
        "VERIFY_X509_STRICT" => 4,
        // options bits (-> SSL_OP_* in C; OR-ed into the context).
        "OP_ALL" => 1,
        "OP_NO_COMPRESSION" => 2,
        "OP_CIPHER_SERVER_PREFERENCE" => 4,
        "OP_SINGLE_DH_USE" => 8,
        "OP_SINGLE_ECDH_USE" => 16,
        "OP_NO_TICKET" => 32,
        "OP_NO_RENEGOTIATION" => 64,
        _ => return None,
    })
}

// The parser cannot produce a name starting with '$'. Keep the omitted
// slot distinct from every source expression, including an explicit None.
const OMITTED_SEAM_ARGUMENT: &str = "$seam_omitted";

pub fn omitted_seam_expr(span: crate::span::Span) -> crate::ast::Expr {
    crate::ast::Expr::Name(OMITTED_SEAM_ARGUMENT.to_string(), span)
}

pub fn is_omitted_seam_expr(expr: &crate::ast::Expr) -> bool {
    matches!(expr, crate::ast::Expr::Name(name, _) if name == OMITTED_SEAM_ARGUMENT)
}

/// Parameters that carry a [`SeamDefault`], keyed by `(module, method,
/// parameter)`. A parameter absent from this table has no default: if it is an
/// interior hole the binder rejects the call as before. Only interior optionals
/// need an entry — a trailing optional is simply left absent when omitted.
pub const SEAM_METHOD_DEFAULTS: &[(&str, &str, &str, SeamDefault)] = &[
    ("json", "dump", "indent", SeamDefault::None),
    ("json", "dump", "separators", SeamDefault::None),
    ("json", "dump", "sort_keys", SeamDefault::Bool(false)),
    ("json", "raw_decode", "idx", SeamDefault::Int("0")),
    ("json", "dumps", "indent", SeamDefault::None),
    ("json", "dumps", "separators", SeamDefault::None),
    ("json", "dumps", "sort_keys", SeamDefault::Bool(false)),
    // #1809: io.StringIO(newline=...) without an initial value.
    ("io", "StringIO", "initial_value", SeamDefault::Str("")),
    ("fractions", "Fraction", "numerator", SeamDefault::Int("0")),
    // hmac.new(key, msg=None, digestmod) (#1947): `msg` is an interior optional,
    // so `hmac.new(key, digestmod="sha256")` fills it with an empty initial
    // message (equivalent to Python's msg=None — no bytes fed at construction).
    ("hmac", "new", "msg", SeamDefault::Str("")),
    // crypto.scrypt(..., dklen=64, maxmem=0) (#1949): `dklen` became an interior
    // optional when `maxmem` was appended, so `crypto.scrypt(pw, s, n, r, p,
    // maxmem=...)` fills `dklen` with its 64-byte default.
    ("crypto", "scrypt", "dklen", SeamDefault::Int("64")),
    // net (#2000): optional trailing keywords default when omitted so the
    // per-method checker always reads the full positional list. `recv`'s `peek`
    // (#1991) and `connect`'s `timeout_ms` (#1984).
    ("net", "recv", "peek", SeamDefault::Bool(false)),
    // #2395: recv_into's byte cap is optional (0 = fill the whole buffer).
    ("net", "recv_into", "nbytes", SeamDefault::Int("0")),
    ("net", "connect", "timeout_ms", SeamDefault::Int("0")),
    // connect source address (#1988): "" = OS-chosen source, 0 = ephemeral port.
    ("net", "connect", "source_host", SeamDefault::Str("")),
    ("net", "connect", "source_port", SeamDefault::Int("0")),
    // listen options (#1988).
    ("net", "listen", "backlog", SeamDefault::Int("128")),
    ("net", "listen", "reuse_port", SeamDefault::Bool(false)),
    ("net", "listen", "dualstack", SeamDefault::Bool(false)),
    // join_multicast interface (#1993): "" = default interface.
    ("net", "join_multicast", "iface", SeamDefault::Str("")),
    // tls (#2010): `ctx` is an optional INTERIOR positional for `connect` — it
    // must default when a caller supplies only `timeout=` (`connect(host, port,
    // timeout=5000)`), so the binder fills the hole with `None` (the lowering
    // reads an absent/None ctx as the no-context dial). `timeout` (ms, 0 = none)
    // bounds the connect + handshake; `handshake_timeout` (ms, 0 = safe default)
    // bounds the deferred server-side handshake.
    ("tls", "connect", "ctx", SeamDefault::None),
    ("tls", "connect", "timeout", SeamDefault::Int("0")),
    ("tls", "accept", "handshake_timeout", SeamDefault::Int("0")),
    // #2019: get_server_certificate's probe timeout (ms, 0 = none) is optional.
    (
        "tls",
        "get_server_certificate",
        "timeout",
        SeamDefault::Int("0"),
    ),
    // #2026: wrap_socket's optionals — no caller context / hostname / server
    // role / handshake timeout by default (a plain client upgrade).
    (
        "tls",
        "wrap_socket",
        "server_hostname",
        SeamDefault::Str(""),
    ),
    ("tls", "wrap_socket", "ctx", SeamDefault::None),
    (
        "tls",
        "wrap_socket",
        "server_side",
        SeamDefault::Bool(false),
    ),
    ("tls", "wrap_socket", "timeout", SeamDefault::Int("0")),
    // #2026: wrap_bio's optionals — client by default, no hostname, no context.
    ("tls", "wrap_bio", "server_side", SeamDefault::Bool(false)),
    ("tls", "wrap_bio", "server_hostname", SeamDefault::Str("")),
    ("tls", "wrap_bio", "ctx", SeamDefault::None),
    // Context constructors / loaders (#2022/#2024): every argument is optional, so
    // each carries a default — `purpose` defaults to PURPOSE_SERVER_AUTH (0, a
    // client), the CA sources and the key `password` to "". A default lets a
    // later keyword be supplied alone (e.g. create_default_context(cadata=...))
    // while the earlier holes fill in.
    (
        "tls",
        "create_default_context",
        "purpose",
        SeamDefault::Int("0"),
    ),
    (
        "tls",
        "create_default_context",
        "cafile",
        SeamDefault::Str(""),
    ),
    (
        "tls",
        "create_default_context",
        "capath",
        SeamDefault::Str(""),
    ),
    (
        "tls",
        "create_default_context",
        "cadata",
        SeamDefault::Str(""),
    ),
    ("tls", "SSLContext", "purpose", SeamDefault::Int("0")),
    (
        "tls",
        "load_verify_locations",
        "cafile",
        SeamDefault::Str(""),
    ),
    (
        "tls",
        "load_verify_locations",
        "capath",
        SeamDefault::Str(""),
    ),
    (
        "tls",
        "load_verify_locations",
        "cadata",
        SeamDefault::Str(""),
    ),
    ("tls", "load_cert_chain", "keyfile", SeamDefault::Str("")),
    ("tls", "load_cert_chain", "password", SeamDefault::Str("")),
    ("tls", "set_sni_cert", "keyfile", SeamDefault::Str("")),
    // zlib (#2100): `level` precedes the trailing `wbits` in `compress`, so it
    // must default when a caller supplies only `wbits=` (`compress(data,
    // wbits=-15)`). `wbits` precedes the trailing `bufsize` in `decompress`.
    // The streaming constructors' options all precede the trailing `zdict`.
    ("gzip", "GzipFile", "filename", SeamDefault::None),
    ("gzip", "GzipFile", "mode", SeamDefault::None),
    ("gzip", "GzipFile", "compresslevel", SeamDefault::Int("6")),
    ("gzip", "GzipFile", "fileobj", SeamDefault::None),
    ("gzip", "open", "mode", SeamDefault::Str("rb")),
    ("gzip", "open", "compresslevel", SeamDefault::Int("6")),
    ("gzip", "open", "encoding", SeamDefault::None),
    ("gzip", "open", "errors", SeamDefault::None),
    ("gzip", "compress", "compresslevel", SeamDefault::Int("6")),
    ("zlib", "compress", "level", SeamDefault::Int("-1")),
    ("zlib", "decompress", "wbits", SeamDefault::Int("15")),
    ("zlib", "compressobj", "level", SeamDefault::Int("-1")),
    ("zlib", "compressobj", "method", SeamDefault::Int("8")),
    ("zlib", "compressobj", "wbits", SeamDefault::Int("15")),
    ("zlib", "compressobj", "memLevel", SeamDefault::Int("8")),
    ("zlib", "compressobj", "strategy", SeamDefault::Int("0")),
    ("zlib", "decompressobj", "wbits", SeamDefault::Int("15")),
    // uuid time-based generators (#1957): `node` (uuid1/uuid6) and `a`/`b`
    // (uuid8) precede a later optional, so each must fill with the omitted-seam
    // marker when a caller supplies only a following keyword (e.g.
    // `uuid.uuid1(clock_seq=2)` or `uuid.uuid8(c=...)`); the lowering reads the
    // marker as "draw this part randomly". The trailing `clock_seq` / `c` /
    // `version` are left absent when omitted.
    ("uuid", "uuid1", "node", SeamDefault::Omitted),
    ("uuid", "uuid6", "node", SeamDefault::Omitted),
    ("uuid", "uuid8", "a", SeamDefault::Omitted),
    ("uuid", "uuid8", "b", SeamDefault::Omitted),
    // linalg.pinv (#2137): `rcond` (NumPy default 1e-15) and `rtol` (the
    // Array-API name) precede the trailing `hermitian`, so each fills when a
    // caller supplies only a following keyword (e.g. `pinv(a, hermitian=True)`
    // or `pinv(a, rtol=1e-10)`). `rtol` defaults to None (cutoff falls back to
    // `rcond`); the trailing `hermitian` is left absent when omitted.
    ("linalg", "pinv", "rcond", SeamDefault::Float("1e-15")),
    ("fft", "hfft", "n", SeamDefault::None),
    ("fft", "hfft", "axis", SeamDefault::Int("-1")),
    ("fft", "ihfft", "n", SeamDefault::None),
    ("fft", "ihfft", "axis", SeamDefault::Int("-1")),
    ("fft", "rfft2", "s", SeamDefault::None),
    ("fft", "rfft2", "axes", SeamDefault::Omitted),
    ("fft", "irfft2", "s", SeamDefault::None),
    ("fft", "irfft2", "axes", SeamDefault::Omitted),
    ("fft", "rfftn", "s", SeamDefault::None),
    ("fft", "rfftn", "axes", SeamDefault::Omitted),
    ("fft", "irfftn", "s", SeamDefault::None),
    ("fft", "irfftn", "axes", SeamDefault::Omitted),
    ("fft", "fft", "n", SeamDefault::None),
    ("fft", "fft", "axis", SeamDefault::Int("-1")),
    ("fft", "ifft", "n", SeamDefault::None),
    ("fft", "ifft", "axis", SeamDefault::Int("-1")),
    ("fft", "rfft", "n", SeamDefault::None),
    ("fft", "rfft", "axis", SeamDefault::Int("-1")),
    ("fft", "irfft", "n", SeamDefault::None),
    ("fft", "irfft", "axis", SeamDefault::Int("-1")),
    ("fft", "fft2", "s", SeamDefault::None),
    ("fft", "fft2", "axes", SeamDefault::Omitted),
    ("fft", "ifft2", "s", SeamDefault::None),
    ("fft", "ifft2", "axes", SeamDefault::Omitted),
    ("fft", "fftn", "s", SeamDefault::None),
    ("fft", "fftn", "axes", SeamDefault::Omitted),
    ("fft", "ifftn", "s", SeamDefault::None),
    ("fft", "ifftn", "axes", SeamDefault::Omitted),
    ("linalg", "pinv", "rtol", SeamDefault::None),
    // linalg.matrix_rank (#2148): `tol` / `hermitian` precede the trailing
    // `rtol`, so each fills when a caller supplies only a following keyword.
    ("linalg", "matrix_rank", "tol", SeamDefault::None),
    (
        "linalg",
        "matrix_rank",
        "hermitian",
        SeamDefault::Bool(false),
    ),
    // linalg.svd (#2144): `full_matrices` / `compute_uv` precede the trailing
    // `hermitian`, so each fills when a caller supplies only a later keyword.
    ("linalg", "svd", "full_matrices", SeamDefault::Bool(true)),
    ("linalg", "svd", "compute_uv", SeamDefault::Bool(true)),
    // linalg norm family (#2146): interior optionals default so a later keyword
    // (e.g. `norm(a, axis=1)`, `vector_norm(a, ord=1)`) binds past them.
    ("linalg", "norm", "ord", SeamDefault::None),
    ("linalg", "norm", "axis", SeamDefault::None),
    ("linalg", "vector_norm", "axis", SeamDefault::None),
    (
        "linalg",
        "vector_norm",
        "keepdims",
        SeamDefault::Bool(false),
    ),
    ("linalg", "matrix_norm", "ord", SeamDefault::None),
    ("os", "walk", "topdown", SeamDefault::Bool(true)),
    ("os", "makedirs", "mode", SeamDefault::Int("511")),
    ("os", "open", "mode", SeamDefault::Int("511")),
    ("fs", "walk", "topdown", SeamDefault::Bool(true)),
    ("fs", "makedirs", "mode", SeamDefault::Int("511")),
    // #2433: fs.read_file(path, *, encoding="utf-8", errors="strict",
    // newline=None). The newline sentinel stands for Python's `newline=None`
    // (universal translation); see PRELUDE_SRC `open`.
    ("fs", "read_file", "encoding", SeamDefault::Str("utf-8")),
    ("fs", "read_file", "errors", SeamDefault::Str("strict")),
    (
        "fs",
        "read_file",
        "newline",
        SeamDefault::Str("__zap_newline_default__"),
    ),
    // os.path_realpath(path, strict=False) (#2028); fs.glob(pattern,
    // root_dir=".", include_hidden=False) (#2027).
    ("os", "path_realpath", "strict", SeamDefault::Bool(false)),
    ("fs", "glob", "root_dir", SeamDefault::Str(".")),
    ("fs", "glob", "include_hidden", SeamDefault::Bool(false)),
    ("threading", "Thread", "daemon", SeamDefault::Bool(false)),
    ("threading", "Barrier", "action", SeamDefault::None),
    ("base64", "b64decode", "altchars", SeamDefault::None),
    ("base64", "b32decode", "casefold", SeamDefault::Bool(false)),
    (
        "base64",
        "a85encode",
        "foldspaces",
        SeamDefault::Bool(false),
    ),
    ("base64", "a85encode", "wrapcol", SeamDefault::Int("0")),
    ("base64", "a85encode", "pad", SeamDefault::Bool(false)),
    (
        "base64",
        "a85decode",
        "foldspaces",
        SeamDefault::Bool(false),
    ),
    ("base64", "a85decode", "adobe", SeamDefault::Bool(false)),
    ("hex", "encode", "sep", SeamDefault::Omitted),
    ("crypto", "hex", "sep", SeamDefault::Omitted),
    ("bytes", "hex", "sep", SeamDefault::Omitted),
    ("bytearray", "hex", "sep", SeamDefault::Omitted),
    ("bytesview", "hex", "sep", SeamDefault::Omitted),
    (
        "logging",
        "RotatingFileHandler",
        "mode",
        SeamDefault::Str("a"),
    ),
    (
        "logging",
        "RotatingFileHandler",
        "maxBytes",
        SeamDefault::Int("0"),
    ),
    ("logging", "basicConfig", "level", SeamDefault::None),
    ("logging", "basicConfig", "format", SeamDefault::None),
    ("logging", "basicConfig", "datefmt", SeamDefault::None),
    ("logging", "basicConfig", "filename", SeamDefault::None),
    ("logging", "basicConfig", "filemode", SeamDefault::Str("a")),
    ("logging", "basicConfig", "stream", SeamDefault::None),
    ("logging", "basicConfig", "handlers", SeamDefault::None),
    ("logging", "basicConfig", "force", SeamDefault::Bool(false)),
    ("logging", "Formatter", "fmt", SeamDefault::Str("")),
    ("logging", "Formatter", "datefmt", SeamDefault::Str("")),
    ("logging", "Formatter", "style", SeamDefault::Str("%")),
    ("logging", "LogRecord", "pathname", SeamDefault::Str("")),
    ("logging", "LogRecord", "lineno", SeamDefault::Int("0")),
    ("logging", "Filter", "name", SeamDefault::Str("")),
    ("logging", "Filter", "replacement", SeamDefault::None),
    ("logging", "Filter", "predicate", SeamDefault::None),
    ("logging", "Formatter", "utc", SeamDefault::None),
    ("logging", "Formatter", "fields", SeamDefault::None),
    ("logging", "warn", "exc_info", SeamDefault::Bool(false)),
    ("logging", "fatal", "exc_info", SeamDefault::Bool(false)),
    ("logging", "debug", "exc_info", SeamDefault::Bool(false)),
    ("logging", "info", "exc_info", SeamDefault::Bool(false)),
    ("logging", "warning", "exc_info", SeamDefault::Bool(false)),
    ("logging", "error", "exc_info", SeamDefault::Bool(false)),
    ("logging", "critical", "exc_info", SeamDefault::Bool(false)),
    ("logging", "log", "exc_info", SeamDefault::Bool(false)),
    ("logging", "exception", "exc_info", SeamDefault::Bool(true)),
    // The ArgumentParser constructor has three optional string arguments.
    ("argparse", "ArgumentParser", "prog", SeamDefault::Str("")),
    (
        "argparse",
        "ArgumentParser",
        "description",
        SeamDefault::Str(""),
    ),
    // `fs.mkstemp(prefix="tmp", suffix="", dir="")` (#979, D-0239): `prefix` and
    // `suffix` precede the trailing `dir`, so each must default when a caller
    // supplies only a later one by keyword (`fs.mkstemp(dir="/var/tmp")`). `dir`
    // is trailing — left absent when omitted, resolved to the temp dir at runtime.
    ("fs", "mkstemp", "prefix", SeamDefault::Str("tmp")),
    ("fs", "mkstemp", "suffix", SeamDefault::Str("")),
    // mkdtemp / temp_dir (#2035): prefix/suffix defaults mirror mkstemp; `dir` is
    // trailing (resolved at runtime when absent, no default row).
    ("fs", "mkdtemp", "prefix", SeamDefault::Str("tmp")),
    ("fs", "mkdtemp", "suffix", SeamDefault::Str("")),
    ("fs", "temp_dir", "prefix", SeamDefault::Str("tmp")),
    ("fs", "temp_dir", "suffix", SeamDefault::Str("")),
    // which (#2034): `mode` defaults to os.F_OK | os.X_OK (= 1) so an interior
    // hole (`fs.which(cmd, path=…)`) fills by name; `path` is trailing (empty =>
    // $PATH at runtime).
    ("fs", "which", "mode", SeamDefault::Int("1")),
    // temp_file (#1077): same prefix/suffix/dir defaults as mkstemp, plus
    // `delete` defaulting to True (Python's `NamedTemporaryFile` default). All
    // four carry a default so any later keyword (e.g. `delete=False`) fills the
    // interior holes before it.
    ("fs", "temp_file", "prefix", SeamDefault::Str("tmp")),
    ("fs", "temp_file", "suffix", SeamDefault::Str("")),
    ("fs", "temp_file", "dir", SeamDefault::Str("")),
    ("fs", "temp_file", "delete", SeamDefault::Bool(true)),
    // #2434: temp_file binary (default False, text for back-compat); temporary_file
    // binary (default True, CPython TemporaryFile's 'w+b').
    ("fs", "temp_file", "binary", SeamDefault::Bool(false)),
    ("fs", "temporary_file", "binary", SeamDefault::Bool(true)),
    // rmtree / copytree (#2023 / #2021): optional trailing bool kwargs, each
    // defaulting to False so an interior hole (e.g. a `dirs_exist_ok=True` that
    // skips `symlinks` / `ignore_dangling_symlinks`) fills by name.
    ("fs", "rmtree", "ignore_errors", SeamDefault::Bool(false)),
    ("fs", "copytree", "symlinks", SeamDefault::Bool(false)),
    (
        "fs",
        "copytree",
        "ignore_dangling_symlinks",
        SeamDefault::Bool(false),
    ),
    ("fs", "copytree", "dirs_exist_ok", SeamDefault::Bool(false)),
    // `http` client verbs: `headers` sits before the trailing `timeout` (#986),
    // so it must default when a caller supplies only `timeout`.
    ("http", "get", "headers", SeamDefault::EmptyDict),
    ("http", "post", "headers", SeamDefault::EmptyDict),
    ("http", "request", "headers", SeamDefault::EmptyDict),
    // `http.request` body is optional (#2002): it sits before the trailing
    // `headers`/`timeout`, so it carries an empty-string default so a
    // keyword-only `timeout=`/`headers=` still leaves a filled body slot. A bare
    // 2-argument `http.request(method, url)` is completed in lowering.
    ("http", "request", "body", SeamDefault::Str("")),
    // Method verbs (#2002): `headers` precedes the trailing `timeout`, exactly
    // like the base verbs, so it must default when only `timeout` is supplied.
    ("http", "put", "headers", SeamDefault::EmptyDict),
    ("http", "patch", "headers", SeamDefault::EmptyDict),
    ("http", "delete", "headers", SeamDefault::EmptyDict),
    ("http", "head", "headers", SeamDefault::EmptyDict),
    ("http", "options", "headers", SeamDefault::EmptyDict),
    // Streaming verbs (#2366): same interior-`headers` default as `request`.
    ("http", "stream", "headers", SeamDefault::EmptyDict),
    ("http", "request_from", "headers", SeamDefault::EmptyDict),
    // Set-Cookie builder (#2376): every attribute after the required `name`/
    // `value` pair is optional. Each must default when a LATER attribute is
    // supplied by keyword (an interior hole), e.g. `set_cookie("s", "v",
    // secure=True)` leaves `domain`/`path`/`expires`/`max_age` to default. The
    // trailing `same_site` is filled in lowering when omitted; it is listed here
    // for symmetry so any interior-hole case is covered. `max_age`'s default is
    // the absent sentinel (i64::MIN + 1), matching the runtime's
    // ZAP_HTTP_COOKIE_NO_MAXAGE, so a real `Max-Age=0`/negative stays expressible.
    ("http", "set_cookie", "domain", SeamDefault::Str("")),
    ("http", "set_cookie", "path", SeamDefault::Str("")),
    ("http", "set_cookie", "expires", SeamDefault::Str("")),
    (
        "http",
        "set_cookie",
        "max_age",
        SeamDefault::Int("-9223372036854775807"),
    ),
    ("http", "set_cookie", "secure", SeamDefault::Bool(false)),
    ("http", "set_cookie", "http_only", SeamDefault::Bool(false)),
    ("http", "set_cookie", "same_site", SeamDefault::Str("")),
    // `math.isclose(a, b, rel_tol=1e-9, abs_tol=0.0)`: `rel_tol` sits before the
    // trailing `abs_tol`, so it must default when a caller supplies only
    // `abs_tol` (`isclose(a, b, abs_tol=0.1)`). `abs_tol` is trailing and is
    // filled in lowering, but is listed for symmetry (#973, D-0234).
    ("math", "isclose", "rel_tol", SeamDefault::Float("1e-9")),
    ("math", "isclose", "abs_tol", SeamDefault::Float("0.0")),
    // `statistics.quantiles(xs, n=4, method='exclusive')`: `n` precedes the
    // trailing `method`, so it must default when a caller supplies only
    // `method=` by keyword (#980, D-0243). `method` is trailing (filled in
    // lowering), listed for symmetry.
    ("statistics", "quantiles", "n", SeamDefault::Int("4")),
    (
        "statistics",
        "quantiles",
        "method",
        SeamDefault::Str("exclusive"),
    ),
    // NormalDist(mu=0.0, sigma=1.0): `mu` precedes `sigma`, so it defaults when a
    // caller supplies only `sigma=` (#1829). `sigma` is trailing (lowering).
    ("statistics", "NormalDist", "mu", SeamDefault::Float("0.0")),
    (
        "statistics",
        "NormalDist",
        "sigma",
        SeamDefault::Float("1.0"),
    ),
    // kde / kde_random `kernel` precedes `cumulative` / `seed`, so it defaults
    // for a `cumulative=`- / `seed=`-only call (#1830). The trailing optionals
    // are filled in lowering.
    ("statistics", "kde", "kernel", SeamDefault::Str("normal")),
    (
        "statistics",
        "kde_random",
        "kernel",
        SeamDefault::Str("normal"),
    ),
    // median_grouped's trailing `interval` (listed for symmetry; lowering fills).
    (
        "statistics",
        "median_grouped",
        "interval",
        SeamDefault::Float("1.0"),
    ),
    // correlation's trailing `method` (listed for symmetry; lowering fills).
    (
        "statistics",
        "correlation",
        "method",
        SeamDefault::Str("linear"),
    ),
    // `process.run(cmd, env={}, cwd="", timeout=0.0, input="",
    // capture_output=True, merge_stderr=False)` and its `check_run` / `run_shell`
    // siblings (#976, D-0237): each option before the last one supplied must
    // default. `merge_stderr` is trailing (no row — left absent when omitted).
    ("process", "run", "env", SeamDefault::EmptyDict),
    ("process", "run", "cwd", SeamDefault::Str("")),
    ("process", "run", "timeout", SeamDefault::Float("0.0")),
    ("process", "run", "input", SeamDefault::Str("")),
    ("process", "run", "capture_output", SeamDefault::Bool(true)),
    ("process", "check_run", "env", SeamDefault::EmptyDict),
    ("process", "check_run", "cwd", SeamDefault::Str("")),
    ("process", "check_run", "timeout", SeamDefault::Float("0.0")),
    ("process", "check_run", "input", SeamDefault::Str("")),
    (
        "process",
        "check_run",
        "capture_output",
        SeamDefault::Bool(true),
    ),
    ("process", "run_shell", "env", SeamDefault::EmptyDict),
    ("process", "run_shell", "cwd", SeamDefault::Str("")),
    ("process", "run_shell", "timeout", SeamDefault::Float("0.0")),
    ("process", "run_shell", "input", SeamDefault::Str("")),
    (
        "process",
        "run_shell",
        "capture_output",
        SeamDefault::Bool(true),
    ),
    (
        "random.Generator",
        "normal",
        "loc",
        SeamDefault::Float("0.0"),
    ),
    ("random", "randrange", "stop", SeamDefault::None),
    ("random", "choices", "weights", SeamDefault::None),
    ("random", "choices", "cum_weights", SeamDefault::None),
    ("random", "triangular", "low", SeamDefault::Float("0.0")),
    ("random", "triangular", "high", SeamDefault::Float("1.0")),
    ("random", "gauss", "mu", SeamDefault::Float("0.0")),
    ("random", "normalvariate", "mu", SeamDefault::Float("0.0")),
    ("random", "binomialvariate", "n", SeamDefault::Int("1")),
    ("bisect", "bisect_left", "lo", SeamDefault::Int("0")),
    ("bisect", "bisect_left", "hi", SeamDefault::None),
    ("bisect", "bisect_right", "lo", SeamDefault::Int("0")),
    ("bisect", "bisect_right", "hi", SeamDefault::None),
    ("bisect", "bisect", "lo", SeamDefault::Int("0")),
    ("bisect", "bisect", "hi", SeamDefault::None),
    ("bisect", "insort_left", "lo", SeamDefault::Int("0")),
    ("bisect", "insort_left", "hi", SeamDefault::None),
    ("bisect", "insort_right", "lo", SeamDefault::Int("0")),
    ("bisect", "insort_right", "hi", SeamDefault::None),
    ("bisect", "insort", "lo", SeamDefault::Int("0")),
    ("bisect", "insort", "hi", SeamDefault::None),
    // url.encode_query(query, plus=False, safe="") (#1965): `plus` sits before
    // the trailing `safe`, so it must default when a caller supplies only
    // `safe=` by keyword (`encode_query(q, safe="/")`). `safe` is last and needs
    // no row.
    ("url", "encode_query", "plus", SeamDefault::Bool(false)),
    // Query readers (#1966): keep_blank_values / strict_parsing / max_num_fields
    // / separator each precede the trailing `errors`, so each must default when a
    // later option is supplied by keyword (e.g. `parse_qsl(q, separator=";")`).
    // `errors` is last and needs no row. Zap keeps blank values by default
    // (keep_blank_values=True), a documented divergence from Python's False.
    (
        "url",
        "parse_query",
        "keep_blank_values",
        SeamDefault::Bool(true),
    ),
    (
        "url",
        "parse_query",
        "strict_parsing",
        SeamDefault::Bool(false),
    ),
    (
        "url",
        "parse_query",
        "max_num_fields",
        SeamDefault::Int("-1"),
    ),
    ("url", "parse_query", "separator", SeamDefault::Str("&")),
    (
        "url",
        "parse_query_first",
        "keep_blank_values",
        SeamDefault::Bool(true),
    ),
    (
        "url",
        "parse_query_first",
        "strict_parsing",
        SeamDefault::Bool(false),
    ),
    (
        "url",
        "parse_query_first",
        "max_num_fields",
        SeamDefault::Int("-1"),
    ),
    (
        "url",
        "parse_query_first",
        "separator",
        SeamDefault::Str("&"),
    ),
    (
        "url",
        "parse_qsl",
        "keep_blank_values",
        SeamDefault::Bool(true),
    ),
    (
        "url",
        "parse_qsl",
        "strict_parsing",
        SeamDefault::Bool(false),
    ),
    ("url", "parse_qsl", "max_num_fields", SeamDefault::Int("-1")),
    ("url", "parse_qsl", "separator", SeamDefault::Str("&")),
    // url.split(s, scheme="", allow_fragments=True) (#1967/#1968): `scheme`
    // precedes the trailing `allow_fragments`, so it must default when a caller
    // supplies only `allow_fragments=` by keyword.
    ("url", "split", "scheme", SeamDefault::Str("")),
    // url.parse(s, scheme="", allow_fragments=True) (#1968): same as split.
    ("url", "parse", "scheme", SeamDefault::Str("")),
];

/// The shared spelling of the decimal rounding constants and their string tags.
pub const DECIMAL_ROUNDING_MODES: &[&str] = &[
    "ROUND_HALF_EVEN",
    "ROUND_HALF_UP",
    "ROUND_HALF_DOWN",
    "ROUND_DOWN",
    "ROUND_UP",
    "ROUND_FLOOR",
    "ROUND_CEILING",
    "ROUND_05UP",
];

/// Normalize the originally documented quantize argument to the Python spelling.
pub fn decimal_quantize_keyword(name: &str) -> &str {
    if name == "exemplar" {
        "exp"
    } else {
        name
    }
}

/// The [`SeamDefault`] for `(module, method, param)`, or `None` when the
/// parameter has no default (an interior hole there is an error, as before).
pub fn seam_param_default(module: &str, method: &str, param: &str) -> Option<SeamDefault> {
    SEAM_METHOD_DEFAULTS
        .iter()
        .find(|(m, me, p, _)| *m == module && *me == method && *p == param)
        .map(|(_, _, _, d)| *d)
}

/// Index where a method's keyword-only tail begins, if any.
pub fn seam_keyword_only_start(module: &str, method: &str) -> Option<usize> {
    match (module, method) {
        ("json", "dumps" | "load") => Some(1),
        ("json", "dump" | "raw_decode") => Some(2),
        ("base64", "a85encode" | "a85decode") => Some(1),
        ("gzip", "open") => Some(3),
        ("random", "sample" | "choices") | ("gzip", "compress") => Some(2),
        ("heap", "merge") | ("logging", "basicConfig") => Some(0),
        (
            "bisect",
            "bisect_left" | "bisect_right" | "bisect" | "insort_left" | "insort_right" | "insort",
        ) => Some(4),
        // #2433: fs.read_file(path, *, encoding, errors, newline).
        ("fs", "read_file") => Some(1),
        _ => None,
    }
}

/// A literal text mode determines the static return type of gzip.open.
pub fn gzip_text_mode(expr: &crate::ast::Expr) -> Option<&'static str> {
    match expr {
        crate::ast::Expr::Str {
            value,
            bytes: false,
            fstring: false,
            ..
        } => match value.as_str() {
            "rt" => Some("rb"),
            "wt" => Some("wb"),
            "xt" => Some("xb"),
            "at" => Some("ab"),
            _ => None,
        },
        _ => None,
    }
}

/// OpenSSL digest name for each scope-bound crypto constructor.
pub fn scoped_hash_evp_name(method: &str) -> Option<&'static str> {
    Some(match method {
        "sha3_256_new" => "SHA3-256",
        "sha3_512_new" => "SHA3-512",
        "blake2b_new" => "BLAKE2b512",
        "blake2s_new" => "BLAKE2s256",
        _ => return None,
    })
}

/// The declared parameter names of a seam method, or `None` when the method
/// has no registered signature and uses the legacy positional-only behavior.
pub fn seam_method_params(module: &str, method: &str) -> Option<&'static [&'static str]> {
    if module == "crypto" && scoped_hash_evp_name(method).is_some() {
        return Some(&["data"]);
    }
    SEAM_METHOD_SIGS
        .iter()
        .find(|(m, me, _)| *m == module && *me == method)
        .map(|(_, _, params)| *params)
}

/// Random module methods whose NumPy overload starts with a positional Generator.
pub fn random_has_generator_overload(method: &str) -> bool {
    matches!(method, "random" | "uniform" | "choice" | "shuffle")
}

/// Fixed level and number of required positional slots in an emitter.
pub fn logging_emitter(method: &str) -> Option<(Option<i64>, usize)> {
    let level = match method {
        "debug" => 10,
        "info" => 20,
        "warning" | "warn" => 30,
        "error" | "exception" => 40,
        "critical" | "fatal" => 50,
        "log" => return Some((None, 2)),
        _ => return None,
    };
    Some((Some(level), 1))
}

/// Keep the required positional prefix and the keywords for the common
/// seam binder. Overflow positionals are interpolation values.
pub fn split_logging_args(
    args: &[crate::ast::Arg],
    required: usize,
) -> (Vec<crate::ast::Arg>, Vec<crate::ast::Arg>) {
    let mut position = 0;
    args.iter().cloned().partition(|arg| {
        if arg.name.is_some() {
            true
        } else {
            position += 1;
            position <= required
        }
    })
}

/// A module signature the shared binder can select without checking types.
pub fn unambiguous_seam_method_params(
    module: &str,
    method: &str,
) -> Option<&'static [&'static str]> {
    if (module == "random" && random_has_generator_overload(method))
        || (module == "logging" && logging_emitter(method).is_some())
        || (module, method) == ("heap", "merge")
    {
        return None;
    }
    seam_method_params(module, method)
}

/// NumPy options carried separately from the positional operands of the draw.
pub fn random_generator_option(method: &str, name: &str) -> bool {
    match name {
        "size" => !matches!(method, "shuffle" | "permutation"),
        "endpoint" => method == "integers",
        "replace" | "p" | "shuffle" => method == "choice",
        _ => false,
    }
}

/// Look up a keyword, including stable compatibility aliases.
pub fn seam_param_index(module: &str, method: &str, params: &[&str], name: &str) -> Option<usize> {
    let name = match (module, method, name) {
        ("random", "seed", "n") => "a",
        ("statistics", "covariance" | "correlation" | "linear_regression", "xs") => "x",
        ("statistics", "covariance" | "correlation" | "linear_regression", "ys") => "y",
        ("statistics", _, "xs") => "data",
        _ => name,
    };
    params.iter().position(|p| *p == name)
}

/// Map a time clock constant to the selector used by the native runtime.
pub fn time_clock_selector(name: &str) -> Option<i64> {
    Some(match name {
        "CLOCK_REALTIME" => 0,
        "CLOCK_MONOTONIC" => 1,
        "CLOCK_PROCESS_CPUTIME_ID" => 2,
        "CLOCK_THREAD_CPUTIME_ID" => 3,
        "CLOCK_MONOTONIC_RAW" => 4,
        "CLOCK_BOOTTIME" => 5,
        "CLOCK_TAI" => 6,
        "CLOCK_REALTIME_COARSE" => 7,
        "CLOCK_MONOTONIC_COARSE" => 8,
        "CLOCK_UPTIME_RAW" => 9,
        "CLOCK_MONOTONIC_RAW_APPROX" => 10,
        "CLOCK_UPTIME_RAW_APPROX" => 11,
        "CLOCK_HIGHRES" => 12,
        "CLOCK_PROF" => 13,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn lookup_hits_and_misses() {
        assert_eq!(
            seam_method_params("zlib", "compress"),
            Some(&["data", "level", "wbits"][..])
        );
        assert_eq!(
            seam_method_params("http", "get"),
            Some(&["url", "headers", "timeout"][..])
        );
        assert_eq!(seam_method_params("zlib", "no_such"), None);
        assert_eq!(seam_method_params("no_such", "compress"), None);
    }

    /// An interior-optional parameter resolves to its default; unmarked
    /// parameters (and methods) have none (#986).
    #[test]
    fn interior_optional_defaults() {
        assert_eq!(
            seam_param_default("http", "get", "headers"),
            Some(SeamDefault::EmptyDict)
        );
        assert_eq!(
            seam_param_default("http", "request", "headers"),
            Some(SeamDefault::EmptyDict)
        );
        assert_eq!(seam_param_default("http", "get", "timeout"), None);
        assert_eq!(seam_param_default("http", "get", "url"), None);
        // zlib.compress's `level` carries a seam default (#2103) so a caller can
        // bind `wbits` by keyword while skipping it (an interior hole). `wbits`
        // is the trailing parameter, so the lowering supplies its default and it
        // needs no seam-default row; the leading `data` is unmarked too.
        assert_eq!(
            seam_param_default("zlib", "compress", "level"),
            Some(SeamDefault::Int("-1"))
        );
        assert_eq!(seam_param_default("zlib", "compress", "wbits"), None);
        assert_eq!(seam_param_default("zlib", "compress", "data"), None);
    }

    /// Every default row names a real parameter of its method (a typo would make
    /// the binder never find the default and silently reject the hole).
    #[test]
    fn default_rows_name_real_params() {
        for (m, me, p, _) in SEAM_METHOD_DEFAULTS {
            let params = seam_method_params(m, me)
                .unwrap_or_else(|| panic!("default row for unknown seam method {m}.{me}"));
            assert!(
                params.contains(p),
                "default row {m}.{me} names parameter '{p}' not in its signature"
            );
        }
    }

    /// A `(module, method)` row is unique (a duplicate would make `find` ignore
    /// the later one silently).
    #[test]
    fn rows_are_unique() {
        let mut seen = BTreeSet::new();
        for (m, me, _) in SEAM_METHOD_SIGS {
            assert!(
                seen.insert((*m, *me)),
                "duplicate seam signature row: {m}.{me}"
            );
        }
    }

    /// Parameter names within one method are distinct (a repeat would make a
    /// keyword bind to the wrong slot / never match).
    #[test]
    fn params_distinct_within_a_method() {
        for (m, me, params) in SEAM_METHOD_SIGS {
            let mut seen = BTreeSet::new();
            for p in *params {
                assert!(seen.insert(*p), "duplicate parameter '{p}' in {m}.{me}");
            }
        }
    }
}
