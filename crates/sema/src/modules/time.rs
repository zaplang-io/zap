//! `time` module — sema facet (ticket #99, D-0056).
//!
//! Checks clocks, sleeps, signed-nanosecond `Duration` constructors and the
//! `StructTime` calendar surface. New Python-shaped calls are positional-only.

use zapc_diag::ErrorCode;
use zapc_syntax::ast::Arg;
use zapc_syntax::span::Span;

use super::{expect_argc, expect_typed_args, ModuleCheck, ModuleConst};
use crate::{expr_span, Checker, Ty};

pub(super) const MODULE: ModuleCheck = ModuleCheck {
    name: "time",
    check,
};

pub(super) const MODULE_CONST: ModuleConst = ModuleConst {
    name: "time",
    const_ty,
};

fn const_ty(name: &str) -> Option<Ty> {
    match name {
        "timezone" | "altzone" | "daylight" => Some(Ty::Int64),
        "tzname" => Some(Ty::Tuple(vec![Ty::Str, Ty::Str])),
        _ => zapc_syntax::seam_sigs::time_clock_selector(name).map(|_| Ty::Int64),
    }
}

fn positional_only(checker: &mut Checker, method: &str, args: &[Arg]) {
    for arg in args {
        if arg.name.is_some() {
            checker.error(
                ErrorCode::ZAP4023,
                format!("time.{method}() accepts positional arguments only"),
                arg.span,
            );
        }
    }
}

/// The prelude type name for a duration (#1047, D-0227): shared by `time` and
/// `datetime`, an `int64`-nanosecond value struct.
const DURATION: &str = "Duration";

/// Require exactly one `Duration` argument, inferring it so it is type-checked.
fn expect_duration1(checker: &mut Checker, method: &str, args: &[Arg], span: Span) {
    if args.len() != 1 {
        checker.error(
            ErrorCode::ZAP4025,
            format!("time.{method}() takes 1 argument, found {}", args.len()),
            span,
        );
        for a in args {
            checker.infer(&a.value);
        }
        return;
    }
    let at = checker.infer(&args[0].value);
    if !matches!(&at, Ty::Named(n, _) if n == DURATION) && !matches!(at, Ty::Unknown) {
        checker.error(
            ErrorCode::ZAP4024,
            format!("time.{method}() expects a Duration, found {}", at.display()),
            expr_span(&args[0].value),
        );
    }
}

/// Require an integer, or a real number for APIs that accept fractions.
fn expect_numeric1(
    checker: &mut Checker,
    method: &str,
    args: &[Arg],
    span: Span,
    fractional: bool,
) {
    if args.len() != 1 {
        checker.error(
            ErrorCode::ZAP4025,
            format!("time.{method}() takes 1 argument, found {}", args.len()),
            span,
        );
        for a in args {
            checker.infer(&a.value);
        }
        return;
    }
    let at = checker.infer(&args[0].value);
    let valid =
        at.is_int() || (fractional && matches!(at, Ty::UntypedFloat | Ty::Float32 | Ty::Float64));
    if !valid && !matches!(at, Ty::Unknown) {
        let expected = if fractional {
            "a real number"
        } else {
            "an integer"
        };
        checker.error(
            ErrorCode::ZAP4024,
            format!("time.{method}() expects {expected}, found {}", at.display()),
            expr_span(&args[0].value),
        );
    }
}

