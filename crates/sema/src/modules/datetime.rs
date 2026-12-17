//! `datetime` module — sema facet (ticket #99, D-0056).
//!
//! Civil (calendar) date-time over a Unix timestamp. Values are the built-in
//! prelude `value struct DateTime` (year/month/day/hour/minute/second), built
//! from a timestamp and rendered/parsed as ISO-8601, or via `strftime` /
//! `strptime` custom formats (the AWS SigV4 / epoch / iso8601 / rfc822 forms,
//! #286 and #338). Timezone handling is **UTC + local only** in v1:
//! `from_timestamp`/`now`/`format`/`parse`/`strptime` operate in UTC, the
//! `*_local` variants in the host's local zone; a full timezone database is
//! deferred (D-0056). `import datetime` is accepted but not required, like
//! `signal`/`gc`/`runtime`.

use zapc_diag::ErrorCode;
use zapc_syntax::ast::Arg;
use zapc_syntax::span::Span;

use super::{expect_argc, ModuleCheck};
use crate::{expr_span, Checker, Ty};

pub(super) const MODULE: ModuleCheck = ModuleCheck {
    name: "datetime",
    check,
};

/// The prelude type name for a civil date-time. Kept in step with
/// `zapc_syntax::parser::PRELUDE_SRC`.
const DATETIME: &str = "DateTime";

/// The prelude type name for a time zone (named or fixed-offset), returned by
/// `zone`/`fixed_offset` and consumed by `astimezone` (#1045, D-0225).
const TIMEZONE: &str = "TimeZone";

/// The prelude type names for the separate date / time-of-day values (#1046,
/// D-0226): `Date { year, month, day }` and `Time { hour, minute, second }`.
const DATE: &str = "Date";
const TIME: &str = "Time";

/// The prelude `Duration` type (#1047, D-0227): the `int64`-ns duration shared
/// with `time`, consumed by `add` and returned by `diff`.
const DURATION: &str = "Duration";

/// The fractional-second fields `replace` may override (#1148, D-0226):
/// `microsecond=` (Python-faithful, scaled ×1000 to the stored nanoseconds) and
/// `nanosecond=` (full precision). At most ONE may appear in a call — they both
/// set the single stored fraction.
const REPLACE_FRACTION_FIELDS: [&str; 2] = ["microsecond", "nanosecond"];

/// Require exactly one argument of the named kind, inferring it so it is still
/// type-checked. `want` is a human description for the diagnostic; `ok` decides
/// whether the inferred type is acceptable.
fn expect1(
    checker: &mut Checker,
    method: &str,
    args: &[Arg],
    span: Span,
    want: &str,
    ok: impl Fn(&Ty) -> bool,
) {
    if args.len() != 1 {
        checker.error(
            ErrorCode::ZAP4025,
            format!("datetime.{method}() takes 1 argument, found {}", args.len()),
            span,
        );
        for a in args {
            checker.infer(&a.value);
        }
        return;
    }
    let at = checker.infer(&args[0].value);
    if !ok(&at) && !matches!(at, Ty::Unknown) {
        checker.error(
            ErrorCode::ZAP4024,
            format!("datetime.{method}() expects {want}, found {}", at.display()),
            expr_span(&args[0].value),
        );
    }
}

fn is_datetime(t: &Ty) -> bool {
    matches!(t, Ty::Named(n, _) if n == DATETIME)
}

fn is_timezone(t: &Ty) -> bool {
    matches!(t, Ty::Named(n, _) if n == TIMEZONE)
}

fn is_date(t: &Ty) -> bool {
    matches!(t, Ty::Named(n, _) if n == DATE)
}

fn is_time(t: &Ty) -> bool {
    matches!(t, Ty::Named(n, _) if n == TIME)
}

fn is_duration(t: &Ty) -> bool {
    matches!(t, Ty::Named(n, _) if n == DURATION)
}

/// Require exactly `n` integer arguments (the `date`/`time` constructors), each
/// inferred so it is type-checked (#1046).
fn expect_ints(checker: &mut Checker, method: &str, args: &[Arg], span: Span, n: usize) {
    if args.len() != n {
        checker.error(
            ErrorCode::ZAP4025,
            format!(
                "datetime.{method}() takes {n} arguments, found {}",
                args.len()
            ),
            span,
        );
        for a in args {
            checker.infer(&a.value);
        }
        return;
    }
    for a in args {
        let t = checker.infer(&a.value);
        if !t.is_int() && !matches!(t, Ty::Unknown) {
            checker.error(
                ErrorCode::ZAP4024,
                format!(
                    "datetime.{method}() expects int fields, found {}",
                    t.display()
                ),
                expr_span(&a.value),
            );
        }
    }
}

/// Check a `(DateTime, str)` custom-format call (`strftime` / 2-arg `format`),
/// inferring both operands so each is type-checked (#286).
fn check_strftime(checker: &mut Checker, method: &str, args: &[Arg], span: Span) {
    if args.len() != 2 {
        checker.error(
            ErrorCode::ZAP4025,
            format!(
                "datetime.{method}() takes 2 arguments, found {}",
                args.len()
            ),
            span,
        );
        for a in args {
            checker.infer(&a.value);
        }
        return;
    }
    let dt = checker.infer(&args[0].value);
    // strftime / 2-arg format accept a DateTime, Date or Time (#1749): the
    // runtime fills the missing civil fields (a Date's time is 00:00:00, a
    // Time's date is 1900-01-01, CPython parity).
    if !is_datetime(&dt) && !is_date(&dt) && !is_time(&dt) && !matches!(dt, Ty::Unknown) {
        checker.error(
            ErrorCode::ZAP4024,
            format!(
                "datetime.{method}() expects a DateTime, Date or Time, found {}",
                dt.display()
            ),
            expr_span(&args[0].value),
        );
    }
    let fmt = checker.infer(&args[1].value);
    if !matches!(fmt, Ty::Str | Ty::Unknown) {
        checker.error(
            ErrorCode::ZAP4024,
            format!(
                "datetime.{method}() expects a str format, found {}",
                fmt.display()
            ),
            expr_span(&args[1].value),
        );
    }
}

