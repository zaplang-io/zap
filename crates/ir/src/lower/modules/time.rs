//! `time` module — lowering facet (ticket #99, D-0056; `Duration` #1047/D-0227).
//!
//! The clocks and sleeps lower to one backing `zap_time_*` runtime call (see
//! `zaprt.c`). A **duration is the prelude `Duration` value struct** (one
//! `int64 nanos` field, #1047): the unit constructors (`seconds`/`millis`/
//! `micros`/`nanos`) compute nanoseconds (reusing the existing `*_to_ns`
//! runtime entries) and **wrap** the result in a `Duration`; the converters
//! (`to_seconds`/…) and `sleep_for` **unwrap** `nanos` and reuse the existing
//! `ns_to_*` / `sleep_ns` entries. So the `Duration` migration adds no runtime
//! code — only struct wrap/unwrap in the lowering.

use zapc_syntax::ast;

use super::{ModuleConst, ModuleLower};
use crate::ir::*;
use crate::lower::{err, FnLower, LowerError};

/// Resolve the prelude `Duration` struct id (injected whenever the `time` or
/// `datetime` surface is used).
fn duration_sid(lowerer: &FnLower) -> Result<u32, LowerError> {
    lowerer
        .ctx
        .ids
        .get("Duration")
        .copied()
        .ok_or_else(|| err("Duration struct unavailable (built-in prelude missing)"))
}

/// Wrap an `int64`-nanosecond value in a fresh `Duration` value struct.
fn wrap_duration(lowerer: &mut FnLower, nanos: Value) -> Result<(Value, Ty), LowerError> {
    let sid = duration_sid(lowerer)?;
    let dest = lowerer.new_value(Ty::Struct(sid));
    lowerer.emit(Inst::StructNew { dest, sid });
    lowerer.emit(Inst::FieldSet {
        base: dest,
        sid,
        idx: 0,
        val: nanos,
    });
    Ok((dest, Ty::Struct(sid)))
}

/// Read the `nanos` field of a `Duration` argument.
fn unwrap_duration(lowerer: &mut FnLower, arg: &ast::Arg) -> Result<Value, LowerError> {
    let sid = duration_sid(lowerer)?;
    let (base, _) = lowerer.expr(&arg.value)?;
    Ok(lowerer.field_get(base, sid, 0, Ty::I64))
}

/// Resolve the prelude `Ticker` struct id (injected whenever the `time` surface
/// or the `Ticker` type is referenced). Used by `time.ticker` (#1409).
fn ticker_sid(lowerer: &FnLower) -> Result<u32, LowerError> {
    lowerer
        .ctx
        .ids
        .get("Ticker")
        .copied()
        .ok_or_else(|| err("Ticker struct unavailable (built-in prelude missing)"))
}

/// Emit `zap_chan_new(1)` — a fresh cap-1 buffered `channel[int64]`. Used to
/// build the two timer channels a `Ticker` owns.
fn new_cap1_i64_chan(lowerer: &mut FnLower) -> Value {
    let ch = lowerer.new_value(Ty::Chan(Elem::I64));
    let cap = lowerer.iconst(Ty::I64, 1);
    lowerer.emit(Inst::Call {
        dest: Some(ch),
        func: "zap_chan_new".to_string(),
        args: vec![cap],
    });
    ch
}

pub(super) const MODULE: ModuleLower = ModuleLower {
    name: "time",
    lower,
};

pub(super) const MODULE_CONST: ModuleConst = ModuleConst {
    name: "time",
    lower: const_lower,
};

