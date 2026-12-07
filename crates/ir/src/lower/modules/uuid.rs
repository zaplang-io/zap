//! `uuid` module — lowering facet (ticket #975, D-0232/D-0233; Python-parity
//! epic #1958).
//!
//! The generators, the constructors and `parse` each produce the 16 raw UUID
//! bytes from a backing `zap_uuid_*` runtime call and wrap them in the prelude
//! `Uuid` value struct (`StructNew` + one `FieldSet`, the `KeyInfo` pattern).
//! `uuid3`/`uuid5` read the namespace argument's raw bytes back out with
//! `FieldGet`. `nanoid` lowers to one `zap_uuid_nanoid(alphabet, size)` call;
//! its 0-arg / size-only forms supply the default URL-safe alphabet as a
//! `StrConst`. The module constants (`uuid.NAMESPACE_DNS`, `uuid.NIL`,
//! `uuid.MAX`, `uuid.RFC_4122`, `uuid.RESERVED_*`) lower via [`MODULE_CONST`].
//! The internal `_format`/`_hex`/`_urn`/`_bytes_le`/`_int`/`_field`/`_version`/
//! `_variant` helpers back the `Uuid` accessor methods.

use zapc_syntax::ast;
use zapc_syntax::seam_sigs::is_omitted_seam_expr;

use super::support::call_ret;
use super::{ModuleConst, ModuleLower};
use crate::ir::*;
use crate::lower::{err, FnLower, LowerError};

pub(super) const MODULE: ModuleLower = ModuleLower {
    name: "uuid",
    lower,
};

/// Module constants (bare `uuid.CONST`, no call). The `Uuid`-valued constants
/// lower to the same runtime symbol + wrap as the matching generator; the
/// variant-classification constants are the CPython strings (#1954).
pub(super) const MODULE_CONST: ModuleConst = ModuleConst {
    name: "uuid",
    lower: const_lower,
};

/// The variant classification strings, matching CPython (`uuid.RFC_4122` etc.).
const VARIANT_NCS: &[u8] = b"reserved for NCS compatibility";
const VARIANT_RFC: &[u8] = b"specified in RFC 4122";
const VARIANT_MICROSOFT: &[u8] = b"reserved for Microsoft compatibility";
const VARIANT_FUTURE: &[u8] = b"reserved for future definition";

fn str_const(lowerer: &mut FnLower, bytes: &[u8]) -> (Value, Ty) {
    let d = lowerer.new_value(Ty::Ptr);
    lowerer.emit(Inst::StrConst {
        dest: d,
        bytes: bytes.to_vec(),
    });
    (d, Ty::Ptr)
}

fn const_lower(lowerer: &mut FnLower, name: &str) -> Option<(Value, Ty)> {
    let func = match name {
        "NAMESPACE_DNS" => "zap_uuid_ns_dns",
        "NAMESPACE_URL" => "zap_uuid_ns_url",
        "NAMESPACE_OID" => "zap_uuid_ns_oid",
        "NAMESPACE_X500" => "zap_uuid_ns_x500",
        "NIL" => "zap_uuid_nil",
        "MAX" => "zap_uuid_max",
        "RFC_4122" => return Some(str_const(lowerer, VARIANT_RFC)),
        "RESERVED_NCS" => return Some(str_const(lowerer, VARIANT_NCS)),
        "RESERVED_MICROSOFT" => return Some(str_const(lowerer, VARIANT_MICROSOFT)),
        "RESERVED_FUTURE" => return Some(str_const(lowerer, VARIANT_FUTURE)),
        _ => return None,
    };
    gen0(lowerer, func, false).ok()
}

/// The ai/nanoid default URL-safe alphabet (`urlAlphabet`, 64 chars). The single
/// authoritative copy; the runtime only ever receives an explicit alphabet.
const NANOID_DEFAULT_ALPHABET: &[u8] =
    b"useandom-26T198340PX75pxJACKVERYMINDBUSHWOLF_GQZbfghjklqvwyzrict";

