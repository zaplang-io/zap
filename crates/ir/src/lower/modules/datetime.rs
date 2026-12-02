//! `datetime` module — lowering facet (ticket #99, D-0056; timezones #1045,
//! D-0225).
//!
//! A `DateTime` is the built-in prelude `value struct` (year/month/day/hour/
//! minute/second, plus `offset` and `is_aware`, #1045). Building one from a
//! timestamp mirrors `gc.stats()`'s `MemStats`: `StructNew` then a `FieldSet`
//! per component, each civil field fed by a `zap_datetime_<field>(ts, is_local)`
//! runtime getter, then the `offset`/`is_aware` fields set directly.
//!
//! **Offset model (D-0225).** The civil fields are the *wall clock in `offset`*
//! (seconds east of UTC); the UTC instant is `timegm(civil) − offset`. A naive
//! value has `offset == 0, is_aware == false` and is byte-for-byte the old UTC
//! behaviour (`from_timestamp`/`now`/`parse`/`strptime`). The `*_local`
//! constructors attach the host offset and are aware. Arithmetic/comparisons
//! ([[D-0221]]) operate on the true instant and reduce to the old UTC math when
//! `offset == 0`; `weekday`/`day_of_year` keep using the local civil fields.
//!
//! **Zones.** `zone(name)`/`fixed_offset(minutes)` build the prelude `TimeZone`
//! value struct; `astimezone(dt, tz)` resolves the offset at the instant
//! (binary search over the bundled IANA tables, `zap_tz_resolve`) and rebuilds
//! the wall clock. `isoformat`/`rfc3339` render RFC-3339 with the offset suffix
//! when aware; `rfc3339_parse` parses `…(Z|±HH:MM)` to an aware value.

use zapc_syntax::ast;

use super::ModuleLower;
use crate::ir::*;
use crate::lower::{err, optional_layout, FnLower, LowerError};

pub(super) const MODULE: ModuleLower = ModuleLower {
    name: "datetime",
    lower,
};

/// The prelude `DateTime` field getters, in field order
/// (year, month, day, hour, minute, second).
const GETTERS: [&str; 6] = [
    "zap_datetime_year",
    "zap_datetime_month",
    "zap_datetime_day",
    "zap_datetime_hour",
    "zap_datetime_minute",
    "zap_datetime_second",
];

/// `DateTime` field index for the UTC offset (seconds east of UTC), #1045.
const F_OFFSET: u32 = 6;
/// `DateTime` field index for the aware flag (bool), #1045.
const F_AWARE: u32 = 7;
/// `DateTime` field index for the named-zone handle (#1149): `-1` for a naive or
/// fixed-offset value, else an index into the bundled name-sorted zone table.
/// Keeps `DateTime` a non-GC-traced POD (a plain integer, not a zone pointer).
const F_ZONE_ID: u32 = 8;
/// `DateTime` field index for the fractional second (#1148): nanoseconds-of-
/// second, `0..=999_999_999`. A plain integer, so `DateTime` stays a non-GC-
/// traced POD; `StructNew` zero-inits it, so whole-second values default to 0.
const F_NANOSECOND: u32 = 9;
/// The zone handle for a value with no retained IANA zone (naive / fixed-offset).
const ZONE_NONE: i64 = -1;

/// `TimeZone` field indices (name / offset-seconds / fixed-flag), #1045.
const TZ_NAME: u32 = 0;
const TZ_OFFSET: u32 = 1;
const TZ_FIXED: u32 = 2;

/// Resolve the prelude `DateTime` struct id (injected by the parser's prelude
/// whenever the `datetime` surface is used).
fn datetime_sid(lowerer: &FnLower) -> Result<u32, LowerError> {
    lowerer
        .ctx
        .ids
        .get("DateTime")
        .copied()
        .ok_or_else(|| err("DateTime struct unavailable (built-in prelude missing)"))
}

/// Resolve the prelude `TimeZone` struct id (#1045).
fn timezone_sid(lowerer: &FnLower) -> Result<u32, LowerError> {
    lowerer
        .ctx
        .ids
        .get("TimeZone")
        .copied()
        .ok_or_else(|| err("TimeZone struct unavailable (built-in prelude missing)"))
}

/// Resolve a prelude struct id by name (`Date` / `Time`, #1046).
fn struct_sid(lowerer: &FnLower, name: &str) -> Result<u32, LowerError> {
    lowerer
        .ctx
        .ids
        .get(name)
        .copied()
        .ok_or_else(|| err("prelude struct unavailable (built-in prelude missing)"))
}

/// The `DateTime`/`Date`/`Time` civil fields `replace` may override, in field
/// order (#1046). Shared with the sema facet's `REPLACE_FIELDS`.
const REPLACE_FIELDS: [&str; 6] = ["year", "month", "day", "hour", "minute", "second"];

/// Build a `DateTime` value struct. The six civil fields come from the
/// `zap_datetime_<field>(getter_ts, is_local)` getters (so `getter_ts` is the
/// wall-clock-as-epoch when `is_local == 0`, or a UTC timestamp decomposed into
/// the host zone when `is_local == 1`). `offset` (seconds east of UTC) and
/// `aware` (an `i1`) are set directly (#1045, D-0225).
fn build_datetime(
    lowerer: &mut FnLower,
    getter_ts: Value,
    is_local: i64,
    offset: Value,
    aware: Value,
    zone_id: Value,
    nanos: Value,
) -> Result<(Value, Ty), LowerError> {
    let sid = datetime_sid(lowerer)?;
    let local = lowerer.iconst(Ty::I64, is_local);
    let dest = lowerer.new_value(Ty::Struct(sid));
    lowerer.emit(Inst::StructNew { dest, sid });
    for (idx, func) in GETTERS.iter().enumerate() {
        let v = lowerer.new_value(Ty::I64);
        lowerer.emit(Inst::Call {
            dest: Some(v),
            func: (*func).to_string(),
            args: vec![getter_ts, local],
        });
        lowerer.emit(Inst::FieldSet {
            base: dest,
            sid,
            idx: idx as u32,
            val: v,
        });
    }
    lowerer.emit(Inst::FieldSet {
        base: dest,
        sid,
        idx: F_OFFSET,
        val: offset,
    });
    lowerer.emit(Inst::FieldSet {
        base: dest,
        sid,
        idx: F_AWARE,
        val: aware,
    });
    lowerer.emit(Inst::FieldSet {
        base: dest,
        sid,
        idx: F_ZONE_ID,
        val: zone_id,
    });
    lowerer.emit(Inst::FieldSet {
        base: dest,
        sid,
        idx: F_NANOSECOND,
        val: nanos,
    });
    Ok((dest, Ty::Struct(sid)))
}

/// A `zone_id` constant for a value carrying no retained IANA zone.
fn zone_none(lowerer: &mut FnLower) -> Value {
    lowerer.iconst(Ty::I64, ZONE_NONE)
}

/// `build_datetime` for a value with no retained IANA zone but a fractional
/// second (#1148): the ISO / RFC-3339 parsers, which read a `.fff…` component.
fn build_datetime_naive_frac(
    lowerer: &mut FnLower,
    getter_ts: Value,
    is_local: i64,
    offset: Value,
    aware: Value,
    nanos: Value,
) -> Result<(Value, Ty), LowerError> {
    let zid = zone_none(lowerer);
    build_datetime(lowerer, getter_ts, is_local, offset, aware, zid, nanos)
}

/// Read the six civil `DateTime` fields of an already-lowered base value.
fn civil_fields(lowerer: &mut FnLower, base: Value, sid: u32) -> Vec<Value> {
    (0..6)
        .map(|idx| lowerer.field_get(base, sid, idx, Ty::I64))
        .collect()
}

/// Read the six `DateTime` fields of the (single) argument into `[y,mo,d,h,mi,s]`.
fn read_components(lowerer: &mut FnLower, args: &[ast::Arg]) -> Result<Vec<Value>, LowerError> {
    let sid = datetime_sid(lowerer)?;
    let (base, _) = lowerer.expr(&args[0].value)?;
    Ok(civil_fields(lowerer, base, sid))
}

/// Read six civil fields `[y,mo,d,h,mi,s]` of a DateTime OR a Date argument
/// (#974, Date accepted in #1751). A Date supplies `h=mi=s=0`, so the weekday /
/// day-of-year runtime helpers work for both.
fn components_of(lowerer: &mut FnLower, arg: &ast::Arg) -> Result<Vec<Value>, LowerError> {
    let date_sid = struct_sid(lowerer, "Date")?;
    let (base, ty) = lowerer.expr(&arg.value)?;
    if matches!(ty, Ty::Struct(s) if s == date_sid) {
        let zero = lowerer.iconst(Ty::I64, 0);
        return Ok(vec![
            lowerer.field_get(base, date_sid, 0, Ty::I64),
            lowerer.field_get(base, date_sid, 1, Ty::I64),
            lowerer.field_get(base, date_sid, 2, Ty::I64),
            zero,
            zero,
            zero,
        ]);
    }
    let sid = datetime_sid(lowerer)?;
    Ok(civil_fields(lowerer, base, sid))
}

/// A `DateTime` argument's UTC Unix instant (`timegm(civil) − offset`) together
/// with its stored `offset` (i64) and `is_aware` (i1). The shared basis for
/// arithmetic and comparisons (#974, D-0221; offset-aware since #1045): for a
/// naive value (`offset == 0`) the instant is exactly `zap_datetime_to_unix` of
/// the civil fields, so the behaviour reduces to the pre-#1045 UTC math.
fn instant_of(
    lowerer: &mut FnLower,
    arg: &ast::Arg,
) -> Result<(Value, Value, Value, Value, Value), LowerError> {
    let sid = datetime_sid(lowerer)?;
    let (base, _) = lowerer.expr(&arg.value)?;
    let comps = civil_fields(lowerer, base, sid);
    let local_ts = lowerer.new_value(Ty::I64);
    lowerer.emit(Inst::Call {
        dest: Some(local_ts),
        func: "zap_datetime_to_unix".to_string(),
        args: comps,
    });
    let off = lowerer.field_get(base, sid, F_OFFSET, Ty::I64);
    let aware = lowerer.field_get(base, sid, F_AWARE, Ty::I1);
    let zone_id = lowerer.field_get(base, sid, F_ZONE_ID, Ty::I64);
    let nanos = lowerer.field_get(base, sid, F_NANOSECOND, Ty::I64);
    let inst = lowerer.new_value(Ty::I64);
    lowerer.emit(Inst::Bin {
        dest: inst,
        op: BinOp::Sub,
        lhs: local_ts,
        rhs: off,
    });
    Ok((inst, off, aware, zone_id, nanos))
}

