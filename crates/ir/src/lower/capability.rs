//! Lowering's side of the capability table (`zapc_sema_types::cap`, #2641,
//! Discussion #2637).
//!
//! Sema looks a protocol operation up on the source type; lowering repeats the
//! lookup on its own concrete ZIR type ([`FnLower::cap_shape`]) and then emits
//! the strategy the cell names. Nothing is passed between the stages: a
//! generic body only has its answer here, after specialization. In debug
//! builds [`FnLower::cap_check_agreement`] compares lowering's shape with the
//! shape of sema's recorded type for the same operand, so a drift between the
//! two stages fails the #2621 gate at the exact site.

use super::*;
use zapc_sema_types::cap::{self, Cap, ContainsStrategy, LenStrategy, Shape};

impl<'a> FnLower<'a> {
    /// The capability-table shape of a ZIR type. Tuples, Optionals, views,
    /// interfaces, exceptions and user structs all lower to `Ty::Struct`; the
    /// struct context tells them apart. A tier-1 enum is its unboxed integer
    /// (`Ty::Enum`), so it is a scalar, exactly as sema classifies it.
    pub(super) fn cap_shape(&self, vt: Ty) -> Shape {
        if self.exc_view_class(vt).is_some() {
            return Shape::Exception;
        }
        match vt {
            Ty::Ptr => Shape::Str,
            Ty::Bytes => Shape::Bytes,
            Ty::ByteArray => Shape::ByteArray,
            Ty::List(_) => Shape::List,
            Ty::VarTuple(_) => Shape::VarTuple,
            Ty::Dict(..) => Shape::Dict,
            Ty::Set(_) => Shape::Set,
            Ty::OSet(_) => Shape::OSet,
            Ty::Heap(_) => Shape::Heap,
            Ty::Deque(_) => Shape::Deque,
            Ty::Array(..) => Shape::Array,
            Ty::Range => Shape::Range,
            Ty::Struct(sid) if self.is_strview_sid(sid) => Shape::StrView,
            Ty::Struct(sid) if self.is_bytesview_sid(sid) => Shape::BytesView,
            Ty::Struct(sid) if self.plain_tuple_fields(sid).is_some() => Shape::Tuple,
            Ty::Struct(_) if optional_layout(self.ctx, vt).is_some() => Shape::Optional,
            Ty::Struct(sid) if self.is_iface_sid(sid) => Shape::Iface,
            Ty::Struct(_) => Shape::Struct,
            Ty::I1
            | Ty::I8
            | Ty::I16
            | Ty::I32
            | Ty::I64
            | Ty::U8
            | Ty::U16
            | Ty::U32
            | Ty::U64
            | Ty::Char
            | Ty::Enum(_)
            | Ty::F32
            | Ty::F64
            | Ty::Bigint
            | Ty::Complex
            | Ty::Void => Shape::Scalar,
            Ty::Func(_) => Shape::Fn,
            Ty::Chan(_) => Shape::Chan,
            Ty::Py => Shape::Dynamic,
            Ty::CPtr | Ty::AtomicArray(_) | Ty::ContextVar(_) | Ty::CtxToken | Ty::Match => {
                Shape::Other
            }
        }
    }

    /// Whether `sid` is an interface value's fat-pointer layout (D-0016).
    fn is_iface_sid(&self, sid: u32) -> bool {
        self.ctx
            .names
            .get(sid as usize)
            .is_some_and(|n| n.starts_with("$iface:"))
    }