fn check(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Option<Ty> {
    // The underscore-prefixed entry points are the `_dur_str` / `_td_*` helpers behind the prelude `Duration` methods (#2483). Outside a
    // compiler-internal (prelude-origin) body fall through to `None`, so the
    // registry reports "module 'time' has no function '…'".
    if method.starts_with('_') && !checker.in_internal_fn {
        return None;
    }
    match method {
        // --- clocks ---
        "monotonic_ns" | "time_ns" | "perf_counter_ns" | "process_time_ns" | "thread_time_ns" => {
            expect_argc(checker, "time", method, args, 0, span);
            Some(Ty::Int64)
        }
        "monotonic" | "time" | "perf_counter" | "process_time" | "thread_time" => {
            expect_argc(checker, "time", method, args, 0, span);
            Some(Ty::Float64)
        }
        "clock_gettime" | "clock_gettime_ns" | "clock_getres" => {
            positional_only(checker, method, args);
            expect_numeric1(checker, method, args, span, false);
            Some(if method == "clock_gettime_ns" {
                Ty::Int64
            } else {
                Ty::Float64
            })
        }
        "get_clock_info" => {
            positional_only(checker, method, args);
            expect_typed_args(checker, "time", method, args, 1, &[Ty::Str], span);
            Some(Ty::Named("ClockInfo".to_string(), vec![]))
        }
        "gmtime" | "localtime" | "ctime" => {
            positional_only(checker, method, args);
            if !args.is_empty() {
                expect_numeric1(checker, method, args, span, true);
            }
            Some(if method == "ctime" {
                Ty::Str
            } else {
                struct_time_ty()
            })
        }
        "struct_time" => {
            positional_only(checker, method, args);
            expect_typed_args(
                checker,
                "time",
                method,
                args,
                1,
                &[Ty::Tuple(vec![Ty::Int64; 9])],
                span,
            );
            Some(struct_time_ty())
        }
        "mktime" | "asctime" => {
            positional_only(checker, method, args);
            expect_typed_args(
                checker,
                "time",
                method,
                args,
                usize::from(method == "mktime"),
                &[struct_time_ty()],
                span,
            );
            Some(if method == "mktime" {
                Ty::Float64
            } else {
                Ty::Str
            })
        }
        "strftime" | "strptime" => {
            positional_only(checker, method, args);
            let formats = if method == "strftime" {
                [Ty::Str, struct_time_ty()]
            } else {
                [Ty::Str, Ty::Str]
            };
            expect_typed_args(checker, "time", method, args, 1, &formats, span);
            Some(if method == "strftime" {
                Ty::Str
            } else {
                struct_time_ty()
            })
        }
        "tzset" => {
            expect_argc(checker, "time", method, args, 0, span);
            Some(Ty::Unit)
        }
        // --- sleep ---
        // time.sleep(seconds): accepts int or float seconds (Python-familiar).
        "sleep" => {
            expect_numeric1(checker, method, args, span, true);
            Some(Ty::Unit)
        }
        // time.sleep_ns(ns): nanosecond-precision sleep (raw int).
        "sleep_ns" => {
            expect_numeric1(checker, method, args, span, false);
            Some(Ty::Unit)
        }
        // time.sleep_for(d): sleep for a Duration (#1047, D-0227).
        "sleep_for" => {
            expect_duration1(checker, "sleep_for", args, span);
            Some(Ty::Unit)
        }
        // time.format(d) -> str: a human-readable Duration (Go-style, #1055).
        "format" => {
            expect_duration1(checker, "format", args, span);
            Some(Ty::Str)
        }
        // time.after(d) -> channel[int64] (#1395): a one-shot timer channel for
        // `select`. Fires once after the Duration, delivering the monotonic-ns
        // instant at which it fired (Go `time.After` shape).
        "after" => {
            expect_duration1(checker, "after", args, span);
            Some(Ty::Chan(Box::new(Ty::Int64)))
        }
        // time.ticker(d) -> Ticker (#1409): a stoppable periodic timer. Returns
        // the prelude `Ticker` handle (receive channel `chan` + `stop()`); each
        // tick delivers the monotonic-ns instant, on a fixed schedule.
        "ticker" => {
            expect_duration1(checker, "ticker", args, span);
            Some(Ty::Named("Ticker".to_string(), vec![]))
        }
        // time.since(start_ns) -> Duration: elapsed since a saved monotonic_ns()
        // reading, as a typed Duration (#1055).
        "since" => {
            expect_numeric1(checker, method, args, span, false);
            Some(Ty::Named(DURATION.to_string(), vec![]))
        }
        // --- duration unit constructors (-> Duration, #1047) ---
        "seconds" | "millis" | "micros" | "nanos" => {
            expect_numeric1(checker, method, args, span, method != "nanos");
            Some(Ty::Named(DURATION.to_string(), vec![]))
        }
        // --- duration unit converters (Duration -> unit as float, #1047) ---
        "to_seconds" | "to_millis" | "to_micros" => {
            expect_duration1(checker, method, args, span);
            Some(Ty::Float64)
        }
        // --- timedelta parity (#1750) ---
        // time.duration(weeks=, days=, hours=, minutes=, seconds=,
        // milliseconds=, microseconds=, nanoseconds=) -> Duration: the combined
        // keyword constructor (CPython `timedelta(...)`). All optional ints,
        // default 0; raises OverflowError past the ~292-year int64-ns range.
        // Bespoke all-optional-keyword binding (the trailing-only seam binder
        // rejects the interior holes), so it is omitted from the seam signatures.
        "duration" => {
            const FIELDS: [&str; 8] = [
                "weeks",
                "days",
                "hours",
                "minutes",
                "seconds",
                "milliseconds",
                "microseconds",
                "nanoseconds",
            ];
            let mut seen: Vec<&str> = Vec::new();
            for a in args {
                let v = checker.infer(&a.value);
                match &a.name {
                    None => checker.error(
                        ErrorCode::ZAP4023,
                        "time.duration() components must be keyword arguments \
                         (weeks=, days=, hours=, minutes=, seconds=, \
                         milliseconds=, microseconds=, nanoseconds=)"
                            .to_string(),
                        a.span,
                    ),
                    Some(name) => {
                        if !FIELDS.contains(&name.as_str()) {
                            checker.error(
                                ErrorCode::ZAP4023,
                                format!("time.duration() has no component '{name}'"),
                                a.span,
                            );
                        } else if seen.contains(&name.as_str()) {
                            checker.error(
                                ErrorCode::ZAP4023,
                                format!("time.duration() got multiple values for '{name}'"),
                                a.span,
                            );
                        } else {
                            seen.push(name.as_str());
                        }
                        if !v.is_int() && !matches!(v, Ty::Unknown) {
                            checker.error(
                                ErrorCode::ZAP4024,
                                format!(
                                    "time.duration() component '{name}' must be an int, found {}",
                                    v.display()
                                ),
                                expr_span(&a.value),
                            );
                        }
                    }
                }
            }
            Some(Ty::Named(DURATION.to_string(), vec![]))
        }
        // Internal: Python-normalized `timedelta` accessors backing the prelude
        // `Duration.days()` / `.seconds()` / `.microseconds()` methods (#1750) —
        // days (signed), seconds (0..86399), microseconds (0..999999). Underscore
        // names, since the public `time.seconds`/`micros` are the unit
        // constructors; the accessors are Duration methods (`d.seconds()`). Not
        // public surface.
        "_td_days" | "_td_seconds" | "_td_micros" => {
            expect_duration1(checker, method, args, span);
            Some(Ty::Int64)
        }
        // Internal: `str(Duration)` backing for the prelude `Duration.__str__`
        // (#1750). Not public surface.
        "_dur_str" => {
            expect_duration1(checker, method, args, span);
            Some(Ty::Str)
        }
        _ => None,
    }
}

fn struct_time_ty() -> Ty {
    Ty::Named("StructTime".to_string(), vec![])
}
