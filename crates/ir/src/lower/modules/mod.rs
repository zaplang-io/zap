//! Built-in stdlib module registry — lowering facet (ticket #121, D-0056/D-0058).
//!
//! The lowering twin of `zapc_sema::modules`. Each compiler-known namespaced
//! module (`signal`, `gc`, `runtime`, …) lives in its own file and registers one
//! [`ModuleLower`] describing its flat name and a per-method lowering hook that
//! emits the backing runtime calls. Dispatch is a data table ([`MODULES`]), not a
//! hand-maintained `match (module, method)` block, so a new module is **parallel-
//! addable**: create `lower/modules/<name>.rs` exposing `pub(super) const MODULE:
//! ModuleLower`, then add one entry to [`MODULES`].
//!
//! Sema has already type-checked these calls; lowering just emits ZIR. A module
//! whose name matches but whose method is unknown returns `Ok(None)` (unreachable
//! after a successful sema pass), matching the pre-seam fall-through.

use zapc_syntax::ast;

use super::{FnLower, LowerError};
use crate::ir::*;

mod arch;
mod argparse;
mod base64;
mod bisect;
mod bz2;
mod concurrent;
pub(super) mod crypto;
mod datetime;
mod decimal;
mod ffi;
mod fft;
mod fractions;
mod fs;
mod gc;
mod gzip;
mod hash;
mod heap;
pub(super) mod hex;
pub(super) mod hmac;
mod http;
mod io;
mod json;
mod linalg;
pub(super) mod logging;
mod lzma;
mod math;
mod net;
mod os;
mod process;
pub(super) mod random;
mod runtime;
pub(super) mod secrets;
pub(super) mod signal;
mod statistics;
mod support;
mod sync;
mod sys;
mod threading;
mod time;
mod tls;
mod url;
mod uuid;
mod xml;
mod yaml;
mod zlib;

/// A module's per-method lowering hook: lower `method(args)` to ZIR, emitting the
/// backing runtime calls. `Ok(Some((value, ty)))` for a method the module
/// provides; `Ok(None)` if the module has no such method (the caller then falls
/// through). Each `modules/<name>.rs` defines one of these.
pub(super) type LowerHook =
    fn(&mut FnLower, method: &str, args: &[ast::Arg]) -> Result<Option<(Value, Ty)>, LowerError>;

/// A built-in module's lowering facet.
pub(super) struct ModuleLower {
    /// The module's flat name as written in source (`gc`, `signal`, …).
    pub name: &'static str,
    /// Lower `name.method(args)` to ZIR.
    pub lower: LowerHook,
}

/// The registered built-in modules (ticket #121). Keep in step with
/// `zapc_sema::modules::MODULES`. Add a module: create `lower/modules/<name>.rs`
/// with `pub(super) const MODULE: ModuleLower` and append it here.
pub(super) const MODULES: &[ModuleLower] = &[
    signal::MODULE,
    gc::MODULE,
    runtime::MODULE,
    ffi::MODULE,
    os::MODULE,
    sys::MODULE,
    io::MODULE,
    fs::MODULE,
    process::MODULE,
    crypto::MODULE,
    hmac::MODULE,
    secrets::MODULE,
    base64::MODULE,
    hex::MODULE,
    hash::MODULE,
    math::MODULE,
    statistics::MODULE,
    decimal::MODULE,
    fractions::MODULE,
    fft::MODULE,
    linalg::MODULE,
    random::MODULE,
    time::MODULE,
    datetime::MODULE,
    json::MODULE,
    yaml::MODULE,
    logging::MODULE,
    argparse::MODULE,
    bisect::MODULE,
    heap::MODULE,
    bz2::MODULE,
    lzma::MODULE,
    zlib::MODULE,
    gzip::MODULE,
    sync::MODULE,
    threading::MODULE,
    net::MODULE,
    http::MODULE,
    tls::MODULE,
    url::MODULE,
    uuid::MODULE,
    concurrent::MODULE,
    xml::MODULE,
    // Architecture-specific low-level intrinsics (I#139 Tier 2, D-0199).
    arch::MODULE_X86_64,
    arch::MODULE_AARCH64,
    // The portable `arch` facade: `cpu_has` (#963, D-0200).
    arch::MODULE_FACADE,
];

/// A module's *constant* lowering hook: lower `module.CONST` (an attribute, not
/// a call) to a ZIR value, e.g. `math.pi` -> an `f64` `FConst`. An **additive**
/// sub-registry over [`MODULES`] — only constant-bearing modules appear, so the
/// common `ModuleLower` shape is unchanged (ticket #98).
pub(super) struct ModuleConst {
    /// The module's flat name as written in source (`math`, …).
    pub name: &'static str,
    /// Lower `name.<const>`, or `None` if the module has no such constant.
    pub lower: fn(&mut FnLower, &str) -> Option<(Value, Ty)>,
}