/// Check a `(str, str)` parse call (`strptime`), inferring both operands so
/// each is type-checked (#338). Mirrors `strftime` but with the string/format
/// argument order of Python's `datetime.strptime`.
fn check_strptime(checker: &mut Checker, args: &[Arg], span: Span) {
    if args.len() != 2 {
        checker.error(
            ErrorCode::ZAP4025,
            format!(
                "datetime.strptime() takes 2 arguments, found {}",
                args.len()
            ),
            span,
        );
        for a in args {
            checker.infer(&a.value);
        }
        return;
    }
    for (idx, what) in [(0usize, "a str"), (1usize, "a str format")] {
        let t = checker.infer(&args[idx].value);
        if !matches!(t, Ty::Str | Ty::Unknown) {
            checker.error(
                ErrorCode::ZAP4024,
                format!("datetime.strptime() expects {what}, found {}", t.display()),
                expr_span(&args[idx].value),
            );
        }
    }
}

/// Check a civil-field constructor `time(...)` / `datetime(...)` (#1751): the
/// ordered civil fields `names` may be given positionally (in order) or by
/// keyword (reordered), the first `min_required` are mandatory, and an optional
/// keyword sub-second `microsecond=` / `nanosecond=` (at most one) follows. Each
/// field is inferred so it is type-checked.
fn check_civil_ctor(
    checker: &mut Checker,
    method: &str,
    args: &[Arg],
    span: Span,
    names: &[&str],
    min_required: usize,
) {
    let mut filled = vec![false; names.len()];
    let mut n_pos = 0usize;
    let mut seen_kw = false;
    let mut seen_frac = false;
    for a in args {
        let v = checker.infer(&a.value);
        let is_int = v.is_int() || matches!(v, Ty::Unknown);
        match &a.name {
            None => {
                if seen_kw {
                    checker.error(
                        ErrorCode::ZAP4023,
                        format!("datetime.{method}() positional fields must precede keywords"),
                        a.span,
                    );
                } else if n_pos >= names.len() {
                    checker.error(
                        ErrorCode::ZAP4025,
                        format!(
                            "datetime.{method}() takes at most {} civil fields",
                            names.len()
                        ),
                        a.span,
                    );
                } else {
                    filled[n_pos] = true;
                    n_pos += 1;
                }
                if !is_int {
                    checker.error(
                        ErrorCode::ZAP4024,
                        format!(
                            "datetime.{method}() fields must be ints, found {}",
                            v.display()
                        ),
                        expr_span(&a.value),
                    );
                }
            }
            Some(name) => {
                seen_kw = true;
                if let Some(idx) = names.iter().position(|n| n == name) {
                    if filled[idx] {
                        checker.error(
                            ErrorCode::ZAP4023,
                            format!("datetime.{method}() got multiple values for '{name}'"),
                            a.span,
                        );
                    }
                    filled[idx] = true;
                } else if name == "microsecond" || name == "nanosecond" {
                    if seen_frac {
                        checker.error(
                            ErrorCode::ZAP4023,
                            format!(
                                "datetime.{method}() got multiple values for the fractional \
                                 second (pass only one of microsecond= / nanosecond=)"
                            ),
                            a.span,
                        );
                    }
                    seen_frac = true;
                } else {
                    checker.error(
                        ErrorCode::ZAP4023,
                        format!("datetime.{method}() has no keyword argument '{name}'"),
                        a.span,
                    );
                }
                if !is_int {
                    checker.error(
                        ErrorCode::ZAP4024,
                        format!(
                            "datetime.{method}() '{name}' must be an int, found {}",
                            v.display()
                        ),
                        expr_span(&a.value),
                    );
                }
            }
        }
    }
    for i in 0..min_required {
        if !filled[i] {
            checker.error(
                ErrorCode::ZAP4025,
                format!("datetime.{method}() requires the '{}' field", names[i]),
                span,
            );
        }
    }
}

