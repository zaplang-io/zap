//! `datetime` module — runtime-symbol declarations (ticket #99, D-0056).
//!
//! Civil-time conversions over a Unix timestamp. The six `zap_datetime_<field>
//! (ts, is_local)` getters decompose a timestamp into calendar components (UTC
//! when `is_local == 0`, else local time) and back `datetime.from_timestamp` /
//! `now` / `parse`. `zap_datetime_to_unix(y,mo,d,h,mi,s)` recomposes a UTC
//! timestamp; `zap_datetime_format_iso(...)` renders an ISO-8601 `ZapStr*`;
//! `zap_datetime_parse_iso(ZapStr*)` parses ISO-8601 to a UTC timestamp;
//! `zap_datetime_strptime(ZapStr* s, ZapStr* fmt)` parses `s` against a
//! strftime-style `fmt` to a UTC timestamp — the inverse of `strftime`, and the
//! basis for the AWS SigV4 / iso8601 / rfc822 parse forms (#338);
//! `zap_datetime_now_unix()` is the current wall-clock time in whole seconds.
//! See `zaprt.c`.

use super::Cg;

pub(crate) fn declare_rt(cg: &mut Cg) {
    let i = cg.ctx.i64_type();
    let p = cg.ctx.ptr_type(inkwell::AddressSpace::default());
    // component getters: (ts, is_local) -> field
    for g in [
        "zap_datetime_year",
        "zap_datetime_month",
        "zap_datetime_day",
        "zap_datetime_hour",
        "zap_datetime_minute",
        "zap_datetime_second",
    ] {
        cg.declare_rt(g, &[i.into(), i.into()], Some(i.into()));
    }
    cg.declare_rt("zap_datetime_now_unix", &[], Some(i.into()));
    // (year, month, day, hour, minute, second) -> unix seconds
    let six = [i.into(), i.into(), i.into(), i.into(), i.into(), i.into()];
    cg.declare_rt("zap_datetime_to_unix", &six, Some(i.into()));
    // Field helpers (#974, D-0221): (y,mo,d,h,mi,s) -> int64 weekday / day-of-year.
    cg.declare_rt("zap_datetime_weekday", &six, Some(i.into()));
    cg.declare_rt("zap_datetime_day_of_year", &six, Some(i.into()));
    cg.declare_rt("zap_datetime_format_iso", &six, Some(p.into()));
    // (year, month, day, hour, minute, second, fmt: ZapStr*, offset, is_aware,
    // nanos, zone_id) -> ZapStr* (#286; offset/aware/zone feed %z/%Z/%f, #1045/
    // #1749).
    let six_fmt_tz = [
        i.into(),
        i.into(),
        i.into(),
        i.into(),
        i.into(),
        i.into(),
        p.into(),
        i.into(),
        i.into(),
        i.into(),
        i.into(),
    ];
    cg.declare_rt("zap_datetime_strftime", &six_fmt_tz, Some(p.into()));
    cg.declare_rt("zap_datetime_parse_iso", &[p.into()], Some(i.into()));
    // Fractional-second (nanoseconds-of-second) of an ISO/RFC-3339 string (#1148).
    cg.declare_rt("zap_datetime_parse_nanos", &[p.into()], Some(i.into()));
    // Subsecond carry/borrow (#1148): (base_nanos, delta_nanos) -> floored
    // whole-second carry / normalized nanoseconds-of-second.
    cg.declare_rt(
        "zap_datetime_nanos_carry",
        &[i.into(), i.into()],
        Some(i.into()),
    );
    cg.declare_rt(
        "zap_datetime_nanos_of_second",
        &[i.into(), i.into()],
        Some(i.into()),
    );
    // (str: ZapStr*, fmt: ZapStr*) -> unix seconds (#338)
    cg.declare_rt(
        "zap_datetime_strptime",
        &[p.into(), p.into()],
        Some(i.into()),
    );

    // Timezone database (#1045, D-0225).
    // Host UTC offset (seconds) at a given instant — for the `*_local` paths.
    cg.declare_rt("zap_datetime_local_offset", &[i.into()], Some(i.into()));
    // The host system's configured local zone as a bundled IANA name (#1171),
    // raising when it cannot be resolved (throwing).
    cg.declare_rt("zap_datetime_local_zone_name", &[], Some(p.into()));
    // (y,mo,d,h,mi,s, offset, is_aware, nanos, sep, timespec) -> RFC-3339/ISO
    // ZapStr* (offset suffix when aware, fraction per #1148, sep/timespec per
    // #1749).
    let six_and_tz_frac = [
        i.into(),
        i.into(),
        i.into(),
        i.into(),
        i.into(),
        i.into(),
        i.into(),
        i.into(),
        i.into(),
        i.into(),
        i.into(),
    ];
    cg.declare_rt("zap_datetime_isoformat", &six_and_tz_frac, Some(p.into()));
    // RFC-3339 trailing offset (`Z`/`±HH:MM`) of a string, in seconds (0 if none).
    cg.declare_rt("zap_datetime_rfc3339_offset", &[p.into()], Some(i.into()));
    // Validate a named zone against the bundled IANA index; returns the name
    // back, raising a catchable error for an unknown zone (throwing).
    cg.declare_rt("zap_tz_zone_require", &[p.into()], Some(p.into()));
    // Resolve a zone's offset at an instant: (name: ZapStr*, fixed_offset,
    // is_fixed, instant) -> offset seconds. Named zones binary-search the
    // bundled tables; an unknown name raises a catchable error (throwing).
    cg.declare_rt(
        "zap_tz_resolve",
        &[p.into(), i.into(), i.into(), i.into()],
        Some(i.into()),
    );
    // Named-zone retention + civil resolution (#1149).
    // (name: ZapStr*, is_fixed) -> zone_id handle (-1 for fixed/none).
    cg.declare_rt("zap_tz_zone_id", &[p.into(), i.into()], Some(i.into()));
    // (zone_id, instant, fixed_off) -> offset at the instant.
    cg.declare_rt(
        "zap_tz_offset_at_id",
        &[i.into(), i.into(), i.into()],
        Some(i.into()),
    );
    // (zone_id, instant) -> IANA abbreviation at the instant as a fresh ZapStr*,
    // or NULL when the value carries no named zone (zone_id < 0). Backs
    // datetime.zone_abbreviation(dt) -> Optional[str] (#1345).
    cg.declare_rt("zap_tz_abbr_at_id", &[i.into(), i.into()], Some(p.into()));
    // (zone_id, y,mo,d,h,mi,s) -> civil kind: 0 unique / 1 gap / 2 overlap.
    let id_and_six = [
        i.into(),
        i.into(),
        i.into(),
        i.into(),
        i.into(),
        i.into(),
        i.into(),
    ];
    cg.declare_rt("zap_tz_civil_kind", &id_and_six, Some(i.into()));
    // (zone_id, y,mo,d,h,mi,s, fold, fixed_off) -> resolved offset for the wall
    // clock (fold selects the overlap instant / gap side).
    cg.declare_rt(
        "zap_tz_resolve_local",
        &[
            i.into(),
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
    // (zone_id, y,mo,d,h,mi,s, fixed_off) -> canonical real instant for
    // resolve_imaginary.
    cg.declare_rt(
        "zap_tz_imaginary_instant",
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

    // Separate date / time-of-day renderers (#1046, D-0226).
    // (year, month, day) -> "YYYY-MM-DD".
    let three = [i.into(), i.into(), i.into()];
    cg.declare_rt("zap_date_isoformat", &three, Some(p.into()));
    // (hour, minute, second, nanos, timespec) -> "HH:MM:SS[.fff]" (#1745/#1749).
    cg.declare_rt(
        "zap_time_isoformat",
        &[i.into(), i.into(), i.into(), i.into(), i.into()],
        Some(p.into()),
    );

    // --- #1740 CPython-parity sweep: new runtime symbols ---
    let f = cg.ctx.f64_type();
    let seven = [
        i.into(),
        i.into(),
        i.into(),
        i.into(),
        i.into(),
        i.into(),
        i.into(),
    ];
    // Sub-second now / float timestamp (#1745).
    cg.declare_rt("zap_datetime_now_wall_ns", &[], Some(i.into()));
    cg.declare_rt("zap_datetime_float_ts_sec", &[f.into()], Some(i.into()));
    cg.declare_rt("zap_datetime_float_ts_nanos", &[f.into()], Some(i.into()));
    cg.declare_rt(
        "zap_datetime_to_timestamp_float",
        &[i.into(), i.into()],
        Some(f.into()),
    );
    // Range validation (#1746): each raises; return void.
    cg.declare_rt("zap_datetime_check_date", &three, None);
    cg.declare_rt(
        "zap_datetime_check_time",
        &[i.into(), i.into(), i.into(), i.into()],
        None,
    );
    cg.declare_rt("zap_datetime_check_datetime", &seven, None);
    cg.declare_rt("zap_datetime_check_fold", &[i.into()], None);
    cg.declare_rt("zap_datetime_check_offset_minutes", &[i.into()], None);
    cg.declare_rt("zap_datetime_check_year_overflow", &[i.into()], None);
    // Strict parse (#1744) + strptime (#1743).
    cg.declare_rt("zap_datetime_parse_validate", &[p.into(), i.into()], None);
    cg.declare_rt("zap_datetime_parse_has_offset", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_datetime_parse_date_validate", &[p.into()], None);
    cg.declare_rt("zap_datetime_parse_time_validate", &[p.into()], None);
    cg.declare_rt(
        "zap_datetime_parse_time_field",
        &[p.into(), i.into()],
        Some(i.into()),
    );
    cg.declare_rt(
        "zap_datetime_strptime_validate",
        &[p.into(), p.into()],
        None,
    );
    for s in [
        "zap_datetime_strptime_nanos",
        "zap_datetime_strptime_offset",
        "zap_datetime_strptime_has_offset",
    ] {
        cg.declare_rt(s, &[p.into(), p.into()], Some(i.into()));
    }
    // isoformat sep/timespec decoders (#1749); timespec_code raises on unknown.
    cg.declare_rt("zap_datetime_sep_char", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_datetime_timespec_code", &[p.into()], Some(i.into()));
    // tzname (#1752): (zone_id, inst, offset, is_aware) -> ZapStr*/NULL.
    cg.declare_rt(
        "zap_datetime_tzname",
        &[i.into(), i.into(), i.into(), i.into()],
        Some(p.into()),
    );
    // Operators / semantics (#1747/#1748).
    cg.declare_rt(
        "zap_datetime_cmp",
        &[i.into(), i.into(), i.into(), i.into()],
        Some(i.into()),
    );
    cg.declare_rt(
        "zap_datetime_require_comparable",
        &[i.into(), i.into()],
        None,
    );
    cg.declare_rt(
        "zap_tz_resolve_preserve",
        &[
            i.into(),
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
    // Calendar (#1751): ordinal + ISO calendar.
    cg.declare_rt("zap_datetime_to_ordinal", &three, Some(i.into()));
    cg.declare_rt("zap_datetime_iso_year", &three, Some(i.into()));
    cg.declare_rt("zap_datetime_iso_week", &three, Some(i.into()));
    cg.declare_rt("zap_datetime_iso_weekday", &three, Some(i.into()));
    cg.declare_rt("zap_datetime_from_isocalendar", &three, Some(i.into()));
}
