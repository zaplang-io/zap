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
use zapc_sema_types::cap::{
    self, Cap, ContainsStrategy, IndexDelStrategy, IndexGetStrategy, IndexPos, IndexSetStrategy,
    IndexShape, IterStrategy, LenStrategy, Shape, SliceBoundPos, SliceForm, SliceGetStrategy,
    SliceDelStrategy, SliceSetStrategy,
};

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
        // Sema's `Unknown` (an earlier error, or a builtin `except X as e`
        // binding) names nothing: fall back to lowering's own name.
        if let Some(t) = span
            .and_then(|s| self.ctx.types.type_at(s))
            .filter(|t| !matches!(t, zapc_sema_types::Ty::Unknown))
        {
            return t.display();
        }
        if let Some(class) = self.exc_view_class(vt) {
            return class;
        }
        if let Some(opt) = optional_layout(self.ctx, vt) {
            return format!("Optional[{}]", self.cap_display(opt.payload_ty, None));
        }
        if let Some(fields) = match vt {
            Ty::Struct(sid) => self.plain_tuple_fields(sid),
            _ => None,
        } {
            let names: Vec<String> = fields.iter().map(|f| self.cap_display(*f, None)).collect();
            return format!("tuple ({})", names.join(", "));
        }
        match vt {
            // A view's layout is an unnamed tuple-like record.
            Ty::Struct(sid) if self.is_strview_sid(sid) => "strview".to_string(),
            Ty::Struct(sid) if self.is_bytesview_sid(sid) => "bytesview".to_string(),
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
            other => self.render_ty(&other),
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

/// Which subscript row a lowering site reads (#2642), or which slice row
/// (#2643).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SubscriptRow {
    Load,
    Store,
    Del,
    /// `c[lo:hi:step]`.
    SliceLoad,
    /// `c[lo:hi:step] = ys`.
    SliceStore,
    /// `del c[lo:hi:step]` (#2683).
    SliceDel,
}

impl SubscriptRow {
    fn dunder(self) -> &'static str {
        match self {
            SubscriptRow::Load | SubscriptRow::SliceLoad => "__getitem__",
            SubscriptRow::Store | SubscriptRow::SliceStore => "__setitem__",
            SubscriptRow::Del | SubscriptRow::SliceDel => "__delitem__",
        }
    }

    fn construct(self) -> &'static str {
        match self {
            SubscriptRow::Load => "subscript",
            SubscriptRow::Store => "subscript assignment",
            SubscriptRow::Del => "del",
            SubscriptRow::SliceLoad => "slice",
            SubscriptRow::SliceStore => "slice assignment",
            SubscriptRow::SliceDel => "slice deletion",
        }
    }

    /// The message for a container the table defers (an interface, a dynamic
    /// value): lowering has no strategy for it. Kept verbatim from the
    /// fallbacks the table replaced.
    fn unsupported(self) -> &'static str {
        match self {
            SubscriptRow::Load => "indexing is only supported on str, list, dict, and array values",
            SubscriptRow::Store => {
                "indexed assignment is only supported on list, dict, and array values"
            }
            SubscriptRow::Del => {
                "del is only supported on dict and list subscripts (`del d[k]` / `del xs[i]`)"
            }
            SubscriptRow::SliceLoad => {
                "slicing is only supported on str, bytes, bytearray, list, and array values"
            }
            SubscriptRow::SliceStore => {
                "a sliced assignment target `xs[lo:hi] = ys` is only supported on a list \
                 or a bytearray"
            }
            SubscriptRow::SliceDel => {
                "del of a slice `del xs[lo:hi]` is only supported on a list or a bytearray"
            }
        }
    }
}

impl<'a> FnLower<'a> {
    // --- subscript load / store / del (CAP-2, #2642) ------------------------