/// Wrap 16 raw bytes in the prelude `Uuid` value struct.
fn build_uuid(lowerer: &mut FnLower, raw: Value) -> Result<(Value, Ty), LowerError> {
    let sid = *lowerer
        .ctx
        .ids
        .get("Uuid")
        .ok_or_else(|| err("Uuid struct unavailable (built-in prelude missing)"))?;
    let dest = lowerer.new_value(Ty::Struct(sid));
    lowerer.emit(Inst::StructNew { dest, sid });
    lowerer.emit(Inst::FieldSet {
        base: dest,
        sid,
        idx: 0,
        val: raw,
    });
    Ok((dest, Ty::Struct(sid)))
}

/// Read a `Uuid` argument's raw-bytes field (field 0).
fn uuid_raw(lowerer: &mut FnLower, uuid_val: Value) -> Result<Value, LowerError> {
    let sid = *lowerer
        .ctx
        .ids
        .get("Uuid")
        .ok_or_else(|| err("Uuid struct unavailable (built-in prelude missing)"))?;
    let raw = lowerer.new_value(Ty::Bytes);
    lowerer.emit(Inst::FieldGet {
        dest: raw,
        base: uuid_val,
        sid,
        idx: 0,
    });
    Ok(raw)
}

/// Emit a zero-argument generator call returning 16 raw bytes, then wrap it.
/// `throwing` is set for the CSPRNG-backed versions: an OS entropy failure in
/// `zap_crypto_fill_random` raises a catchable `OSError`, so the call needs the
/// unwind edge. The constant generators (`nil`/`max`/namespace constants) draw
/// no entropy and stay non-throwing.
fn gen0(lowerer: &mut FnLower, func: &str, throwing: bool) -> Result<(Value, Ty), LowerError> {
    let (raw, _) = call_ret(lowerer, func, Vec::new(), Ty::Bytes, throwing);
    build_uuid(lowerer, raw)
}

/// Lower an optional integer argument at `idx`: the coerced i64 value, or the
/// `-1` "omitted" sentinel when the slot is absent or filled with the seam
/// omitted-argument marker (an interior optional the binder could not supply).
fn opt_i64(lowerer: &mut FnLower, args: &[ast::Arg], idx: usize) -> Result<Value, LowerError> {
    match args.get(idx) {
        Some(a) if !is_omitted_seam_expr(&a.value) => {
            let (v, t) = lowerer.expr(&a.value)?;
            Ok(lowerer.coerce(v, t, Ty::I64))
        }
        _ => Ok(lowerer.iconst(Ty::I64, -1)),
    }
}

