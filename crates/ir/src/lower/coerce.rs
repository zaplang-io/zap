//! Coercions / numeric helpers.
//!
//! Value coercion between types (`coerce`), the `as_f64` float widening helper,
//! numeric `convert`, and `truthy` (value → `i1`). Extracted verbatim from
//! `lower.rs` (#1127); `use super::*` re-exposes the parent scope.

use super::*;

impl<'a> FnLower<'a> {
    pub(super) fn coerce(&mut self, v: Value, from: Ty, to: Ty) -> Value {
        if from == to {
            return v;
        }
        // Exception values (#2070): a subclass value used as a base-class value
        // is the same object; an exception value where a `str` is expected
        // stands for its message (compatibility with message-only handlers).
        if self.exc_view_class(from).is_some() {
            if to == Ty::Ptr {
                return self.exc_message(v);
            }
            if self.exc_view_class(to).is_some() {
                return self.retype_ptr(v, to);
            }
        }
        if to == Ty::Bigint {
            let d = self.new_value(Ty::Bigint);
            if from.int_width().is_some() {
                if from.is_unsigned() {
                    // Zero-extend an unsigned source to `u64` and build from the
                    // unsigned magnitude (#2283): routing a `uint64`/`usize` (or
                    // any `uintN`) above INT64_MAX through the signed
                    // `from_i64`/`I64` coerce reinterpreted its bits as a
                    // negative `int64`, so `bigint(uint64 max)` became `-1`. The
                    // `U64` coerce zero-extends (narrower unsigned widths too),
                    // and `from_u64` keeps the true value.
                    let arg = self.coerce(v, from, Ty::U64);
                    self.emit(Inst::Call {
                        dest: Some(d),
                        func: "zap_bigint_from_u64".to_string(),
                        args: vec![arg],
                    });
                } else {
                    let arg = self.coerce(v, from, Ty::I64);
                    self.emit(Inst::Call {
                        dest: Some(d),
                        func: "zap_bigint_from_i64".to_string(),
                        args: vec![arg],
                    });
                }
            } else if from.is_float() {
                let arg = self.as_f64(v, from);
                self.throwing_call(Some(d), "zap_bigint_from_f64", vec![arg]);
            } else {
                return v;
            }
            return d;
        }
        if from == Ty::Bigint && to == Ty::Complex {
            let real = self.coerce(v, from, Ty::F64);
            let d = self.new_value(Ty::Complex);
            self.emit(Inst::Call {
                dest: Some(d),
                func: "zap_complex_from_f64".to_string(),
                args: vec![real],
            });
            return d;
        }
        if from == Ty::Bigint && to.is_float() {
            // Raises OverflowError beyond the binary64 range (#2503).
            let f64v = self.new_value(Ty::F64);
            self.throwing_call(Some(f64v), "zap_bigint_to_f64", vec![v]);
            return if to == Ty::F64 {
                f64v
            } else {
                self.coerce(f64v, Ty::F64, to)
            };
        }
        if to == Ty::Complex && (from.int_width().is_some() || from.is_float()) {
            let real = self.as_f64(v, from);
            let d = self.new_value(Ty::Complex);
            self.emit(Inst::Call {
                dest: Some(d),
                func: "zap_complex_from_f64".to_string(),
                args: vec![real],
            });
            return d;
        }
        // Concrete struct -> interface value: build the `{data, itable}` fat
        // pointer (D-0016, design/0006 §2.4). A reference struct is used directly
        // as `data` (shared heap identity). A `value struct` is **boxed** first
        // (I#75 Part 1, D-0051): copied to a fresh heap instance so `data` holds a
        // stable, GC-traced pointer to a copy that is independent of the source
        // (whose storage may be a stack slot under the register/sret ABI, or an
        // lvalue that must not alias). interface -> interface and `None` ->
        // interface are documented follow-ups.
        if let Ty::Struct(to_sid) = to {
            if let Some(iid) = self.ctx.iid_of_fat_sid(to_sid) {
                // A built-in capability interface target (#2300): a bare hashable
                // primitive (int widths / `bool` / `char` / `str` / `bytes` /
                // float) conformer boxes into the uniform `$hashbox` (so its
                // hashed-key identity mirrors #2179 — `1`/`1.0`/`True` collapse by
                // numeric value). A struct / tuple / tier-1 enum conformer is NOT
                // boxed for a capability target in this PR: its `__hash__`/`__eq__`
                // are not exposed as interface-dispatchable itable methods (a
                // tracked follow-up), so sema rejects such a key
                // (`is_boxable_primitive_key`) and the arms below never fire for it.
                let target_is_capability =
                    is_capability_iface_name(&self.ctx.interfaces[iid as usize].name);
                if let Ty::Struct(from_sid) = from {
                    // A struct conformer boxes into a USER interface's itable
                    // (its real `__hash__`/`__eq__`/methods). A *capability*
                    // interface target (#2300) is NOT handled here: a struct key
                    // in a `set[Hashable]` / `dict[Hashable, _]` needs its derived
                    // dunders exposed as itable methods, which is a tracked
                    // follow-up — sema rejects it (`is_boxable_primitive_key`), so
                    // this guard only keeps lowering from ever emitting an
                    // `IfaceMake` codegen cannot resolve.
                    if self.ctx.iid_of_fat_sid(from_sid).is_none() && !target_is_capability {
                        let dest = if self.ctx.is_value_struct(from_sid) {
                            let data = self.copy_value_struct(v, from_sid);
                            let dest = self.new_value(to);
                            self.emit(Inst::IfaceMake {
                                dest,
                                data,
                                iid,
                                concrete_sid: from_sid,
                            });
                            dest
                        } else {
                            self.iface_make_nullable(v, from_sid, iid, to)
                        };
                        // Synthesize and record the concrete type's Display
                        // renderer (#707, D-0124) so codegen can place it in the
                        // renderer slot of this `(concrete, iid)` itable — letting
                        // `print`/`str`/f-string on the resulting interface value
                        // dynamically dispatch to the concrete type's renderer
                        // (`Circle(r=2.0)`, a tier-3 enum's structural form, …).
                        // Synthesis is memoized, so repeated coercions of the same
                        // concrete type are free. A renderer that cannot be built
                        // (an unrenderable field type — not reachable for the field
                        // types D-0124 supports) simply records nothing, leaving a
                        // null renderer slot rather than failing construction, so an
                        // interface used only for method dispatch is never regressed.
                        if !self.ctx.iface_renderers.borrow().contains_key(&from_sid) {
                            // One renderer slot per itable (#707): keep the
                            // str-preferred renderer so `print`/`str` of an
                            // interface value is unchanged. `repr()` of a bare
                            // interface value therefore uses the concrete type's
                            // str-preferred renderer for a dual-dunder type — a
                            // narrow, documented #707 follow-up (a second repr
                            // slot), not Iterator/#1384-blocking.
                            if let Ok(sym) = self.struct_repr_fn(from_sid, false) {
                                self.ctx.iface_renderers.borrow_mut().insert(from_sid, sym);
                            }
                        }
                        return dest;
                    }
                } else if let (Ty::Enum(eid), false) = (from, target_is_capability) {
                    // Tier-1 (unboxed-integer) enum -> interface value (#731,
                    // D-0016). A tier-1 enum has no pointer identity, so box its
                    // scalar tag into a fresh heap cell `{Enum}$box = { $tag:i64 }`
                    // and use that pointer as the fat pointer's `data`. Each
                    // widening boxes afresh — so the box's `is`-identity is unique
                    // per conversion, NOT shared across widenings of the same tag
                    // (documented under the D-0016 extension); use `==` for value
                    // equality. The box is an immutable, pointer-free leaf: GC
                    // traces it trivially and rooting is transitive through the fat
                    // pointer (as for value-struct boxing, I#75). Dispatch goes
                    // through the itable's per-method thunks `{Enum}$box__m`.
                    let ename = self
                        .ctx
                        .enums
                        .values()
                        .find(|e| !e.is_sum && e.enum_id == eid)
                        .map(|e| e.enum_name.clone());
                    if let Some((name, box_sid)) = ename.and_then(|name| {
                        let &box_sid = self.ctx.ids.get(&format!("{name}$box"))?;
                        Some((name, box_sid))
                    }) {
                        // The table holds box thunks, which call the enum's
                        // own methods on the unboxed tag.
                        self.ctx.require_interface_methods(&name, iid);
                        let boxv = self.new_value(Ty::Struct(box_sid));
                        self.emit(Inst::StructNew {
                            dest: boxv,
                            sid: box_sid,
                        });
                        self.emit(Inst::FieldSet {
                            base: boxv,
                            sid: box_sid,
                            idx: 0,
                            val: v,
                        });
                        let dest = self.new_value(to);
                        self.emit(Inst::IfaceMake {
                            dest,
                            data: boxv,
                            iid,
                            concrete_sid: box_sid,
                        });
                        // #707 renderer slot: a per-box renderer that reloads the
                        // tag and renders the enum member (`Color.Green`), so
                        // `print`/`str`/f-string on the interface value works.
                        if !self.ctx.iface_renderers.borrow().contains_key(&box_sid) {
                            if let Ok(sym) = self.tier1_box_repr_fn(box_sid, eid) {
                                self.ctx.iface_renderers.borrow_mut().insert(box_sid, sym);
                            }
                        }
                        return dest;
                    }
                }
                // A bare hashable **primitive** -> a capability interface value
                // (#2300): box it into the uniform `$hashbox` and build the fat
                // pointer, mirroring the tier-1-enum box above. This is how a
                // heterogeneous `set[Hashable]` / `dict[Hashable, _]` holds
                // scalars (`{1, "a", 3.0}`): each primitive presents as a
                // `Hashable` fat pointer whose `$hashbox` itable routes
                // `__hash__`/`__eq__` to the numeric/byte-wise primitives. Only
                // for a capability target (sema admits a scalar conformer only for
                // `Hashable`/`Equatable`/`Comparable`); a `str`/`bytes` key uses
                // the `$p` slot, every other primitive the numeric `$iword`/
                // `$fword` pair (so `1`/`1.0`/`True` collapse to one key).
                if let Some(hb) = self.ctx.hashbox_sid {
                    if target_is_capability && is_boxable_hashable_primitive(from) {
                        let boxv = self.new_value(Ty::Struct(hb));
                        self.emit(Inst::StructNew {
                            dest: boxv,
                            sid: hb,
                        });
                        let (tag, fill) = hashbox_fill(from);
                        let tagv = self.iconst(Ty::I64, tag);
                        self.emit(Inst::FieldSet {
                            base: boxv,
                            sid: hb,
                            idx: HASHBOX_FLD_TAG,
                            val: tagv,
                        });
                        match fill {
                            HashBoxFill::Int => {
                                // Exact bits in `$iword`, the `double` image in
                                // `$fword` — so numeric hash/eq route uniformly
                                // through `$fword` while an integer-exact eq uses
                                // `$iword`.
                                let iw = self.coerce(v, from, Ty::I64);
                                let fw = self.coerce(v, from, Ty::F64);
                                self.emit(Inst::FieldSet {
                                    base: boxv,
                                    sid: hb,
                                    idx: HASHBOX_FLD_IWORD,
                                    val: iw,
                                });
                                self.emit(Inst::FieldSet {
                                    base: boxv,
                                    sid: hb,
                                    idx: HASHBOX_FLD_FWORD,
                                    val: fw,
                                });
                            }
                            HashBoxFill::Float => {
                                let fw = self.coerce(v, from, Ty::F64);
                                self.emit(Inst::FieldSet {
                                    base: boxv,
                                    sid: hb,
                                    idx: HASHBOX_FLD_FWORD,
                                    val: fw,
                                });
                            }
                            HashBoxFill::Ptr => {
                                self.emit(Inst::FieldSet {
                                    base: boxv,
                                    sid: hb,
                                    idx: HASHBOX_FLD_P,
                                    val: v,
                                });
                            }
                        }
                        let dest = self.new_value(to);
                        self.emit(Inst::IfaceMake {
                            dest,
                            data: boxv,
                            iid,
                            concrete_sid: hb,
                        });
                        return dest;
                    }
                }
                // Not a concrete-struct source we can box — leave unchanged; sema
                // has already rejected a non-conforming or unsupported source.
                return v;
            }
        }
        if let (Some(fw), Some(tw)) = (from.int_width(), to.int_width()) {
            if fw == tw {
                return v;
            }
            let d = self.new_value(to);
            // Widen by zero-extension when the *source* is unsigned (#552) or is
            // `bool` (an unsigned 0/1, #1344 — sign-extending the i1 `True` would
            // give -1, not +1, which inverted `bool` ordering comparisons, e.g.
            // `False < True` promoted to `0 < -1`), by sign-extension otherwise;
            // narrowing is a plain truncation for both. (Implicit widening
            // otherwise only ever pairs same-sign types — sema's `assignable`
            // forbids a sign crossing — so the source's sign is the right key.)
            let kind = if tw > fw {
                if from.is_unsigned() || from == Ty::I1 {
                    CastKind::ZExt
                } else {
                    CastKind::SExt
                }
            } else {
                CastKind::Trunc
            };
            self.emit(Inst::Cast {
                dest: d,
                kind,
                val: v,
            });
            return d;
        }
        if from.int_width().is_some() && to.is_float() {
            let d = self.new_value(to);
            // `uitofp` for an unsigned source so a `uint64` above `INT64_MAX`
            // converts to the right magnitude (reached by `/` on unsigned
            // operands, which promotes to `f64`); `sitofp` otherwise (#552).
            // `bool` (`i1`) is an unsigned 0/1: it must widen to `0.0`/`1.0`, so
            // it uses `uitofp` too — a signed i1 `True` would `sitofp` to `-1.0`
            // (the `math.copysign(2.0, True)` bug, #1770).
            let kind = if from.is_unsigned() || from == Ty::I1 {
                CastKind::UIToFP
            } else {
                CastKind::SIToFP
            };
            self.emit(Inst::Cast {
                dest: d,
                kind,
                val: v,
            });
            return d;
        }
        if from.is_float() && to.is_float() {
            let d = self.new_value(to);
            let kind = if to == Ty::F64 {
                CastKind::FPExt
            } else {
                CastKind::FPTrunc
            };
            self.emit(Inst::Cast {
                dest: d,
                kind,
                val: v,
            });
            return d;
        }
        // Nothing above converted the value, so it passes through unchanged. If
        // that changes what its bits mean — a scalar into a pointer slot or the
        // reverse, or a float read as an integer — record it (#2467): the
        // enclosing statement reports it rather than miscompile.
        let float_int = (from.is_float() && to.int_width().is_some())
            || (from.int_width().is_some() && to.is_float());
        if (float_int || self.representation_mismatch(from, to))
            && from != Ty::Void
            && to != Ty::Void
            && self.repr_violation.is_none()
        {
            self.repr_violation = Some((from, to, self.last_expr_span));
        }
        v
    }