    /// The subscript shape of a container of ZIR type `bty`: its capability
    /// shape, except that an anonymous record registered as a tuple layout
    /// that is not a source tuple (a generator-expression iterator record)
    /// keeps its constant-field access, as before the table. The flag says
    /// whether that override applied (such a record is never written in the
    /// source, so it skips the agreement assertion).
    fn subscript_shape(&self, bty: Ty) -> (Shape, bool) {
        let shape = self.cap_shape(bty);
        if let (Shape::Struct, Ty::Struct(sid)) = (shape, bty) {
            if self.ctx.tuples.borrow().fields(sid).is_some() {
                return (Shape::Tuple, true);
            }
        }
        (shape, false)
    }

    /// Whether a struct-backed container answers `row`'s dunder. `JsonValue`
    /// read with a `str` key goes through the prelude adapter
    /// `__json_index_key`.
    fn subscript_has_dunder(&self, bty: Ty, row: SubscriptRow) -> bool {
        let Ty::Struct(sid) = bty else {
            return false;
        };
        self.struct_has_dunder(sid, row.dunder())
            || (row == SubscriptRow::Load
                && self.ctx.ids.get("JsonValue") == Some(&sid)
                && self.sigs.contains_key("__json_index_key"))
    }

    /// The located half of a subscript cell: the agreement assertion for a
    /// `Lower` cell, and a located, source-named error for a `Reject` or a
    /// `Defer` cell. `base` is the container expression.
    fn subscript_choose<S>(
        &self,
        row: SubscriptRow,
        cell: Cap<S>,
        shape: Shape,
        record: bool,
        bty: Ty,
        base: &Expr,
    ) -> Result<S, LowerError> {
        let b_span = expr_span(base);
        let source = !is_synthesized_operand(base);
        match cell {
            Cap::Lower(s) => {
                if source && !record {
                    self.cap_check_agreement(row.construct(), shape, b_span);
                }
                Ok(s)
            }
            Cap::Reject(r) if source => {
                Err(self.cap_reject(row.construct(), row.dunder(), r, bty, b_span))
            }
            Cap::Reject(r) => Err(err_at(r.render(&self.cap_display(bty, None)), b_span)),
            Cap::Defer => Err(err(row.unsupported())),
        }
    }

    /// `c[i]`: the load row on the container, after `c` is evaluated.
    pub(super) fn index_get_strategy(
        &self,
        bty: Ty,
        base: &Expr,
    ) -> Result<IndexGetStrategy, LowerError> {
        let (shape, record) = self.subscript_shape(bty);
        let has = self.subscript_has_dunder(bty, SubscriptRow::Load);
        let cell = cap::index_get_container_cap(shape, has);
        self.subscript_choose(SubscriptRow::Load, cell, shape, record, bty, base)
    }

    /// `c[i] = v`: the store row on the container, after `c` is evaluated.
    pub(super) fn index_set_strategy(
        &self,
        bty: Ty,
        base: &Expr,
    ) -> Result<IndexSetStrategy, LowerError> {
        let (shape, record) = self.subscript_shape(bty);
        let has = self.subscript_has_dunder(bty, SubscriptRow::Store);
        let cell = cap::index_set_container_cap(shape, has);
        self.subscript_choose(SubscriptRow::Store, cell, shape, record, bty, base)
    }

    /// `del c[i]`: the `del` row on the container, after `c` is evaluated.
    pub(super) fn index_del_strategy(
        &self,
        bty: Ty,
        base: &Expr,
    ) -> Result<IndexDelStrategy, LowerError> {
        let (shape, record) = self.subscript_shape(bty);
        let has = self.subscript_has_dunder(bty, SubscriptRow::Del);
        let cell = cap::index_del_container_cap(shape, has);
        self.subscript_choose(SubscriptRow::Del, cell, shape, record, bty, base)
    }

    /// `c[lo:hi:step]`: the slice-load row on the container (#2643), after
    /// `c` is evaluated and before any bound is.
    pub(super) fn slice_get_strategy(
        &self,
        bty: Ty,
        base: &Expr,
        form: SliceForm,
    ) -> Result<SliceGetStrategy, LowerError> {
        let (shape, record) = self.subscript_shape(bty);
        let cell = cap::slice_get_container_cap(shape, form);
        self.subscript_choose(SubscriptRow::SliceLoad, cell, shape, record, bty, base)
    }