/// Lower a `(DateTime, fmt)` custom-format call: read the six civil fields plus
/// `offset`/`is_aware` of the first argument, lower the format string, and hand
/// everything to `zap_datetime_strftime` (#286; `%z`/`%Z` are meaningful once a
/// value is aware, #1045). The result is a fresh `str` (`Ty::Ptr`).
fn strftime(lowerer: &mut FnLower, args: &[ast::Arg]) -> Result<(Value, Ty), LowerError> {
    let date_sid = struct_sid(lowerer, "Date")?;
    let time_sid = struct_sid(lowerer, "Time")?;
    let (base, ty) = lowerer.expr(&args[0].value)?;
    let (fmt, _) = lowerer.expr(&args[1].value)?;
    // Assemble the 11-arg runtime call [y,mo,d,h,mi,s, fmt, offset, aware,
    // nanos, zone_id] for a DateTime / Date / Time (#1749). A Date fills the
    // time fields with 0; a Time uses 1900-01-01 for the date (CPython
    // `time.strftime`). Date / Time carry no zone, so offset/aware/zone_id are
    // the naive defaults.
    let zero = lowerer.iconst(Ty::I64, 0);
    let neg1 = lowerer.iconst(Ty::I64, -1);
    let call_args: Vec<Value> = match ty {
        Ty::Struct(s) if s == date_sid => {
            let y = lowerer.field_get(base, date_sid, 0, Ty::I64);
            let mo = lowerer.field_get(base, date_sid, 1, Ty::I64);
            let d = lowerer.field_get(base, date_sid, 2, Ty::I64);
            vec![y, mo, d, zero, zero, zero, fmt, zero, zero, zero, neg1]
        }
        Ty::Struct(s) if s == time_sid => {
            let y = lowerer.iconst(Ty::I64, 1900);
            let one = lowerer.iconst(Ty::I64, 1);
            let h = lowerer.field_get(base, time_sid, 0, Ty::I64);
            let mi = lowerer.field_get(base, time_sid, 1, Ty::I64);
            let s2 = lowerer.field_get(base, time_sid, 2, Ty::I64);
            let ns = lowerer.field_get(base, time_sid, 3, Ty::I64);
            vec![y, one, one, h, mi, s2, fmt, zero, zero, ns, neg1]
        }
        _ => {
            let sid = datetime_sid(lowerer)?;
            let mut v = civil_fields(lowerer, base, sid);
            let off = lowerer.field_get(base, sid, F_OFFSET, Ty::I64);
            let aware_i1 = lowerer.field_get(base, sid, F_AWARE, Ty::I1);
            let aware_i64 = lowerer.coerce(aware_i1, Ty::I1, Ty::I64);
            let nanos = lowerer.field_get(base, sid, F_NANOSECOND, Ty::I64);
            let zone_id = lowerer.field_get(base, sid, F_ZONE_ID, Ty::I64);
            v.push(fmt);
            v.push(off);
            v.push(aware_i64);
            v.push(nanos);
            v.push(zone_id);
            v
        }
    };
    let d = lowerer.new_value(Ty::Ptr);
    lowerer.emit(Inst::Call {
        dest: Some(d),
        func: "zap_datetime_strftime".to_string(),
        args: call_args,
    });
    Ok((d, Ty::Ptr))
}

/// Lower `isoformat(x)` / `rfc3339(dt)`, overloaded on the argument type
/// (#1045/#1046): a `DateTime` renders RFC-3339 (`zap_datetime_isoformat`, with
/// the offset suffix when aware); a `Date` renders `YYYY-MM-DD`
/// (`zap_date_isoformat`); a `Time` renders `HH:MM:SS` (`zap_time_isoformat`).
/// Dispatch is by the lowered struct id (sema guarantees one of the three).
fn isoformat(lowerer: &mut FnLower, args: &[ast::Arg]) -> Result<(Value, Ty), LowerError> {
    let (base, ty) = lowerer.expr(&args[0].value)?;
    let date_sid = struct_sid(lowerer, "Date")?;
    let time_sid = struct_sid(lowerer, "Time")?;
    // Optional `sep=` / `timespec=` keywords (#1749). Defaults: 'T' and `auto`
    // (0). A string sep/timespec decodes at runtime (timespec raises on an
    // unknown name).
    let mut sep = lowerer.iconst(Ty::I64, 'T' as i64);
    let mut timespec = lowerer.iconst(Ty::I64, 0);
    for a in &args[1..] {
        let (v, _) = lowerer.expr(&a.value)?;
        match a.name.as_deref() {
            Some("sep") => {
                let sc = lowerer.new_value(Ty::I64);
                lowerer.emit(Inst::Call {
                    dest: Some(sc),
                    func: "zap_datetime_sep_char".to_string(),
                    args: vec![v],
                });
                sep = sc;
            }
            Some("timespec") => {
                let tc = lowerer.new_value(Ty::I64);
                lowerer.throwing_call(Some(tc), "zap_datetime_timespec_code", vec![v]);
                timespec = tc;
            }
            _ => return Err(err("datetime.isoformat() unexpected argument")),
        }
    }
    let d = lowerer.new_value(Ty::Ptr);
    let (func, call_args): (&str, Vec<Value>) = match ty {
        Ty::Struct(s) if s == date_sid => (
            "zap_date_isoformat",
            (0..3)
                .map(|i| lowerer.field_get(base, date_sid, i, Ty::I64))
                .collect(),
        ),
        Ty::Struct(s) if s == time_sid => {
            // hour, minute, second, nanosecond + timespec (#1745/#1749).
            let mut v: Vec<Value> = (0..4)
                .map(|i| lowerer.field_get(base, time_sid, i, Ty::I64))
                .collect();
            v.push(timespec);
            ("zap_time_isoformat", v)
        }
        _ => {
            // DateTime: six civil fields + offset + is_aware + nanosecond + sep
            // + timespec (#1148/#1749).
            let sid = datetime_sid(lowerer)?;
            let mut v = civil_fields(lowerer, base, sid);
            let off = lowerer.field_get(base, sid, F_OFFSET, Ty::I64);
            let aware_i1 = lowerer.field_get(base, sid, F_AWARE, Ty::I1);
            let aware_i64 = lowerer.coerce(aware_i1, Ty::I1, Ty::I64);
            let nanos = lowerer.field_get(base, sid, F_NANOSECOND, Ty::I64);
            v.push(off);
            v.push(aware_i64);
            v.push(nanos);
            v.push(sep);
            v.push(timespec);
            ("zap_datetime_isoformat", v)
        }
    };
    lowerer.emit(Inst::Call {
        dest: Some(d),
        func: func.to_string(),
        args: call_args,
    });
    Ok((d, Ty::Ptr))
}

/// Build a 3-field `Date`/`Time` value struct from three `i64` values.
fn build_triple(
    lowerer: &mut FnLower,
    sid: u32,
    vals: [Value; 3],
) -> Result<(Value, Ty), LowerError> {
    let dest = lowerer.new_value(Ty::Struct(sid));
    lowerer.emit(Inst::StructNew { dest, sid });
    for (idx, v) in vals.into_iter().enumerate() {
        lowerer.emit(Inst::FieldSet {
            base: dest,
            sid,
            idx: idx as u32,
            val: v,
        });
    }
    Ok((dest, Ty::Struct(sid)))
}

/// Build the 4-field `Time` value struct (hour, minute, second, nanosecond),
/// #1745. The `nanosecond` field is the sub-second fraction (0 for a whole
/// second). Field order matches the prelude struct.
fn build_time(
    lowerer: &mut FnLower,
    sid: u32,
    h: Value,
    mi: Value,
    s: Value,
    nanos: Value,
) -> Result<(Value, Ty), LowerError> {
    let dest = lowerer.new_value(Ty::Struct(sid));
    lowerer.emit(Inst::StructNew { dest, sid });
    for (idx, v) in [h, mi, s, nanos].into_iter().enumerate() {
        lowerer.emit(Inst::FieldSet {
            base: dest,
            sid,
            idx: idx as u32,
            val: v,
        });
    }
    Ok((dest, Ty::Struct(sid)))
}

/// Bind a `time(...)` / `datetime(...)` constructor's civil fields — the ordered
/// `names` by position (in order) or keyword (reordered) — plus the keyword
/// sub-second (`microsecond=` ×1000 / `nanosecond=`), #1751. Unfilled fields
/// default to 0; the fraction defaults to 0. Evaluates each argument once, in
/// source order (sema has already validated shape).
fn bind_civil(
    lowerer: &mut FnLower,
    args: &[ast::Arg],
    names: &[&str],
) -> Result<(Vec<Value>, Value), LowerError> {
    let mut slots: Vec<Option<Value>> = vec![None; names.len()];
    let mut frac: Option<Value> = None;
    let mut n_pos = 0usize;
    for a in args {
        let (v, vt) = lowerer.expr(&a.value)?;
        let iv = lowerer.coerce(v, vt, Ty::I64);
        match a.name.as_deref() {
            None => {
                if n_pos < slots.len() {
                    slots[n_pos] = Some(iv);
                }
                n_pos += 1;
            }
            Some("nanosecond") => frac = Some(iv),
            Some("microsecond") => {
                let k = lowerer.iconst(Ty::I64, 1000);
                let ns = lowerer.new_value(Ty::I64);
                lowerer.emit(Inst::Bin {
                    dest: ns,
                    op: BinOp::Mul,
                    lhs: iv,
                    rhs: k,
                });
                frac = Some(ns);
            }
            Some(name) => {
                if let Some(idx) = names.iter().position(|n| *n == name) {
                    slots[idx] = Some(iv);
                }
            }
        }
    }
    let vals: Vec<Value> = slots
        .into_iter()
        .map(|s| s.unwrap_or_else(|| lowerer.iconst(Ty::I64, 0)))
        .collect();
    let frac = frac.unwrap_or_else(|| lowerer.iconst(Ty::I64, 0));
    Ok((vals, frac))
}

/// Collect the leading positional civil int arguments (name-less), padded with
/// 0 up to `n`, for the `time(...)` / `datetime(...)` constructors (#1751).
fn positional_civil(
    lowerer: &mut FnLower,
    args: &[ast::Arg],
    n: usize,
) -> Result<Vec<Value>, LowerError> {
    let mut out: Vec<Value> = Vec::with_capacity(n);
    for a in args.iter().filter(|a| a.name.is_none()) {
        let (v, vt) = lowerer.expr(&a.value)?;
        out.push(lowerer.coerce(v, vt, Ty::I64));
    }
    while out.len() < n {
        out.push(lowerer.iconst(Ty::I64, 0));
    }
    out.truncate(n);
    Ok(out)
}

/// Build a `Date` value struct from a UTC Unix timestamp, via the civil getters
/// (used by `from_ordinal` / `from_isocalendar` / `date_from_timestamp`, #1751).
fn date_from_ts(lowerer: &mut FnLower, ts: Value) -> Result<(Value, Ty), LowerError> {
    let sid = struct_sid(lowerer, "Date")?;
    let utc = lowerer.iconst(Ty::I64, 0);
    let mut vals: Vec<Value> = Vec::with_capacity(3);
    for g in [
        "zap_datetime_year",
        "zap_datetime_month",
        "zap_datetime_day",
    ] {
        let v = lowerer.new_value(Ty::I64);
        lowerer.emit(Inst::Call {
            dest: Some(v),
            func: g.to_string(),
            args: vec![ts, utc],
        });
        vals.push(v);
    }
    build_triple(lowerer, sid, [vals[0], vals[1], vals[2]])
}

/// Build a naive `DateTime` from constant civil fields + a nanosecond fraction
/// (the `min`/`max` constants, #1751): offset 0, naive, no retained zone.
fn build_civil_datetime(
    lowerer: &mut FnLower,
    sid: u32,
    civil: [i64; 6],
    ns: i64,
) -> Result<(Value, Ty), LowerError> {
    let dest = lowerer.new_value(Ty::Struct(sid));
    lowerer.emit(Inst::StructNew { dest, sid });
    for (idx, cv) in civil.iter().enumerate() {
        let v = lowerer.iconst(Ty::I64, *cv);
        lowerer.emit(Inst::FieldSet {
            base: dest,
            sid,
            idx: idx as u32,
            val: v,
        });
    }
    let zero = lowerer.iconst(Ty::I64, 0);
    let aware = lowerer.bconst(false);
    let zid = zone_none(lowerer);
    let nanos = lowerer.iconst(Ty::I64, ns);
    lowerer.emit(Inst::FieldSet {
        base: dest,
        sid,
        idx: F_OFFSET,
        val: zero,
    });
    lowerer.emit(Inst::FieldSet {
        base: dest,
        sid,
        idx: F_AWARE,
        val: aware,
    });
    lowerer.emit(Inst::FieldSet {
        base: dest,
        sid,
        idx: F_ZONE_ID,
        val: zid,
    });
    lowerer.emit(Inst::FieldSet {
        base: dest,
        sid,
        idx: F_NANOSECOND,
        val: nanos,
    });
    Ok((dest, Ty::Struct(sid)))
}