fn const_lower(lowerer: &mut FnLower, name: &str) -> Option<(Value, Ty)> {
    if let Some(field) = match name {
        "timezone" => Some(0),
        "altzone" => Some(1),
        "daylight" => Some(2),
        _ => None,
    } {
        let field = lowerer.iconst(Ty::I64, field);
        return Some(call_value(
            lowerer,
            "zap_time_timezone_value",
            vec![field],
            Ty::I64,
        ));
    }
    if name == "tzname" {
        let (handle, _) = call_value(lowerer, "zap_time_tzname_open", vec![], Ty::Ptr);
        let sid = lowerer
            .ctx
            .tuples
            .borrow_mut()
            .intern(vec![Ty::Ptr, Ty::Ptr]);
        let dest = lowerer.new_value(Ty::Struct(sid));
        lowerer.emit(Inst::StructNew { dest, sid });
        for idx in 0..2 {
            let flag = lowerer.iconst(Ty::I64, i64::from(idx));
            let (val, _) = call_value(lowerer, "zap_time_tzname_part", vec![handle, flag], Ty::Ptr);
            lowerer.emit(Inst::FieldSet {
                base: dest,
                sid,
                idx,
                val,
            });
        }
        return Some((dest, Ty::Struct(sid)));
    }
    let selector = zapc_syntax::seam_sigs::time_clock_selector(name)?;
    let selector = lowerer.iconst(Ty::I64, selector);
    Some(call_throwing(
        lowerer,
        "zap_clock_constant",
        vec![selector],
        Ty::I64,
    ))
}

fn clock_info(lowerer: &mut FnLower, name: Value) -> Result<(Value, Ty), LowerError> {
    let sid = *lowerer
        .ctx
        .ids
        .get("ClockInfo")
        .ok_or_else(|| err("ClockInfo prelude missing"))?;
    let (id, _) = call_throwing(lowerer, "zap_clock_info_id", vec![name], Ty::I64);
    let (resolution, _) = call_throwing(lowerer, "zap_clock_getres", vec![id], Ty::F64);
    let dest = lowerer.new_value(Ty::Struct(sid));
    lowerer.emit(Inst::StructNew { dest, sid });
    for (idx, (func, ret)) in [
        ("zap_clock_info_implementation", Ty::Ptr),
        ("zap_clock_info_monotonic", Ty::I64),
        ("zap_clock_info_adjustable", Ty::I64),
    ]
    .into_iter()
    .enumerate()
    {
        let value = lowerer.new_value(ret);
        lowerer.emit(Inst::Call {
            dest: Some(value),
            func: func.to_string(),
            args: vec![id],
        });
        let val = if ret == Ty::I64 {
            lowerer.truthy(value, ret)
        } else {
            value
        };
        lowerer.emit(Inst::FieldSet {
            base: dest,
            sid,
            idx: idx as u32,
            val,
        });
    }
    lowerer.emit(Inst::FieldSet {
        base: dest,
        sid,
        idx: 3,
        val: resolution,
    });
    Ok((dest, Ty::Struct(sid)))
}

fn call_value(lowerer: &mut FnLower, func: &str, args: Vec<Value>, ret: Ty) -> (Value, Ty) {
    let dest = lowerer.new_value(ret);
    lowerer.emit(Inst::Call {
        dest: Some(dest),
        func: func.to_string(),
        args,
    });
    (dest, ret)
}

fn call0(lowerer: &mut FnLower, func: &str, ret: Ty) -> (Value, Ty) {
    call_value(lowerer, func, vec![], ret)
}

fn call_throwing(lowerer: &mut FnLower, func: &str, args: Vec<Value>, ret: Ty) -> (Value, Ty) {
    let dest = lowerer.new_value(ret);
    lowerer.throwing_call(Some(dest), func, args);
    (dest, ret)
}

fn struct_time_sid(lowerer: &FnLower) -> Result<u32, LowerError> {
    lowerer
        .ctx
        .ids
        .get("StructTime")
        .copied()
        .ok_or_else(|| err("StructTime prelude missing"))
}

fn calendar_fields(lowerer: &mut FnLower, base: Value, sid: u32) -> Vec<Value> {
    (0..9)
        .map(|idx| lowerer.field_get(base, sid, idx, Ty::I64))
        .collect()
}

