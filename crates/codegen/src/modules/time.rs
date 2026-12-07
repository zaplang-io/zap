//! `time` module — runtime-symbol declarations (ticket #99, D-0056).
//!
//! Clocks, sleep, and duration-unit conversions. `zap_time_monotonic_*` read
//! `CLOCK_MONOTONIC`, `zap_time_wall_*` read `CLOCK_REALTIME`; the `*_ns`
//! variants return `int64` nanoseconds and the bare variants `float64` seconds.
//! `zap_time_sleep_seconds`/`_ns` wrap `nanosleep`. The `*_to_ns`/`ns_to_*`
//! helpers convert between a human unit and the `int64`-nanosecond duration
//! representation. See `zaprt.c`.

use super::Cg;

pub(crate) fn declare_rt(cg: &mut Cg) {
    let i = cg.ctx.i64_type();
    let f = cg.ctx.f64_type();
    // clocks
    cg.declare_rt("zap_time_monotonic_ns", &[], Some(i.into()));
    cg.declare_rt("zap_time_monotonic_seconds", &[], Some(f.into()));
    cg.declare_rt("zap_time_wall_ns", &[], Some(i.into()));
    cg.declare_rt("zap_time_wall_seconds", &[], Some(f.into()));
    cg.declare_rt("zap_time_process_cpu_ns", &[], Some(i.into()));
    cg.declare_rt("zap_time_process_cpu_seconds", &[], Some(f.into()));
    cg.declare_rt("zap_time_thread_cpu_ns", &[], Some(i.into()));
    cg.declare_rt("zap_time_thread_cpu_seconds", &[], Some(f.into()));
    let p = cg.ctx.ptr_type(inkwell::AddressSpace::default());
    cg.declare_rt("zap_clock_constant", &[i.into()], Some(i.into()));
    cg.declare_rt("zap_clock_gettime", &[i.into()], Some(f.into()));
    cg.declare_rt("zap_clock_gettime_ns", &[i.into()], Some(i.into()));
    cg.declare_rt("zap_clock_getres", &[i.into()], Some(f.into()));
    cg.declare_rt("zap_clock_info_id", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_clock_info_implementation", &[i.into()], Some(p.into()));
    cg.declare_rt("zap_clock_info_monotonic", &[i.into()], Some(i.into()));
    cg.declare_rt("zap_clock_info_adjustable", &[i.into()], Some(i.into()));
    cg.declare_rt("zap_time_calendar_now", &[], Some(i.into()));
    cg.declare_rt("zap_time_floor_timestamp", &[f.into()], Some(i.into()));
    cg.declare_rt(
        "zap_time_calendar_open",
        &[i.into(), i.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_time_calendar_field",
        &[p.into(), i.into()],
        Some(i.into()),
    );
    cg.declare_rt("zap_time_calendar_zone", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_time_calendar_offset", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_time_calendar_has_offset", &[p.into()], Some(i.into()));
    let civil_fields = [i.into(); 9];
    cg.declare_rt(
        "zap_time_calendar_from_fields",
        &civil_fields,
        Some(p.into()),
    );
    cg.declare_rt("zap_time_mktime", &civil_fields, Some(f.into()));
    cg.declare_rt("zap_time_asctime", &civil_fields, Some(p.into()));
    cg.declare_rt("zap_time_asctime_handle", &[p.into()], Some(p.into()));
    let mut format_fields = civil_fields.to_vec();
    format_fields.extend_from_slice(&[p.into(), i.into(), i.into(), p.into()]);
    cg.declare_rt("zap_time_strftime", &format_fields, Some(p.into()));
    cg.declare_rt(
        "zap_time_strftime_handle",
        &[p.into(), p.into()],
        Some(p.into()),
    );
    cg.declare_rt("zap_time_strptime", &[p.into(), p.into()], Some(p.into()));
    cg.declare_rt("zap_time_tzset", &[], None);
    cg.declare_rt("zap_time_timezone_value", &[i.into()], Some(i.into()));
    cg.declare_rt("zap_time_tzname_open", &[], Some(p.into()));
    cg.declare_rt(
        "zap_time_tzname_part",
        &[p.into(), i.into()],
        Some(p.into()),
    );
    // sleep (blocking nanosleep — native-thread / no-scope fallback)
    cg.declare_rt("zap_time_sleep_seconds", &[f.into()], None);
    cg.declare_rt("zap_time_sleep_ns", &[i.into()], None);
    // cancellable, scheduler-aware sleep (#1357): parks the G on the netpoller
    // timer (frees the M) and raises `Cancelled` on scope cancellation. These
    // are the targets a coroutine `time.sleep*` lowers to; they may raise, so
    // the lowering emits them as `throwing_call`s.
    cg.declare_rt("zap_time_sleep_cancellable_seconds", &[f.into()], None);
    cg.declare_rt("zap_time_sleep_cancellable_ns", &[i.into()], None);
    // one-shot timer channel `time.after(ns)` -> channel[int64] (#1395): makes a
    // cap-1 channel + a detached firing coroutine and returns the channel ptr.
    cg.declare_rt("zap_time_after", &[i.into()], Some(p.into()));
    cg.declare_rt("zap_time_unsigned_to_i64", &[i.into()], Some(i.into()));
    cg.declare_rt(
        "zap_time_fraction_to_ns",
        &[f.into(), i.into()],
        Some(i.into()),
    );
    // duration unit constructors (-> nanoseconds)
    cg.declare_rt("zap_time_seconds_to_ns", &[i.into()], Some(i.into()));
    cg.declare_rt("zap_time_millis_to_ns", &[i.into()], Some(i.into()));
    cg.declare_rt("zap_time_micros_to_ns", &[i.into()], Some(i.into()));
    // duration unit converters (nanoseconds -> unit as float)
    cg.declare_rt("zap_time_ns_to_seconds", &[i.into()], Some(f.into()));
    cg.declare_rt("zap_time_ns_to_millis", &[i.into()], Some(f.into()));
    cg.declare_rt("zap_time_ns_to_micros", &[i.into()], Some(f.into()));
    // human-readable Duration formatting (Go-style, #1055): nanos -> ZapStr*.
    cg.declare_rt("zap_duration_format", &[i.into()], Some(p.into()));
    // Duration timedelta parity (#1750): normalized accessors, Python str,
    // overflow-checked span + combined constructor.
    cg.declare_rt("zap_duration_days", &[i.into()], Some(i.into()));
    cg.declare_rt("zap_duration_seconds", &[i.into()], Some(i.into()));
    cg.declare_rt("zap_duration_micros", &[i.into()], Some(i.into()));
    cg.declare_rt("zap_duration_pystr", &[i.into()], Some(p.into()));
    cg.declare_rt(
        "zap_duration_checked_span",
        &[i.into(), i.into()],
        Some(i.into()),
    );
    cg.declare_rt(
        "zap_duration_from_components",
        &[
            i.into(),
            i.into(),
            i.into(),
            i.into(),
            i.into(),
            i.into(),
            i.into(),
            i.into(),
        ],
        Some(i.into()),
    );
}