    /// Widen a numeric value to `f64` (int -> sitofp, f32 -> fpext, f64 -> self).
    pub(super) fn as_f64(&mut self, v: Value, t: Ty) -> Value {
        self.coerce(v, t, Ty::F64)
    }

    /// An explicit numeric conversion to `to` (the `int32(x)` / `float64(x)`
    /// form, D-0020). Unlike [`coerce`], which only widens, this also narrows
    /// and converts float -> int (a user wrote the cast, so data loss is their
    /// intent). Non-numeric operands pass through unchanged.
    pub(super) fn convert(&mut self, v: Value, from: Ty, to: Ty) -> Value {
        if from == to {
            return v;
        }
        if from == Ty::Bigint && to.int_width().is_some() {
            // bigint -> an UNSIGNED target (#2283): take the low-64-bit value for
            // a bigint in [0, 2^64) (raising OverflowError for a negative bigint
            // or one >= 2^64), then modular-truncate down to a narrower unsigned
            // width. `uint64(bigint)` is now reachable above INT64_MAX, and
            // `uintN(bigint)` matches the fixed-width `uintN(uint64)` reinterpret
            // (#552). The signed path below (`int64(bigint)`) is unchanged.
            if to.is_unsigned() {
                let u64v = self.new_value(Ty::U64);
                self.throwing_call(Some(u64v), "zap_bigint_to_u64", vec![v]);
                return self.coerce(u64v, Ty::U64, to);
            }
            if to == Ty::I32 {
                let i32v = self.new_value(Ty::I32);
                self.throwing_call(Some(i32v), "zap_bigint_to_i32", vec![v]);
                return i32v;
            }
            let i64v = self.new_value(Ty::I64);
            self.throwing_call(Some(i64v), "zap_bigint_to_i64", vec![v]);
            return self.coerce(i64v, Ty::I64, to);
        }
        if from == Ty::Bigint && to.is_float() {
            return self.coerce(v, from, to);
        }
        let kind = match (from, to) {
            (f, t) if f.int_width().is_some() && t.int_width().is_some() => {
                if f.int_width() == t.int_width() {
                    // Same physical width, possibly a sign reinterpret
                    // (`int64(u)` / `uint64(i)`): the bit pattern is unchanged,
                    // so no cast instruction is needed — the dest type already
                    // carries the new signedness (#552). This is how an
                    // out-of-range round-trip wraps (`int64(uint64 > INT64_MAX)`
                    // is negative), matching a C reinterpret cast.
                    return v;
                }
                // Widen by zero-extension from an unsigned source (`uint64(small_u)`),
                // by sign-extension from a signed source; narrowing truncates
                // for both (C cast / modular-wrap semantics, #552).
                if t.int_width().unwrap() > f.int_width().unwrap() {
                    if f.is_unsigned() {
                        CastKind::ZExt
                    } else {
                        CastKind::SExt
                    }
                } else {
                    CastKind::Trunc
                }
            }
            (f, t) if f.int_width().is_some() && t.is_float() => {
                if f.is_unsigned() {
                    CastKind::UIToFP
                } else {
                    CastKind::SIToFP
                }
            }
            // Float -> int: `fptoui` into an unsigned target, `fptosi` into a
            // signed one (#552). Out-of-range float -> int is C-undefined; Zap
            // documents it as implementation-defined saturation/wrap.
            (f, t) if f.is_float() && t.is_unsigned() => CastKind::FPToUI,
            (f, t) if f.is_float() && t.int_width().is_some() => CastKind::FPToSI,
            (f, t) if f.is_float() && t.is_float() => {
                if t == Ty::F64 {
                    CastKind::FPExt
                } else {
                    CastKind::FPTrunc
                }
            }
            _ => return v,
        };
        let d = self.new_value(to);
        self.emit(Inst::Cast {
            dest: d,
            kind,
            val: v,
        });
        d
    }

