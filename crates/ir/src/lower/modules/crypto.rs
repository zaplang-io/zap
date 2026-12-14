//! `crypto` module — lowering facet (ticket #105, D-0056).
//!
//! Emits the backing `zap_crypto_*` runtime calls (implemented in `zaprt.c`).
//! `str` and `bytes` share the `ZapStr*` ABI, but actual byte-buffer results
//! retain `Ty::Bytes` for binary operations (#644, #647). Text results and opaque
//! `_new` context handles remain `Ty::Ptr`; handles are not digest buffers.
//! Count arguments (`random_bytes`/`token_hex`) coerce to `i64`. Sema has already
//! type-checked these calls.

use zapc_syntax::ast;
use zapc_syntax::seam_sigs::scoped_hash_evp_name;

use super::support::{call_bool, call_ret, call_void, lower_zapstr_data};
use super::{ModuleConst, ModuleLower};
use crate::ir::*;
use crate::lower::{err, FnLower, LowerError};

pub(super) const MODULE: ModuleLower = ModuleLower {
    name: "crypto",
    lower,
};

/// A literal `None` argument (#1946). Sema accepts `None` only in the optional
/// trailing slots (`salt`/`info`/`aad`/`dklen`), where it means "use the
/// default"; lowering must then substitute the default rather than lower the
/// `None` (which has no runtime representation these runtime entry points
/// accept). In every non-optional slot sema has already rejected `None`.
fn is_none_arg(arg: &ast::Arg) -> bool {
    matches!(arg.value, ast::Expr::None(_))
}

/// Public streaming constructor names. Runtime dispatch uses the spelling.
const STREAM_HASH_NAMES: &[&str] = &["md5", "sha1", "sha224", "sha256", "sha384", "sha512"];

pub(super) const MODULE_CONST: ModuleConst = ModuleConst {
    name: "crypto",
    lower: |lowerer, name| {
        // RSA-PSS salt-length codes (#1952): crypto.PSS_SALT_DIGEST / PSS_SALT_MAX.
        if let Some(v) = zapc_syntax::seam_sigs::crypto_const_value(name) {
            return Some((lowerer.iconst(Ty::I64, v), Ty::I64));
        }
        if !matches!(name, "algorithms_guaranteed" | "algorithms_available") {
            return None;
        }
        let names: Vec<_> = STREAM_HASH_NAMES
            .iter()
            .map(|name| ast::Expr::Str {
                value: name.to_string(),
                raw: false,
                bytes: false,
                fstring: false,
                span: Default::default(),
                fstring_fields: Vec::new(),
            })
            .collect();
        Some(
            lowerer
                .lower_set_lit(&names, Some(Elem::Ptr))
                .expect("literal hash name set"),
        )
    },
};

/// Central result classification for every crypto runtime entry point. Missing
/// registrations fail lowering instead of silently defaulting a byte buffer to
/// Ptr. Opaque hash handles deliberately differ from actual bytes buffers.
fn result_type(lowerer: &FnLower, func: &str) -> Result<Ty, LowerError> {
    Ok(match func {
        "zap_crypto_hash_copy" | "zap_crypto_new_named" | "zap_crypto_file_digest" => {
            Ty::Struct(lowerer.ctx.hash_ctx_sid)
        }
        "zap_crypto_evp_hash_open" | "zap_crypto_evp_hash_copy" => {
            Ty::Struct(lowerer.ctx.scoped_hash_ctx_sid)
        }
        "zap_crypto_digest"
        | "zap_crypto_evp_hash_digest"
        | "zap_crypto_hmac_sha256_raw"
        | "zap_crypto_rsa_sha1_sign"
        | "zap_crypto_rsa_sha256_sign"
        | "zap_crypto_rsa_public_key_pem"
        | "zap_crypto_p256_public_key_pem"
        | "zap_crypto_ed25519_public_key_pem"
        | "zap_crypto_p256_sha256_sign"
        | "zap_crypto_ed25519_sign"
        | "zap_crypto_pbkdf2_hmac"
        | "zap_crypto_hkdf"
        | "zap_crypto_hkdf_expand"
        | "zap_crypto_scrypt"
        | "zap_crypto_aesgcm_generate_key"
        | "zap_crypto_chacha20poly1305_generate_key"
        | "zap_crypto_aes256gcm_encrypt"
        | "zap_crypto_aes256gcm_decrypt"
        | "zap_crypto_chacha20poly1305_encrypt"
        | "zap_crypto_chacha20poly1305_decrypt"
        | "zap_crypto_hmac_digest"
        | "zap_crypto_rsa_sha384_sign"
        | "zap_crypto_rsa_sha512_sign"
        | "zap_crypto_rsa_pss_sha256_sign"
        | "zap_crypto_rsa_pss_sha384_sign"
        | "zap_crypto_rsa_pss_sha512_sign"
        | "zap_crypto_p384_public_key_pem"
        | "zap_crypto_p521_public_key_pem"
        | "zap_crypto_rsa_private_key_pem"
        | "zap_crypto_p256_private_key_pem"
        | "zap_crypto_ed25519_private_key_pem"
        | "zap_crypto_p384_sha384_sign"
        | "zap_crypto_p521_sha512_sign"
        // Asymmetric key management + signature interop (#1951, #1952).
        | "zap_crypto_rsa_generate"
        | "zap_crypto_ec_generate"
        | "zap_crypto_ed25519_generate"
        | "zap_crypto_ed448_generate"
        | "zap_crypto_public_key_pem"
        | "zap_crypto_load_pem_private_key"
        | "zap_crypto_load_der_private_key"
        | "zap_crypto_load_der_public_key"
        | "zap_crypto_encrypt_pem_private_key"
        | "zap_crypto_ec_private_value"
        | "zap_crypto_ed_public_bytes"
        | "zap_crypto_ed_private_bytes"
        | "zap_crypto_p384_private_key_pem"
        | "zap_crypto_p521_private_key_pem"
        | "zap_crypto_secp256k1_private_key_pem"
        | "zap_crypto_secp256k1_public_key_pem"
        | "zap_crypto_secp256k1_sha256_sign"
        | "zap_crypto_ed448_sign"
        | "zap_crypto_ed448_public_key_pem"
        | "zap_crypto_ed448_private_key_pem"
        | "zap_crypto_rsa_sha224_sign"
        | "zap_crypto_rsa_pss_sha224_sign"
        | "zap_crypto_ecdsa_rs_to_der"
        | "zap_crypto_ecdsa_der_to_rs"
        | "zap_base64_decode"
        | "zap_crypto_random_bytes" => Ty::Bytes,
        // JWK-component export returns list[bytes] (#1951). Lower a typed
        // List(Elem::Ptr) so the elements read back as `bytes` under subscript.
        "zap_crypto_rsa_public_numbers"
        | "zap_crypto_rsa_private_numbers"
        | "zap_crypto_ec_public_numbers" => Ty::List(Elem::Ptr),
        "zap_crypto_sha256"
        | "zap_crypto_sha512"
        | "zap_crypto_sha1"
        | "zap_crypto_md5"
        | "zap_crypto_sha384"
        | "zap_crypto_sha224"
        | "zap_crypto_sha3_224"
        | "zap_crypto_sha3_384"
        | "zap_crypto_shake_128"
        | "zap_crypto_shake_256"
        | "zap_crypto_sha3_256"
        | "zap_crypto_sha3_512"
        | "zap_crypto_blake2b"
        | "zap_crypto_blake2s"
        | "zap_crypto_hexdigest"
        | "zap_crypto_hmac_sha256"
        | "zap_crypto_hmac_sha512"
        | "zap_crypto_hmac_new"
        | "zap_crypto_hmac_hexdigest"
        | "zap_crypto_token_hex"
        | "zap_crypto_token_urlsafe"
        | "zap_crypto_key_kind"
        | "zap_crypto_key_curve"
        | "zap_base64_encode"
        | "zap_crypto_hash_name"
        | "zap_crypto_evp_hash_name"
        | "zap_crypto_evp_hash_hexdigest" => Ty::Ptr,
        "zap_crypto_rsa_sha256_verify"
        | "zap_crypto_rsa_sha384_verify"
        | "zap_crypto_rsa_sha512_verify"
        | "zap_crypto_rsa_pss_sha256_verify"
        | "zap_crypto_rsa_pss_sha384_verify"
        | "zap_crypto_rsa_pss_sha512_verify"
        | "zap_crypto_p256_sha256_verify"
        | "zap_crypto_p384_sha384_verify"
        | "zap_crypto_p521_sha512_verify"
        | "zap_crypto_ed25519_verify"
        | "zap_crypto_rsa_sha1_verify"
        | "zap_crypto_rsa_sha224_verify"
        | "zap_crypto_rsa_pss_sha224_verify"
        | "zap_crypto_secp256k1_sha256_verify"
        | "zap_crypto_ed448_verify"
        | "zap_crypto_constant_time_eq" => Ty::I1,
        "zap_crypto_hash_digest_size"
        | "zap_crypto_hash_block_size"
        | "zap_crypto_evp_hash_digest_size"
        | "zap_crypto_evp_hash_block_size"
        | "zap_crypto_key_bits"
        | "zap_crypto_key_is_private"
        | "zap_crypto_randbelow" => Ty::I64,
        "zap_crypto_update" | "zap_crypto_evp_hash_update" | "zap_crypto_hmac_update" => Ty::Void,
        _ => return Err(err("unknown crypto runtime symbol in result-type table")),
    })
}