fn lower(
    lowerer: &mut FnLower,
    method: &str,
    args: &[ast::Arg],
) -> Result<Option<(Value, Ty)>, LowerError> {
    Ok(Some(match method {
        // Zero-argument generators + the Appendix C namespace generators. The
        // random versions (uuid4/uuid7) are CSPRNG-backed and throwing (#1580);
        // the constant generators draw no entropy and are infallible.
        "uuid4" => gen0(lowerer, "zap_uuid_v4", true)?,
        "uuid7" => gen0(lowerer, "zap_uuid_v7", true)?,
        "nil" => gen0(lowerer, "zap_uuid_nil", false)?,
        "max" => gen0(lowerer, "zap_uuid_max", false)?,
        "namespace_dns" => gen0(lowerer, "zap_uuid_ns_dns", false)?,
        "namespace_url" => gen0(lowerer, "zap_uuid_ns_url", false)?,
        "namespace_oid" => gen0(lowerer, "zap_uuid_ns_oid", false)?,
        "namespace_x500" => gen0(lowerer, "zap_uuid_ns_x500", false)?,
        // getnode() -> int64: stable per-process node (CSPRNG-seeded, throwing).
        "getnode" => call_ret(lowerer, "zap_uuid_getnode", Vec::new(), Ty::I64, true),
        // uuid1(node=None, clock_seq=None) / uuid6(...): both optional ints;
        // -1 means "draw randomly" (node -> stable getnode, clock_seq -> random).
        "uuid1" | "uuid6" => {
            let node = opt_i64(lowerer, args, 0)?;
            let clock_seq = opt_i64(lowerer, args, 1)?;
            let func = if method == "uuid1" {
                "zap_uuid_v1"
            } else {
                "zap_uuid_v6"
            };
            let (raw, _) = call_ret(lowerer, func, vec![node, clock_seq], Ty::Bytes, true);
            build_uuid(lowerer, raw)?
        }
        // uuid8(a=None, b=None, c=None): three optional field ints (-1 = random).
        "uuid8" => {
            let a = opt_i64(lowerer, args, 0)?;
            let b = opt_i64(lowerer, args, 1)?;
            let c = opt_i64(lowerer, args, 2)?;
            let (raw, _) = call_ret(lowerer, "zap_uuid_v8", vec![a, b, c], Ty::Bytes, true);
            build_uuid(lowerer, raw)?
        }
        // uuid3(namespace, name) / uuid5(namespace, name): hash(namespace.raw || name).
        "uuid3" | "uuid5" => {
            if args.len() != 2 {
                return Err(err("uuid.uuid3/uuid5 takes exactly two arguments"));
            }
            let (ns_val, _) = lowerer.expr(&args[0].value)?;
            let ns_raw = uuid_raw(lowerer, ns_val)?;
            let (name, _) = lowerer.expr(&args[1].value)?;
            let func = if method == "uuid3" {
                "zap_uuid_v3"
            } else {
                "zap_uuid_v5"
            };
            let (raw, _) = call_ret(lowerer, func, vec![ns_raw, name], Ty::Bytes, false);
            build_uuid(lowerer, raw)?
        }
        // parse(s): throwing (raises ValueError on a malformed string).
        "parse" => {
            if args.len() != 1 {
                return Err(err("uuid.parse takes exactly one argument"));
            }
            let (s, _) = lowerer.expr(&args[0].value)?;
            let (raw, _) = call_ret(lowerer, "zap_uuid_parse", vec![s], Ty::Bytes, true);
            build_uuid(lowerer, raw)?
        }
        // UUID(hex, version=None): parse + optional version stamp (throwing).
        "UUID" => {
            if args.is_empty() {
                return Err(err("uuid.UUID takes a hex string"));
            }
            let (s, _) = lowerer.expr(&args[0].value)?;
            let version = opt_i64(lowerer, args, 1)?;
            let (raw, _) = call_ret(
                lowerer,
                "zap_uuid_from_hex",
                vec![s, version],
                Ty::Bytes,
                true,
            );
            build_uuid(lowerer, raw)?
        }
        // from_bytes(data, version=None) / from_bytes_le(bytes_le, version=None).
        "from_bytes" | "from_bytes_le" => {
            if args.is_empty() {
                return Err(err("uuid.from_bytes takes a 16-byte value"));
            }
            let (b, _) = lowerer.expr(&args[0].value)?;
            let version = opt_i64(lowerer, args, 1)?;
            let func = if method == "from_bytes" {
                "zap_uuid_from_bytes"
            } else {
                "zap_uuid_from_bytes_le"
            };
            let (raw, _) = call_ret(lowerer, func, vec![b, version], Ty::Bytes, true);
            build_uuid(lowerer, raw)?
        }
        // from_int(value, version=None): a 0 <= value < 2**128 bigint.
        "from_int" => {
            if args.is_empty() {
                return Err(err("uuid.from_int takes an integer value"));
            }
            let (v, vt) = lowerer.expr(&args[0].value)?;
            let big = lowerer.coerce(v, vt, Ty::Bigint);
            let version = opt_i64(lowerer, args, 1)?;
            let (raw, _) = call_ret(
                lowerer,
                "zap_uuid_from_int",
                vec![big, version],
                Ty::Bytes,
                true,
            );
            build_uuid(lowerer, raw)?
        }
        // from_fields(time_low, time_mid, time_hi_version, clock_seq_hi_variant,
        //             clock_seq_low, node, version=None).
        "from_fields" => {
            if args.len() < 6 {
                return Err(err("uuid.from_fields takes six field integers"));
            }
            let mut ops = Vec::with_capacity(7);
            for arg in &args[..6] {
                let (v, t) = lowerer.expr(&arg.value)?;
                ops.push(lowerer.coerce(v, t, Ty::I64));
            }
            ops.push(opt_i64(lowerer, args, 6)?);
            let (raw, _) = call_ret(lowerer, "zap_uuid_from_fields", ops, Ty::Bytes, true);
            build_uuid(lowerer, raw)?
        }
        // nanoid() / nanoid(size) / nanoid(alphabet, size) -> str (throwing: a
        // negative size or an out-of-range alphabet length raises ValueError).
        "nanoid" => {
            let (alphabet, size) = match args.len() {
                0 => {
                    let a = lowerer.new_value(Ty::Ptr);
                    lowerer.emit(Inst::StrConst {
                        dest: a,
                        bytes: NANOID_DEFAULT_ALPHABET.to_vec(),
                    });
                    (a, lowerer.iconst(Ty::I64, 21))
                }
                1 => {
                    let a = lowerer.new_value(Ty::Ptr);
                    lowerer.emit(Inst::StrConst {
                        dest: a,
                        bytes: NANOID_DEFAULT_ALPHABET.to_vec(),
                    });
                    let (sz, szt) = lowerer.expr(&args[0].value)?;
                    (a, lowerer.coerce(sz, szt, Ty::I64))
                }
                2 => {
                    let (a, _) = lowerer.expr(&args[0].value)?;
                    let (sz, szt) = lowerer.expr(&args[1].value)?;
                    (a, lowerer.coerce(sz, szt, Ty::I64))
                }
                _ => return Err(err("uuid.nanoid takes 0, 1, or 2 arguments")),
            };
            call_ret(
                lowerer,
                "zap_uuid_nanoid",
                vec![alphabet, size],
                Ty::Ptr,
                true,
            )
        }
        // Internal accessors over the raw 16 bytes (back the `Uuid` methods).
        "_format" | "_hex" | "_urn" => {
            if args.len() != 1 {
                return Err(err("uuid internal accessor takes one argument"));
            }
            let (raw, _) = lowerer.expr(&args[0].value)?;
            let func = match method {
                "_format" => "zap_uuid_format",
                "_hex" => "zap_uuid_hex",
                _ => "zap_uuid_urn",
            };
            call_ret(lowerer, func, vec![raw], Ty::Ptr, false)
        }
        "_bytes_le" => {
            if args.len() != 1 {
                return Err(err("uuid internal accessor takes one argument"));
            }
            let (raw, _) = lowerer.expr(&args[0].value)?;
            call_ret(lowerer, "zap_uuid_bytes_le", vec![raw], Ty::Bytes, false)
        }
        "_int" => {
            if args.len() != 1 {
                return Err(err("uuid internal accessor takes one argument"));
            }
            let (raw, _) = lowerer.expr(&args[0].value)?;
            call_ret(lowerer, "zap_uuid_int", vec![raw], Ty::Bigint, false)
        }
        "_field" => {
            if args.len() != 2 {
                return Err(err("uuid._field takes the raw bytes and a selector"));
            }
            let (raw, _) = lowerer.expr(&args[0].value)?;
            let (sel, selt) = lowerer.expr(&args[1].value)?;
            let sel = lowerer.coerce(sel, selt, Ty::I64);
            call_ret(lowerer, "zap_uuid_field", vec![raw, sel], Ty::I64, false)
        }
        "_version" | "_variant" => {
            if args.len() != 1 {
                return Err(err("uuid internal accessor takes one argument"));
            }
            let (raw, _) = lowerer.expr(&args[0].value)?;
            let func = if method == "_version" {
                "zap_uuid_version"
            } else {
                "zap_uuid_variant"
            };
            call_ret(lowerer, func, vec![raw], Ty::I64, false)
        }
        _ => return Ok(None),
    }))
}