    pub(super) fn truthy(&mut self, v: Value, t: Ty) -> Value {
        if t == Ty::I1 {
            return v;
        }
        // The truth value of a (possibly multi-element) array is ambiguous
        // (#510, D-0175) — exactly NumPy's rule. This covers `if a:`, `a and b`,
        // `not a`, and chained comparison `lo < a < hi` (which desugars through
        // `and`). Raise a catchable `ValueError`; the result value is unused.
        if matches!(t, Ty::Array(..)) {
            self.throwing_call(None, "zap_array_truth_ambiguous", vec![]);
            return self.iconst(Ty::I1, 0);
        }
        if t == Ty::Complex || t == Ty::Bigint {
            let raw = self.new_value(Ty::I64);
            self.emit(Inst::Call {
                dest: Some(raw),
                func: if t == Ty::Complex {
                    "zap_complex_truthy".to_string()
                } else {
                    "zap_bigint_truthy".to_string()
                },
                args: vec![v],
            });
            let zero = self.iconst(Ty::I64, 0);
            let d = self.new_value(Ty::I1);
            self.emit(Inst::ICmp {
                dest: d,
                pred: CmpPred::Ne,
                lhs: raw,
                rhs: zero,
            });
            return d;
        }
        // A fixed tuple's truth value is `len(t) > 0` (#2172) — Python's rule for
        // a sequence — and its arity is statically known, so this is a compile-
        // time constant (`()` is falsy, every non-empty tuple truthy). Recognized
        // before the generic struct `__bool__` path, which a tuple does not
        // define and whose `ctx.names[sid]` lookup would panic on a tuple sid.
        if let Ty::Struct(sid) = t {
            if let Some(fields) = self.plain_tuple_fields(sid) {
                return self.iconst(Ty::I1, i64::from(!fields.is_empty()));
            }
        }
        // An exception value (#2070) is always truthy (Python: an exception
        // object defines neither `__bool__` nor `__len__`).
        if self.exc_view_class(t).is_some() {
            return self.iconst(Ty::I1, 1);
        }
        // Truthiness prefers __bool__, then compares a declared __len__ to zero.
        if let Ty::Struct(sid) = t {
            if let Some(name) = self.ctx.names.get(sid as usize) {
                let bool_fn = format!("{name}____bool__");
                if self
                    .sigs
                    .get(&bool_fn)
                    .is_some_and(|(params, ret)| params.as_slice() == [t] && *ret == Ty::I1)
                {
                    let result = self.new_value(Ty::I1);
                    self.throwing_call(Some(result), &bool_fn, vec![v]);
                    return result;
                }
                let len_fn = format!("{name}____len__");
                if let Some((_, ty)) = self
                    .sigs
                    .get(&len_fn)
                    .filter(|(params, ret)| params.as_slice() == [t] && ret.int_width().is_some())
                {
                    let ty = *ty;
                    let len = self.new_value(ty);
                    self.throwing_call(Some(len), &len_fn, vec![v]);
                    return self.truthy(len, ty);
                }
            }
            return self.iconst(Ty::I1, 1);
        }
        if matches!(t, Ty::Match | Ty::Py) {
            // Reference types are truthy when non-null. Codegen's `ICmp` only
            // compares integers, so go through the runtime (`zap_ptr_nonnull`
            // returns 0/1) and compare that i64 against zero. For a match
            // object, null means "no match" (D-0010). A Python handle is a
            // non-null wrapper, so it is effectively always truthy here; real
            // Python truthiness (`PyObject_IsTrue`) is a documented follow-up.
            let nn = self.new_value(Ty::I64);
            self.emit(Inst::Call {
                dest: Some(nn),
                func: "zap_ptr_nonnull".to_string(),
                args: vec![v],
            });
            let z = self.iconst(Ty::I64, 0);
            let d = self.new_value(Ty::I1);
            self.emit(Inst::ICmp {
                dest: d,
                pred: CmpPred::Ne,
                lhs: nn,
                rhs: z,
            });
            return d;
        }
        // Strings/bytes and built-in containers (list/dict/set/heap/array) follow
        // Python / D-0022 truthiness: empty is falsy, non-empty truthy. They are
        // heap pointers, so the integer `ICmp` fallthrough below would feed a
        // `PointerValue` where codegen expects an `IntValue` and crash (#382), and
        // the old `zap_ptr_nonnull` path made every non-null `str` truthy so `""`
        // was wrongly truthy (#385). Route through the length runtime and compare
        // the element/byte count to zero instead. `str` and `bytes` share the
        // `ZapStr {len, data}` layout, so both use `zap_str_len`.
        let len_fn = match t {
            Ty::Ptr | Ty::Bytes => Some("zap_str_len"),
            // A `bytearray` is truthy when non-empty (#1385).
            Ty::ByteArray => Some("zap_bytearray_len"),
            Ty::List(_) => Some("zap_list_len"),
            Ty::Dict(..) => Some("zap_dict_len"),
            Ty::Set(_) => Some("zap_set_len"),
            Ty::Heap(_) => Some("zap_heap_len"),
            Ty::Deque(_) => Some("zap_deque_len"),
            Ty::OSet(_) => Some("zap_oset_len"),
            Ty::Array(..) => Some("zap_array_len"),
            _ => None,
        };
        if let Some(len_fn) = len_fn {
            let len = self.new_value(Ty::I64);
            self.emit(Inst::Call {
                dest: Some(len),
                func: len_fn.to_string(),
                args: vec![v],
            });
            let z = self.iconst(Ty::I64, 0);
            let d = self.new_value(Ty::I1);
            self.emit(Inst::ICmp {
                dest: d,
                pred: CmpPred::Ne,
                lhs: len,
                rhs: z,
            });
            return d;
        }
        if t.is_float() {
            let z = self.fconst(t, 0.0);
            let d = self.new_value(Ty::I1);
            self.emit(Inst::FCmp {
                dest: d,
                pred: CmpPred::Ne,
                lhs: v,
                rhs: z,
            });
            d
        } else {
            let z = self.iconst(t, 0);
            let d = self.new_value(Ty::I1);
            self.emit(Inst::ICmp {
                dest: d,
                pred: CmpPred::Ne,
                lhs: v,
                rhs: z,
            });
            d
        }
    }