    /// The source-level name of the operand at `span` for a rejection message:
    /// sema's recorded type when there is one (so a specialized generic still
    /// reports `Optional[list[int64]]`, not `Optional$list$int64`), else the
    /// lowering name.
    pub(super) fn cap_display(&self, vt: Ty, span: Option<Span>) -> String {
        if let Some(t) = span.and_then(|s| self.ctx.types.type_at(s)) {
            return t.display();
        }
        match vt {
            Ty::Struct(sid) => self
                .ctx
                .names
                .get(sid as usize)
                .cloned()
                .unwrap_or_else(|| "this value".to_string()),
            Ty::Ptr => "str".to_string(),
            Ty::Bytes => "bytes".to_string(),
            Ty::I1 => "bool".to_string(),
            Ty::I8 => "int8".to_string(),
            Ty::I16 => "int16".to_string(),
            Ty::I32 => "int32".to_string(),
            Ty::I64 => "int64".to_string(),
            Ty::U8 => "uint8".to_string(),
            Ty::U16 => "uint16".to_string(),
            Ty::U32 => "uint32".to_string(),
            Ty::U64 => "uint64".to_string(),
            Ty::F32 => "float32".to_string(),
            Ty::F64 => "float64".to_string(),
            Ty::Char => "char".to_string(),
            Ty::Bigint => "bigint".to_string(),
            Ty::Complex => "complex".to_string(),
            other => format!("{other:?}"),
        }
    }

    /// The debug agreement assertion (#2641): lowering's shape for the operand
    /// at `span` must match the shape of sema's recorded type there, whenever
    /// sema's cell was decided. Sema's cell is undecided for an interface or a
    /// dynamic value (`Defer`), and lowering cannot see sema's tables for a
    /// nominal name, so a name is classified only as far as lowering knows it
    /// (a tier-1 enum is a scalar, anything else a struct) and exceptions and
    /// interfaces compare as structs ([`Shape::agreement_class`]).
    ///
    /// Routed through `backstop`, so it panics only where the #2621
    /// assertions do (debug builds, unless `ZAP_BACKSTOP_ASSERT=0`). Call it
    /// only for an operand written in the source: a call lowering synthesizes
    /// (`sorted(xs, key=len)` -> `len($heap_key_item)`) reuses the span of an
    /// unrelated source expression.
    pub(super) fn cap_check_agreement(&self, construct: &str, shape: Shape, span: Span) {
        if !backstop_assertions_enabled() {
            return;
        }
        let Some(t) = self.ctx.types.type_at(span) else {
            return;
        };
        let Some(sema) = self.sema_decided_shape(t) else {
            return;
        };
        if sema.agreement_class() != shape.agreement_class() {
            let _ = backstop(
                "capability agreement",
                err_at(
                    format!(
                        "{construct}: sema sees {} as {sema:?} but lowering lowers it as \
                         {shape:?} (#2641)",
                        t.display()
                    ),
                    span,
                ),
            );
        }
    }

    /// The shape of sema's recorded type `t`, when sema's cell for it was
    /// decided. `None` for an interface or a dynamic value, and for a nominal
    /// name lowering does not know as a struct or enum (a generic type
    /// variable such as `T`, an interface name): sema deferred those.
    fn sema_decided_shape(&self, t: &zapc_sema_types::Ty) -> Option<Shape> {
        let shape = cap::sema_shape(t, |n| match self.ctx.enums.get(n) {
            Some(e) if !e.is_sum => Shape::Scalar,
            Some(_) => Shape::Struct,
            None if self.ctx.ids.contains_key(n) => Shape::Struct,
            None => Shape::Dynamic,
        });
        (!matches!(shape, Shape::Iface | Shape::Dynamic)).then_some(shape)
    }

    /// The error for a cell the table rejects in lowering. Sema rejects the
    /// same cell, so reaching it with a decided sema type at `span` means
    /// sema admitted it: that is a backstop (a debug panic, #2621). With no
    /// recorded type, or one sema deferred (a generic, an interface, a tier-1
    /// enum declaring the dunder, #2639), it is an ordinary located error.
    fn cap_reject(
        &self,
        construct: &str,
        dunder: &str,
        r: cap::Reject,
        vt: Ty,
        span: Span,
    ) -> LowerError {
        let e = err_at(r.render(&self.cap_display(vt, Some(span))), span);
        let sema_decided = self.ctx.types.type_at(span).is_some_and(|t| {
            let tier1_dunder = matches!(t, zapc_sema_types::Ty::Named(n, _)
                if self.ctx.enums.get(n).is_some_and(|e| !e.is_sum)
                    && self.sigs.contains_key(&format!("{n}__{dunder}")));
            !tier1_dunder && self.sema_decided_shape(t).is_some()
        });
        if sema_decided {
            backstop(construct, e)
        } else {
            e
        }
    }

