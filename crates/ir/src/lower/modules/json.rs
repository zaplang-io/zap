//! `json` module — lowering facet (ticket #100/#131, D-0059).
//!
//! `json.loads(s)` / `json.dumps(v)` lower to the Zap prelude builders
//! `__json_loads` / `__json_dumps` (which construct/walk the `JsonValue` tree via
//! ordinary enum/list/dict ops, keeping layout knowledge out of the runtime).
//! The internal `json._lex_*` cursor primitives and the `dumps` helpers
//! (`_escape`/`_obj_keys`/`_join`, plus integer/float formatting) lower to the
//! `zap_json_*` C runtime in `zaprt.c`. `str`/`bytes`/cursor-handle/list values
//! are all pointers.

use zapc_syntax::ast;

use super::support::{call_ret, lower_args};
use super::ModuleLower;
use crate::ir::*;
use crate::lower::{err, FnLower, LowerError};

pub(super) const MODULE: ModuleLower = ModuleLower {
    name: "json",
    lower,
};

fn lower(
    lowerer: &mut FnLower,
    method: &str,
    args: &[ast::Arg],
) -> Result<Option<(Value, Ty)>, LowerError> {
    // json.loads(s) -> JsonValue: call the prelude tree builder, whose result
    // type is the compiler-known `JsonValue` enum struct.
    if method == "loads" {
        let sid = lowerer
            .ctx
            .ids
            .get("JsonValue")
            .copied()
            .ok_or_else(|| err("JsonValue unavailable (built-in prelude missing)"))?;
        let (s, _) = lowerer.expr(&args[0].value)?;
        let d = lowerer.new_value(Ty::Struct(sid));
        // `json.loads(s)` → the default builder (fractions become lossy
        // `Float`); `json.loads(s, parse_float="decimal")` → the parse-hook
        // builder that threads the carrier tag so a fraction decodes to an exact
        // `Decimal` (#1806). The seam binder guarantees arg order; a 2-arg call
        // routes to `__json_loads_pf`.
        if args.len() == 2 {
            let (pf, _) = lowerer.expr(&args[1].value)?;
            lowerer.throwing_call(Some(d), "__json_loads_pf", vec![s, pf]);
        } else {
            lowerer.throwing_call(Some(d), "__json_loads", vec![s]);
        }
        return Ok(Some((d, Ty::Struct(sid))));
    }
    // json.scan(s) -> JsonScanner: a prelude struct holding the tokenizer cursor;
    // its __iter__/__next__ (D-0048) pull tokens. Construct it here.
    if method == "scan" {
        let (s, _) = lowerer.expr(&args[0].value)?;
        let sid = lowerer
            .ctx
            .ids
            .get("JsonScanner")
            .copied()
            .ok_or_else(|| err("JsonScanner unavailable (built-in prelude missing)"))?;
        // Reuse the shared `_lex_new` cursor-construction lowering so the
        // throwing contract (validate-or-raise) lives in exactly one place.
        let (cur, _) = call_ret(lowerer, "zap_json_lex_new", vec![s], Ty::Ptr, true);
        let d = lowerer.new_value(Ty::Struct(sid));
        lowerer.emit(Inst::StructNew { dest: d, sid });
        lowerer.emit(Inst::FieldSet {
            base: d,
            sid,
            idx: 0,
            val: cur,
        });
        return Ok(Some((d, Ty::Struct(sid))));
    }
    if method == "dumps" {
        let (value, _) = lowerer.expr(&args[0].value)?;
        let result = lower_dump(lowerer, value, &args[1..])?;
        return Ok(Some(result));
    }
    let a = lower_args(lowerer, args)?;
    Ok(Some(match method {
        // Tokenizer cursor primitives.
        // The lexer cursor handle is an opaque GC pointer sema types as `bytes`;
        // the IR agrees (`Ty::Bytes`) for sema/IR type consistency now that
        // `bytes`/`str` are distinct `Elem` kinds (#1074, D-0241).
        "_lex_new" => call_ret(lowerer, "zap_json_lex_new", a, Ty::Bytes, true),
        "_lex_next" => call_ret(lowerer, "zap_json_lex_next", a, Ty::I64, false),
        "_lex_int" => call_ret(lowerer, "zap_json_lex_int", a, Ty::I64, false),
        "_lex_float" => call_ret(lowerer, "zap_json_lex_float", a, Ty::F64, false),
        "_lex_str" => call_ret(lowerer, "zap_json_lex_str", a, Ty::Ptr, false),
        "_lex_num" => call_ret(lowerer, "zap_json_lex_num", a, Ty::Ptr, false),
        // dumps helpers.
        "_escape" => call_ret(lowerer, "zap_json_escape", a, Ty::Ptr, false),
        "_escape_fmt" => {
            let ascii = lowerer.coerce(a[1], Ty::I1, Ty::I64);
            call_ret(
                lowerer,
                "zap_json_escape_fmt",
                vec![a[0], ascii],
                Ty::Ptr,
                false,
            )
        }
        "_i64_str" => call_ret(lowerer, "zap_i64_to_str", a, Ty::Ptr, false),
        "_f64_str" => call_ret(lowerer, "zap_f64_to_str", a, Ty::Ptr, false),
        "_obj_keys" => call_ret(lowerer, "zap_dict_keys", a, Ty::List(Elem::Ptr), false),
        "_join" => call_ret(lowerer, "zap_json_join", a, Ty::Ptr, false),
        _ => return Ok(None),
    }))
}

fn lower_dump(
    lowerer: &mut FnLower,
    value: Value,
    args: &[ast::Arg],
) -> Result<(Value, Ty), LowerError> {
    if args.is_empty() {
        return Ok(call_ret(
            lowerer,
            "__json_dumps",
            vec![value],
            Ty::Ptr,
            true,
        ));
    }
    let arg = |i| {
        args.get(i)
            .filter(|a: &&ast::Arg| !matches!(a.value, ast::Expr::None(_)))
    };
    let (pretty, indent) = match arg(0) {
        None => (false, lowerer.strconst("")),
        Some(indent) => {
            let (v, ty) = lowerer.expr(&indent.value)?;
            let text = if ty == Ty::Ptr {
                v
            } else {
                let width = lowerer.widen_int_to_i64(v, &ty);
                call_ret(lowerer, "__json_indent", vec![width], Ty::Ptr, true).0
            };
            (true, text)
        }
    };
    let (item, key) = match arg(1) {
        None => (
            lowerer.strconst(","),
            lowerer.strconst(if pretty { ": " } else { ":" }),
        ),
        Some(separators) => {
            let (base, Ty::Struct(sid)) = lowerer.expr(&separators.value)? else {
                return Err(err("json separators must be a pair of strings"));
            };
            let item = lowerer.new_value(Ty::Ptr);
            let key = lowerer.new_value(Ty::Ptr);
            for (idx, dest) in [(0, item), (1, key)] {
                lowerer.emit(Inst::FieldGet {
                    dest,
                    base,
                    sid,
                    idx,
                });
            }
            (item, key)
        }
    };
    let sort = match arg(2) {
        Some(a) => lowerer.expr(&a.value)?.0,
        None => lowerer.iconst(Ty::I1, 0),
    };
    let ascii = match arg(3) {
        Some(a) => lowerer.expr(&a.value)?.0,
        None => lowerer.iconst(Ty::I1, 0),
    };
    let pretty = lowerer.iconst(Ty::I1, i64::from(pretty));
    Ok(call_ret(
        lowerer,
        "__json_dumps_fmt",
        vec![value, pretty, indent, item, key, sort, ascii],
        Ty::Ptr,
        true,
    ))
}