/// Convert a UTC `inst` (+ sub-second `src_ns`) into an aware `DateTime` in the
/// zone described by `(zname, zoff, zfixed)` — resolve the offset at the
/// instant, retain the named-zone id, and rebuild the wall clock. Shared by
/// `astimezone` / `to_local` / `now_in` / `from_timestamp_in` (#1045/#1752).
fn build_in_zone(
    lowerer: &mut FnLower,
    inst: Value,
    src_ns: Value,
    zname: Value,
    zoff: Value,
    zfixed: Value,
) -> Result<(Value, Ty), LowerError> {
    let off = lowerer.new_value(Ty::I64);
    lowerer.throwing_call(Some(off), "zap_tz_resolve", vec![zname, zoff, zfixed, inst]);
    let zid = lowerer.new_value(Ty::I64);
    lowerer.emit(Inst::Call {
        dest: Some(zid),
        func: "zap_tz_zone_id".to_string(),
        args: vec![zname, zfixed],
    });
    let local_ts = lowerer.new_value(Ty::I64);
    lowerer.emit(Inst::Bin {
        dest: local_ts,
        op: BinOp::Add,
        lhs: inst,
        rhs: off,
    });
    let aware = lowerer.bconst(true);
    build_datetime(lowerer, local_ts, 0, off, aware, zid, src_ns)
}

/// Lower `fixed_offset(minutes)` / `zone(name)` into a `TimeZone` value struct.
fn build_timezone(
    lowerer: &mut FnLower,
    name: Value,
    offset: Value,
    fixed: Value,
) -> Result<(Value, Ty), LowerError> {
    let sid = timezone_sid(lowerer)?;
    let dest = lowerer.new_value(Ty::Struct(sid));
    lowerer.emit(Inst::StructNew { dest, sid });
    lowerer.emit(Inst::FieldSet {
        base: dest,
        sid,
        idx: TZ_NAME,
        val: name,
    });
    lowerer.emit(Inst::FieldSet {
        base: dest,
        sid,
        idx: TZ_OFFSET,
        val: offset,
    });
    lowerer.emit(Inst::FieldSet {
        base: dest,
        sid,
        idx: TZ_FIXED,
        val: fixed,
    });
    Ok((dest, Ty::Struct(sid)))
}

