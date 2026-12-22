//! `xml` module — lowering facet (ticket #351, D-0085).
//!
//! Content parsing calls the prelude with an encoding flag based on the input
//! type. Other public functions run as ordinary prelude calls. The underscore
//! seams lower to the C tokenizer and helpers, keeping DOM layout in Zap.

use zapc_syntax::ast;

use super::support::{call_bool, call_ret, call_void, lower_args};
use super::ModuleLower;
use crate::ir::*;
use crate::lower::{err, FnLower, LowerError};

pub(super) const MODULE: ModuleLower = ModuleLower { name: "xml", lower };

fn lower(
    lowerer: &mut FnLower,
    method: &str,
    args: &[ast::Arg],
) -> Result<Option<(Value, Ty)>, LowerError> {
    if matches!(method, "parse" | "fromstring" | "XML") {
        let (source, ty) = lowerer.expr(&args[0].value)?;
        let raw = lowerer.iconst(Ty::I64, i64::from(ty == Ty::Bytes));
        let sid = lowerer
            .ctx
            .ids
            .get("XmlElement")
            .copied()
            .ok_or_else(|| err("XmlElement unavailable (built-in prelude missing)"))?;
        return Ok(Some(call_ret(
            lowerer,
            "__xml_parse",
            vec![source, raw],
            Ty::Struct(sid),
            true,
        )));
    }
    let a = lower_args(lowerer, args)?;
    Ok(Some(match method {
        // Tokenizer cursor primitives.
        // The opaque xml.Cursor lowers to one GC pointer word.
        "_lex_new" => call_ret(lowerer, "zap_xml_lex_new", a, Ty::Bytes, false),
        "_lex_next" => call_ret(lowerer, "zap_xml_lex_next", a, Ty::I64, false),
        "_lex_name" => call_ret(lowerer, "zap_xml_lex_name", a, Ty::Ptr, false),
        "_lex_value" => call_ret(lowerer, "zap_xml_lex_value", a, Ty::Ptr, false),
        "_lex_offset" => call_ret(lowerer, "zap_xml_lex_offset", a, Ty::I64, false),
        "_lex_fail" => call_void(lowerer, "zap_xml_lex_fail", a, true),
        "_valid_name" => call_bool(lowerer, "zap_xml_valid_name", a),
        "_stream_new" => call_ret(lowerer, "zap_xml_stream_new", a, Ty::Bytes, false),
        "_stream_feed" => call_void(lowerer, "zap_xml_stream_feed", a, false),
        "_stream_encoding" => call_void(lowerer, "zap_xml_stream_encoding", a, false),
        // Serializer helpers (text/attr escaping, fragment join).
        "_esc_text" => call_ret(lowerer, "zap_xml_esc_text", a, Ty::Ptr, false),
        "_esc_attr" => call_ret(lowerer, "zap_xml_esc_attr", a, Ty::Ptr, false),
        "_join" => call_ret(lowerer, "zap_json_join", a, Ty::Ptr, false),
        _ => return Ok(None),
    }))
}