/// The registered modules that expose compile-time constants (ticket #98). Keep
/// in step with `zapc_sema::modules::CONST_MODULES`.
pub(super) const CONST_MODULES: &[ModuleConst] = &[
    argparse::MODULE_CONST,
    decimal::MODULE_CONST,
    math::MODULE_CONST,
    time::MODULE_CONST,
    logging::MODULE_CONST,
    threading::MODULE_CONST,
    os::MODULE_CONST,
    sys::MODULE_CONST,
    uuid::MODULE_CONST,
    crypto::MODULE_CONST,
    secrets::MODULE_CONST,
    zlib::MODULE_CONST,
    tls::MODULE_CONST,
    signal::MODULE_CONST,
    concurrent::MODULE_CONST,
    io::MODULE_CONST,
    process::MODULE_CONST,
];

/// Lower a built-in `signal`/`gc`/`runtime`-style module call, or return
/// `Ok(None)` if `module` is not a registered built-in module (so the caller
/// falls through to ordinary resolution). See `zapc_sema::modules` for the type-
/// checking twin (ticket #77, D-0058).
pub(super) fn lower_builtin_module_call(
    lowerer: &mut FnLower,
    module: &str,
    method: &str,
    args: &[ast::Arg],
) -> Result<Option<(Value, Ty)>, LowerError> {
    match MODULES.iter().find(|m| m.name == module) {
        Some(desc) => {
            // Seam calling convention (#998, D-0204): reorder keyword arguments
            // into declared positional order (from the shared signature
            // registry) so the per-method lowering, which reads positionally,
            // emits the runtime call with arguments in the right slots. Sema has
            // already validated the binding; this is a pure reorder. A method
            // with no registry row keeps legacy positional behavior.
            match zapc_syntax::seam_sigs::unambiguous_seam_method_params(module, method) {
                Some(params) => {
                    let ordered = lower_seam_args(lowerer, module, method, params, args)?;
                    (desc.lower)(lowerer, method, &ordered)
                }
                None => (desc.lower)(lowerer, method, args),
            }
        }
        None => Ok(None),
    }
}

/// Lower a built-in `module.CONST` attribute access (e.g. `math.pi`), or return
/// `None` if `module` is not a registered constant-bearing module or has no such
/// constant (so the caller falls through to ordinary attribute resolution). See
/// `zapc_sema::modules::check_builtin_module_const` for the type-checking twin
/// (ticket #98).
pub(super) fn lower_builtin_module_const(
    lowerer: &mut FnLower,
    module: &str,
    name: &str,
) -> Option<(Value, Ty)> {
    let desc = CONST_MODULES.iter().find(|m| m.name == module)?;
    (desc.lower)(lowerer, name)
}

/// Shared helper: emit a zero-argument runtime call. A `Ty::Void` return models a
/// statement-position call (no result), yielding a throwaway `i32 0` so the call
/// expression still has a value; any other `ret` yields a fresh typed value.
/// Mirrors the pre-seam `call0` closure.
/// Evaluate source arguments in written order before binding their keywords
/// to positional slots (#1922). All-positional and spread calls keep their
/// existing lowering path.
fn lower_seam_args(
    lowerer: &mut FnLower,
    module: &str,
    method: &str,
    params: &[&str],
    args: &[ast::Arg],
) -> Result<Vec<ast::Arg>, LowerError> {
    // Bisect captures untyped lambda arguments in source order before binding
    // so it can obtain their parameter type from the sequence argument.
    if matches!(module, "bisect" | "heap") {
        return Ok(args.to_vec());
    }
    if module == "logging" {
        if let Some(bound) = logging::lower_callback_args(lowerer, method, params, args) {
            return bound;
        }
    }
    let needs_order_fix = args.iter().any(|a| a.name.is_some())
        && args
            .iter()
            .all(|a| matches!(a.spread, ast::ArgSpread::None));
    if needs_order_fix {
        // `threading`'s constructors take a callback whose expected type the
        // materializer needs so a lambda argument lowers against it (main).
        let callback = if module == "threading" {
            threading::callback_type(lowerer, method)?
        } else {
            None
        };
        let materialized = lowerer.materialize_seam_args(args, callback)?;
        Ok(reorder_seam_args(module, method, params, &materialized))
    } else {
        Ok(reorder_seam_args(module, method, params, args))
    }
}