fn calendar_result(lowerer: &mut FnLower, handle: Value) -> Result<(Value, Ty), LowerError> {
    let sid = struct_time_sid(lowerer)?;
    let mut fields = Vec::with_capacity(12);
    for idx in 0..9 {
        let index = lowerer.iconst(Ty::I64, idx);
        fields.push(
            call_value(
                lowerer,
                "zap_time_calendar_field",
                vec![handle, index],
                Ty::I64,
            )
            .0,
        );
    }
    fields.push(call_value(lowerer, "zap_time_calendar_zone", vec![handle], Ty::Ptr).0);
    fields.push(call_value(lowerer, "zap_time_calendar_offset", vec![handle], Ty::I64).0);
    let (known, ty) = call_value(
        lowerer,
        "zap_time_calendar_has_offset",
        vec![handle],
        Ty::I64,
    );
    fields.push(lowerer.truthy(known, ty));
    let dest = lowerer.new_value(Ty::Struct(sid));
    lowerer.emit(Inst::StructNew { dest, sid });
    for (idx, val) in fields.into_iter().enumerate() {
        lowerer.emit(Inst::FieldSet {
            base: dest,
            sid,
            idx: idx as u32,
            val,
        });
    }
    Ok((dest, Ty::Struct(sid)))
}

fn calendar_open(
    lowerer: &mut FnLower,
    args: &[ast::Arg],
    local: bool,
) -> Result<Value, LowerError> {
    let seconds = if let Some(arg) = args.first() {
        let (value, ty) = lowerer.expr(&arg.value)?;
        if ty.is_float() {
            let value = lowerer.as_f64(value, ty);
            call_throwing(lowerer, "zap_time_floor_timestamp", vec![value], Ty::I64).0
        } else {
            checked_i64(lowerer, value, ty)
        }
    } else {
        call_throwing(lowerer, "zap_time_calendar_now", vec![], Ty::I64).0
    };
    let local = lowerer.iconst(Ty::I64, i64::from(local));
    Ok(call_throwing(
        lowerer,
        "zap_time_calendar_open",
        vec![seconds, local],
        Ty::Ptr,
    )
    .0)
}

/// Lower the single argument and coerce it to `to`.
fn arg1(lowerer: &mut FnLower, args: &[ast::Arg], to: Ty) -> Result<Value, LowerError> {
    let (v, vt) = lowerer.expr(&args[0].value)?;
    Ok(if to == Ty::I64 {
        checked_i64(lowerer, v, vt)
    } else {
        lowerer.coerce(v, vt, to)
    })
}

fn checked_i64(lowerer: &mut FnLower, value: Value, ty: Ty) -> Value {
    if ty == Ty::U64 {
        let signed = lowerer.new_value(Ty::I64);
        lowerer.throwing_call(Some(signed), "zap_time_unsigned_to_i64", vec![value]);
        signed
    } else {
        lowerer.convert(value, ty, Ty::I64)
    }
}

/// Emit a one-argument void runtime call that **may raise** (so it must be an
/// `invoke`/`throwing_call`, not a plain `Call`, or an enclosing `try` could not
/// catch the exception — see the cancellable sleeps below, which raise
/// `Cancelled` when the owning scope is cancelled during the wait).
fn call1_void_throwing(
    lowerer: &mut FnLower,
    func: &str,
    args: &[ast::Arg],
    at: Ty,
) -> Result<(Value, Ty), LowerError> {
    let a = arg1(lowerer, args, at)?;
    lowerer.throwing_call(None, func, vec![a]);
    Ok((lowerer.iconst(Ty::I32, 0), Ty::I32))
}