    // --- len --------------------------------------------------------------

    /// `len(v)`: the `len` row of the capability table, then the strategy it
    /// names. `source` is false for a call lowering synthesized, which skips
    /// the agreement assertion.
    pub(super) fn lower_len(
        &mut self,
        v: Value,
        vt: Ty,
        span: Span,
        source: bool,
    ) -> Result<(Value, Ty), LowerError> {
        let shape = self.cap_shape(vt);
        let has_dunder = match vt {
            Ty::Struct(sid) => self.struct_has_dunder(sid, "__len__"),
            _ => false,
        };
        let strategy = match cap::len_cap(shape, has_dunder) {
            Cap::Lower(s) => {
                // A rejection below is already a backstop when sema decided
                // the operand, so the agreement assertion covers the cells
                // lowering would emit.
                if source {
                    self.cap_check_agreement("len()", shape, span);
                }
                s
            }
            // Sema rejects these cells; reaching one means sema admitted it.
            Cap::Reject(r) => return Err(self.cap_reject("len()", "__len__", r, vt, span)),
            // An interface or dynamic operand: no lowering for `len` on it.
            Cap::Defer => {
                return Err(err_at(
                    format!(
                        "len() of {} is not supported",
                        self.cap_display(vt, Some(span))
                    ),
                    span,
                ))
            }
        };
        // `len(n)` on a null built-in reference (a non-`Optional`
        // `str`/`list`/`dict`/… field left unset) raises a located
        // `NullReferenceError` instead of a SIGSEGV (#1489/#1493): `len`
        // dereferences the object header to read its length. Cross-cutting,
        // not a per-shape cell: the struct-backed shapes (views, tuples,
        // `__len__`, exceptions) are not built-in references, so
        // `builtin_ref_owner` returns `None` for them.
        if let Some(owner) = Self::builtin_ref_owner(&vt) {
            self.null_deref_guard(v, NullDerefSite::BuiltinLen, None, Some(owner), span);
        }
        match strategy {
            // `len(e)` on an exception value (#2070) is the length of its
            // message.
            LenStrategy::ExcMessage => {
                let m = self.exc_message(v);
                self.lower_len(m, Ty::Ptr, span, false)
            }
            // `len(strview)` = codepoint count of the borrowed range (#1082),
            // with no owned allocation.
            LenStrategy::StrViewCodepoints => {
                let (base, off, len) = self.strview_fields(v);
                let d = self.new_value(Ty::I64);
                self.emit(Inst::Call {
                    dest: Some(d),
                    func: "zap_strview_cp_count".to_string(),
                    args: vec![base, off, len],
                });
                Ok((d, Ty::I64))
            }
            // `len(bytesview)` = byte count = the length field (I#337).
            LenStrategy::ViewLenField => {
                let Ty::Struct(sid) = vt else {
                    unreachable!("a bytesview is a struct layout")
                };
                let (_base, _off, len) = self.view_fields(v, sid);
                Ok((len, Ty::I64))
            }
            // `len((a, b, c))` is the tuple's static arity (#2172).
            LenStrategy::TupleArity => {
                let Ty::Struct(sid) = vt else {
                    unreachable!("a tuple is a struct layout")
                };
                let n = self.plain_tuple_fields(sid).map_or(0, |f| f.len());
                Ok((self.iconst(Ty::I64, n as i64), Ty::I64))
            }
            // Size overloading (D-0047): `len(a)` -> `a.__len__()`.
            LenStrategy::Dunder => {
                let Ty::Struct(sid) = vt else {
                    unreachable!("a __len__ owner is a struct layout")
                };
                self.call_dunder(sid, "__len__", vec![(v, vt)])
            }
            LenStrategy::Runtime { func, throws } => {
                let d = self.new_value(Ty::I64);
                if throws {
                    self.throwing_call(Some(d), func, vec![v]);
                } else {
                    self.emit(Inst::Call {
                        dest: Some(d),
                        func: func.to_string(),
                        args: vec![v],
                    });
                }
                Ok((d, Ty::I64))
            }
        }
    }