/// All crypto calls share result typing and emission, after the caller has
/// lowered arguments (including count coercion). Keep RSA errors catchable;
/// normalize the verifier's C int64 boolean and the update expression's void.
fn call_crypto(
    lowerer: &mut FnLower,
    func: &str,
    args: Vec<Value>,
) -> Result<(Value, Ty), LowerError> {
    let throwing = matches!(
        func,
        "zap_crypto_rsa_sha1_sign"
            | "zap_crypto_rsa_sha256_sign"
            | "zap_crypto_rsa_public_key_pem"
            | "zap_crypto_p256_public_key_pem"
            | "zap_crypto_ed25519_public_key_pem"
            | "zap_crypto_p256_sha256_sign"
            | "zap_crypto_ed25519_sign"
            | "zap_crypto_key_kind"
            | "zap_crypto_key_bits"
            | "zap_crypto_key_curve"
            | "zap_crypto_key_is_private"
            | "zap_crypto_pbkdf2_hmac"
            | "zap_crypto_hkdf"
            | "zap_crypto_hkdf_expand"
            | "zap_crypto_scrypt"
            | "zap_crypto_aesgcm_generate_key"
            | "zap_crypto_chacha20poly1305_generate_key"
            | "zap_crypto_aes256gcm_encrypt"
            | "zap_crypto_aes256gcm_decrypt"
            | "zap_crypto_chacha20poly1305_encrypt"
            | "zap_crypto_chacha20poly1305_decrypt"
            | "zap_crypto_token_urlsafe"
            // CSPRNG-backed secrets APIs (#1580): a hardware/OS entropy failure in
            // zap_crypto_fill_random now raises a catchable OSError, so the call
            // needs the unwind edge. (token_urlsafe/randbelow above are also
            // CSPRNG-backed; they were already throwing for their ValueError paths.)
            | "zap_crypto_random_bytes"
            | "zap_crypto_token_hex"
            | "zap_crypto_sha3_224"
            | "zap_crypto_sha3_256"
            | "zap_crypto_sha3_384"
            | "zap_crypto_sha3_512"
            | "zap_crypto_blake2b"
            | "zap_crypto_blake2s"
            | "zap_crypto_shake_128"
            | "zap_crypto_shake_256"
            | "zap_crypto_new_named"
            | "zap_crypto_file_digest"
            | "zap_crypto_hash_copy"
            | "zap_crypto_hash_name"
            | "zap_crypto_hash_digest_size"
            | "zap_crypto_hash_block_size"
            | "zap_crypto_evp_hash_open"
            | "zap_crypto_evp_hash_copy"
            | "zap_crypto_evp_hash_update"
            | "zap_crypto_evp_hash_digest"
            | "zap_crypto_evp_hash_hexdigest"
            | "zap_crypto_evp_hash_name"
            | "zap_crypto_evp_hash_digest_size"
            | "zap_crypto_evp_hash_block_size"
            | "zap_crypto_update"
            | "zap_crypto_hexdigest"
            | "zap_crypto_digest"
            | "zap_crypto_hmac_update"
            | "zap_crypto_hmac_hexdigest"
            | "zap_crypto_hmac_digest"
            | "zap_crypto_hmac_new"
            | "zap_crypto_randbelow"
            | "zap_crypto_rsa_sha384_sign"
            | "zap_crypto_rsa_sha512_sign"
            | "zap_crypto_rsa_pss_sha256_sign"
            | "zap_crypto_rsa_pss_sha384_sign"
            | "zap_crypto_rsa_pss_sha512_sign"
            | "zap_crypto_p384_public_key_pem"
            | "zap_crypto_p521_public_key_pem"
            | "zap_crypto_p384_sha384_sign"
            | "zap_crypto_p521_sha512_sign"
            | "zap_crypto_rsa_private_key_pem"
            | "zap_crypto_p256_private_key_pem"
            | "zap_crypto_ed25519_private_key_pem"
            // Asymmetric key management + signature interop (#1951, #1952): all
            // raise a catchable ValueError (generation / loading / export /
            // conversion failures, bad components, wrong password, bad salt code,
            // malformed DER). The verifiers return `false` and stay non-throwing,
            // like every other crypto verifier.
            | "zap_crypto_rsa_generate"
            | "zap_crypto_ec_generate"
            | "zap_crypto_ed25519_generate"
            | "zap_crypto_ed448_generate"
            | "zap_crypto_public_key_pem"
            | "zap_crypto_load_pem_private_key"
            | "zap_crypto_load_der_private_key"
            | "zap_crypto_load_der_public_key"
            | "zap_crypto_encrypt_pem_private_key"
            | "zap_crypto_rsa_public_numbers"
            | "zap_crypto_rsa_private_numbers"
            | "zap_crypto_ec_public_numbers"
            | "zap_crypto_ec_private_value"
            | "zap_crypto_ed_public_bytes"
            | "zap_crypto_ed_private_bytes"
            | "zap_crypto_p384_private_key_pem"
            | "zap_crypto_p521_private_key_pem"
            | "zap_crypto_secp256k1_private_key_pem"
            | "zap_crypto_secp256k1_public_key_pem"
            | "zap_crypto_secp256k1_sha256_sign"
            | "zap_crypto_ed448_sign"
            | "zap_crypto_ed448_public_key_pem"
            | "zap_crypto_ed448_private_key_pem"
            | "zap_crypto_rsa_sha224_sign"
            | "zap_crypto_rsa_pss_sha224_sign"
            | "zap_crypto_ecdsa_rs_to_der"
            | "zap_crypto_ecdsa_der_to_rs"
            | "zap_base64_decode"
    );
    Ok(match result_type(lowerer, func)? {
        Ty::I1 => call_bool(lowerer, func, args),
        Ty::Void => call_void(lowerer, func, args, throwing),
        ty => call_ret(lowerer, func, args, ty, throwing),
    })
}