fn lower(
    lowerer: &mut FnLower,
    method: &str,
    args: &[ast::Arg],
) -> Result<Option<(Value, Ty)>, LowerError> {
    let r = match method {
        "from_timestamp" | "from_timestamp_local" | "utcfromtimestamp" => {
            let local = method == "from_timestamp_local";
            let (v, vt) = lowerer.expr(&args[0].value)?;
            // A float timestamp (AWS fractional `unixTimestamp`, CPython
            // `fromtimestamp(float)`) keeps its sub-second fraction (#1745): the
            // second is FLOORED (negatives borrow correctly) and the fraction is
            // rounded to whole microseconds, half-to-even, both raising on a
            // non-finite value. An int timestamp is whole seconds (fraction 0).
            let (ts, nanos) = if vt.is_float() {
                let f = lowerer.coerce(v, vt, Ty::F64);
                let sec = lowerer.new_value(Ty::I64);
                lowerer.throwing_call(Some(sec), "zap_datetime_float_ts_sec", vec![f]);
                let ns = lowerer.new_value(Ty::I64);
                lowerer.throwing_call(Some(ns), "zap_datetime_float_ts_nanos", vec![f]);
                (sec, ns)
            } else {
                (lowerer.coerce(v, vt, Ty::I64), lowerer.iconst(Ty::I64, 0))
            };
            if !local {
                let off = lowerer.iconst(Ty::I64, 0);
                let aware = lowerer.bconst(false);
                build_datetime_naive_frac(lowerer, ts, 0, off, aware, nanos)?
            } else {
                let off = lowerer.new_value(Ty::I64);
                lowerer.emit(Inst::Call {
                    dest: Some(off),
                    func: "zap_datetime_local_offset".to_string(),
                    args: vec![ts],
                });
                let aware = lowerer.bconst(true);
                build_datetime_naive_frac(lowerer, ts, 1, off, aware, nanos)?
            }
        }
        // today() / utcnow() are UTC-naive aliases of now() (D-0056).
        "now" | "now_local" | "today" | "utcnow" => {
            let local = method == "now_local";
            // Sub-second `now` (#1745): one wall-clock reading in nanoseconds,
            // split into the whole second (the civil getters decompose it) and
            // the nanoseconds-of-second carried as the fraction.
            let wall = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Call {
                dest: Some(wall),
                func: "zap_datetime_now_wall_ns".to_string(),
                args: vec![],
            });
            let zero = lowerer.iconst(Ty::I64, 0);
            let ts = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Call {
                dest: Some(ts),
                func: "zap_datetime_nanos_carry".to_string(),
                args: vec![zero, wall],
            });
            let zero2 = lowerer.iconst(Ty::I64, 0);
            let nanos = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Call {
                dest: Some(nanos),
                func: "zap_datetime_nanos_of_second".to_string(),
                args: vec![zero2, wall],
            });
            if !local {
                let off = lowerer.iconst(Ty::I64, 0);
                let aware = lowerer.bconst(false);
                build_datetime_naive_frac(lowerer, ts, 0, off, aware, nanos)?
            } else {
                let off = lowerer.new_value(Ty::I64);
                lowerer.emit(Inst::Call {
                    dest: Some(off),
                    func: "zap_datetime_local_offset".to_string(),
                    args: vec![ts],
                });
                let aware = lowerer.bconst(true);
                build_datetime_naive_frac(lowerer, ts, 1, off, aware, nanos)?
            }
        }
        // Strict `fromisoformat` equivalent (#1744, supersedes the lenient v1
        // contract): naive when the input carries no offset, aware when it does
        // (`Z` / `±HH:MM[:SS]`). Structural errors, out-of-range fields and
        // trailing data raise a catchable `ValueError` (validated first).
        "parse" => {
            let (s, _) = lowerer.expr(&args[0].value)?;
            let no_req = lowerer.iconst(Ty::I64, 0);
            lowerer.throwing_call(None, "zap_datetime_parse_validate", vec![s, no_req]);
            let ts = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Call {
                dest: Some(ts),
                func: "zap_datetime_parse_iso".to_string(),
                args: vec![s],
            });
            // Fractional second (#1148): nanoseconds-of-second, 0 when absent.
            let nanos = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Call {
                dest: Some(nanos),
                func: "zap_datetime_parse_nanos".to_string(),
                args: vec![s],
            });
            // Offset (0 when none) + whether one was present -> naive vs aware.
            let off = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Call {
                dest: Some(off),
                func: "zap_datetime_rfc3339_offset".to_string(),
                args: vec![s],
            });
            let has_off = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Call {
                dest: Some(has_off),
                func: "zap_datetime_parse_has_offset".to_string(),
                args: vec![s],
            });
            let zero = lowerer.iconst(Ty::I64, 0);
            let aware = lowerer.new_value(Ty::I1);
            lowerer.emit(Inst::ICmp {
                dest: aware,
                pred: CmpPred::Ne,
                lhs: has_off,
                rhs: zero,
            });
            build_datetime_naive_frac(lowerer, ts, 0, off, aware, nanos)?
        }
        // (str, strftime format) -> DateTime (#338, strict since #1743): a
        // mismatch / trailing data / unknown directive / out-of-range field
        // raises a catchable `ValueError` (validated first). A `%z` makes the
        // value aware; `%f` carries the sub-second fraction.
        "strptime" => {
            let (s, _) = lowerer.expr(&args[0].value)?;
            let (fmt, _) = lowerer.expr(&args[1].value)?;
            lowerer.throwing_call(None, "zap_datetime_strptime_validate", vec![s, fmt]);
            let ts = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Call {
                dest: Some(ts),
                func: "zap_datetime_strptime".to_string(),
                args: vec![s, fmt],
            });
            let nanos = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Call {
                dest: Some(nanos),
                func: "zap_datetime_strptime_nanos".to_string(),
                args: vec![s, fmt],
            });
            let off = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Call {
                dest: Some(off),
                func: "zap_datetime_strptime_offset".to_string(),
                args: vec![s, fmt],
            });
            let has_off = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Call {
                dest: Some(has_off),
                func: "zap_datetime_strptime_has_offset".to_string(),
                args: vec![s, fmt],
            });
            let zero = lowerer.iconst(Ty::I64, 0);
            let aware = lowerer.new_value(Ty::I1);
            lowerer.emit(Inst::ICmp {
                dest: aware,
                pred: CmpPred::Ne,
                lhs: has_off,
                rhs: zero,
            });
            build_datetime_naive_frac(lowerer, ts, 0, off, aware, nanos)?
        }
        "to_timestamp" => {
            let (inst, _off, _aware, _zid, _ns) = instant_of(lowerer, &args[0])?;
            (inst, Ty::I64)
        }
        // to_timestamp_float(dt) -> float64 (#1745): the UTC instant plus the
        // sub-second fraction, so a fractional timestamp round-trips (CPython
        // `datetime.timestamp()`).
        "to_timestamp_float" => {
            let (inst, _off, _aware, _zid, ns) = instant_of(lowerer, &args[0])?;
            let d = lowerer.new_value(Ty::F64);
            lowerer.emit(Inst::Call {
                dest: Some(d),
                func: "zap_datetime_to_timestamp_float".to_string(),
                args: vec![inst, ns],
            });
            (d, Ty::F64)
        }
        // One arg: ISO-8601. Two args: strftime-style custom format (#286).
        "format" if args.len() == 2 => strftime(lowerer, args)?,
        "format" => {
            let comps = read_components(lowerer, args)?;
            let d = lowerer.new_value(Ty::Ptr);
            lowerer.emit(Inst::Call {
                dest: Some(d),
                func: "zap_datetime_format_iso".to_string(),
                args: comps,
            });
            (d, Ty::Ptr)
        }
        "strftime" => strftime(lowerer, args)?,
        // isoformat accepts optional sep=/timespec= (#1749); rfc3339 is the
        // DateTime-only RFC-3339 renderer (default 'T' / auto).
        "isoformat" => isoformat(lowerer, args)?,
        "rfc3339" => isoformat(lowerer, &args[0..1])?,
        "rfc3339_parse" => {
            let (s, _) = lowerer.expr(&args[0].value)?;
            // Strict RFC-3339 (#1744): require a `Z`/`±HH:MM[:SS]` offset and
            // reject structural errors / out-of-range fields / trailing data
            // with a catchable `ValueError` (validated first).
            let require = lowerer.iconst(Ty::I64, 1);
            lowerer.throwing_call(None, "zap_datetime_parse_validate", vec![s, require]);
            // Civil wall clock as written (ISO parse ignores the zone suffix).
            let local_ts = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Call {
                dest: Some(local_ts),
                func: "zap_datetime_parse_iso".to_string(),
                args: vec![s],
            });
            // The `(Z|±HH:MM)` offset, in seconds (0 if none / `Z`).
            let off = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Call {
                dest: Some(off),
                func: "zap_datetime_rfc3339_offset".to_string(),
                args: vec![s],
            });
            // Fractional second (#1148): nanoseconds-of-second, 0 when absent.
            let nanos = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Call {
                dest: Some(nanos),
                func: "zap_datetime_parse_nanos".to_string(),
                args: vec![s],
            });
            let aware = lowerer.bconst(true);
            // An offset-parsed value carries a fixed numeric offset, no IANA zone.
            build_datetime_naive_frac(lowerer, local_ts, 0, off, aware, nanos)?
        }
        // parse_date(s) -> Date (#1744, `Date.fromisoformat`): a calendar/week
        // date only, raising `ValueError` on a time/offset/trailing/out-of-range.
        "parse_date" => {
            let (s, _) = lowerer.expr(&args[0].value)?;
            lowerer.throwing_call(None, "zap_datetime_parse_date_validate", vec![s]);
            let ts = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Call {
                dest: Some(ts),
                func: "zap_datetime_parse_iso".to_string(),
                args: vec![s],
            });
            let sid = struct_sid(lowerer, "Date")?;
            let utc = lowerer.iconst(Ty::I64, 0);
            let mut vals: Vec<Value> = Vec::with_capacity(3);
            for g in [
                "zap_datetime_year",
                "zap_datetime_month",
                "zap_datetime_day",
            ] {
                let v = lowerer.new_value(Ty::I64);
                lowerer.emit(Inst::Call {
                    dest: Some(v),
                    func: g.to_string(),
                    args: vec![ts, utc],
                });
                vals.push(v);
            }
            build_triple(lowerer, sid, [vals[0], vals[1], vals[2]])?
        }
        // parse_time(s) -> Time (#1744, `Time.fromisoformat`): a wall-clock time
        // only (with optional fraction), raising `ValueError` otherwise.
        "parse_time" => {
            let (s, _) = lowerer.expr(&args[0].value)?;
            lowerer.throwing_call(None, "zap_datetime_parse_time_validate", vec![s]);
            let sid = struct_sid(lowerer, "Time")?;
            let mut f: Vec<Value> = Vec::with_capacity(4);
            for which in 0..4i64 {
                let w = lowerer.iconst(Ty::I64, which);
                let v = lowerer.new_value(Ty::I64);
                lowerer.emit(Inst::Call {
                    dest: Some(v),
                    func: "zap_datetime_parse_time_field".to_string(),
                    args: vec![s, w],
                });
                f.push(v);
            }
            build_time(lowerer, sid, f[0], f[1], f[2], f[3])?
        }
        // add(dt, delta) -> DateTime: pure-Python WALL-CLOCK arithmetic (#974,
        // D-0221; zone-aware since #1149, §4). The Duration advances the NAIVE
        // wall-clock fields (days and sub-day units alike — in Python
        // `timedelta(days=1) == timedelta(seconds=86400)`, both naive-field
        // additions), then the offset is RE-RESOLVED at the new naive wall time
        // (fold = 0). For a naive / fixed-offset value (`zone_id == -1`) the
        // re-resolve returns the stored offset unchanged, and advancing the naive
        // wall clock equals the old instant-plus-delta math, so those results are
        // byte-for-byte identical to pre-#1149.
        "add" => {
            let sid = datetime_sid(lowerer)?;
            let (base, _) = lowerer.expr(&args[0].value)?;
            let civil = civil_fields(lowerer, base, sid);
            let old_off = lowerer.field_get(base, sid, F_OFFSET, Ty::I64);
            let aware = lowerer.field_get(base, sid, F_AWARE, Ty::I1);
            let zone_id = lowerer.field_get(base, sid, F_ZONE_ID, Ty::I64);
            let old_nanos = lowerer.field_get(base, sid, F_NANOSECOND, Ty::I64);
            // The naive wall clock as an epoch (timegm of the civil fields).
            let wall0 = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Call {
                dest: Some(wall0),
                func: "zap_datetime_to_unix".to_string(),
                args: civil,
            });
            // delta is a Duration (ns, #1047). Combine it with the base's
            // nanoseconds-of-second and split FLOORED into a whole-second carry
            // and the new fractional second (#1148), so a ±1µs delta is preserved
            // and borrows correctly across a second (and thus day/month/year)
            // boundary — no more truncating the Duration to whole seconds.
            let dur_sid = struct_sid(lowerer, "Duration")?;
            let (dbase, _) = lowerer.expr(&args[1].value)?;
            let delta = lowerer.field_get(dbase, dur_sid, 0, Ty::I64);
            let carry = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Call {
                dest: Some(carry),
                func: "zap_datetime_nanos_carry".to_string(),
                args: vec![old_nanos, delta],
            });
            let new_nanos = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Call {
                dest: Some(new_nanos),
                func: "zap_datetime_nanos_of_second".to_string(),
                args: vec![old_nanos, delta],
            });
            // Advance the NAIVE wall clock by the whole-second carry (not the UTC
            // instant); the fractional remainder rides in `new_nanos`.
            let wall1 = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Bin {
                dest: wall1,
                op: BinOp::Add,
                lhs: wall0,
                rhs: carry,
            });
            // Recompose the new civil fields from the advanced wall clock
            // (is_local = 0: the wall epoch is decomposed as UTC civil fields).
            let utc = lowerer.iconst(Ty::I64, 0);
            let mut new_civil: Vec<Value> = Vec::with_capacity(6);
            for func in GETTERS {
                let v = lowerer.new_value(Ty::I64);
                lowerer.emit(Inst::Call {
                    dest: Some(v),
                    func: func.to_string(),
                    args: vec![wall1, utc],
                });
                new_civil.push(v);
            }
            // Re-resolve the offset at the new naive wall time (fold = 0); a
            // naive / fixed value (zone_id == -1) returns `old_off` unchanged.
            let fold = lowerer.iconst(Ty::I64, 0);
            let mut rl = Vec::with_capacity(9);
            rl.push(zone_id);
            rl.extend_from_slice(&new_civil);
            rl.push(fold);
            rl.push(old_off);
            let off2 = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Call {
                dest: Some(off2),
                func: "zap_tz_resolve_local".to_string(),
                args: rl,
            });
            // Overflow-check the result year (#1746): CPython raises
            // `OverflowError` when `datetime` arithmetic leaves year 1..9999.
            lowerer.throwing_call(None, "zap_datetime_check_year_overflow", vec![new_civil[0]]);
            // Build with the advanced civil fields verbatim + the resolved offset.
            let dest = lowerer.new_value(Ty::Struct(sid));
            lowerer.emit(Inst::StructNew { dest, sid });
            for (idx, v) in new_civil.into_iter().enumerate() {
                lowerer.emit(Inst::FieldSet {
                    base: dest,
                    sid,
                    idx: idx as u32,
                    val: v,
                });
            }
            lowerer.emit(Inst::FieldSet {
                base: dest,
                sid,
                idx: F_OFFSET,
                val: off2,
            });
            lowerer.emit(Inst::FieldSet {
                base: dest,
                sid,
                idx: F_AWARE,
                val: aware,
            });
            lowerer.emit(Inst::FieldSet {
                base: dest,
                sid,
                idx: F_ZONE_ID,
                val: zone_id,
            });
            lowerer.emit(Inst::FieldSet {
                base: dest,
                sid,
                idx: F_NANOSECOND,
                val: new_nanos,
            });
            (dest, Ty::Struct(sid))
        }
        "diff" => {
            let (a, _, a_aware, _, a_ns) = instant_of(lowerer, &args[0])?;
            let (b, _, b_aware, _, b_ns) = instant_of(lowerer, &args[1])?;
            // Mixing a naive and an aware value raises TypeError (#1748, CPython).
            let aa = lowerer.coerce(a_aware, Ty::I1, Ty::I64);
            let ba = lowerer.coerce(b_aware, Ty::I1, Ty::I64);
            lowerer.throwing_call(None, "zap_datetime_require_comparable", vec![aa, ba]);
            let secs = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Bin {
                dest: secs,
                op: BinOp::Sub,
                lhs: a,
                rhs: b,
            });
            // -> Duration (ns). The whole-second difference × 1e9 plus the
            // sub-second difference (#1148). Beyond ±292 years the int64-ns
            // product overflows the Duration range (D-0227); `checked_span`
            // raises OverflowError instead of wrapping silently (#1750).
            let dur_sid = struct_sid(lowerer, "Duration")?;
            let frac = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Bin {
                dest: frac,
                op: BinOp::Sub,
                lhs: a_ns,
                rhs: b_ns,
            });
            let nanos = lowerer.new_value(Ty::I64);
            lowerer.throwing_call(Some(nanos), "zap_duration_checked_span", vec![secs, frac]);
            let dest = lowerer.new_value(Ty::Struct(dur_sid));
            lowerer.emit(Inst::StructNew { dest, sid: dur_sid });
            lowerer.emit(Inst::FieldSet {
                base: dest,
                sid: dur_sid,
                idx: 0,
                val: nanos,
            });
            (dest, Ty::Struct(dur_sid))
        }
        "before" | "after" | "equal" => {
            let (a, _, a_aware, _, a_ns) = instant_of(lowerer, &args[0])?;
            let (b, _, b_aware, _, b_ns) = instant_of(lowerer, &args[1])?;
            // Naive/aware mixing (#1748, CPython): `before`/`after` raise
            // TypeError; `equal` returns False (never raises). Compute
            // `same_aware` for `equal` and gate `before`/`after` with a check.
            let aa = lowerer.coerce(a_aware, Ty::I1, Ty::I64);
            let ba = lowerer.coerce(b_aware, Ty::I1, Ty::I64);
            if method == "equal" {
                let same_aware = lowerer.new_value(Ty::I1);
                lowerer.emit(Inst::ICmp {
                    dest: same_aware,
                    pred: CmpPred::Eq,
                    lhs: aa,
                    rhs: ba,
                });
                let inst_eq = lowerer.new_value(Ty::I1);
                lowerer.emit(Inst::ICmp {
                    dest: inst_eq,
                    pred: CmpPred::Eq,
                    lhs: a,
                    rhs: b,
                });
                let ns_eq = lowerer.new_value(Ty::I1);
                lowerer.emit(Inst::ICmp {
                    dest: ns_eq,
                    pred: CmpPred::Eq,
                    lhs: a_ns,
                    rhs: b_ns,
                });
                let t = lowerer.new_value(Ty::I1);
                lowerer.emit(Inst::Bin {
                    dest: t,
                    op: BinOp::And,
                    lhs: inst_eq,
                    rhs: ns_eq,
                });
                let d = lowerer.new_value(Ty::I1);
                lowerer.emit(Inst::Bin {
                    dest: d,
                    op: BinOp::And,
                    lhs: t,
                    rhs: same_aware,
                });
                return Ok(Some((d, Ty::I1)));
            }
            lowerer.throwing_call(None, "zap_datetime_require_comparable", vec![aa, ba]);
            // Compare (instant, nanosecond) LEXICOGRAPHICALLY (#1148): the
            // sub-second fraction is observed without narrowing the date range a
            // single `instant·1e9 + nanos` int64 would (overflows outside
            // ≈1678–2262). `before`/`after` = instant ordered, or equal instants
            // with the fraction ordered.
            let inst_eq = lowerer.new_value(Ty::I1);
            lowerer.emit(Inst::ICmp {
                dest: inst_eq,
                pred: CmpPred::Eq,
                lhs: a,
                rhs: b,
            });
            let d = if method == "equal" {
                let ns_eq = lowerer.new_value(Ty::I1);
                lowerer.emit(Inst::ICmp {
                    dest: ns_eq,
                    pred: CmpPred::Eq,
                    lhs: a_ns,
                    rhs: b_ns,
                });
                let d = lowerer.new_value(Ty::I1);
                lowerer.emit(Inst::Bin {
                    dest: d,
                    op: BinOp::And,
                    lhs: inst_eq,
                    rhs: ns_eq,
                });
                d
            } else {
                let pred = if method == "before" {
                    CmpPred::Lt
                } else {
                    CmpPred::Gt
                };
                let inst_ord = lowerer.new_value(Ty::I1);
                lowerer.emit(Inst::ICmp {
                    dest: inst_ord,
                    pred,
                    lhs: a,
                    rhs: b,
                });
                let ns_ord = lowerer.new_value(Ty::I1);
                lowerer.emit(Inst::ICmp {
                    dest: ns_ord,
                    pred,
                    lhs: a_ns,
                    rhs: b_ns,
                });
                // inst_ord | (inst_eq & ns_ord)
                let tie = lowerer.new_value(Ty::I1);
                lowerer.emit(Inst::Bin {
                    dest: tie,
                    op: BinOp::And,
                    lhs: inst_eq,
                    rhs: ns_ord,
                });
                let d = lowerer.new_value(Ty::I1);
                lowerer.emit(Inst::Bin {
                    dest: d,
                    op: BinOp::Or,
                    lhs: inst_ord,
                    rhs: tie,
                });
                d
            };
            (d, Ty::I1)
        }
        "weekday" | "day_of_year" => {
            let comps = components_of(lowerer, &args[0])?;
            let func = if method == "weekday" {
                "zap_datetime_weekday"
            } else {
                "zap_datetime_day_of_year"
            };
            let d = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Call {
                dest: Some(d),
                func: func.to_string(),
                args: comps,
            });
            (d, Ty::I64)
        }
        "isoweekday" => {
            let comps = components_of(lowerer, &args[0])?;
            let w = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Call {
                dest: Some(w),
                func: "zap_datetime_weekday".to_string(),
                args: comps,
            });
            let one = lowerer.iconst(Ty::I64, 1);
            let d = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Bin {
                dest: d,
                op: BinOp::Add,
                lhs: w,
                rhs: one,
            });
            (d, Ty::I64)
        }
        // Timezone database (#1045, D-0225).
        "zone" => {
            let (nm, _) = lowerer.expr(&args[0].value)?;
            // Validate against the bundled zone index; returns the name back,
            // raising a catchable error for an unknown zone.
            let valid = lowerer.new_value(Ty::Ptr);
            lowerer.throwing_call(Some(valid), "zap_tz_zone_require", vec![nm]);
            let off = lowerer.iconst(Ty::I64, 0);
            let fixed = lowerer.bconst(false);
            build_timezone(lowerer, valid, off, fixed)?
        }
        // local_zone() -> TimeZone (#1171): the host system's configured zone as
        // a NAMED handle (a bundled IANA name), so it re-resolves across DST in
        // astimezone/resolve just like zone(name). Raises (throwing) when the
        // host zone cannot be resolved to a bundled key.
        "local_zone" => {
            let name = lowerer.new_value(Ty::Ptr);
            lowerer.throwing_call(Some(name), "zap_datetime_local_zone_name", vec![]);
            let off = lowerer.iconst(Ty::I64, 0);
            let fixed = lowerer.bconst(false);
            build_timezone(lowerer, name, off, fixed)?
        }
        "fixed_offset" => {
            // offset as positional OR minutes=; optional name= (#1752).
            let mv_arg = args
                .iter()
                .find(|a| a.name.is_none() || a.name.as_deref() == Some("minutes"))
                .expect("sema requires the minutes offset");
            let (mv, mt) = lowerer.expr(&mv_arg.value)?;
            let mins = lowerer.coerce(mv, mt, Ty::I64);
            // Range-validate the offset (#1746): CPython requires a fixed offset
            // strictly within ±24h; |minutes| >= 1440 raises a `ValueError`.
            lowerer.throwing_call(None, "zap_datetime_check_offset_minutes", vec![mins]);
            let sixty = lowerer.iconst(Ty::I64, 60);
            let off = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Bin {
                dest: off,
                op: BinOp::Mul,
                lhs: mins,
                rhs: sixty,
            });
            let name = match args.iter().find(|a| a.name.as_deref() == Some("name")) {
                Some(a) => lowerer.expr(&a.value)?.0,
                None => {
                    let empty = lowerer.new_value(Ty::Ptr);
                    lowerer.emit(Inst::StrConst {
                        dest: empty,
                        bytes: Vec::new(),
                    });
                    empty
                }
            };
            let fixed = lowerer.bconst(true);
            build_timezone(lowerer, name, off, fixed)?
        }
        // utc() -> TimeZone: the UTC constant (fixed offset 0, name "UTC"), #1752.
        "utc" => {
            let off = lowerer.iconst(Ty::I64, 0);
            let name = lowerer.new_value(Ty::Ptr);
            lowerer.emit(Inst::StrConst {
                dest: name,
                bytes: b"UTC".to_vec(),
            });
            let fixed = lowerer.bconst(true);
            build_timezone(lowerer, name, off, fixed)?
        }
        "astimezone" => {
            let (inst, _off, _aware, _zid, src_ns) = instant_of(lowerer, &args[0])?;
            let tzsid = timezone_sid(lowerer)?;
            let (tzbase, _) = lowerer.expr(&args[1].value)?;
            let zname = lowerer.field_get(tzbase, tzsid, TZ_NAME, Ty::Ptr);
            let zoff = lowerer.field_get(tzbase, tzsid, TZ_OFFSET, Ty::I64);
            let zfixed_i1 = lowerer.field_get(tzbase, tzsid, TZ_FIXED, Ty::I1);
            let zfixed = lowerer.coerce(zfixed_i1, Ty::I1, Ty::I64);
            build_in_zone(lowerer, inst, src_ns, zname, zoff, zfixed)?
        }
        // to_local(dt) -> DateTime (#1752): convert to the host local named zone
        // (CPython `dt.astimezone()`), resolved across DST like `local_zone()`.
        "to_local" => {
            let (inst, _off, _aware, _zid, src_ns) = instant_of(lowerer, &args[0])?;
            let name = lowerer.new_value(Ty::Ptr);
            lowerer.throwing_call(Some(name), "zap_datetime_local_zone_name", vec![]);
            let zoff = lowerer.iconst(Ty::I64, 0);
            let not_fixed = lowerer.iconst(Ty::I64, 0);
            build_in_zone(lowerer, inst, src_ns, name, zoff, not_fixed)?
        }
        // now_in(tz) -> DateTime (#1752): the current instant as an aware value
        // in `tz` (CPython `datetime.now(tz)`).
        "now_in" => {
            let wall = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Call {
                dest: Some(wall),
                func: "zap_datetime_now_wall_ns".to_string(),
                args: vec![],
            });
            let zero = lowerer.iconst(Ty::I64, 0);
            let inst = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Call {
                dest: Some(inst),
                func: "zap_datetime_nanos_carry".to_string(),
                args: vec![zero, wall],
            });
            let zero2 = lowerer.iconst(Ty::I64, 0);
            let src_ns = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Call {
                dest: Some(src_ns),
                func: "zap_datetime_nanos_of_second".to_string(),
                args: vec![zero2, wall],
            });
            let tzsid = timezone_sid(lowerer)?;
            let (tzbase, _) = lowerer.expr(&args[0].value)?;
            let zname = lowerer.field_get(tzbase, tzsid, TZ_NAME, Ty::Ptr);
            let zoff = lowerer.field_get(tzbase, tzsid, TZ_OFFSET, Ty::I64);
            let zfixed_i1 = lowerer.field_get(tzbase, tzsid, TZ_FIXED, Ty::I1);
            let zfixed = lowerer.coerce(zfixed_i1, Ty::I1, Ty::I64);
            build_in_zone(lowerer, inst, src_ns, zname, zoff, zfixed)?
        }
        // from_timestamp_in(ts, tz) -> DateTime (#1752): an aware value in `tz`
        // from a Unix timestamp (CPython `datetime.fromtimestamp(ts, tz)`).
        "from_timestamp_in" => {
            let (v, vt) = lowerer.expr(&args[0].value)?;
            let (inst, src_ns) = if vt.is_float() {
                let f = lowerer.coerce(v, vt, Ty::F64);
                let sec = lowerer.new_value(Ty::I64);
                lowerer.throwing_call(Some(sec), "zap_datetime_float_ts_sec", vec![f]);
                let ns = lowerer.new_value(Ty::I64);
                lowerer.throwing_call(Some(ns), "zap_datetime_float_ts_nanos", vec![f]);
                (sec, ns)
            } else {
                (lowerer.coerce(v, vt, Ty::I64), lowerer.iconst(Ty::I64, 0))
            };
            let tzsid = timezone_sid(lowerer)?;
            let (tzbase, _) = lowerer.expr(&args[1].value)?;
            let zname = lowerer.field_get(tzbase, tzsid, TZ_NAME, Ty::Ptr);
            let zoff = lowerer.field_get(tzbase, tzsid, TZ_OFFSET, Ty::I64);
            let zfixed_i1 = lowerer.field_get(tzbase, tzsid, TZ_FIXED, Ty::I1);
            let zfixed = lowerer.coerce(zfixed_i1, Ty::I1, Ty::I64);
            build_in_zone(lowerer, inst, src_ns, zname, zoff, zfixed)?
        }
        // replace(dt, field=val, ...) -> DateTime (#1046, D-0226; zone-aware
        // since #1149): copy the civil fields, override the supplied ones, carry
        // the zone (is_aware / zone_id). For a NAMED-zone value (zone_id >= 0)
        // the offset is RE-RESOLVED against the new wall clock (fold = 0), so
        // e.g. local noon Mar 9 replaced to day=10 moves -05:00 → -04:00. A
        // naive / fixed value (zone_id == -1) keeps its stored offset, matching
        // the pre-#1149 pure-civil-substitution behaviour.
        "replace" => {
            let date_sid = struct_sid(lowerer, "Date")?;
            let time_sid = struct_sid(lowerer, "Time")?;
            let (base, vty) = lowerer.expr(&args[0].value)?;
            // Date.replace(year=, month=, day=) -> Date (#1751).
            if matches!(vty, Ty::Struct(s) if s == date_sid) {
                let mut c = [
                    lowerer.field_get(base, date_sid, 0, Ty::I64),
                    lowerer.field_get(base, date_sid, 1, Ty::I64),
                    lowerer.field_get(base, date_sid, 2, Ty::I64),
                ];
                for a in &args[1..] {
                    let name = a.name.as_deref().unwrap_or("");
                    let (v, vt) = lowerer.expr(&a.value)?;
                    let iv = lowerer.coerce(v, vt, Ty::I64);
                    match name {
                        "year" => c[0] = iv,
                        "month" => c[1] = iv,
                        _ => c[2] = iv,
                    }
                }
                lowerer.throwing_call(None, "zap_datetime_check_date", vec![c[0], c[1], c[2]]);
                return build_triple(lowerer, date_sid, c).map(Some);
            }
            // Time.replace(hour=, minute=, second=, microsecond=/nanosecond=) -> Time.
            if matches!(vty, Ty::Struct(s) if s == time_sid) {
                let mut t = [
                    lowerer.field_get(base, time_sid, 0, Ty::I64),
                    lowerer.field_get(base, time_sid, 1, Ty::I64),
                    lowerer.field_get(base, time_sid, 2, Ty::I64),
                ];
                let mut nanos = lowerer.field_get(base, time_sid, 3, Ty::I64);
                for a in &args[1..] {
                    let name = a.name.as_deref().unwrap_or("");
                    let (v, vt) = lowerer.expr(&a.value)?;
                    let iv = lowerer.coerce(v, vt, Ty::I64);
                    match name {
                        "hour" => t[0] = iv,
                        "minute" => t[1] = iv,
                        "second" => t[2] = iv,
                        "microsecond" => {
                            let k = lowerer.iconst(Ty::I64, 1000);
                            let n = lowerer.new_value(Ty::I64);
                            lowerer.emit(Inst::Bin {
                                dest: n,
                                op: BinOp::Mul,
                                lhs: iv,
                                rhs: k,
                            });
                            nanos = n;
                        }
                        _ => nanos = iv,
                    }
                }
                lowerer.throwing_call(
                    None,
                    "zap_datetime_check_time",
                    vec![t[0], t[1], t[2], nanos],
                );
                return build_time(lowerer, time_sid, t[0], t[1], t[2], nanos).map(Some);
            }
            // DateTime.replace (#1046, zone-aware since #1149) — reuse `base`.
            let sid = datetime_sid(lowerer)?;
            let mut civil = civil_fields(lowerer, base, sid);
            let old_off = lowerer.field_get(base, sid, F_OFFSET, Ty::I64);
            let aware = lowerer.field_get(base, sid, F_AWARE, Ty::I1);
            let zone_id = lowerer.field_get(base, sid, F_ZONE_ID, Ty::I64);
            // The fractional second rides through unchanged unless `microsecond=`
            // / `nanosecond=` overrides it (#1148); sema rejects both at once.
            let mut nanos = lowerer.field_get(base, sid, F_NANOSECOND, Ty::I64);
            for a in &args[1..] {
                let name = a
                    .name
                    .as_deref()
                    .ok_or_else(|| err("datetime.replace() field must be a keyword argument"))?;
                let (v, vt) = lowerer.expr(&a.value)?;
                let iv = lowerer.coerce(v, vt, Ty::I64);
                match name {
                    "microsecond" => {
                        let thousand = lowerer.iconst(Ty::I64, 1000);
                        let n = lowerer.new_value(Ty::I64);
                        lowerer.emit(Inst::Bin {
                            dest: n,
                            op: BinOp::Mul,
                            lhs: iv,
                            rhs: thousand,
                        });
                        nanos = n;
                    }
                    "nanosecond" => {
                        nanos = iv;
                    }
                    _ => {
                        let idx = REPLACE_FIELDS
                            .iter()
                            .position(|f| *f == name)
                            .ok_or_else(|| err("datetime.replace() unknown field"))?;
                        civil[idx] = iv;
                    }
                }
            }
            // Range-validate the substituted civil fields + fraction (#1746):
            // `replace(dt, month=13)` / `microsecond=1000000` etc. raise a
            // catchable `ValueError`, matching CPython's `replace`.
            lowerer.throwing_call(
                None,
                "zap_datetime_check_datetime",
                vec![
                    civil[0], civil[1], civil[2], civil[3], civil[4], civil[5], nanos,
                ],
            );
            // Re-resolve the offset at the new wall clock for a named zone,
            // PRESERVING dt's side of a fall-back overlap (its carried offset
            // identifies the fold, #1748) instead of always snapping to fold=0.
            // A naive/fixed value (zone_id < 0) keeps `old_off`.
            let mut rl_args = Vec::with_capacity(9);
            rl_args.push(zone_id);
            rl_args.extend_from_slice(&civil);
            rl_args.push(old_off);
            rl_args.push(old_off);
            let off = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Call {
                dest: Some(off),
                func: "zap_tz_resolve_preserve".to_string(),
                args: rl_args,
            });
            let dest = lowerer.new_value(Ty::Struct(sid));
            lowerer.emit(Inst::StructNew { dest, sid });
            for (idx, v) in civil.into_iter().enumerate() {
                lowerer.emit(Inst::FieldSet {
                    base: dest,
                    sid,
                    idx: idx as u32,
                    val: v,
                });
            }
            lowerer.emit(Inst::FieldSet {
                base: dest,
                sid,
                idx: F_OFFSET,
                val: off,
            });
            lowerer.emit(Inst::FieldSet {
                base: dest,
                sid,
                idx: F_AWARE,
                val: aware,
            });
            lowerer.emit(Inst::FieldSet {
                base: dest,
                sid,
                idx: F_ZONE_ID,
                val: zone_id,
            });
            lowerer.emit(Inst::FieldSet {
                base: dest,
                sid,
                idx: F_NANOSECOND,
                val: nanos,
            });
            (dest, Ty::Struct(sid))
        }
        // date(y, mo, d) -> Date / time(h, mi, s) -> Time (#1046): civil-field
        // constructors. Fields are range-validated (#1746): an out-of-range
        // value raises a catchable `ValueError` (CPython parity, supersedes
        // D-0226), routed through `throwing_call` so a `try/except` catches it.
        "date" => {
            let sid = struct_sid(lowerer, "Date")?;
            let v = positional_civil(lowerer, args, 3)?;
            lowerer.throwing_call(None, "zap_datetime_check_date", vec![v[0], v[1], v[2]]);
            build_triple(lowerer, sid, [v[0], v[1], v[2]])?
        }
        // time(hour=0, minute=0, second=0, microsecond=0, nanosecond=0) -> Time
        // (#1751): 0..3 positional + keyword sub-second, range-validated.
        "time" => {
            let sid = struct_sid(lowerer, "Time")?;
            let (v, nanos) = bind_civil(lowerer, args, &["hour", "minute", "second"])?;
            lowerer.throwing_call(
                None,
                "zap_datetime_check_time",
                vec![v[0], v[1], v[2], nanos],
            );
            build_time(lowerer, sid, v[0], v[1], v[2], nanos)?
        }
        // datetime(y, mo, d, hour=0, minute=0, second=0, microsecond=0,
        // nanosecond=0) -> naive DateTime (#1751): 3..6 positional + keyword
        // sub-second, range-validated.
        "datetime" => {
            let sid = datetime_sid(lowerer)?;
            let (v, nanos) = bind_civil(
                lowerer,
                args,
                &["year", "month", "day", "hour", "minute", "second"],
            )?;
            lowerer.throwing_call(
                None,
                "zap_datetime_check_datetime",
                vec![v[0], v[1], v[2], v[3], v[4], v[5], nanos],
            );
            let zero = lowerer.iconst(Ty::I64, 0);
            let aware = lowerer.bconst(false);
            let zid = zone_none(lowerer);
            let dest = lowerer.new_value(Ty::Struct(sid));
            lowerer.emit(Inst::StructNew { dest, sid });
            for (idx, cv) in v.iter().enumerate() {
                lowerer.emit(Inst::FieldSet {
                    base: dest,
                    sid,
                    idx: idx as u32,
                    val: *cv,
                });
            }
            lowerer.emit(Inst::FieldSet {
                base: dest,
                sid,
                idx: F_OFFSET,
                val: zero,
            });
            lowerer.emit(Inst::FieldSet {
                base: dest,
                sid,
                idx: F_AWARE,
                val: aware,
            });
            lowerer.emit(Inst::FieldSet {
                base: dest,
                sid,
                idx: F_ZONE_ID,
                val: zid,
            });
            lowerer.emit(Inst::FieldSet {
                base: dest,
                sid,
                idx: F_NANOSECOND,
                val: nanos,
            });
            (dest, Ty::Struct(sid))
        }
        // to_date(dt) -> Date (fields 0..=2).
        "to_date" => {
            let dtsid = datetime_sid(lowerer)?;
            let (base, _) = lowerer.expr(&args[0].value)?;
            let sid = struct_sid(lowerer, "Date")?;
            let vals = [
                lowerer.field_get(base, dtsid, 0, Ty::I64),
                lowerer.field_get(base, dtsid, 1, Ty::I64),
                lowerer.field_get(base, dtsid, 2, Ty::I64),
            ];
            build_triple(lowerer, sid, vals)?
        }
        // to_time(dt) -> Time (civil hour/minute/second at 3..=5, plus the
        // sub-second fraction carried from the DateTime, #1745).
        "to_time" => {
            let dtsid = datetime_sid(lowerer)?;
            let (base, _) = lowerer.expr(&args[0].value)?;
            let sid = struct_sid(lowerer, "Time")?;
            let h = lowerer.field_get(base, dtsid, 3, Ty::I64);
            let mi = lowerer.field_get(base, dtsid, 4, Ty::I64);
            let s = lowerer.field_get(base, dtsid, 5, Ty::I64);
            let ns = lowerer.field_get(base, dtsid, F_NANOSECOND, Ty::I64);
            build_time(lowerer, sid, h, mi, s, ns)?
        }
        // combine(date, time) -> naive DateTime (#1046).
        "combine" => {
            let dtsid = datetime_sid(lowerer)?;
            let date_sid = struct_sid(lowerer, "Date")?;
            let time_sid = struct_sid(lowerer, "Time")?;
            let (dbase, _) = lowerer.expr(&args[0].value)?;
            let (tbase, _) = lowerer.expr(&args[1].value)?;
            let civil = [
                lowerer.field_get(dbase, date_sid, 0, Ty::I64),
                lowerer.field_get(dbase, date_sid, 1, Ty::I64),
                lowerer.field_get(dbase, date_sid, 2, Ty::I64),
                lowerer.field_get(tbase, time_sid, 0, Ty::I64),
                lowerer.field_get(tbase, time_sid, 1, Ty::I64),
                lowerer.field_get(tbase, time_sid, 2, Ty::I64),
            ];
            let dest = lowerer.new_value(Ty::Struct(dtsid));
            lowerer.emit(Inst::StructNew { dest, sid: dtsid });
            for (idx, v) in civil.into_iter().enumerate() {
                lowerer.emit(Inst::FieldSet {
                    base: dest,
                    sid: dtsid,
                    idx: idx as u32,
                    val: v,
                });
            }
            let zero = lowerer.iconst(Ty::I64, 0);
            lowerer.emit(Inst::FieldSet {
                base: dest,
                sid: dtsid,
                idx: F_OFFSET,
                val: zero,
            });
            let naive = lowerer.bconst(false);
            lowerer.emit(Inst::FieldSet {
                base: dest,
                sid: dtsid,
                idx: F_AWARE,
                val: naive,
            });
            let zid = zone_none(lowerer);
            lowerer.emit(Inst::FieldSet {
                base: dest,
                sid: dtsid,
                idx: F_ZONE_ID,
                val: zid,
            });
            // Carry the Time's sub-second fraction into the DateTime (#1745).
            let t_ns = lowerer.field_get(tbase, time_sid, 3, Ty::I64);
            lowerer.emit(Inst::FieldSet {
                base: dest,
                sid: dtsid,
                idx: F_NANOSECOND,
                val: t_ns,
            });
            (dest, Ty::Struct(dtsid))
        }
        // date_today() -> Date: the current LOCAL calendar date.
        "date_today" => {
            let sid = struct_sid(lowerer, "Date")?;
            let ts = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Call {
                dest: Some(ts),
                func: "zap_datetime_now_unix".to_string(),
                args: vec![],
            });
            let local = lowerer.iconst(Ty::I64, 1);
            let vals = [
                {
                    let v = lowerer.new_value(Ty::I64);
                    lowerer.emit(Inst::Call {
                        dest: Some(v),
                        func: "zap_datetime_year".to_string(),
                        args: vec![ts, local],
                    });
                    v
                },
                {
                    let v = lowerer.new_value(Ty::I64);
                    lowerer.emit(Inst::Call {
                        dest: Some(v),
                        func: "zap_datetime_month".to_string(),
                        args: vec![ts, local],
                    });
                    v
                },
                {
                    let v = lowerer.new_value(Ty::I64);
                    lowerer.emit(Inst::Call {
                        dest: Some(v),
                        func: "zap_datetime_day".to_string(),
                        args: vec![ts, local],
                    });
                    v
                },
            ];
            build_triple(lowerer, sid, vals)?
        }
        // (Date) -> int64 weekday / isoweekday / day_of_year (#1055). Reuse the
        // DateTime runtime helpers over (y, mo, d, 0, 0, 0).
        "date_weekday" | "date_isoweekday" | "date_day_of_year" => {
            let date_sid = struct_sid(lowerer, "Date")?;
            let (base, _) = lowerer.expr(&args[0].value)?;
            let zero = lowerer.iconst(Ty::I64, 0);
            let comps = vec![
                lowerer.field_get(base, date_sid, 0, Ty::I64),
                lowerer.field_get(base, date_sid, 1, Ty::I64),
                lowerer.field_get(base, date_sid, 2, Ty::I64),
                zero,
                zero,
                zero,
            ];
            let func = if method == "date_day_of_year" {
                "zap_datetime_day_of_year"
            } else {
                "zap_datetime_weekday"
            };
            let w = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Call {
                dest: Some(w),
                func: func.to_string(),
                args: comps,
            });
            if method == "date_isoweekday" {
                let one = lowerer.iconst(Ty::I64, 1);
                let d = lowerer.new_value(Ty::I64);
                lowerer.emit(Inst::Bin {
                    dest: d,
                    op: BinOp::Add,
                    lhs: w,
                    rhs: one,
                });
                (d, Ty::I64)
            } else {
                (w, Ty::I64)
            }
        }
        // resolve(tz, year, month, day, hour, minute, second, fold=0,
        // nanosecond=0) -> DateTime (#1149, #1361): localize a wall clock into
        // `tz`, picking the `fold` instant on an overlap and PEP-495-resolving a
        // gap, and carrying an optional sub-second `nanosecond=` fraction. The
        // civil fields are stored verbatim; only the offset is zone-resolved (the
        // UTC instant is derived on demand as timegm(civil) − offset, as
        // everywhere else).
        "resolve" => {
            let sid = datetime_sid(lowerer)?;
            let tzsid = timezone_sid(lowerer)?;
            let (tzbase, _) = lowerer.expr(&args[0].value)?;
            let zname = lowerer.field_get(tzbase, tzsid, TZ_NAME, Ty::Ptr);
            let zoff = lowerer.field_get(tzbase, tzsid, TZ_OFFSET, Ty::I64);
            let zfixed_i1 = lowerer.field_get(tzbase, tzsid, TZ_FIXED, Ty::I1);
            let zfixed = lowerer.coerce(zfixed_i1, Ty::I1, Ty::I64);
            let zone_id = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Call {
                dest: Some(zone_id),
                func: "zap_tz_zone_id".to_string(),
                args: vec![zname, zfixed],
            });
            // Six civil components (positional, after `tz`).
            let mut civil: Vec<Value> = Vec::with_capacity(6);
            for a in args.iter().skip(1).take(6) {
                let (v, vt) = lowerer.expr(&a.value)?;
                civil.push(lowerer.coerce(v, vt, Ty::I64));
            }
            let fold = resolve_fold(lowerer, args)?;
            let nanos = resolve_nanosecond(lowerer, args)?;
            // Range-validate the user civil fields, fold and fraction (#1746):
            // `resolve(tz, 2024, 2, 30, …)` / `fold=7` raise a catchable
            // `ValueError`, matching CPython. The zone offset is derived after.
            lowerer.throwing_call(
                None,
                "zap_datetime_check_datetime",
                vec![
                    civil[0], civil[1], civil[2], civil[3], civil[4], civil[5], nanos,
                ],
            );
            lowerer.throwing_call(None, "zap_datetime_check_fold", vec![fold]);
            // Offset for the wall clock in the zone; a fixed zone (zone_id == -1)
            // returns its constant `zoff`.
            let mut rl = Vec::with_capacity(9);
            rl.push(zone_id);
            rl.extend_from_slice(&civil);
            rl.push(fold);
            rl.push(zoff);
            let off = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Call {
                dest: Some(off),
                func: "zap_tz_resolve_local".to_string(),
                args: rl,
            });
            let aware = lowerer.bconst(true);
            let dest = lowerer.new_value(Ty::Struct(sid));
            lowerer.emit(Inst::StructNew { dest, sid });
            for (idx, v) in civil.into_iter().enumerate() {
                lowerer.emit(Inst::FieldSet {
                    base: dest,
                    sid,
                    idx: idx as u32,
                    val: v,
                });
            }
            lowerer.emit(Inst::FieldSet {
                base: dest,
                sid,
                idx: F_OFFSET,
                val: off,
            });
            lowerer.emit(Inst::FieldSet {
                base: dest,
                sid,
                idx: F_AWARE,
                val: aware,
            });
            lowerer.emit(Inst::FieldSet {
                base: dest,
                sid,
                idx: F_ZONE_ID,
                val: zone_id,
            });
            // Optional sub-second fraction (#1361): a `nanosecond=` keyword
            // overrides the default 0 (whole seconds), so a chosen `fold` and a
            // fractional second can be constructed together. `nanos` was computed
            // and range-validated above (#1746).
            lowerer.emit(Inst::FieldSet {
                base: dest,
                sid,
                idx: F_NANOSECOND,
                val: nanos,
            });
            (dest, Ty::Struct(sid))
        }
        // is_ambiguous(dt) / is_imaginary(dt) -> bool (#1149): classify dt's wall
        // clock against its retained zone. A naive / fixed value (zone_id == -1)
        // is always unique (kind 0), so both are false.
        "is_ambiguous" | "is_imaginary" => {
            let sid = datetime_sid(lowerer)?;
            let (base, _) = lowerer.expr(&args[0].value)?;
            let zone_id = lowerer.field_get(base, sid, F_ZONE_ID, Ty::I64);
            let mut ck = Vec::with_capacity(7);
            ck.push(zone_id);
            ck.extend(civil_fields(lowerer, base, sid));
            let kind = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Call {
                dest: Some(kind),
                func: "zap_tz_civil_kind".to_string(),
                args: ck,
            });
            let want = lowerer.iconst(Ty::I64, if method == "is_ambiguous" { 2 } else { 1 });
            let d = lowerer.new_value(Ty::I1);
            lowerer.emit(Inst::ICmp {
                dest: d,
                pred: CmpPred::Eq,
                lhs: kind,
                rhs: want,
            });
            (d, Ty::I1)
        }
        // resolve_imaginary(dt) -> DateTime (#1149): if dt's wall clock falls in a
        // spring-forward gap, shift it forward by the gap length onto the real
        // post-transition time; otherwise return dt unchanged. Computed via the
        // canonical real instant + its offset, so a non-gap value rebuilds to the
        // same wall clock.
        "resolve_imaginary" => {
            let sid = datetime_sid(lowerer)?;
            let (base, _) = lowerer.expr(&args[0].value)?;
            let zone_id = lowerer.field_get(base, sid, F_ZONE_ID, Ty::I64);
            let old_off = lowerer.field_get(base, sid, F_OFFSET, Ty::I64);
            let aware = lowerer.field_get(base, sid, F_AWARE, Ty::I1);
            // The gap shift is whole seconds, so the fraction rides through (#1148).
            let src_ns = lowerer.field_get(base, sid, F_NANOSECOND, Ty::I64);
            let mut ia = Vec::with_capacity(8);
            ia.push(zone_id);
            ia.extend(civil_fields(lowerer, base, sid));
            ia.push(old_off);
            let inst = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Call {
                dest: Some(inst),
                func: "zap_tz_imaginary_instant".to_string(),
                args: ia,
            });
            let off = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Call {
                dest: Some(off),
                func: "zap_tz_offset_at_id".to_string(),
                args: vec![zone_id, inst, old_off],
            });
            let local_ts = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Bin {
                dest: local_ts,
                op: BinOp::Add,
                lhs: inst,
                rhs: off,
            });
            build_datetime(lowerer, local_ts, 0, off, aware, zone_id, src_ns)?
        }
        // --- #1751: calendar methods + constants ---
        // date_from_timestamp(ts) -> Date (CPython `date.fromtimestamp`): the
        // UTC civil date of the (floored) timestamp.
        "date_from_timestamp" => {
            let (v, vt) = lowerer.expr(&args[0].value)?;
            let ts = if vt.is_float() {
                let f = lowerer.coerce(v, vt, Ty::F64);
                let sec = lowerer.new_value(Ty::I64);
                lowerer.throwing_call(Some(sec), "zap_datetime_float_ts_sec", vec![f]);
                sec
            } else {
                lowerer.coerce(v, vt, Ty::I64)
            };
            date_from_ts(lowerer, ts)?
        }
        // to_ordinal(x) -> int (proleptic Gregorian ordinal; Date or DateTime).
        "to_ordinal" => {
            let comps = components_of(lowerer, &args[0])?;
            let d = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Call {
                dest: Some(d),
                func: "zap_datetime_to_ordinal".to_string(),
                args: vec![comps[0], comps[1], comps[2]],
            });
            (d, Ty::I64)
        }
        // from_ordinal(n) -> Date: n days since 0001-01-01 (== 1) -> civil date.
        "from_ordinal" => {
            let (v, vt) = lowerer.expr(&args[0].value)?;
            let n = lowerer.coerce(v, vt, Ty::I64);
            let base = lowerer.iconst(Ty::I64, 719163);
            let days = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Bin {
                dest: days,
                op: BinOp::Sub,
                lhs: n,
                rhs: base,
            });
            let secpd = lowerer.iconst(Ty::I64, 86400);
            let ts = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Bin {
                dest: ts,
                op: BinOp::Mul,
                lhs: days,
                rhs: secpd,
            });
            date_from_ts(lowerer, ts)?
        }
        // isocalendar(x) -> (iso_year, iso_week, iso_weekday); Date or DateTime.
        "isocalendar" => {
            let comps = components_of(lowerer, &args[0])?;
            let (y, mo, d) = (comps[0], comps[1], comps[2]);
            let mut vals: Vec<Value> = Vec::with_capacity(3);
            for func in [
                "zap_datetime_iso_year",
                "zap_datetime_iso_week",
                "zap_datetime_iso_weekday",
            ] {
                let v = lowerer.new_value(Ty::I64);
                lowerer.emit(Inst::Call {
                    dest: Some(v),
                    func: func.to_string(),
                    args: vec![y, mo, d],
                });
                vals.push(v);
            }
            let sid = lowerer
                .ctx
                .tuples
                .borrow_mut()
                .intern(vec![Ty::I64, Ty::I64, Ty::I64]);
            let dest = lowerer.new_value(Ty::Struct(sid));
            lowerer.emit(Inst::StructNew { dest, sid });
            for (idx, v) in vals.into_iter().enumerate() {
                lowerer.emit(Inst::FieldSet {
                    base: dest,
                    sid,
                    idx: idx as u32,
                    val: v,
                });
            }
            (dest, Ty::Struct(sid))
        }
        // from_isocalendar(iso_year, week, weekday) -> Date.
        "from_isocalendar" => {
            let v = positional_civil(lowerer, args, 3)?;
            let ts = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Call {
                dest: Some(ts),
                func: "zap_datetime_from_isocalendar".to_string(),
                args: vec![v[0], v[1], v[2]],
            });
            date_from_ts(lowerer, ts)?
        }
        // MINYEAR / MAXYEAR constants.
        "minyear" => (lowerer.iconst(Ty::I64, 1), Ty::I64),
        "maxyear" => (lowerer.iconst(Ty::I64, 9999), Ty::I64),
        // DateTime.min / .max (naive). resolution = 1 nanosecond.
        "min" | "max" => {
            let sid = datetime_sid(lowerer)?;
            let (y, mo, d, h, mi, s, ns) = if method == "min" {
                (1, 1, 1, 0, 0, 0, 0)
            } else {
                (9999, 12, 31, 23, 59, 59, 999_999_999)
            };
            build_civil_datetime(lowerer, sid, [y, mo, d, h, mi, s], ns)?
        }
        "date_min" | "date_max" => {
            let sid = struct_sid(lowerer, "Date")?;
            let v = if method == "date_min" {
                [1i64, 1, 1]
            } else {
                [9999, 12, 31]
            };
            let a = lowerer.iconst(Ty::I64, v[0]);
            let b = lowerer.iconst(Ty::I64, v[1]);
            let c = lowerer.iconst(Ty::I64, v[2]);
            build_triple(lowerer, sid, [a, b, c])?
        }
        "time_min" | "time_max" => {
            let sid = struct_sid(lowerer, "Time")?;
            let v = if method == "time_min" {
                [0i64, 0, 0, 0]
            } else {
                [23, 59, 59, 999_999_999]
            };
            let h = lowerer.iconst(Ty::I64, v[0]);
            let mi = lowerer.iconst(Ty::I64, v[1]);
            let s = lowerer.iconst(Ty::I64, v[2]);
            let ns = lowerer.iconst(Ty::I64, v[3]);
            build_time(lowerer, sid, h, mi, s, ns)?
        }
        "resolution" => {
            let dur_sid = struct_sid(lowerer, "Duration")?;
            let one = lowerer.iconst(Ty::I64, 1);
            let dest = lowerer.new_value(Ty::Struct(dur_sid));
            lowerer.emit(Inst::StructNew { dest, sid: dur_sid });
            lowerer.emit(Inst::FieldSet {
                base: dest,
                sid: dur_sid,
                idx: 0,
                val: one,
            });
            (dest, Ty::Struct(dur_sid))
        }
        // --- #1747: operator-method backings ---
        // _dt_cmp(a, b) -> int64: instant-based three-way compare; raises
        // TypeError on a naive/aware mismatch (#1748).
        "_dt_cmp" => {
            let (a, _, a_aware, _, a_ns) = instant_of(lowerer, &args[0])?;
            let (b, _, b_aware, _, b_ns) = instant_of(lowerer, &args[1])?;
            let aa = lowerer.coerce(a_aware, Ty::I1, Ty::I64);
            let ba = lowerer.coerce(b_aware, Ty::I1, Ty::I64);
            lowerer.throwing_call(None, "zap_datetime_require_comparable", vec![aa, ba]);
            let d = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Call {
                dest: Some(d),
                func: "zap_datetime_cmp".to_string(),
                args: vec![a, a_ns, b, b_ns],
            });
            (d, Ty::I64)
        }
        // _dt_hash(a) -> int64: instant-consistent hash (instant * prime + nanos).
        "_dt_hash" => {
            let (inst, _off, _aware, _zid, ns) = instant_of(lowerer, &args[0])?;
            let prime = lowerer.iconst(Ty::I64, 1_000_003);
            let scaled = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Bin {
                dest: scaled,
                op: BinOp::Mul,
                lhs: inst,
                rhs: prime,
            });
            let h = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Bin {
                dest: h,
                op: BinOp::Add,
                lhs: scaled,
                rhs: ns,
            });
            (h, Ty::I64)
        }
        // _date_add(d, dur) -> Date: d + the floored-days of dur (CPython `date +
        // timedelta`, day-resolution via the ordinal).
        "_date_add" => {
            let date_sid = struct_sid(lowerer, "Date")?;
            let (dbase, _) = lowerer.expr(&args[0].value)?;
            let y = lowerer.field_get(dbase, date_sid, 0, Ty::I64);
            let mo = lowerer.field_get(dbase, date_sid, 1, Ty::I64);
            let dd = lowerer.field_get(dbase, date_sid, 2, Ty::I64);
            let ord = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Call {
                dest: Some(ord),
                func: "zap_datetime_to_ordinal".to_string(),
                args: vec![y, mo, dd],
            });
            let dur_sid = struct_sid(lowerer, "Duration")?;
            let (durbase, _) = lowerer.expr(&args[1].value)?;
            let nanos = lowerer.field_get(durbase, dur_sid, 0, Ty::I64);
            let days = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Call {
                dest: Some(days),
                func: "zap_duration_days".to_string(),
                args: vec![nanos],
            });
            let ord2 = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Bin {
                dest: ord2,
                op: BinOp::Add,
                lhs: ord,
                rhs: days,
            });
            let base_ord = lowerer.iconst(Ty::I64, 719163);
            let dnum = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Bin {
                dest: dnum,
                op: BinOp::Sub,
                lhs: ord2,
                rhs: base_ord,
            });
            let secpd = lowerer.iconst(Ty::I64, 86400);
            let ts = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Bin {
                dest: ts,
                op: BinOp::Mul,
                lhs: dnum,
                rhs: secpd,
            });
            let _ = date_sid;
            date_from_ts(lowerer, ts)?
        }
        // _date_diff(a, b) -> Duration: (ordinal(a) - ordinal(b)) days, raising
        // OverflowError past the Duration range.
        "_date_diff" => {
            let date_sid = struct_sid(lowerer, "Date")?;
            let read_ord = |lowerer: &mut FnLower, arg: &ast::Arg| -> Result<Value, LowerError> {
                let (b, _) = lowerer.expr(&arg.value)?;
                let y = lowerer.field_get(b, date_sid, 0, Ty::I64);
                let mo = lowerer.field_get(b, date_sid, 1, Ty::I64);
                let d = lowerer.field_get(b, date_sid, 2, Ty::I64);
                let ord = lowerer.new_value(Ty::I64);
                lowerer.emit(Inst::Call {
                    dest: Some(ord),
                    func: "zap_datetime_to_ordinal".to_string(),
                    args: vec![y, mo, d],
                });
                Ok(ord)
            };
            let oa = read_ord(lowerer, &args[0])?;
            let ob = read_ord(lowerer, &args[1])?;
            let days = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Bin {
                dest: days,
                op: BinOp::Sub,
                lhs: oa,
                rhs: ob,
            });
            let secpd = lowerer.iconst(Ty::I64, 86400);
            let secs = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Bin {
                dest: secs,
                op: BinOp::Mul,
                lhs: days,
                rhs: secpd,
            });
            let zero = lowerer.iconst(Ty::I64, 0);
            let nanos = lowerer.new_value(Ty::I64);
            lowerer.throwing_call(Some(nanos), "zap_duration_checked_span", vec![secs, zero]);
            let dur_sid = struct_sid(lowerer, "Duration")?;
            let dest = lowerer.new_value(Ty::Struct(dur_sid));
            lowerer.emit(Inst::StructNew { dest, sid: dur_sid });
            lowerer.emit(Inst::FieldSet {
                base: dest,
                sid: dur_sid,
                idx: 0,
                val: nanos,
            });
            (dest, Ty::Struct(dur_sid))
        }
        // zone_abbreviation(dt) -> Optional[str] (#1345): the IANA abbreviation
        // of dt's retained named zone at its UTC instant. Monomorphization has
        // encoded the concrete `Optional$str` instance into the symbol
        // (`zone_abbreviation$Optional$str`), since this lowering cannot name it
        // — the same device the dict.get path uses (`get$Optional$str`).
        m if m.starts_with("zone_abbreviation$") => {
            let opt_name = m
                .strip_prefix("zone_abbreviation$")
                .expect("prefix checked");
            let (inst, _off, _aware, zone_id, _nanos) = instant_of(lowerer, &args[0])?;
            let ptr = lowerer.new_value(Ty::Ptr);
            lowerer.emit(Inst::Call {
                dest: Some(ptr),
                func: "zap_tz_abbr_at_id".to_string(),
                args: vec![zone_id, inst],
            });
            wrap_opt_str(lowerer, ptr, opt_name)?
        }
        // tzname(dt) -> Optional[str] (#1752): a named zone's abbreviation, a
        // fixed offset's `UTC`/`UTC±HH:MM`, or None for naive.
        m if m.starts_with("tzname$") => {
            let opt_name = m.strip_prefix("tzname$").expect("prefix checked");
            let (inst, off, aware_i1, zone_id, _nanos) = instant_of(lowerer, &args[0])?;
            let aware = lowerer.coerce(aware_i1, Ty::I1, Ty::I64);
            let ptr = lowerer.new_value(Ty::Ptr);
            lowerer.emit(Inst::Call {
                dest: Some(ptr),
                func: "zap_datetime_tzname".to_string(),
                args: vec![zone_id, inst, off, aware],
            });
            wrap_opt_str(lowerer, ptr, opt_name)?
        }
        _ => return Ok(None),
    };
    Ok(Some(r))
}