    // --- in / not in --------------------------------------------------------

    /// The `in` cell for a container of ZIR type `rt` probed with a value of
    /// type `lt`. A struct-backed container answers the dunder question from
    /// the signature table; whether it is iterable is decided by
    /// `drive_iteration` itself (iteration joins the table in #2644), so the
    /// fallback is always offered here. An interface value (sema's `Defer`)
    /// is resolved by the same struct protocol on its fat-pointer layout.
    pub(super) fn contains_cell(&self, lt: Ty, rt: Ty) -> Cap<ContainsStrategy> {
        // A `char` container probed with text is its one-codepoint `str`
        // (#2541); `char_text_binop` normalizes it before `lower_contains`.
        let rt = if rt == Ty::Char && matches!(lt, Ty::Ptr | Ty::Char) {
            Ty::Ptr
        } else {
            rt
        };
        let shape = match self.cap_shape(rt) {
            Shape::Iface => Shape::Struct,
            s => s,
        };
        let has_dunder = match rt {
            Ty::Struct(sid) => {
                self.json_text_probe(lt, sid) || self.struct_has_dunder(sid, "__contains__")
            }
            _ => false,
        };
        cap::contains_cap(shape, has_dunder, true)
    }

    /// `JsonValue` probed with a `str`: the prelude adapter
    /// `__json_contains_text` wraps the key and calls `__contains__`.
    pub(super) fn json_text_probe(&self, lt: Ty, sid: u32) -> bool {
        lt == Ty::Ptr
            && self.ctx.ids.get("JsonValue") == Some(&sid)
            && self.sigs.contains_key("__json_contains_text")
    }

    /// The located half of `in` (#2641), run by the source-level `in` /
    /// `not in` lowerers before `binop`: the agreement assertion on the right
    /// operand, and a located, source-named error for a container the table
    /// rejects. Emits nothing, so the lowered code is unchanged.
    ///
    /// `rhs` is the container expression: one that lowering or the driver
    /// synthesized (`@cache`'s `$k in <wrapper>$cache.data`) reuses an
    /// unrelated source span, so neither the agreement assertion nor sema's
    /// recorded type applies to it.
    pub(super) fn cap_check_contains(&self, lt: Ty, rt: Ty, rhs: &Expr) -> Result<(), LowerError> {
        let r_span = expr_span(rhs);
        let source = !is_synthesized_operand(rhs);
        let typed_span = source.then_some(r_span);
        let cell = self.contains_cell(lt, rt);
        if source && matches!(cell, Cap::Lower(_)) {
            self.cap_check_agreement("'in'", self.cap_shape(rt), r_span);
        }
        match cell {
            Cap::Reject(r) if source => Err(self.cap_reject("'in'", "__contains__", r, rt, r_span)),
            Cap::Reject(r) => Err(err_at(r.render(&self.cap_display(rt, None)), r_span)),
            Cap::Defer => Err(err_at(
                format!(
                    "'in' on {} is not supported",
                    self.cap_display(rt, typed_span)
                ),
                r_span,
            )),
            Cap::Lower(_) => Ok(()),
        }
    }
}

/// Whether `e` is an operand the compiler synthesized rather than one the
/// programmer wrote: it is rooted at a name with a `$` in it, which no source
/// identifier can contain (`$heap_key_item` from `key=len`, `$k` and
/// `fib$cache` from `@cache`). Such an operand carries a borrowed span, so
/// sema's type at that span belongs to some other expression.
pub(super) fn is_synthesized_operand(e: &Expr) -> bool {
    match e {
        Expr::Name(n, _) => n.contains('$'),
        Expr::Attr { base, .. } | Expr::Index { base, .. } => is_synthesized_operand(base),
        Expr::Call { callee, .. } => is_synthesized_operand(callee),
        _ => false,
    }
}