pub(in crate::lower) fn lower_hash_attr(
    lowerer: &mut FnLower,
    handle: Value,
    ty: Ty,
    name: &str,
) -> Result<(Value, Ty), LowerError> {
    call_hash(lowerer, ty, name, vec![handle])
}

pub(in crate::lower) fn lower_hash_method(
    lowerer: &mut FnLower,
    handle: Value,
    ty: Ty,
    name: &str,
    args: &[ast::Arg],
) -> Result<(Value, Ty), LowerError> {
    if name == "update" {
        let params = zapc_syntax::seam_sigs::seam_method_params("Hash", name)
            .expect("Hash.update signature");
        let args = super::lower_seam_args(lowerer, "Hash", name, params, args)?;
        let [data] = args.as_slice() else {
            return Err(err("Hash.update requires data"));
        };
        let data = lower_zapstr_data(lowerer, data)?;
        return call_hash(lowerer, ty, name, vec![handle, data]);
    }
    if !args.is_empty() {
        return Err(err("hash method takes no arguments"));
    }
    call_hash(lowerer, ty, name, vec![handle])
}

fn call_hash(
    lowerer: &mut FnLower,
    ty: Ty,
    name: &str,
    args: Vec<Value>,
) -> Result<(Value, Ty), LowerError> {
    let (portable, scoped) = match name {
        "update" => ("zap_crypto_update", "zap_crypto_evp_hash_update"),
        "digest" => ("zap_crypto_digest", "zap_crypto_evp_hash_digest"),
        "hexdigest" => ("zap_crypto_hexdigest", "zap_crypto_evp_hash_hexdigest"),
        "copy" => ("zap_crypto_hash_copy", "zap_crypto_evp_hash_copy"),
        "name" => ("zap_crypto_hash_name", "zap_crypto_evp_hash_name"),
        "digest_size" => (
            "zap_crypto_hash_digest_size",
            "zap_crypto_evp_hash_digest_size",
        ),
        "block_size" => (
            "zap_crypto_hash_block_size",
            "zap_crypto_evp_hash_block_size",
        ),
        _ => return Err(err("unknown hash operation")),
    };
    let symbol = if ty == Ty::Struct(lowerer.ctx.scoped_hash_ctx_sid) {
        scoped
    } else {
        portable
    };
    call_crypto(lowerer, symbol, args)
}

fn make_hash(
    lowerer: &mut FnLower,
    name: Value,
    initial: Option<&ast::Arg>,
) -> Result<(Value, Ty), LowerError> {
    let data = initial
        .map(|arg| lower_zapstr_data(lowerer, arg))
        .transpose()?;
    let hash = call_crypto(lowerer, "zap_crypto_new_named", vec![name])?;
    if let Some(data) = data {
        call_crypto(lowerer, "zap_crypto_update", vec![hash.0, data])?;
    }
    Ok(hash)
}

fn call_result1(
    lowerer: &mut FnLower,
    func: &str,
    arg: &ast::Arg,
) -> Result<(Value, Ty), LowerError> {
    // The single argument is bytes-like (an Ed25519 public key), so normalize a
    // `bytearray`/`bytesview` into the shared layout (#1946).
    let v = lower_zapstr_data(lowerer, arg)?;
    call_crypto(lowerer, func, vec![v])
}

/// Build a `KeyInfo` value struct (#643, D-0126) from the validated-key getters,
/// in the prelude field order `kind, bits, curve, is_private`. The `kind` getter
/// is the validating gate: it is emitted first and is throwing, so an
/// unparseable / unsupported / encrypted PEM raises a catchable `ValueError`
/// before any other field is read. The remaining getters run only once the key
/// has validated, so they never panic for a supported key.
fn lower_key_info(lowerer: &mut FnLower, arg: &ast::Arg) -> Result<(Value, Ty), LowerError> {
    let sid = *lowerer
        .ctx
        .ids
        .get("KeyInfo")
        .ok_or_else(|| err("KeyInfo struct unavailable (built-in prelude missing)"))?;
    // Normalize a `bytearray`/`bytesview` PEM into the shared layout (#1946).
    let pem = lower_zapstr_data(lowerer, arg)?;
    let dest = lowerer.new_value(Ty::Struct(sid));
    lowerer.emit(Inst::StructNew { dest, sid });

    // Field 0: kind (str) — the validating gate, throwing.
    let kind = lowerer.new_value(Ty::Ptr);
    lowerer.throwing_call(Some(kind), "zap_crypto_key_kind", vec![pem]);
    lowerer.emit(Inst::FieldSet {
        base: dest,
        sid,
        idx: 0,
        val: kind,
    });

    // Field 1: bits (int64).
    let bits = lowerer.new_value(Ty::I64);
    lowerer.emit(Inst::Call {
        dest: Some(bits),
        func: "zap_crypto_key_bits".to_string(),
        args: vec![pem],
    });
    lowerer.emit(Inst::FieldSet {
        base: dest,
        sid,
        idx: 1,
        val: bits,
    });

    // Field 2: curve (str).
    let curve = lowerer.new_value(Ty::Ptr);
    lowerer.emit(Inst::Call {
        dest: Some(curve),
        func: "zap_crypto_key_curve".to_string(),
        args: vec![pem],
    });
    lowerer.emit(Inst::FieldSet {
        base: dest,
        sid,
        idx: 2,
        val: curve,
    });

    // Field 3: is_private (bool) — normalize the C int64 0/1 to an i1.
    let (is_private, _) = call_bool(lowerer, "zap_crypto_key_is_private", vec![pem]);
    lowerer.emit(Inst::FieldSet {
        base: dest,
        sid,
        idx: 3,
        val: is_private,
    });

    Ok((dest, Ty::Struct(sid)))
}

