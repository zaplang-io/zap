//! `heap` module — lowering facet (ticket #978, D-0236).
//!
//! The `heap[T]` *type* — construction, O(n) heapify via `heap[T](xs)`, and the
//! `push`/`pop`/`peek`/`replace`/`pushpop` methods — is lowered in `crate::lower`
//! directly (it is a built-in generic collection, not a seam module). This file
//! hosts only the two free FUNCTIONS that take an iterable and return a fresh
//! `list[T]`: `heap.nlargest` / `heap.nsmallest`, each with an optional `key=`
//! selector. This mirrors Python, where the top-K helpers live in the `heapq`
//! module rather than on a heap object; the actual loop (which evaluates `key=`
//! per element) is built by [`FnLower::lower_heap_topk`].

use zapc_syntax::ast::{self, Expr};

use super::{reorder_seam_args, ModuleLower};
use crate::ir::*;
use crate::lower::{FnLower, LowerError};

pub(super) const MODULE: ModuleLower = ModuleLower {
    name: "heap",
    lower,
};

fn lower(
    lowerer: &mut FnLower,
    method: &str,
    args: &[ast::Arg],
) -> Result<Option<(Value, Ty)>, LowerError> {
    if method == "merge" {
        return lowerer.lower_heap_merge(args).map(Some);
    }
    // `dir` selects the heap direction and thus the result order: nlargest uses
    // a max-heap (largest first), nsmallest a min-heap (smallest first).
    let dir = match method {
        "nlargest" => 1,
        "nsmallest" => 0,
        _ => return Ok(None),
    };
    let params =
        zapc_syntax::seam_sigs::seam_method_params("heap", method).expect("heap signature");
    let mut materialized = Vec::with_capacity(args.len());
    let mut captures = None;
    for (index, arg) in args.iter().enumerate() {
        if arg.name.as_deref() == Some("key") || (arg.name.is_none() && index == 2) {
            match &arg.value {
                Expr::Lambda { params, body, .. } => {
                    captures = Some(lowerer.capture_lambda(params, body));
                    materialized.push(arg.clone());
                    continue;
                }
                Expr::Name(name, _)
                    if lowerer.lookup(name).is_none()
                        && !lowerer.sigs.contains_key(name)
                        && matches!(name.as_str(), "len" | "abs") =>
                {
                    materialized.push(arg.clone());
                    continue;
                }
                Expr::Attr { base, name, span } => {
                    let expr = if matches!(base.as_ref(), Expr::Name(n, _) if n == "str") {
                        arg.value.clone()
                    } else {
                        let recv = ast::Arg {
                            name: None,
                            value: (**base).clone(),
                            spread: ast::ArgSpread::None,
                            span: *span,
                        };
                        let mut recv = lowerer.materialize_seam_args(&[recv], None)?;
                        Expr::Attr {
                            base: Box::new(recv.remove(0).value),
                            name: name.clone(),
                            span: *span,
                        }
                    };
                    materialized.push(ast::Arg {
                        value: expr,
                        ..arg.clone()
                    });
                    continue;
                }
                _ => {}
            }
        }
        if (arg.name.as_deref() == Some("iterable") || (arg.name.is_none() && index == 1))
            && crate::lower::stmts::is_for_header_only_iterable(&arg.value)
        {
            let (value, ty) = lowerer.lower_iter_builtin(&arg.value)?;
            let slot = lowerer.entry_alloca(ty);
            lowerer.store(slot, value);
            let name = format!("$heap_iterable{slot}");
            lowerer.declare(&name, slot, ty);
            materialized.push(ast::Arg {
                value: Expr::Name(name, arg.span),
                ..arg.clone()
            });
            continue;
        }
        materialized.extend(lowerer.materialize_seam_args(std::slice::from_ref(arg), None)?);
    }
    let args = reorder_seam_args("heap", method, params, &materialized);
    Ok(Some(lowerer.lower_heap_topk(dir, method, &args, captures)?))
}