    /// `c[lo:hi:step] = ys`: the slice-store row on the container (#2643).
    pub(super) fn slice_set_strategy(
        &self,
        bty: Ty,
        base: &Expr,
        form: SliceForm,
    ) -> Result<SliceSetStrategy, LowerError> {
        let (shape, record) = self.subscript_shape(bty);
        let cell = cap::slice_set_container_cap(shape, form);
        self.subscript_choose(SubscriptRow::SliceStore, cell, shape, record, bty, base)
    }

    /// `del c[lo:hi:step]`: the slice-`del` row on the container (#2683).
    pub(super) fn slice_del_strategy(
        &self,
        bty: Ty,
        base: &Expr,
        form: SliceForm,
    ) -> Result<SliceDelStrategy, LowerError> {
        let (shape, record) = self.subscript_shape(bty);
        let cell = cap::slice_del_container_cap(shape, form);
        self.subscript_choose(SubscriptRow::SliceDel, cell, shape, record, bty, base)
    }

    /// The bound rule of a slice cell (#2643), run on an evaluated bound of
    /// ZIR type `it` before it is converted: a rejection is located at the
    /// bound and named by its source type. Sema rejects the same bound, so
    /// reaching a rejection with a decided sema type is a backstop. Every
    /// slice strategy takes integer bounds ([`SliceBoundPos::Integer`]; a
    /// fixed tuple's constant bounds are checked where they are folded).
    /// Emits nothing.
    pub(super) fn cap_check_slice_bound(
        &self,
        row: SubscriptRow,
        it: Ty,
        bound: &Expr,
    ) -> Result<(), LowerError> {
        let shape = self.lower_index_shape(it, bound);
        match cap::slice_bound_cap(SliceBoundPos::Integer, shape) {
            None => Ok(()),
            Some(r) => Err(self.cap_operand_reject(row, r, it, bound)),
        }
    }

    /// The index shape of an evaluated index of ZIR type `it`. A tier-1 enum
    /// is its unboxed integer; `py` is decided at run time.
    fn lower_index_shape(&self, it: Ty, index: &Expr) -> IndexShape {
        if matches!(index, Expr::Tuple(..) | Expr::SliceSpec { .. }) {
            return IndexShape::Axes;
        }
        match it {
            Ty::I1
            | Ty::I8
            | Ty::I16
            | Ty::I32
            | Ty::I64
            | Ty::U8
            | Ty::U16
            | Ty::U32
            | Ty::U64
            | Ty::Enum(_) => IndexShape::Int,
            Ty::Array(..) => IndexShape::Array,
            Ty::Py => IndexShape::Dynamic,
            _ => IndexShape::Other,
        }
    }

    /// The index-operand rule of a subscript cell (#2642), run on the
    /// evaluated index of ZIR type `it` before it is converted: a rejection
    /// is located at the index and named by its source type. Sema rejects the
    /// same index, so reaching a rejection with a decided sema type is a
    /// backstop. Emits nothing.
    pub(super) fn cap_check_index(
        &self,
        row: SubscriptRow,
        pos: IndexPos,
        it: Ty,
        index: &Expr,
    ) -> Result<(), LowerError> {
        let Some(r) = cap::index_operand_cap(pos, self.lower_index_shape(it, index)) else {
            return Ok(());
        };
        Err(self.cap_operand_reject(row, r, it, index))
    }

    /// The located error for an index or slice-bound operand the table
    /// rejects: a backstop when sema decided the operand's type.
    fn cap_operand_reject(
        &self,
        row: SubscriptRow,
        r: cap::Reject,
        it: Ty,
        index: &Expr,
    ) -> LowerError {
        let span = expr_span(index);
        let e = err_at(r.render(&self.cap_display(it, Some(span))), span);
        let decided = !is_synthesized_operand(index)
            && self.ctx.types.type_at(span).is_some_and(|t| {
                !matches!(
                    t,
                    zapc_sema_types::Ty::Unknown
                        | zapc_sema_types::Ty::Py
                        | zapc_sema_types::Ty::Any
                ) && !matches!(t, zapc_sema_types::Ty::Named(n, _) if !self.ctx.ids.contains_key(n)
                    && !self.ctx.enums.contains_key(n))
            });
        if decided {
            backstop(row.construct(), e)
        } else {
            e
        }
    }
}