/// RSA-PSS signing with an optional `salt_length` code (#1952): the trailing
/// `salt_length` kwarg defaults to `crypto.PSS_SALT_DIGEST` (code 0, the JOSE
/// convention) when omitted or `None`. The code coerces to i64 and the runtime
/// maps it to the OpenSSL salt-length sentinel (rejecting any other value).
fn lower_pss_sign(
    lowerer: &mut FnLower,
    args: &[ast::Arg],
    func: &str,
) -> Result<Option<(Value, Ty)>, LowerError> {
    if args.len() != 2 && args.len() != 3 {
        return Err(err(
            "crypto.rsa_pss_*_sign takes 2 or 3 arguments (pem_key, data, salt_length=PSS_SALT_DIGEST)",
        ));
    }
    let key = lower_zapstr_data(lowerer, &args[0])?;
    let data = lower_zapstr_data(lowerer, &args[1])?;
    let salt = if args.len() == 3 && !is_none_arg(&args[2]) {
        let (v, vt) = lowerer.expr(&args[2].value)?;
        lowerer.coerce(v, vt, Ty::I64)
    } else {
        lowerer.iconst(Ty::I64, 0)
    };
    Ok(Some(call_crypto(lowerer, func, vec![key, data, salt])?))
}

fn lower(
    lowerer: &mut FnLower,
    method: &str,
    args: &[ast::Arg],
) -> Result<Option<(Value, Ty)>, LowerError> {
    if let Some(evp_name) = scoped_hash_evp_name(method) {
        // The atomic runtime handle keeps the Zap name as a static literal.
        let name = lowerer.new_value(Ty::Ptr);
        lowerer.emit(Inst::StrConst {
            dest: name,
            bytes: method.trim_end_matches("_new").as_bytes().to_vec(),
        });
        let evp = lowerer.new_value(Ty::Ptr);
        lowerer.emit(Inst::StrConst {
            dest: evp,
            bytes: evp_name.as_bytes().to_vec(),
        });
        let data = if let Some(initial) = args.first() {
            lower_zapstr_data(lowerer, initial)?
        } else {
            let empty = lowerer.new_value(Ty::Ptr);
            lowerer.emit(Inst::StrConst {
                dest: empty,
                bytes: Vec::new(),
            });
            empty
        };
        return Ok(Some(call_crypto(
            lowerer,
            "zap_crypto_evp_hash_open",
            vec![name, evp, data],
        )?));
    }
    let one_shot = |m: &mut FnLower, func: &str| -> Result<Option<(Value, Ty)>, LowerError> {
        if args.len() != 1 {
            return Err(err("crypto hash one-shot takes exactly one argument"));
        }
        let data = lower_zapstr_data(m, &args[0])?;
        Ok(Some(call_crypto(m, func, vec![data])?))
    };
    // Lower exactly `n` reference (str/bytes/handle) arguments and call `func`.
    let refs = |m: &mut FnLower, func: &str, n: usize| -> Result<Option<(Value, Ty)>, LowerError> {
        if args.len() != n {
            return Err(err("crypto call has the wrong number of arguments"));
        }
        let mut vals = Vec::with_capacity(n);
        for a in args {
            vals.push(m.expr(&a.value)?.0);
        }
        Ok(Some(call_crypto(m, func, vals)?))
    };
    // Lower exactly `n` bytes-like data arguments through `lower_zapstr_data`,
    // which normalizes a `bytearray`/`bytesview` into the shared `ZapStr` byte
    // layout the runtime reads (#1946) and is a no-op for `str`/`bytes`. Used for
    // the all-data functions (HMAC one-shots, signatures, key import/export),
    // so a `bytearray`/`bytesview` key/message/PEM/component is accepted exactly
    // where `bytes` is, instead of being passed through with the wrong layout.
    let data_refs =
        |m: &mut FnLower, func: &str, n: usize| -> Result<Option<(Value, Ty)>, LowerError> {
            if args.len() != n {
                return Err(err("crypto call has the wrong number of arguments"));
            }
            let mut vals = Vec::with_capacity(n);
            for a in args {
                vals.push(lower_zapstr_data(m, a)?);
            }
            Ok(Some(call_crypto(m, func, vals)?))
        };
    match method {
        "sha256" => one_shot(lowerer, "zap_crypto_sha256"),
        "sha512" => one_shot(lowerer, "zap_crypto_sha512"),
        "sha1" => one_shot(lowerer, "zap_crypto_sha1"),
        "md5" => one_shot(lowerer, "zap_crypto_md5"),
        // SHA-384 / SHA-224 one-shot hex (#765): same shape as sha256/sha512.
        "sha384" => one_shot(lowerer, "zap_crypto_sha384"),
        "sha224" => one_shot(lowerer, "zap_crypto_sha224"),
        "new" => {
            let name = lowerer.expr(&args[0].value)?.0;
            Ok(Some(make_hash(lowerer, name, args.get(1))?))
        }
        "file_digest" => refs(lowerer, "zap_crypto_file_digest", 2),
        "sha256_new" | "sha512_new" | "sha1_new" | "md5_new" | "sha384_new" | "sha224_new" => {
            let name = lowerer.new_value(Ty::Ptr);
            lowerer.emit(Inst::StrConst {
                dest: name,
                bytes: method.trim_end_matches("_new").as_bytes().to_vec(),
            });
            Ok(Some(make_hash(lowerer, name, args.first())?))
        }
        // crypto.update(handle, data): mutate the handle in place (no result).
        "update" => {
            if args.len() != 2 {
                return Err(err("crypto.update takes exactly two arguments"));
            }
            let (h, ty) = lowerer.expr(&args[0].value)?;
            let data = lower_zapstr_data(lowerer, &args[1])?;
            Ok(Some(call_hash(lowerer, ty, method, vec![h, data])?))
        }
        "hexdigest" | "digest" => {
            let [arg] = args else {
                return Err(err("crypto digest result requires one hash object"));
            };
            let (h, ty) = lowerer.expr(&arg.value)?;
            Ok(Some(call_hash(lowerer, ty, method, vec![h])?))
        }
        "hmac_sha256" | "hmac_sha512" => {
            if args.len() != 2 {
                return Err(err("crypto.hmac takes exactly two arguments"));
            }
            let func = if method == "hmac_sha256" {
                "zap_crypto_hmac_sha256"
            } else {
                "zap_crypto_hmac_sha512"
            };
            let key = lower_zapstr_data(lowerer, &args[0])?;
            let msg = lower_zapstr_data(lowerer, &args[1])?;
            Ok(Some(call_crypto(lowerer, func, vec![key, msg])?))
        }
        // crypto.hmac_sha256_raw(key, msg) -> bytes: the raw 32-byte digest (#153).
        "hmac_sha256_raw" => {
            if args.len() != 2 {
                return Err(err("crypto.hmac_sha256_raw takes exactly two arguments"));
            }
            let key = lower_zapstr_data(lowerer, &args[0])?;
            let msg = lower_zapstr_data(lowerer, &args[1])?;
            Ok(Some(call_crypto(
                lowerer,
                "zap_crypto_hmac_sha256_raw",
                vec![key, msg],
            )?))
        }
        // crypto.constant_time_eq(a, b) -> bool (#729, D-0131). The runtime
        // returns i64 (0/1); call_crypto normalizes to i1. Not throwing — a
        // length mismatch returns false, never a panic.
        "constant_time_eq" => {
            if args.len() != 2 {
                return Err(err("crypto.constant_time_eq takes exactly two arguments"));
            }
            let a = lower_zapstr_data(lowerer, &args[0])?;
            let b = lower_zapstr_data(lowerer, &args[1])?;
            Ok(Some(call_crypto(
                lowerer,
                "zap_crypto_constant_time_eq",
                vec![a, b],
            )?))
        }
        // crypto.rsa_<hash>_sign(pem_key, data) -> bytes (#628): the raw PKCS#1
        // v1.5 signature. Keep the result Ty::Bytes for byte operations (#644);
        // args retain their existing pointer ABI.
        "rsa_sha1_sign" | "rsa_sha256_sign" => {
            if args.len() != 2 {
                return Err(err("crypto.rsa_*_sign takes exactly two arguments"));
            }
            let func = if method == "rsa_sha1_sign" {
                "zap_crypto_rsa_sha1_sign"
            } else {
                "zap_crypto_rsa_sha256_sign"
            };
            let key = lower_zapstr_data(lowerer, &args[0])?;
            let data = lower_zapstr_data(lowerer, &args[1])?;
            Ok(Some(call_crypto(lowerer, func, vec![key, data])?))
        }
        // crypto.rsa_sha256_verify(pem_pubkey, data, sig) -> bool (#628). The
        // runtime returns an i64 (0/1); the compare-to-zero yields the i1 `bool`.
        "rsa_sha256_verify" => {
            if args.len() != 3 {
                return Err(err(
                    "crypto.rsa_sha256_verify takes exactly three arguments",
                ));
            }
            let key = lower_zapstr_data(lowerer, &args[0])?;
            let data = lower_zapstr_data(lowerer, &args[1])?;
            let sig = lower_zapstr_data(lowerer, &args[2])?;
            Ok(Some(call_crypto(
                lowerer,
                "zap_crypto_rsa_sha256_verify",
                vec![key, data, sig],
            )?))
        }
        // crypto.key_info(pem) -> KeyInfo (#643): build the metadata value struct.
        "key_info" => {
            if args.len() != 1 {
                return Err(err("crypto.key_info takes exactly one argument"));
            }
            Ok(Some(lower_key_info(lowerer, &args[0])?))
        }
        // crypto.{rsa,p256}_public_key_pem(a, b) -> bytes (#643): validated public
        // key import from JWK integer/octet components.
        "rsa_public_key_pem" | "p256_public_key_pem" => {
            if args.len() != 2 {
                return Err(err("crypto.*_public_key_pem takes exactly two arguments"));
            }
            let func = if method == "rsa_public_key_pem" {
                "zap_crypto_rsa_public_key_pem"
            } else {
                "zap_crypto_p256_public_key_pem"
            };
            let a = lower_zapstr_data(lowerer, &args[0])?;
            let b = lower_zapstr_data(lowerer, &args[1])?;
            Ok(Some(call_crypto(lowerer, func, vec![a, b])?))
        }
        // crypto.ed25519_public_key_pem(x_bytes) -> bytes (#643).
        "ed25519_public_key_pem" => {
            if args.len() != 1 {
                return Err(err(
                    "crypto.ed25519_public_key_pem takes exactly one argument",
                ));
            }
            Ok(Some(call_result1(
                lowerer,
                "zap_crypto_ed25519_public_key_pem",
                &args[0],
            )?))
        }
        // crypto.p256_sha256_sign / ed25519_sign(private_pem, msg) -> bytes (#643).
        "p256_sha256_sign" | "ed25519_sign" => {
            if args.len() != 2 {
                return Err(err(
                    "crypto.{p256_sha256,ed25519}_sign takes exactly two arguments",
                ));
            }
            let func = if method == "p256_sha256_sign" {
                "zap_crypto_p256_sha256_sign"
            } else {
                "zap_crypto_ed25519_sign"
            };
            let key = lower_zapstr_data(lowerer, &args[0])?;
            let msg = lower_zapstr_data(lowerer, &args[1])?;
            Ok(Some(call_crypto(lowerer, func, vec![key, msg])?))
        }
        // crypto.p256_sha256_verify / ed25519_verify(public_pem, msg, sig) -> bool
        // (#643). The runtime returns i64 (0/1); call_crypto normalizes to i1.
        "p256_sha256_verify" | "ed25519_verify" => {
            if args.len() != 3 {
                return Err(err(
                    "crypto.{p256_sha256,ed25519}_verify takes exactly three arguments",
                ));
            }
            let func = if method == "p256_sha256_verify" {
                "zap_crypto_p256_sha256_verify"
            } else {
                "zap_crypto_ed25519_verify"
            };
            let key = lower_zapstr_data(lowerer, &args[0])?;
            let msg = lower_zapstr_data(lowerer, &args[1])?;
            let sig = lower_zapstr_data(lowerer, &args[2])?;
            Ok(Some(call_crypto(lowerer, func, vec![key, msg, sig])?))
        }
        // crypto.pbkdf2_hmac(hash_name, password, salt, iterations, dklen=0)
        // -> bytes (#762). `iterations`/`dklen` coerce to i64; an omitted
        // `dklen` becomes 0 (the hash's native digest length). The runtime
        // raises a catchable ValueError on bad arguments or an unknown hash.
        "pbkdf2_hmac" => {
            if args.len() != 4 && args.len() != 5 {
                return Err(err(
                    "crypto.pbkdf2_hmac takes 4 or 5 arguments (hash_name, password, salt, iterations, dklen=0)",
                ));
            }
            let name = lower_zapstr_data(lowerer, &args[0])?;
            let password = lower_zapstr_data(lowerer, &args[1])?;
            let salt = lower_zapstr_data(lowerer, &args[2])?;
            let (iter_v, iter_t) = lowerer.expr(&args[3].value)?;
            let iterations = lowerer.coerce(iter_v, iter_t, Ty::I64);
            // `dklen=None` (or omitted) → the i64::MIN sentinel, which the runtime
            // reads as "the hash's native digest length" (#1949). An explicit 0 is
            // a distinct value the runtime rejects with ValueError. The sentinel
            // cannot collide with a real length (a byte count is never i64::MIN).
            let dklen = if args.len() == 5 && !is_none_arg(&args[4]) {
                let (dk_v, dk_t) = lowerer.expr(&args[4].value)?;
                lowerer.coerce(dk_v, dk_t, Ty::I64)
            } else {
                lowerer.iconst(Ty::I64, i64::MIN)
            };
            Ok(Some(call_crypto(
                lowerer,
                "zap_crypto_pbkdf2_hmac",
                vec![name, password, salt, iterations, dklen],
            )?))
        }
        // crypto.scrypt(password, salt, n, r, p, dklen=64) -> bytes (#775,
        // D-0134). n/r/p coerce to i64; an omitted dklen becomes 64 (Python's
        // default). The runtime raises a catchable ValueError on bad parameters.
        "scrypt" => {
            if !(5..=7).contains(&args.len()) {
                return Err(err(
                    "crypto.scrypt takes 5 to 7 arguments (password, salt, n, r, p, dklen=64, maxmem=0)",
                ));
            }
            let password = lower_zapstr_data(lowerer, &args[0])?;
            let salt = lower_zapstr_data(lowerer, &args[1])?;
            let (n_v, n_t) = lowerer.expr(&args[2].value)?;
            let n = lowerer.coerce(n_v, n_t, Ty::I64);
            let (r_v, r_t) = lowerer.expr(&args[3].value)?;
            let r = lowerer.coerce(r_v, r_t, Ty::I64);
            let (p_v, p_t) = lowerer.expr(&args[4].value)?;
            let p = lowerer.coerce(p_v, p_t, Ty::I64);
            // `dklen=None` (or omitted) → 64, Python's default.
            let dklen = if args.len() >= 6 && !is_none_arg(&args[5]) {
                let (dk_v, dk_t) = lowerer.expr(&args[5].value)?;
                lowerer.coerce(dk_v, dk_t, Ty::I64)
            } else {
                lowerer.iconst(Ty::I64, 64)
            };
            // `maxmem=None` (or omitted) → 0, OpenSSL's default (~32 MiB) (#1949).
            let maxmem = if args.len() == 7 && !is_none_arg(&args[6]) {
                let (mm_v, mm_t) = lowerer.expr(&args[6].value)?;
                lowerer.coerce(mm_v, mm_t, Ty::I64)
            } else {
                lowerer.iconst(Ty::I64, 0)
            };
            Ok(Some(call_crypto(
                lowerer,
                "zap_crypto_scrypt",
                vec![password, salt, n, r, p, dklen, maxmem],
            )?))
        }
        // crypto.hkdf_expand(hash_name, prk, length, info="") -> bytes (#1949,
        // RFC 5869 expand). `length` coerces to i64; an omitted `info` defaults
        // to the empty string. Runtime raises ValueError on bad length / hash.
        "hkdf_expand" => {
            if !(3..=4).contains(&args.len()) {
                return Err(err(
                    "crypto.hkdf_expand takes 3 or 4 arguments (hash_name, prk, length, info=\"\")",
                ));
            }
            let name = lower_zapstr_data(lowerer, &args[0])?;
            let prk = lower_zapstr_data(lowerer, &args[1])?;
            let (len_v, len_t) = lowerer.expr(&args[2].value)?;
            let length = lowerer.coerce(len_v, len_t, Ty::I64);
            let info = if args.len() == 4 && !is_none_arg(&args[3]) {
                lower_zapstr_data(lowerer, &args[3])?
            } else {
                let d = lowerer.new_value(Ty::Ptr);
                lowerer.emit(Inst::StrConst {
                    dest: d,
                    bytes: Vec::new(),
                });
                d
            };
            Ok(Some(call_crypto(
                lowerer,
                "zap_crypto_hkdf_expand",
                vec![name, prk, length, info],
            )?))
        }
        // crypto.aesgcm_generate_key(bit_length) -> bytes (#1950): count coerces
        // to i64; the runtime raises ValueError on a bad bit_length.
        "aesgcm_generate_key" => {
            if args.len() != 1 {
                return Err(err("crypto.aesgcm_generate_key takes exactly one argument"));
            }
            let (v, vt) = lowerer.expr(&args[0].value)?;
            let bits = lowerer.coerce(v, vt, Ty::I64);
            Ok(Some(call_crypto(
                lowerer,
                "zap_crypto_aesgcm_generate_key",
                vec![bits],
            )?))
        }
        // crypto.chacha20poly1305_generate_key() -> bytes (#1950).
        "chacha20poly1305_generate_key" => {
            if !args.is_empty() {
                return Err(err(
                    "crypto.chacha20poly1305_generate_key takes no arguments",
                ));
            }
            Ok(Some(call_crypto(
                lowerer,
                "zap_crypto_chacha20poly1305_generate_key",
                vec![],
            )?))
        }
        // AEAD (#772, D-0135): <alg>_encrypt/_decrypt(key, nonce, data, aad="").
        // An omitted `aad` defaults to the empty string; the runtime validates
        // key/nonce lengths and (on decrypt) the authentication tag.
        "aes256gcm_encrypt"
        | "aes256gcm_decrypt"
        | "chacha20poly1305_encrypt"
        | "chacha20poly1305_decrypt" => {
            if args.len() != 3 && args.len() != 4 {
                return Err(err(
                    "crypto AEAD takes 3 or 4 arguments (key, nonce, data, aad=\"\")",
                ));
            }
            let key = lower_zapstr_data(lowerer, &args[0])?;
            let nonce = lower_zapstr_data(lowerer, &args[1])?;
            let data = lower_zapstr_data(lowerer, &args[2])?;
            // `aad=None` (or omitted) → the empty string (no associated data).
            let aad = if args.len() == 4 && !is_none_arg(&args[3]) {
                lower_zapstr_data(lowerer, &args[3])?
            } else {
                let d = lowerer.new_value(Ty::Ptr);
                lowerer.emit(Inst::StrConst {
                    dest: d,
                    bytes: Vec::new(),
                });
                d
            };
            let func = match method {
                "aes256gcm_encrypt" => "zap_crypto_aes256gcm_encrypt",
                "aes256gcm_decrypt" => "zap_crypto_aes256gcm_decrypt",
                "chacha20poly1305_encrypt" => "zap_crypto_chacha20poly1305_encrypt",
                _ => "zap_crypto_chacha20poly1305_decrypt",
            };
            Ok(Some(call_crypto(
                lowerer,
                func,
                vec![key, nonce, data, aad],
            )?))
        }
        // crypto.hkdf(hash_name, ikm, length, salt="", info="") -> bytes (#763,
        // RFC 5869). `length` coerces to i64; omitted `salt`/`info` default to the
        // empty string. The runtime raises ValueError on bad length / unknown hash.
        "hkdf" => {
            if !(3..=5).contains(&args.len()) {
                return Err(err(
                    "crypto.hkdf takes 3 to 5 arguments (hash_name, ikm, length, salt=\"\", info=\"\")",
                ));
            }
            let name = lower_zapstr_data(lowerer, &args[0])?;
            let ikm = lower_zapstr_data(lowerer, &args[1])?;
            let (len_v, len_t) = lowerer.expr(&args[2].value)?;
            let length = lowerer.coerce(len_v, len_t, Ty::I64);
            let empty_str = |m: &mut FnLower| -> Value {
                let d = m.new_value(Ty::Ptr);
                m.emit(Inst::StrConst {
                    dest: d,
                    bytes: Vec::new(),
                });
                d
            };
            // `salt=None` / `info=None` (or omitted) → the empty string.
            let salt = if args.len() >= 4 && !is_none_arg(&args[3]) {
                lower_zapstr_data(lowerer, &args[3])?
            } else {
                empty_str(lowerer)
            };
            let info = if args.len() == 5 && !is_none_arg(&args[4]) {
                lower_zapstr_data(lowerer, &args[4])?
            } else {
                empty_str(lowerer)
            };
            Ok(Some(call_crypto(
                lowerer,
                "zap_crypto_hkdf",
                vec![name, ikm, length, salt, info],
            )?))
        }
        // crypto.token_urlsafe(nbytes) -> str (#764): count coerces to i64; a
        // negative count raises a catchable ValueError in the runtime.
        "token_urlsafe" => {
            if args.len() != 1 {
                return Err(err("crypto.token_urlsafe takes exactly one argument"));
            }
            let (v, vt) = lowerer.expr(&args[0].value)?;
            let n = lowerer.coerce(v, vt, Ty::I64);
            Ok(Some(call_crypto(
                lowerer,
                "zap_crypto_token_urlsafe",
                vec![n],
            )?))
        }
        // SHA-3 / BLAKE2 one-shot hex (#770), OpenSSL-backed.
        "sha3_224" => one_shot(lowerer, "zap_crypto_sha3_224"),
        "sha3_384" => one_shot(lowerer, "zap_crypto_sha3_384"),
        "shake_128" | "shake_256" => {
            let [data, length] = args else {
                return Err(err("SHAKE takes data and length"));
            };
            let data = lower_zapstr_data(lowerer, data)?;
            let (length, ty) = lowerer.expr(&length.value)?;
            let length = lowerer.coerce(length, ty, Ty::I64);
            let symbol = if method == "shake_128" {
                "zap_crypto_shake_128"
            } else {
                "zap_crypto_shake_256"
            };
            Ok(Some(call_crypto(lowerer, symbol, vec![data, length])?))
        }
        "sha3_256" => one_shot(lowerer, "zap_crypto_sha3_256"),
        "sha3_512" => one_shot(lowerer, "zap_crypto_sha3_512"),
        "blake2b" => one_shot(lowerer, "zap_crypto_blake2b"),
        "blake2s" => one_shot(lowerer, "zap_crypto_blake2s"),
        "hex" => Ok(Some(super::hex::lower_encode(lowerer, args)?)),
        "unhex" => Ok(Some(super::hex::lower_decode(lowerer, args)?)),
        // b64url_encode(data) -> zap_base64_encode(data, urlsafe=1, pad=0).
        "b64url_encode" => {
            if args.len() != 1 {
                return Err(err("crypto.b64url_encode takes exactly one argument"));
            }
            let data = lower_zapstr_data(lowerer, &args[0])?;
            let urlsafe = lowerer.iconst(Ty::I64, 1);
            let pad = lowerer.iconst(Ty::I64, 0);
            Ok(Some(call_crypto(
                lowerer,
                "zap_base64_encode",
                vec![data, urlsafe, pad],
            )?))
        }
        // b64url_decode(s) -> zap_base64_decode(s, urlsafe=1).
        "b64url_decode" => {
            if args.len() != 1 {
                return Err(err("crypto.b64url_decode takes exactly one argument"));
            }
            let data = lower_zapstr_data(lowerer, &args[0])?;
            let urlsafe = lowerer.iconst(Ty::I64, 1);
            Ok(Some(call_crypto(
                lowerer,
                "zap_base64_decode",
                vec![data, urlsafe],
            )?))
        }
        // Streaming HMAC (#766): hmac_new(hash_name, key) -> handle; update(h,
        // data); hexdigest/digest(h). Mirrors the streaming-hash handle surface.
        "hmac_new" => data_refs(lowerer, "zap_crypto_hmac_new", 2),
        // The first argument is the opaque HMAC handle (lowered unchanged); only
        // the second (`data`) is bytes-like and is normalized (#1946).
        "hmac_update" => {
            if args.len() != 2 {
                return Err(err("crypto.hmac_update takes exactly two arguments"));
            }
            let (handle, _) = lowerer.expr(&args[0].value)?;
            let data = lower_zapstr_data(lowerer, &args[1])?;
            Ok(Some(call_crypto(
                lowerer,
                "zap_crypto_hmac_update",
                vec![handle, data],
            )?))
        }
        "hmac_hexdigest" => refs(lowerer, "zap_crypto_hmac_hexdigest", 1),
        "hmac_digest" => refs(lowerer, "zap_crypto_hmac_digest", 1),
        // crypto.randbelow(n) -> int (#767): count coerces to i64; the runtime
        // raises on n <= 0.
        "randbelow" => {
            if args.len() != 1 {
                return Err(err("crypto.randbelow takes exactly one argument"));
            }
            let (v, vt) = lowerer.expr(&args[0].value)?;
            let n = lowerer.coerce(v, vt, Ty::I64);
            Ok(Some(call_crypto(lowerer, "zap_crypto_randbelow", vec![n])?))
        }
        // crypto.choice(seq) -> a uniformly random element (#767), CSPRNG-backed.
        // The index operation raises a catchable ValueError on an empty list.
        "choice" => {
            if args.len() != 1 {
                return Err(err("crypto.choice takes exactly one argument"));
            }
            let (lst, lty) = lowerer.expr(&args[0].value)?;
            let elem = match lty {
                Ty::List(elem) => elem,
                _ => return Err(err("crypto.choice expects a list")),
            };
            let (index, _) = call_ret(lowerer, "zap_crypto_list_index", vec![lst], Ty::I64, true);
            Ok(Some(super::support::choose_list_element(
                lowerer, lst, elem, index,
            )))
        }
        // RSA PKCS#1 v1.5 SHA-384/512 and RSA-PSS (PS256/384/512) sign/verify
        // (#768). Sign takes (pem, data) -> bytes; verify (pem, data, sig) -> bool.
        "rsa_sha384_sign" => data_refs(lowerer, "zap_crypto_rsa_sha384_sign", 2),
        "rsa_sha512_sign" => data_refs(lowerer, "zap_crypto_rsa_sha512_sign", 2),
        "rsa_sha384_verify" => data_refs(lowerer, "zap_crypto_rsa_sha384_verify", 3),
        "rsa_sha512_verify" => data_refs(lowerer, "zap_crypto_rsa_sha512_verify", 3),
        "rsa_pss_sha256_sign" => lower_pss_sign(lowerer, args, "zap_crypto_rsa_pss_sha256_sign"),
        "rsa_pss_sha384_sign" => lower_pss_sign(lowerer, args, "zap_crypto_rsa_pss_sha384_sign"),
        "rsa_pss_sha512_sign" => lower_pss_sign(lowerer, args, "zap_crypto_rsa_pss_sha512_sign"),
        "rsa_pss_sha256_verify" => data_refs(lowerer, "zap_crypto_rsa_pss_sha256_verify", 3),
        "rsa_pss_sha384_verify" => data_refs(lowerer, "zap_crypto_rsa_pss_sha384_verify", 3),
        "rsa_pss_sha512_verify" => data_refs(lowerer, "zap_crypto_rsa_pss_sha512_verify", 3),
        // Additional JOSE ECDSA curves P-384 (ES384) / P-521 (ES512) (#769).
        "p384_public_key_pem" => data_refs(lowerer, "zap_crypto_p384_public_key_pem", 2),
        "p521_public_key_pem" => data_refs(lowerer, "zap_crypto_p521_public_key_pem", 2),
        "p384_sha384_sign" => data_refs(lowerer, "zap_crypto_p384_sha384_sign", 2),
        "p384_sha384_verify" => data_refs(lowerer, "zap_crypto_p384_sha384_verify", 3),
        "p521_sha512_sign" => data_refs(lowerer, "zap_crypto_p521_sha512_sign", 2),
        "p521_sha512_verify" => data_refs(lowerer, "zap_crypto_p521_sha512_verify", 3),
        // Private-key PEM builders from private JWK components (#778, D-0136).
        "rsa_private_key_pem" => data_refs(lowerer, "zap_crypto_rsa_private_key_pem", 8),
        "p256_private_key_pem" => data_refs(lowerer, "zap_crypto_p256_private_key_pem", 1),
        "ed25519_private_key_pem" => data_refs(lowerer, "zap_crypto_ed25519_private_key_pem", 1),
        // ---- key management (#1951) ----
        // rsa_generate(bits=2048): count coerces to i64; omitted / None -> 2048.
        "rsa_generate" => {
            if args.len() > 1 {
                return Err(err("crypto.rsa_generate takes at most one argument"));
            }
            let bits = match args.first() {
                Some(a) if !is_none_arg(a) => {
                    let (v, vt) = lowerer.expr(&a.value)?;
                    lowerer.coerce(v, vt, Ty::I64)
                }
                _ => lowerer.iconst(Ty::I64, 2048),
            };
            Ok(Some(call_crypto(
                lowerer,
                "zap_crypto_rsa_generate",
                vec![bits],
            )?))
        }
        "ec_generate" => data_refs(lowerer, "zap_crypto_ec_generate", 1),
        "ed25519_generate" => {
            if !args.is_empty() {
                return Err(err("crypto.ed25519_generate takes no arguments"));
            }
            Ok(Some(call_crypto(
                lowerer,
                "zap_crypto_ed25519_generate",
                vec![],
            )?))
        }
        "ed448_generate" => {
            if !args.is_empty() {
                return Err(err("crypto.ed448_generate takes no arguments"));
            }
            Ok(Some(call_crypto(
                lowerer,
                "zap_crypto_ed448_generate",
                vec![],
            )?))
        }
        "public_key_pem" => data_refs(lowerer, "zap_crypto_public_key_pem", 1),
        // Password / DER loading: (data, password="") -> normalized PEM. An
        // omitted / None password lowers to the empty string (no password).
        "load_pem_private_key" | "load_der_private_key" => {
            if args.len() != 1 && args.len() != 2 {
                return Err(err(
                    "crypto.load_*_private_key takes 1 or 2 arguments (data, password=\"\")",
                ));
            }
            let data = lower_zapstr_data(lowerer, &args[0])?;
            let password = if args.len() == 2 && !is_none_arg(&args[1]) {
                lower_zapstr_data(lowerer, &args[1])?
            } else {
                let d = lowerer.new_value(Ty::Ptr);
                lowerer.emit(Inst::StrConst {
                    dest: d,
                    bytes: Vec::new(),
                });
                d
            };
            let func = if method == "load_pem_private_key" {
                "zap_crypto_load_pem_private_key"
            } else {
                "zap_crypto_load_der_private_key"
            };
            Ok(Some(call_crypto(lowerer, func, vec![data, password])?))
        }
        "load_der_public_key" => data_refs(lowerer, "zap_crypto_load_der_public_key", 1),
        "encrypt_pem_private_key" => data_refs(lowerer, "zap_crypto_encrypt_pem_private_key", 2),
        // JWK-component export (#1951): list[bytes] / single bytes.
        "rsa_public_numbers" => data_refs(lowerer, "zap_crypto_rsa_public_numbers", 1),
        "rsa_private_numbers" => data_refs(lowerer, "zap_crypto_rsa_private_numbers", 1),
        "ec_public_numbers" => data_refs(lowerer, "zap_crypto_ec_public_numbers", 1),
        "ec_private_value" => data_refs(lowerer, "zap_crypto_ec_private_value", 1),
        "ed_public_bytes" => data_refs(lowerer, "zap_crypto_ed_public_bytes", 1),
        "ed_private_bytes" => data_refs(lowerer, "zap_crypto_ed_private_bytes", 1),
        // Missing P-384 / P-521 private builders (#1951) + rsa_sha1_verify.
        "p384_private_key_pem" => data_refs(lowerer, "zap_crypto_p384_private_key_pem", 1),
        "p521_private_key_pem" => data_refs(lowerer, "zap_crypto_p521_private_key_pem", 1),
        "rsa_sha1_verify" => data_refs(lowerer, "zap_crypto_rsa_sha1_verify", 3),
        // ---- signature interop (#1952) ----
        // RSA SHA-224 (PKCS#1 v1.5 + PSS).
        "rsa_sha224_sign" => data_refs(lowerer, "zap_crypto_rsa_sha224_sign", 2),
        "rsa_sha224_verify" => data_refs(lowerer, "zap_crypto_rsa_sha224_verify", 3),
        "rsa_pss_sha224_sign" => lower_pss_sign(lowerer, args, "zap_crypto_rsa_pss_sha224_sign"),
        "rsa_pss_sha224_verify" => data_refs(lowerer, "zap_crypto_rsa_pss_sha224_verify", 3),
        // secp256k1 (ES256K).
        "secp256k1_public_key_pem" => data_refs(lowerer, "zap_crypto_secp256k1_public_key_pem", 2),
        "secp256k1_private_key_pem" => {
            data_refs(lowerer, "zap_crypto_secp256k1_private_key_pem", 1)
        }
        "secp256k1_sha256_sign" => data_refs(lowerer, "zap_crypto_secp256k1_sha256_sign", 2),
        "secp256k1_sha256_verify" => data_refs(lowerer, "zap_crypto_secp256k1_sha256_verify", 3),
        // Ed448.
        "ed448_sign" => data_refs(lowerer, "zap_crypto_ed448_sign", 2),
        "ed448_verify" => data_refs(lowerer, "zap_crypto_ed448_verify", 3),
        "ed448_public_key_pem" => data_refs(lowerer, "zap_crypto_ed448_public_key_pem", 1),
        "ed448_private_key_pem" => data_refs(lowerer, "zap_crypto_ed448_private_key_pem", 1),
        // ECDSA r||s <-> DER converters.
        "ecdsa_rs_to_der" => data_refs(lowerer, "zap_crypto_ecdsa_rs_to_der", 2),
        "ecdsa_der_to_rs" => data_refs(lowerer, "zap_crypto_ecdsa_der_to_rs", 2),
        // crypto.random_bytes(n) / crypto.token_hex(n): count coerces to i64.
        "random_bytes" | "token_hex" => {
            if args.len() != 1 {
                return Err(err(
                    "crypto.random_bytes/token_hex takes exactly one argument",
                ));
            }
            let (v, vt) = lowerer.expr(&args[0].value)?;
            let n = lowerer.coerce(v, vt, Ty::I64);
            let func = if method == "random_bytes" {
                "zap_crypto_random_bytes"
            } else {
                "zap_crypto_token_hex"
            };
            Ok(Some(call_crypto(lowerer, func, vec![n])?))
        }
        _ => Ok(None),
    }
}