/// Reorder a seam call's keyword arguments into declared positional order so the
/// positional lowering below (`args[0]`, `args.get(1)`, …) emits the runtime
/// call with the arguments in the right slots (#998). The twin of
/// `zapc_sema::modules::bind_seam_args`: sema has already validated the binding
/// (unknown keyword, duplicate, hole all rejected there), so this is a pure,
/// defensive reorder — on anything unexpected it returns the arguments
/// untouched. Spread arguments (`*`/`**`) and all-positional calls pass through
/// unchanged. A migrated seam lowering calls this with its parameter names
/// before reading arguments positionally.
pub(super) fn reorder_seam_args(
    module: &str,
    method: &str,
    params: &[&str],
    args: &[ast::Arg],
) -> Vec<ast::Arg> {
    if args.iter().all(|a| a.name.is_none())
        || args
            .iter()
            .any(|a| !matches!(a.spread, ast::ArgSpread::None))
    {
        return args.to_vec();
    }
    let mut slots: Vec<Option<ast::Arg>> = vec![None; params.len()];
    let mut overflow: Vec<ast::Arg> = Vec::new();
    let mut next_pos = 0usize;
    for a in args {
        match &a.name {
            None => {
                if next_pos < slots.len() {
                    slots[next_pos] = Some(a.clone());
                } else {
                    overflow.push(a.clone());
                }
                next_pos += 1;
            }
            Some(name) => {
                match zapc_syntax::seam_sigs::seam_param_index(module, method, params, name) {
                    Some(idx) if slots[idx].is_none() => {
                        let mut bound = a.clone();
                        bound.name = None;
                        slots[idx] = Some(bound);
                    }
                    // Unknown keyword or duplicate — sema already rejected it, so we
                    // should never get here; stay faithful to the source order.
                    _ => return args.to_vec(),
                }
            }
        }
    }
    // Fill interior-optional holes with their declared default, exactly as the
    // sema binder does (#986), so the emitted runtime call gets a value in the
    // defaulted slot (e.g. an empty `headers` dict when only `timeout` is
    // supplied). A trailing omitted parameter stays absent; an interior hole with
    // no default is a sema-rejected footgun we defensively pass through unchanged.
    let last_filled = slots.iter().rposition(|s| s.is_some());
    let mut out: Vec<ast::Arg> = Vec::new();
    for (i, slot) in slots.into_iter().enumerate() {
        match slot {
            Some(a) => out.push(a),
            None => {
                if last_filled.is_some_and(|lf| i < lf) {
                    match zapc_syntax::seam_sigs::seam_param_default(module, method, params[i]) {
                        Some(def) => out.push(seam_default_arg(def, args)),
                        None => return args.to_vec(),
                    }
                }
            }
        }
    }
    out.extend(overflow);
    out
}

/// Lowering twin of `zapc_sema::modules::seam_default_arg`: build the argument a
/// [`SeamDefault`](zapc_syntax::seam_sigs::SeamDefault) stands for. The span is
/// borrowed from the call's own arguments (purely for diagnostics, of which a
/// well-formed default produces none).
fn seam_default_arg(def: zapc_syntax::seam_sigs::SeamDefault, args: &[ast::Arg]) -> ast::Arg {
    let span = args
        .first()
        .map(|a| a.span)
        .unwrap_or_else(|| zapc_syntax::span::Span::new(0, 0));
    let value = match def {
        zapc_syntax::seam_sigs::SeamDefault::None => ast::Expr::None(span),
        zapc_syntax::seam_sigs::SeamDefault::Omitted => {
            zapc_syntax::seam_sigs::omitted_seam_expr(span)
        }
        zapc_syntax::seam_sigs::SeamDefault::EmptyDict => ast::Expr::Dict(Vec::new(), span),
        zapc_syntax::seam_sigs::SeamDefault::Float(lexeme) => {
            ast::Expr::Float(lexeme.to_string(), span)
        }
        zapc_syntax::seam_sigs::SeamDefault::Int(lexeme) => {
            ast::Expr::Int(lexeme.to_string(), span)
        }
        zapc_syntax::seam_sigs::SeamDefault::Str(s) => ast::Expr::Str {
            value: s.to_string(),
            raw: false,
            bytes: false,
            fstring: false,
            span,
            fstring_fields: Vec::new(),
        },
        zapc_syntax::seam_sigs::SeamDefault::Bool(b) => ast::Expr::Bool(b, span),
    };
    ast::Arg {
        name: None,
        value,
        spread: ast::ArgSpread::None,
        span,
    }
}

pub(super) fn call0(lowerer: &mut FnLower, func: &str, ret: Ty) -> (Value, Ty) {
    if ret == Ty::Void {
        lowerer.emit(Inst::Call {
            dest: None,
            func: func.to_string(),
            args: vec![],
        });
        (lowerer.iconst(Ty::I32, 0), Ty::I32)
    } else {
        let d = lowerer.new_value(ret);
        lowerer.emit(Inst::Call {
            dest: Some(d),
            func: func.to_string(),
            args: vec![],
        });
        (d, ret)
    }
}