fn check(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Option<Ty> {
    // The underscore-prefixed entry points are the `_dt_cmp` / `_dt_hash` / `_date_add` / `_date_diff` helpers behind the prelude `DateTime` / `Date` operators (#2483). Outside a
    // compiler-internal (prelude-origin) body fall through to `None`, so the
    // registry reports "module 'datetime' has no function '…'".
    if method.starts_with('_') && !checker.in_internal_fn {
        return None;
    }
    match method {
        // DateTime from a Unix timestamp (seconds since the epoch). Accepts a
        // float too (AWS `unixTimestamp` may be fractional); it is truncated to
        // whole seconds, the resolution `DateTime` carries.
        "from_timestamp" | "from_timestamp_local" => {
            expect1(
                checker,
                method,
                args,
                span,
                "an int or float timestamp",
                |t| t.is_int() || matches!(t, Ty::Float64 | Ty::Float32 | Ty::UntypedFloat),
            );
            Some(Ty::Named(DATETIME.to_string(), vec![]))
        }
        // Current civil time.
        "now" | "now_local" => {
            expect_argc(checker, "datetime", method, args, 0, span);
            Some(Ty::Named(DATETIME.to_string(), vec![]))
        }
        // DateTime -> Unix timestamp (seconds since the epoch).
        "to_timestamp" => {
            expect1(checker, method, args, span, "a DateTime", is_datetime);
            Some(Ty::Int64)
        }
        // DateTime -> fractional Unix timestamp (seconds + sub-second as a
        // float), CPython `datetime.timestamp()` (#1745).
        "to_timestamp_float" => {
            expect1(checker, method, args, span, "a DateTime", is_datetime);
            Some(Ty::Float64)
        }
        // DateTime -> string. One arg: ISO-8601. Two args: strftime-style
        // custom format (`format(dt, fmt)`), the overload of `strftime` (#286).
        "format" => {
            if args.len() == 2 {
                check_strftime(checker, method, args, span);
            } else {
                expect1(checker, method, args, span, "a DateTime", is_datetime);
            }
            Some(Ty::Str)
        }
        // DateTime + strftime format string -> string (#286). Python-faithful
        // directives built from the numeric fields; see the runtime.
        "strftime" => {
            check_strftime(checker, method, args, span);
            Some(Ty::Str)
        }
        // ISO-8601 string -> DateTime (UTC).
        "parse" => {
            expect1(checker, method, args, span, "a str", |t| {
                matches!(t, Ty::Str)
            });
            Some(Ty::Named(DATETIME.to_string(), vec![]))
        }
        // (str, strftime format) -> DateTime (UTC). The inverse of `strftime`;
        // parses the AWS SigV4 / iso8601 / rfc822 forms (#338).
        "strptime" => {
            check_strptime(checker, args, span);
            Some(Ty::Named(DATETIME.to_string(), vec![]))
        }
        // Date arithmetic + comparisons + field helpers (#974, D-0221; the
        // duration is now a `Duration`, #1047/D-0227).
        // add(dt, delta: Duration) -> DateTime. Wall-clock arithmetic (#1149);
        // the Duration's sub-second nanos are carried into the fractional second,
        // not truncated (#1148).
        "add" => {
            if args.len() != 2 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!("datetime.add() takes 2 arguments, found {}", args.len()),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                let dt = checker.infer(&args[0].value);
                if !is_datetime(&dt) && !matches!(dt, Ty::Unknown) {
                    checker.error(
                        ErrorCode::ZAP4024,
                        format!("datetime.add() expects a DateTime, found {}", dt.display()),
                        expr_span(&args[0].value),
                    );
                }
                let delta = checker.infer(&args[1].value);
                if !is_duration(&delta) && !matches!(delta, Ty::Unknown) {
                    checker.error(
                        ErrorCode::ZAP4024,
                        format!(
                            "datetime.add() delta must be a Duration, found {}",
                            delta.display()
                        ),
                        expr_span(&args[1].value),
                    );
                }
            }
            Some(Ty::Named(DATETIME.to_string(), vec![]))
        }
        // (DateTime, DateTime): diff -> Duration (a - b, #1047); the comparisons
        // -> bool.
        "diff" | "before" | "after" | "equal" => {
            if args.len() != 2 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "datetime.{method}() takes 2 arguments, found {}",
                        args.len()
                    ),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                for a in args {
                    let t = checker.infer(&a.value);
                    if !is_datetime(&t) && !matches!(t, Ty::Unknown) {
                        checker.error(
                            ErrorCode::ZAP4024,
                            format!(
                                "datetime.{method}() expects a DateTime, found {}",
                                t.display()
                            ),
                            expr_span(&a.value),
                        );
                    }
                }
            }
            Some(if method == "diff" {
                Ty::Named(DURATION.to_string(), vec![])
            } else {
                Ty::Bool
            })
        }
        // (DateTime | Date) -> int64 field helpers: weekday (Mon=0), isoweekday
        // (Mon=1), day_of_year (1..=366). Accepts a Date too (#1751), so the one
        // name works for both (the separate `date_weekday`/… stay as aliases).
        "weekday" | "isoweekday" | "day_of_year" => {
            expect1(checker, method, args, span, "a DateTime or Date", |t| {
                is_datetime(t) || is_date(t)
            });
            Some(Ty::Int64)
        }
        // Timezone database (#1045, D-0225).
        // zone(name) -> TimeZone: a named-zone handle (IANA bundle).
        "zone" => {
            expect1(checker, method, args, span, "a str zone name", |t| {
                matches!(t, Ty::Str)
            });
            Some(Ty::Named(TIMEZONE.to_string(), vec![]))
        }
        // local_zone() -> TimeZone (#1171): the host system's configured zone as
        // a named handle. No arguments; raises at runtime if the host zone cannot
        // be resolved to a bundled IANA key.
        "local_zone" => {
            expect_argc(checker, "datetime", method, args, 0, span);
            Some(Ty::Named(TIMEZONE.to_string(), vec![]))
        }
        // fixed_offset(minutes, name="") -> TimeZone: a constant-offset zone,
        // with an optional name (#1752, CPython `timezone(td, name)`). `minutes`
        // is positional; `name=` is an optional keyword str. Bespoke binding.
        "fixed_offset" => {
            // offset as positional OR `minutes=`; optional `name=` str.
            let mut seen_minutes = false;
            for a in args {
                let v = checker.infer(&a.value);
                match a.name.as_deref() {
                    None | Some("minutes") => {
                        if seen_minutes {
                            checker.error(
                                ErrorCode::ZAP4023,
                                "datetime.fixed_offset() got multiple values for the minutes offset"
                                    .to_string(),
                                a.span,
                            );
                        }
                        seen_minutes = true;
                        if !v.is_int() && !matches!(v, Ty::Unknown) {
                            checker.error(
                                ErrorCode::ZAP4024,
                                format!(
                                    "datetime.fixed_offset() expects an int minutes offset, found {}",
                                    v.display()
                                ),
                                expr_span(&a.value),
                            );
                        }
                    }
                    Some("name") => {
                        if !matches!(v, Ty::Str | Ty::Unknown) {
                            checker.error(
                                ErrorCode::ZAP4024,
                                format!(
                                    "datetime.fixed_offset() name= must be a str, found {}",
                                    v.display()
                                ),
                                expr_span(&a.value),
                            );
                        }
                    }
                    Some(other) => checker.error(
                        ErrorCode::ZAP4023,
                        format!("datetime.fixed_offset() has no keyword argument '{other}'"),
                        a.span,
                    ),
                }
            }
            if !seen_minutes {
                checker.error(
                    ErrorCode::ZAP4025,
                    "datetime.fixed_offset() requires an int minutes offset".to_string(),
                    span,
                );
            }
            Some(Ty::Named(TIMEZONE.to_string(), vec![]))
        }
        // utc() -> TimeZone: the UTC constant (CPython timezone.utc / UTC) (#1752).
        "utc" => {
            expect_argc(checker, "datetime", method, args, 0, span);
            Some(Ty::Named(TIMEZONE.to_string(), vec![]))
        }
        // to_local(dt) -> DateTime: convert to the host local zone (CPython
        // `dt.astimezone()` with no argument) (#1752).
        "to_local" => {
            expect1(checker, method, args, span, "a DateTime", is_datetime);
            Some(Ty::Named(DATETIME.to_string(), vec![]))
        }
        // now_in(tz) -> DateTime: the current instant as an aware value in `tz`
        // (CPython `datetime.now(tz)`) (#1752).
        "now_in" => {
            expect1(checker, method, args, span, "a TimeZone", is_timezone);
            Some(Ty::Named(DATETIME.to_string(), vec![]))
        }
        // from_timestamp_in(ts, tz) -> DateTime: an aware value in `tz` from a
        // Unix timestamp (CPython `datetime.fromtimestamp(ts, tz)`) (#1752).
        "from_timestamp_in" => {
            if args.len() != 2 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "datetime.from_timestamp_in() takes 2 arguments, found {}",
                        args.len()
                    ),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                let ts = checker.infer(&args[0].value);
                if !ts.is_int()
                    && !matches!(
                        ts,
                        Ty::Float64 | Ty::Float32 | Ty::UntypedFloat | Ty::Unknown
                    )
                {
                    checker.error(
                        ErrorCode::ZAP4024,
                        format!(
                            "datetime.from_timestamp_in() expects an int or float timestamp, found {}",
                            ts.display()
                        ),
                        expr_span(&args[0].value),
                    );
                }
                let tz = checker.infer(&args[1].value);
                if !is_timezone(&tz) && !matches!(tz, Ty::Unknown) {
                    checker.error(
                        ErrorCode::ZAP4024,
                        format!(
                            "datetime.from_timestamp_in() expects a TimeZone, found {}",
                            tz.display()
                        ),
                        expr_span(&args[1].value),
                    );
                }
            }
            Some(Ty::Named(DATETIME.to_string(), vec![]))
        }
        // astimezone(dt, tz) -> DateTime: convert an instant into `tz`'s wall
        // clock, attaching its offset (an aware DateTime).
        "astimezone" => {
            if args.len() != 2 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "datetime.astimezone() takes 2 arguments, found {}",
                        args.len()
                    ),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                let dt = checker.infer(&args[0].value);
                if !is_datetime(&dt) && !matches!(dt, Ty::Unknown) {
                    checker.error(
                        ErrorCode::ZAP4024,
                        format!(
                            "datetime.astimezone() expects a DateTime, found {}",
                            dt.display()
                        ),
                        expr_span(&args[0].value),
                    );
                }
                let tz = checker.infer(&args[1].value);
                if !is_timezone(&tz) && !matches!(tz, Ty::Unknown) {
                    checker.error(
                        ErrorCode::ZAP4024,
                        format!(
                            "datetime.astimezone() expects a TimeZone, found {}",
                            tz.display()
                        ),
                        expr_span(&args[1].value),
                    );
                }
            }
            Some(Ty::Named(DATETIME.to_string(), vec![]))
        }
        // isoformat(x) -> str. Overloaded on the argument type (#1046): a
        // DateTime renders RFC-3339 (offset suffix when aware), a Date renders
        // `YYYY-MM-DD`, a Time renders `HH:MM:SS`.
        // isoformat(x, sep=, timespec=) (#1046/#1749): x positional (DateTime /
        // Date / Time); `sep=` (str, DateTime only) and `timespec=` (str,
        // DateTime / Time) are optional keyword selectors. Bespoke binding (like
        // `replace`), so it is omitted from the seam signatures.
        "isoformat" => {
            if args.is_empty() {
                checker.error(
                    ErrorCode::ZAP4025,
                    "datetime.isoformat() takes a DateTime, Date or Time".to_string(),
                    span,
                );
            } else {
                // The value is the first argument, positional or bound by its
                // seam name `dt=` (back-compat with the old seam binding).
                if !matches!(args[0].name.as_deref(), None | Some("dt")) {
                    checker.error(
                        ErrorCode::ZAP4023,
                        "datetime.isoformat() takes the value as the first argument (dt=)"
                            .to_string(),
                        args[0].span,
                    );
                }
                let x = checker.infer(&args[0].value);
                let (x_dt, x_time, x_date) = (is_datetime(&x), is_time(&x), is_date(&x));
                if !x_dt && !x_time && !x_date && !matches!(x, Ty::Unknown) {
                    checker.error(
                        ErrorCode::ZAP4024,
                        format!(
                            "datetime.isoformat() expects a DateTime, Date or Time, found {}",
                            x.display()
                        ),
                        expr_span(&args[0].value),
                    );
                }
                let mut seen: Vec<&str> = Vec::new();
                for a in &args[1..] {
                    let v = checker.infer(&a.value);
                    match a.name.as_deref() {
                        Some(name @ ("sep" | "timespec")) => {
                            if x_date {
                                checker.error(
                                    ErrorCode::ZAP4023,
                                    "datetime.isoformat() on a Date takes no sep=/timespec="
                                        .to_string(),
                                    a.span,
                                );
                            } else if name == "sep" && x_time {
                                checker.error(
                                    ErrorCode::ZAP4023,
                                    "datetime.isoformat() on a Time takes no sep= (timespec= only)"
                                        .to_string(),
                                    a.span,
                                );
                            }
                            if seen.contains(&name) {
                                checker.error(
                                    ErrorCode::ZAP4023,
                                    format!(
                                        "datetime.isoformat() got multiple values for '{name}'"
                                    ),
                                    a.span,
                                );
                            } else {
                                seen.push(name);
                            }
                            if !matches!(v, Ty::Str | Ty::Unknown) {
                                checker.error(
                                    ErrorCode::ZAP4024,
                                    format!(
                                        "datetime.isoformat() '{name}' must be a str, found {}",
                                        v.display()
                                    ),
                                    expr_span(&a.value),
                                );
                            }
                        }
                        Some(other) => checker.error(
                            ErrorCode::ZAP4023,
                            format!("datetime.isoformat() has no keyword argument '{other}'"),
                            a.span,
                        ),
                        None => checker.error(
                            ErrorCode::ZAP4023,
                            "datetime.isoformat() sep=/timespec= must be keyword arguments"
                                .to_string(),
                            a.span,
                        ),
                    }
                }
            }
            Some(Ty::Str)
        }
        // rfc3339(dt) -> str: the offset-aware DateTime renderer (DateTime only).
        "rfc3339" => {
            expect1(checker, method, args, span, "a DateTime", is_datetime);
            Some(Ty::Str)
        }
        // replace(dt, year=, month=, day=, hour=, minute=, second=) -> DateTime
        // (#1046, D-0226): a copy with some civil fields changed, the zone
        // (offset / is_aware) preserved. The DateTime is positional; every field
        // is an optional keyword (any subset, in any order). Bespoke binding —
        // not the trailing-only seam binder (D-0204), which rejects the interior
        // holes an all-optional surface needs.
        "replace" => {
            let mut ret = Ty::Named(DATETIME.to_string(), vec![]);
            if args.is_empty() {
                checker.error(
                    ErrorCode::ZAP4025,
                    "datetime.replace() takes the value as its first argument".to_string(),
                    span,
                );
            } else {
                if args[0].name.is_some() {
                    checker.error(
                        ErrorCode::ZAP4023,
                        "datetime.replace() takes the value as a positional first argument"
                            .to_string(),
                        args[0].span,
                    );
                }
                let dt = checker.infer(&args[0].value);
                // replace works on a DateTime, Date or Time (#1751); the allowed
                // fields and the result type follow the value's type.
                let (is_dt, is_d, is_t) = (is_datetime(&dt), is_date(&dt), is_time(&dt));
                if !is_dt && !is_d && !is_t && !matches!(dt, Ty::Unknown) {
                    checker.error(
                        ErrorCode::ZAP4024,
                        format!(
                            "datetime.replace() expects a DateTime, Date or Time, found {}",
                            dt.display()
                        ),
                        expr_span(&args[0].value),
                    );
                }
                ret = if is_d {
                    Ty::Named(DATE.to_string(), vec![])
                } else if is_t {
                    Ty::Named(TIME.to_string(), vec![])
                } else {
                    Ty::Named(DATETIME.to_string(), vec![])
                };
                // Date has no time fields / fraction; Time has no date fields.
                let allow_date = is_dt || is_d || matches!(dt, Ty::Unknown);
                let allow_time = is_dt || is_t || matches!(dt, Ty::Unknown);
                let allow_frac = allow_time;
                let mut seen: Vec<&str> = Vec::new();
                for a in &args[1..] {
                    let v = checker.infer(&a.value);
                    match &a.name {
                        None => checker.error(
                            ErrorCode::ZAP4023,
                            "datetime.replace() fields must be keyword arguments \
                             (year=, month=, day=, hour=, minute=, second=, \
                             microsecond=, nanosecond=)"
                                .to_string(),
                            a.span,
                        ),
                        Some(name) => {
                            let is_date_field = matches!(name.as_str(), "year" | "month" | "day");
                            let is_time_field =
                                matches!(name.as_str(), "hour" | "minute" | "second");
                            let is_civil =
                                (allow_date && is_date_field) || (allow_time && is_time_field);
                            let is_fraction =
                                allow_frac && REPLACE_FRACTION_FIELDS.contains(&name.as_str());
                            if !is_civil && !is_fraction {
                                checker.error(
                                    ErrorCode::ZAP4023,
                                    format!("datetime.replace() has no field named '{name}'"),
                                    a.span,
                                );
                            } else if seen.contains(&name.as_str()) {
                                checker.error(
                                    ErrorCode::ZAP4023,
                                    format!(
                                        "datetime.replace() got multiple values for field '{name}'"
                                    ),
                                    a.span,
                                );
                            } else if is_fraction
                                && seen.iter().any(|s| REPLACE_FRACTION_FIELDS.contains(s))
                            {
                                // microsecond= and nanosecond= both set the one
                                // stored fraction — at most one per call (#1148).
                                checker.error(
                                    ErrorCode::ZAP4023,
                                    "datetime.replace() got multiple values for the fractional \
                                     second (pass only one of microsecond= / nanosecond=)"
                                        .to_string(),
                                    a.span,
                                );
                            } else {
                                seen.push(name.as_str());
                            }
                            if !v.is_int() && !matches!(v, Ty::Unknown) {
                                checker.error(
                                    ErrorCode::ZAP4024,
                                    format!(
                                        "datetime.replace() field '{name}' must be an int, found {}",
                                        v.display()
                                    ),
                                    expr_span(&a.value),
                                );
                            }
                        }
                    }
                }
            }
            Some(ret)
        }
        // date(year, month, day) -> Date (#1046): civil-field constructor.
        // Fields are range-validated at runtime (#1746, supersedes D-0226).
        "date" => {
            expect_ints(checker, method, args, span, 3);
            Some(Ty::Named(DATE.to_string(), vec![]))
        }
        // time(hour=0, minute=0, second=0, microsecond=0, nanosecond=0) -> Time
        // (#1046/#1751): CPython `time()` — all civil fields optional (default 0),
        // plus a keyword sub-second (`microsecond=` / `nanosecond=`, at most one).
        "time" => {
            check_civil_ctor(
                checker,
                "time",
                args,
                span,
                &["hour", "minute", "second"],
                0,
            );
            Some(Ty::Named(TIME.to_string(), vec![]))
        }
        // datetime(year, month, day, hour=0, minute=0, second=0, microsecond=0,
        // nanosecond=0) -> DateTime (#1751): CPython `datetime(...)` — a NAIVE
        // value (tzinfo=/fold= are #1752). y/mo/d required, h/mi/s optional
        // positional, plus the keyword sub-second. Range-validated (#1746).
        "datetime" => {
            check_civil_ctor(
                checker,
                "datetime",
                args,
                span,
                &["year", "month", "day", "hour", "minute", "second"],
                3,
            );
            Some(Ty::Named(DATETIME.to_string(), vec![]))
        }
        // to_date(dt) -> Date / to_time(dt) -> Time: the civil date / time-of-day
        // of a DateTime (Python `dt.date()` / `dt.time()`).
        "to_date" => {
            expect1(checker, method, args, span, "a DateTime", is_datetime);
            Some(Ty::Named(DATE.to_string(), vec![]))
        }
        "to_time" => {
            expect1(checker, method, args, span, "a DateTime", is_datetime);
            Some(Ty::Named(TIME.to_string(), vec![]))
        }
        // combine(date, time) -> DateTime: a naive DateTime from a Date + Time
        // (Python `datetime.combine`).
        "combine" => {
            if args.len() != 2 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!("datetime.combine() takes 2 arguments, found {}", args.len()),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                let d = checker.infer(&args[0].value);
                if !is_date(&d) && !matches!(d, Ty::Unknown) {
                    checker.error(
                        ErrorCode::ZAP4024,
                        format!("datetime.combine() expects a Date, found {}", d.display()),
                        expr_span(&args[0].value),
                    );
                }
                let t = checker.infer(&args[1].value);
                if !is_time(&t) && !matches!(t, Ty::Unknown) {
                    checker.error(
                        ErrorCode::ZAP4024,
                        format!("datetime.combine() expects a Time, found {}", t.display()),
                        expr_span(&args[1].value),
                    );
                }
            }
            Some(Ty::Named(DATETIME.to_string(), vec![]))
        }
        // date_today() -> Date: the current local calendar date.
        "date_today" => {
            expect_argc(checker, "datetime", method, args, 0, span);
            Some(Ty::Named(DATE.to_string(), vec![]))
        }
        // (Date) -> int64 field helpers (#1055): weekday (Mon=0), isoweekday
        // (Mon=1), day_of_year (1..=366) — the Date analogues of the DateTime
        // helpers.
        "date_weekday" | "date_isoweekday" | "date_day_of_year" => {
            expect1(checker, method, args, span, "a Date", is_date);
            Some(Ty::Int64)
        }
        // rfc3339_parse(s) -> DateTime: parse `...(Z|±HH:MM)` to an aware value.
        "rfc3339_parse" => {
            expect1(checker, method, args, span, "a str", |t| {
                matches!(t, Ty::Str)
            });
            Some(Ty::Named(DATETIME.to_string(), vec![]))
        }
        // parse_date(s) -> Date / parse_time(s) -> Time (#1744): strict ISO-8601
        // `fromisoformat` equivalents for the standalone civil types; raise a
        // catchable `ValueError` on malformed input.
        "parse_date" => {
            expect1(checker, method, args, span, "a str", |t| {
                matches!(t, Ty::Str)
            });
            Some(Ty::Named(DATE.to_string(), vec![]))
        }
        "parse_time" => {
            expect1(checker, method, args, span, "a str", |t| {
                matches!(t, Ty::Str)
            });
            Some(Ty::Named(TIME.to_string(), vec![]))
        }
        // --- #1751: name-parity constructors, calendar methods, constants ---
        // today() / utcnow() -> DateTime: the current civil time (UTC naive, per
        // D-0056 — `now_local()` is the aware-local variant). Name parity.
        "today" | "utcnow" => {
            expect_argc(checker, "datetime", method, args, 0, span);
            Some(Ty::Named(DATETIME.to_string(), vec![]))
        }
        // utcfromtimestamp(ts) -> DateTime: name parity with `from_timestamp`.
        "utcfromtimestamp" => {
            expect1(
                checker,
                method,
                args,
                span,
                "an int or float timestamp",
                |t| t.is_int() || matches!(t, Ty::Float64 | Ty::Float32 | Ty::UntypedFloat),
            );
            Some(Ty::Named(DATETIME.to_string(), vec![]))
        }
        // date_from_timestamp(ts) -> Date (CPython `date.fromtimestamp`).
        "date_from_timestamp" => {
            expect1(
                checker,
                method,
                args,
                span,
                "an int or float timestamp",
                |t| t.is_int() || matches!(t, Ty::Float64 | Ty::Float32 | Ty::UntypedFloat),
            );
            Some(Ty::Named(DATE.to_string(), vec![]))
        }
        // to_ordinal(x) -> int (proleptic Gregorian ordinal, 0001-01-01 == 1),
        // CPython `.toordinal()`. Accepts a Date or DateTime.
        "to_ordinal" => {
            expect1(checker, method, args, span, "a DateTime or Date", |t| {
                is_datetime(t) || is_date(t)
            });
            Some(Ty::Int64)
        }
        // from_ordinal(n) -> Date (CPython `date.fromordinal`).
        "from_ordinal" => {
            expect1(checker, method, args, span, "an int ordinal", |t| {
                t.is_int()
            });
            Some(Ty::Named(DATE.to_string(), vec![]))
        }
        // isocalendar(x) -> (iso_year, iso_week, iso_weekday), CPython
        // `.isocalendar()`. Accepts a Date or DateTime.
        "isocalendar" => {
            expect1(checker, method, args, span, "a DateTime or Date", |t| {
                is_datetime(t) || is_date(t)
            });
            Some(Ty::Tuple(vec![Ty::Int64, Ty::Int64, Ty::Int64]))
        }
        // from_isocalendar(iso_year, week, weekday) -> Date (CPython
        // `date.fromisocalendar`).
        "from_isocalendar" => {
            expect_ints(checker, method, args, span, 3);
            Some(Ty::Named(DATE.to_string(), vec![]))
        }
        // Constants (CPython `MINYEAR`/`MAXYEAR`/`min`/`max`/`resolution`),
        // exposed as zero-arg module functions.
        "minyear" | "maxyear" => {
            expect_argc(checker, "datetime", method, args, 0, span);
            Some(Ty::Int64)
        }
        "min" | "max" => {
            expect_argc(checker, "datetime", method, args, 0, span);
            Some(Ty::Named(DATETIME.to_string(), vec![]))
        }
        "date_min" | "date_max" => {
            expect_argc(checker, "datetime", method, args, 0, span);
            Some(Ty::Named(DATE.to_string(), vec![]))
        }
        "time_min" | "time_max" => {
            expect_argc(checker, "datetime", method, args, 0, span);
            Some(Ty::Named(TIME.to_string(), vec![]))
        }
        "resolution" => {
            expect_argc(checker, "datetime", method, args, 0, span);
            Some(Ty::Named(DURATION.to_string(), vec![]))
        }
        // resolve(tz, year, month, day, hour, minute, second, fold=0,
        // nanosecond=0) -> DateTime (#1149, #1361): localize a wall clock into
        // `tz`, classifying gap / overlap and selecting the instant with `fold`,
        // and carrying an optional sub-second `nanosecond=` fraction (#1361). The
        // TimeZone is positional first, then six int civil fields; `fold` is an
        // optional trailing int (keyword `fold=` or an 8th positional) and
        // `nanosecond` is keyword-only (`nanosecond=`). Bespoke binding (optional
        // trailing selectors, like `replace`), so it is omitted from the seam
        // signatures.
        "resolve" => {
            let n = args.len();
            if !(7..=9).contains(&n) {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "datetime.resolve() takes a TimeZone, 6 civil fields, and optional \
                         fold= / nanosecond= selectors ({}–{} arguments), found {}",
                        7, 9, n
                    ),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                if args[0].name.is_some() {
                    checker.error(
                        ErrorCode::ZAP4023,
                        "datetime.resolve() takes the TimeZone as a positional first argument"
                            .to_string(),
                        args[0].span,
                    );
                }
                let tz = checker.infer(&args[0].value);
                if !is_timezone(&tz) && !matches!(tz, Ty::Unknown) {
                    checker.error(
                        ErrorCode::ZAP4024,
                        format!(
                            "datetime.resolve() expects a TimeZone, found {}",
                            tz.display()
                        ),
                        expr_span(&args[0].value),
                    );
                }
                let mut seen_fold = false;
                let mut seen_nanosecond = false;
                for (i, a) in args.iter().enumerate().skip(1) {
                    match a.name.as_deref() {
                        // A positional civil field (slots 1..=6) or the optional
                        // 8th positional `fold` (slot 7, kept for back-compat). A
                        // 9th positional (slot >= 8) is rejected: `nanosecond`
                        // must be passed by keyword.
                        None => {
                            if i >= 8 {
                                checker.error(
                                    ErrorCode::ZAP4023,
                                    "datetime.resolve() nanosecond must be passed by keyword \
                                     (nanosecond=)"
                                        .to_string(),
                                    a.span,
                                );
                            } else if i == 7 {
                                seen_fold = true;
                            }
                        }
                        Some("fold") => {
                            if seen_fold {
                                checker.error(
                                    ErrorCode::ZAP4023,
                                    "datetime.resolve() got multiple values for 'fold'".to_string(),
                                    a.span,
                                );
                            }
                            seen_fold = true;
                        }
                        Some("nanosecond") => {
                            if seen_nanosecond {
                                checker.error(
                                    ErrorCode::ZAP4023,
                                    "datetime.resolve() got multiple values for 'nanosecond'"
                                        .to_string(),
                                    a.span,
                                );
                            }
                            seen_nanosecond = true;
                        }
                        Some(name) => {
                            checker.error(
                                ErrorCode::ZAP4023,
                                format!("datetime.resolve() has no keyword argument '{name}'"),
                                a.span,
                            );
                        }
                    }
                    let v = checker.infer(&a.value);
                    if !v.is_int() && !matches!(v, Ty::Unknown) {
                        checker.error(
                            ErrorCode::ZAP4024,
                            format!(
                                "datetime.resolve() civil fields, fold, and nanosecond must be \
                                 ints, found {}",
                                v.display()
                            ),
                            expr_span(&a.value),
                        );
                    }
                }
            }
            Some(Ty::Named(DATETIME.to_string(), vec![]))
        }
        // is_ambiguous(dt) / is_imaginary(dt) -> bool (#1149): does dt's wall
        // clock occur twice (fall-back) / never (spring-forward) in its retained
        // zone. Naive / fixed values are always unique, so both are false.
        "is_ambiguous" | "is_imaginary" => {
            expect1(checker, method, args, span, "a DateTime", is_datetime);
            Some(Ty::Bool)
        }
        // resolve_imaginary(dt) -> DateTime (#1149): shift a gap (imaginary) wall
        // clock forward onto the real post-transition time; other values are
        // returned unchanged (dateutil `resolve_imaginary`).
        "resolve_imaginary" => {
            expect1(checker, method, args, span, "a DateTime", is_datetime);
            Some(Ty::Named(DATETIME.to_string(), vec![]))
        }
        // zone_abbreviation(dt) -> Optional[str] (#1345): the IANA abbreviation
        // of dt's retained named zone at its instant (e.g. `EDT`/`EST`, `CET`/
        // `CEST`), faithful to the bundled tz database — including numeric forms
        // (`-04`, `+0530`) and `LMT` for pre-standard intervals, matching CPython
        // `zoneinfo.tzname()`. A naive, fixed-offset, or unknown value carries no
        // named zone (`zone_id == -1`) and yields `None`. Additive: `strftime`'s
        // `%Z` still renders the numeric offset (`UTC-04:00`) unchanged.
        "zone_abbreviation" => {
            expect1(checker, method, args, span, "a DateTime", is_datetime);
            // `Optional[str]`, un-erased (#1452) so it is payload-compatible with
            // an `Optional[str]` annotation (the old opaque `Named("Optional")` no
            // longer matches the payload-aware `Ty::Optional`).
            Some(Ty::Optional(Box::new(Ty::Str)))
        }
        // tzname(dt) -> Optional[str] (#1752, CPython `dt.tzname()`): a named
        // zone's abbreviation, `UTC`/`UTC±HH:MM` for a fixed offset, `None` naive.
        "tzname" => {
            expect1(checker, method, args, span, "a DateTime", is_datetime);
            Some(Ty::Optional(Box::new(Ty::Str)))
        }
        // --- #1747: internal backings for the DateTime/Date operator methods ---
        // _dt_cmp(a, b) -> int64: instant-based three-way compare (raises
        // TypeError on a naive/aware mismatch). _dt_hash(a) -> int64: an
        // instant-consistent hash.
        "_dt_cmp" => {
            if args.len() != 2 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!("datetime._dt_cmp() takes 2 arguments, found {}", args.len()),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                for a in args {
                    let t = checker.infer(&a.value);
                    if !is_datetime(&t) && !matches!(t, Ty::Unknown) {
                        checker.error(
                            ErrorCode::ZAP4024,
                            format!(
                                "datetime._dt_cmp() expects a DateTime, found {}",
                                t.display()
                            ),
                            expr_span(&a.value),
                        );
                    }
                }
            }
            Some(Ty::Int64)
        }
        "_dt_hash" => {
            expect1(checker, method, args, span, "a DateTime", is_datetime);
            Some(Ty::Int64)
        }
        // _date_add(d, dur) -> Date / _date_diff(a, b) -> Duration: the Date
        // arithmetic backings (day-resolution, CPython `date + timedelta`).
        "_date_add" => {
            if args.len() != 2 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "datetime._date_add() takes 2 arguments, found {}",
                        args.len()
                    ),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                let d = checker.infer(&args[0].value);
                if !is_date(&d) && !matches!(d, Ty::Unknown) {
                    checker.error(
                        ErrorCode::ZAP4024,
                        format!("datetime._date_add() expects a Date, found {}", d.display()),
                        expr_span(&args[0].value),
                    );
                }
                let dur = checker.infer(&args[1].value);
                if !is_duration(&dur) && !matches!(dur, Ty::Unknown) {
                    checker.error(
                        ErrorCode::ZAP4024,
                        format!(
                            "datetime._date_add() expects a Duration, found {}",
                            dur.display()
                        ),
                        expr_span(&args[1].value),
                    );
                }
            }
            Some(Ty::Named(DATE.to_string(), vec![]))
        }
        "_date_diff" => {
            if args.len() != 2 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "datetime._date_diff() takes 2 arguments, found {}",
                        args.len()
                    ),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                for a in args {
                    let t = checker.infer(&a.value);
                    if !is_date(&t) && !matches!(t, Ty::Unknown) {
                        checker.error(
                            ErrorCode::ZAP4024,
                            format!(
                                "datetime._date_diff() expects a Date, found {}",
                                t.display()
                            ),
                            expr_span(&a.value),
                        );
                    }
                }
            }
            Some(Ty::Named(DURATION.to_string(), vec![]))
        }
        _ => None,
    }
}