fn lower(
    lowerer: &mut FnLower,
    method: &str,
    args: &[ast::Arg],
) -> Result<Option<(Value, Ty)>, LowerError> {
    let r = match method {
        // clocks
        "monotonic_ns" | "perf_counter_ns" => call0(lowerer, "zap_time_monotonic_ns", Ty::I64),
        "monotonic" | "perf_counter" => call0(lowerer, "zap_time_monotonic_seconds", Ty::F64),
        "time_ns" => call0(lowerer, "zap_time_wall_ns", Ty::I64),
        "time" => call0(lowerer, "zap_time_wall_seconds", Ty::F64),
        "process_time" => call_throwing(lowerer, "zap_time_process_cpu_seconds", vec![], Ty::F64),
        "process_time_ns" => call_throwing(lowerer, "zap_time_process_cpu_ns", vec![], Ty::I64),
        "thread_time" => call_throwing(lowerer, "zap_time_thread_cpu_seconds", vec![], Ty::F64),
        "thread_time_ns" => call_throwing(lowerer, "zap_time_thread_cpu_ns", vec![], Ty::I64),
        "clock_gettime" | "clock_gettime_ns" | "clock_getres" => {
            let id = arg1(lowerer, args, Ty::I64)?;
            let (func, ret) = match method {
                "clock_gettime" => ("zap_clock_gettime", Ty::F64),
                "clock_gettime_ns" => ("zap_clock_gettime_ns", Ty::I64),
                _ => ("zap_clock_getres", Ty::F64),
            };
            call_throwing(lowerer, func, vec![id], ret)
        }
        "get_clock_info" => {
            let name = arg1(lowerer, args, Ty::Ptr)?;
            clock_info(lowerer, name)?
        }
        "gmtime" | "localtime" => {
            let handle = calendar_open(lowerer, args, method == "localtime")?;
            calendar_result(lowerer, handle)?
        }
        "ctime" => {
            let handle = calendar_open(lowerer, args, true)?;
            call_value(lowerer, "zap_time_asctime_handle", vec![handle], Ty::Ptr)
        }
        "asctime" if args.is_empty() => {
            let handle = calendar_open(lowerer, args, true)?;
            call_value(lowerer, "zap_time_asctime_handle", vec![handle], Ty::Ptr)
        }
        "mktime" | "asctime" => {
            let (value, _) = lowerer.expr(&args[0].value)?;
            let sid = struct_time_sid(lowerer)?;
            let fields = calendar_fields(lowerer, value, sid);
            if method == "mktime" {
                call_throwing(lowerer, "zap_time_mktime", fields, Ty::F64)
            } else {
                call_throwing(lowerer, "zap_time_asctime", fields, Ty::Ptr)
            }
        }
        "struct_time" => {
            let (tuple, ty) = lowerer.expr(&args[0].value)?;
            let Ty::Struct(sid) = ty else {
                return Err(err("time.struct_time requires a tuple"));
            };
            let field_types = lowerer
                .ctx
                .tuples
                .borrow()
                .fields(sid)
                .ok_or_else(|| err("time.struct_time requires a tuple"))?;
            let fields = field_types
                .into_iter()
                .enumerate()
                .map(|(index, ty)| {
                    let field = lowerer.field_get(tuple, sid, index as u32, ty);
                    lowerer.coerce(field, ty, Ty::I64)
                })
                .collect();
            let handle = call_throwing(lowerer, "zap_time_calendar_from_fields", fields, Ty::Ptr).0;
            calendar_result(lowerer, handle)?
        }
        "strftime" => {
            let format = arg1(lowerer, args, Ty::Ptr)?;
            if let Some(arg) = args.get(1) {
                let (value, _) = lowerer.expr(&arg.value)?;
                let sid = struct_time_sid(lowerer)?;
                let mut fields = calendar_fields(lowerer, value, sid);
                fields.push(lowerer.field_get(value, sid, 9, Ty::Ptr));
                fields.push(lowerer.field_get(value, sid, 10, Ty::I64));
                let aware = lowerer.field_get(value, sid, 11, Ty::I1);
                fields.push(lowerer.coerce(aware, Ty::I1, Ty::I64));
                fields.push(format);
                call_throwing(lowerer, "zap_time_strftime", fields, Ty::Ptr)
            } else {
                let handle = calendar_open(lowerer, &[], true)?;
                call_value(
                    lowerer,
                    "zap_time_strftime_handle",
                    vec![handle, format],
                    Ty::Ptr,
                )
            }
        }
        "strptime" => {
            let input = arg1(lowerer, args, Ty::Ptr)?;
            let format = if let Some(arg) = args.get(1) {
                let (value, ty) = lowerer.expr(&arg.value)?;
                lowerer.coerce(value, ty, Ty::Ptr)
            } else {
                let dest = lowerer.new_value(Ty::Ptr);
                lowerer.emit(Inst::NullConst { dest });
                dest
            };
            let handle =
                call_throwing(lowerer, "zap_time_strptime", vec![input, format], Ty::Ptr).0;
            calendar_result(lowerer, handle)?
        }
        "tzset" => {
            lowerer.emit(Inst::Call {
                dest: None,
                func: "zap_time_tzset".to_string(),
                args: vec![],
            });
            (lowerer.iconst(Ty::I32, 0), Ty::I32)
        }
        // sleep (raw-number forms). Scheduler-aware + cancellable (#1357): on a
        // coroutine with an owning scope these park the G (freeing the M) and
        // raise `Cancelled` if the scope is cancelled mid-wait, so they are
        // `throwing_call`s; on a native thread / no scope they fall back to the
        // blocking nanosleep inside the runtime.
        "sleep" => {
            return call1_void_throwing(
                lowerer,
                "zap_time_sleep_cancellable_seconds",
                args,
                Ty::F64,
            )
            .map(Some)
        }
        "sleep_ns" => {
            return call1_void_throwing(lowerer, "zap_time_sleep_cancellable_ns", args, Ty::I64)
                .map(Some)
        }
        // sleep_for(d: Duration): unwrap nanos, reuse the cancellable ns sleep.
        "sleep_for" => {
            let nanos = unwrap_duration(lowerer, &args[0])?;
            lowerer.throwing_call(None, "zap_time_sleep_cancellable_ns", vec![nanos]);
            (lowerer.iconst(Ty::I32, 0), Ty::I32)
        }
        // after(d: Duration) -> channel[int64] (#1395): a one-shot timer channel.
        // Unwrap nanos and hand to the runtime, which makes a cap-1 buffered
        // channel and a detached firing coroutine that delivers the fire instant
        // once. This returns the channel immediately (it does not park here), so
        // it is a plain `Call`, not a `throwing_call`. The element is the fire
        // monotonic-ns timestamp (`Elem::I64`).
        "after" => {
            let nanos = unwrap_duration(lowerer, &args[0])?;
            let d = lowerer.new_value(Ty::Chan(Elem::I64));
            lowerer.emit(Inst::Call {
                dest: Some(d),
                func: "zap_time_after".to_string(),
                args: vec![nanos],
            });
            (d, Ty::Chan(Elem::I64))
        }
        // ticker(d: Duration) -> Ticker (#1409): a stoppable periodic timer.
        // Build the tick stream `chan` and the `_done` stop signal (both cap-1
        // int64 channels), spawn the prelude firing loop `__ticker_fire` over
        // them DETACHED (so a never-stopped ticker neither joins at program exit
        // nor stalls it — it is terminated at exit), and wrap both channels in
        // the prelude `Ticker` handle (field 0 = `chan`, field 1 = `_done`). The
        // loop, the drop-on-slow send, and `stop()` live in the Zap prelude; this
        // only assembles the handle around the existing channel/spawn primitives.
        "ticker" => {
            let nanos = unwrap_duration(lowerer, &args[0])?;
            let out = new_cap1_i64_chan(lowerer);
            let done = new_cap1_i64_chan(lowerer);
            lowerer.emit(Inst::Spawn {
                func: "__ticker_fire".to_string(),
                args: vec![out, done, nanos],
                name: None,
                owner: Owner::Detached,
            });
            let sid = ticker_sid(lowerer)?;
            let dest = lowerer.new_value(Ty::Struct(sid));
            lowerer.emit(Inst::StructNew { dest, sid });
            lowerer.emit(Inst::FieldSet {
                base: dest,
                sid,
                idx: 0,
                val: out,
            });
            lowerer.emit(Inst::FieldSet {
                base: dest,
                sid,
                idx: 1,
                val: done,
            });
            (dest, Ty::Struct(sid))
        }
        // duration unit constructors (-> Duration, #1047): compute nanoseconds
        // via the existing runtime entries, then wrap.
        "seconds" | "millis" | "micros" => {
            let (value, ty) = lowerer.expr(&args[0].value)?;
            let (function, arguments) = if ty.is_float() {
                let scale = match method {
                    "seconds" => 1_000_000_000,
                    "millis" => 1_000_000,
                    _ => 1_000,
                };
                let value = lowerer.as_f64(value, ty);
                let scale = lowerer.iconst(Ty::I64, scale);
                ("zap_time_fraction_to_ns", vec![value, scale])
            } else {
                let function = match method {
                    "seconds" => "zap_time_seconds_to_ns",
                    "millis" => "zap_time_millis_to_ns",
                    _ => "zap_time_micros_to_ns",
                };
                (function, vec![checked_i64(lowerer, value, ty)])
            };
            let ns = lowerer.new_value(Ty::I64);
            lowerer.throwing_call(Some(ns), function, arguments);
            return wrap_duration(lowerer, ns).map(Some);
        }
        // nanos(n): the identity on nanoseconds, wrapped.
        "nanos" => {
            let n = arg1(lowerer, args, Ty::I64)?;
            return wrap_duration(lowerer, n).map(Some);
        }
        // time.format(d) -> str: Go-style human-readable Duration (#1055).
        "format" => {
            let nanos = unwrap_duration(lowerer, &args[0])?;
            let d = lowerer.new_value(Ty::Ptr);
            lowerer.emit(Inst::Call {
                dest: Some(d),
                func: "zap_duration_format".to_string(),
                args: vec![nanos],
            });
            (d, Ty::Ptr)
        }
        // time.since(start_ns) -> Duration: (monotonic_ns() - start_ns), wrapped.
        "since" => {
            let start = arg1(lowerer, args, Ty::I64)?;
            let now = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Call {
                dest: Some(now),
                func: "zap_time_monotonic_ns".to_string(),
                args: vec![],
            });
            let delta = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Bin {
                dest: delta,
                op: BinOp::Sub,
                lhs: now,
                rhs: start,
            });
            return wrap_duration(lowerer, delta).map(Some);
        }
        // duration unit converters (Duration -> unit as float, #1047): unwrap
        // nanos, reuse the existing ns->unit runtime entries.
        "to_seconds" | "to_millis" | "to_micros" => {
            let nanos = unwrap_duration(lowerer, &args[0])?;
            let func = match method {
                "to_seconds" => "zap_time_ns_to_seconds",
                "to_millis" => "zap_time_ns_to_millis",
                _ => "zap_time_ns_to_micros",
            };
            let d = lowerer.new_value(Ty::F64);
            lowerer.emit(Inst::Call {
                dest: Some(d),
                func: func.to_string(),
                args: vec![nanos],
            });
            (d, Ty::F64)
        }
        // time.duration(weeks=, days=, hours=, minutes=, seconds=,
        // milliseconds=, microseconds=, nanoseconds=) -> Duration (#1750): read
        // each keyword component (default 0), combine with overflow checking,
        // then wrap. The runtime raises OverflowError past the int64-ns range.
        "duration" => {
            let order = [
                "weeks",
                "days",
                "hours",
                "minutes",
                "seconds",
                "milliseconds",
                "microseconds",
                "nanoseconds",
            ];
            let mut comps: Vec<Value> = Vec::with_capacity(8);
            for field in order {
                let val = match args.iter().find(|a| a.name.as_deref() == Some(field)) {
                    Some(a) => {
                        let (v, vt) = lowerer.expr(&a.value)?;
                        lowerer.coerce(v, vt, Ty::I64)
                    }
                    None => lowerer.iconst(Ty::I64, 0),
                };
                comps.push(val);
            }
            let ns = lowerer.new_value(Ty::I64);
            lowerer.throwing_call(Some(ns), "zap_duration_from_components", comps);
            return wrap_duration(lowerer, ns).map(Some);
        }
        // Internal Python-normalized Duration accessors backing the prelude
        // `Duration.days()`/`.seconds()`/`.microseconds()` methods (#1750).
        "_td_days" | "_td_seconds" | "_td_micros" => {
            let nanos = unwrap_duration(lowerer, &args[0])?;
            let func = match method {
                "_td_days" => "zap_duration_days",
                "_td_seconds" => "zap_duration_seconds",
                _ => "zap_duration_micros",
            };
            let d = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Call {
                dest: Some(d),
                func: func.to_string(),
                args: vec![nanos],
            });
            (d, Ty::I64)
        }
        // Internal: `str(Duration)` backing for `Duration.__str__` (#1750).
        "_dur_str" => {
            let nanos = unwrap_duration(lowerer, &args[0])?;
            let d = lowerer.new_value(Ty::Ptr);
            lowerer.emit(Inst::Call {
                dest: Some(d),
                func: "zap_duration_pystr".to_string(),
                args: vec![nanos],
            });
            (d, Ty::Ptr)
        }
        _ => return Ok(None),
    };
    Ok(Some(r))
}