/// Reinterpret a nullable `ZapStr*` (`ptr`) as the niche-laid-out `Optional[str]`
/// enum instance `opt_name` (null == None, non-null == Some), without a branch —
/// the shared tail of `zone_abbreviation` / `tzname` (#1345/#1752).
fn wrap_opt_str(
    lowerer: &mut FnLower,
    ptr: Value,
    opt_name: &str,
) -> Result<(Value, Ty), LowerError> {
    let sid = lowerer.ctx.ids.get(opt_name).copied().ok_or_else(|| {
        err(format!(
            "datetime Optional[str] result type '{opt_name}' was not instantiated (internal)"
        ))
    })?;
    let opt = optional_layout(lowerer.ctx, Ty::Struct(sid)).ok_or_else(|| {
        err(format!(
            "datetime Optional[str] result type '{opt_name}' is not an Optional instance (internal)"
        ))
    })?;
    if !opt.niche {
        return Err(err(
            "datetime Optional[str] is not niche-laid-out (internal)",
        ));
    }
    let slot = lowerer.alloca(Ty::Struct(opt.sid));
    lowerer.store(slot, ptr);
    let val = lowerer.load(slot, Ty::Struct(opt.sid));
    Ok((val, Ty::Struct(opt.sid)))
}

/// Extract the optional `fold` selector for `resolve` (#1149): a trailing
/// `fold=` keyword wins; otherwise a positional 8th argument; otherwise `0`
/// (the earlier instant on an overlap, PEP 495 default).
fn resolve_fold(lowerer: &mut FnLower, args: &[ast::Arg]) -> Result<Value, LowerError> {
    if let Some(a) = args.iter().find(|a| a.name.as_deref() == Some("fold")) {
        let (v, vt) = lowerer.expr(&a.value)?;
        return Ok(lowerer.coerce(v, vt, Ty::I64));
    }
    if args.len() > 7 && args[7].name.is_none() {
        let (v, vt) = lowerer.expr(&args[7].value)?;
        return Ok(lowerer.coerce(v, vt, Ty::I64));
    }
    Ok(lowerer.iconst(Ty::I64, 0))
}

/// Extract the optional `nanosecond` fraction for `resolve` (#1361): a
/// keyword-only `nanosecond=` selector gives the nanoseconds-of-second written
/// to `F_NANOSECOND`; otherwise `0` (whole seconds, the historical behaviour).
/// Stored verbatim, mirroring `replace` and the lenient civil fields.
fn resolve_nanosecond(lowerer: &mut FnLower, args: &[ast::Arg]) -> Result<Value, LowerError> {
    if let Some(a) = args
        .iter()
        .find(|a| a.name.as_deref() == Some("nanosecond"))
    {
        let (v, vt) = lowerer.expr(&a.value)?;
        return Ok(lowerer.coerce(v, vt, Ty::I64));
    }
    Ok(lowerer.iconst(Ty::I64, 0))
}