    /// Is `sid` a plain nullable heap reference struct, whose `None` is the null
    /// pointer (D-0014)? Excludes value structs (never null), a monomorphized
    /// `Optional` (its `None` is its own value), and a tier-3 sum enum (a unit
    /// variant is physically a null pointer but is a real value, not `None`).
    pub(super) fn is_nullable_ref_struct(&self, sid: u32) -> bool {
        let name = &self.ctx.names[sid as usize];
        !self.ctx.is_value_struct(sid)
            && name != "Optional"
            && !name.starts_with("Optional$")
            && !self.ctx.enums.values().any(|e| e.sid == Some(sid))
            && self.ctx.iid_of_fat_sid(sid).is_none()
    }

    /// Widen a reference-struct conformer `data` to interface `iid` (#2562).
    /// `None` is `None` at every reference type (D-0014), so a null `data`
    /// widens to the null interface value (`r is None` holds and a method call
    /// raises `NullReferenceError`) rather than to a non-null pair whose `data`
    /// word is null. A conformer this block just built is never null and widens
    /// directly; a tier-3 enum (whose unit variant is a null-pointer value) and
    /// a value struct (never null) also widen directly.
    pub(super) fn iface_make_nullable(
        &mut self,
        data: Value,
        from_sid: u32,
        iid: u32,
        to: Ty,
    ) -> Value {
        if !self.is_nullable_ref_struct(from_sid) || self.is_fresh_heap_struct(data) {
            let dest = self.new_value(to);
            self.emit(Inst::IfaceMake {
                dest,
                data,
                iid,
                concrete_sid: from_sid,
            });
            return dest;
        }
        let slot = self.alloca(to);
        let null = self.new_value(to);
        self.emit(Inst::NullConst { dest: null });
        self.store(slot, null);
        let is_null = self.new_value(Ty::I1);
        self.emit(Inst::IsNull {
            dest: is_null,
            val: data,
        });
        let make = self.new_block();
        let done = self.new_block();
        self.set_term(Term::BrIf {
            cond: is_null,
            then_bb: done,
            else_bb: make,
        });
        self.position(make);
        let dest = self.new_value(to);
        self.emit(Inst::IfaceMake {
            dest,
            data,
            iid,
            concrete_sid: from_sid,
        });
        self.store(slot, dest);
        self.set_term(Term::Br(done));
        self.position(done);
        self.load(slot, to)
    }
}