/// The slice form of a slice whose step is `step` (#2643), decided exactly as
/// sema decides it: absent, the literal `None` or the constant `1` is a unit
/// window.
pub(super) fn lower_slice_form(step: Option<&Expr>) -> SliceForm {
    match step {
        None => SliceForm::Unit,
        Some(e) if is_none_bound(e) || const_int_value(e) == Some(1) => SliceForm::Unit,
        Some(_) => SliceForm::Stepped,
    }
}

/// Whether a written slice bound is the literal `None`, which Python treats
/// as an omitted bound (`s[None:2]` is `s[:2]`, #2661).
pub(super) fn is_none_bound(e: &Expr) -> bool {
    matches!(e, Expr::None(_))
}

impl<'a> FnLower<'a> {
    // --- iteration (CAP-4, #2644) -----------------------------------------

    /// Whether a struct-backed value takes part in the iteration protocol
    /// (D-0048): it defines `__iter__`, or `__next__` itself (a user
    /// iterator, a generator), or it is a generator-expression state record
    /// (#596, whose `__next__` lives in the side table).
    fn iter_protocol(&self, vt: Ty) -> bool {
        let Ty::Struct(sid) = vt else {
            return false;
        };
        self.ctx.genexpr_iters.borrow().contains_key(&sid)
            || self.struct_has_dunder(sid, "__iter__")
            || self.struct_has_dunder(sid, "__next__")
    }

    /// Whether `vt` is a generator function's state struct (`$gen:<name>`).
    fn is_generator_state(&self, vt: Ty) -> bool {
        matches!(vt, Ty::Struct(sid) if self.ctx.names.get(sid as usize)
            .is_some_and(|n| n.starts_with("$gen:")))
    }

    /// The iteration row of the capability table for an iterable of ZIR type
    /// `vt`: statement `for`, comprehensions and generator expressions, and
    /// every builtin that consumes an iterable read it. Emits nothing.
    ///
    /// `iter` is the iterable expression as written, when there is one: it
    /// locates a rejection and drives the debug agreement assertion. Without
    /// it (a value a builtin lowering already evaluated) a rejection is an
    /// unlocated error, as before the table.
    ///
    /// `agree` is false for an iterable whose span a compiler-built wrapper
    /// shares (sema recorded the wrapper's type there): the agreement
    /// assertion is skipped, the rejection stays located.
    pub(super) fn iter_strategy(
        &self,
        vt: Ty,
        iter: Option<&Expr>,
        agree: bool,
    ) -> Result<IterStrategy, LowerError> {
        let shape = self.cap_shape(vt);
        let cell = cap::iter_cap(shape, self.iter_protocol(vt));
        let source = iter.filter(|e| !is_synthesized_operand(e));
        match cell {
            Cap::Lower(s) => {
                if let Some(e) = source.filter(|_| agree) {
                    self.cap_check_agreement("iteration", shape, expr_span(e));
                }
                Ok(s)
            }
            // A generator's state struct (`$gen:<name>`) always defines
            // `__next__` once its body lowers: one without it is the cascade of
            // an earlier lowering error in that body, not a cell sema admitted.
            Cap::Reject(r) if self.is_generator_state(vt) => Err(match iter {
                Some(e) => err_at(r.render(&self.cap_display(vt, None)), expr_span(e)),
                None => err(r.render(&self.cap_display(vt, None))),
            }),
            Cap::Reject(r) => match source {
                Some(e) => Err(self.cap_reject("iteration", "__iter__", r, vt, expr_span(e))),
                None => Err(err(r.render(&self.cap_display(vt, None)))),
            },
            Cap::Defer => {
                let msg = if shape == Shape::Array {
                    cap::ITER_ARRAY_UNDECIDED.to_string()
                } else {
                    format!(
                        "iterating a value of type {} is not supported",
                        self.cap_display(vt, source.map(expr_span))
                    )
                };
                Err(match iter {
                    Some(e) => err_at(msg, expr_span(e)),
                    None => err(msg),
                })
            }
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
