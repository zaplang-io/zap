//! Built-in `set[T]` mutation and set-algebra methods (#2480).
//!
//! Python's `set` surface beyond `add`/`reserve`: `remove`, `discard`, `pop`,
//! `clear`, `copy`, the in-place `update` family and the new-set `union` family,
//! and the `issubset`/`issuperset`/`isdisjoint` predicates. The single-member
//! primitives are runtime calls (`zap_set_discard_*`, `zap_set_remove_*`,
//! `zap_set_pop_*`, `zap_set_clear`, `zap_set_copy`); the algebra is composed
//! here from those plus `add`/`contains` over a `zap_set_items` snapshot. Every
//! intermediate set is an IR value (rooted on the shadow stack), so no runtime
//! routine holds a fresh GC object across a user `__hash__`/`__eq__` callback
//! (the struct / tuple / exception member key functions are honoured because
//! every probe goes through the same `key_fn_args` path as `add` and `in`).
//!
//! A method's `other` operand may be any iterable (Python accepts one); a set of
//! the same element kind is used as-is, anything else is first collected into a
//! temporary set of the receiver's element kind. Iterating a snapshot makes the
//! self-aliased forms (`s.difference_update(s)`, `s ^= s`-style
//! `s.symmetric_difference_update(s)`) well-defined.

use super::*;

impl<'a> FnLower<'a> {
    /// Lower `recv.<name>(args)` for the set methods added by #2480, or `None`
    /// when `name` is not one of them (the caller reports the unknown method).
    pub(super) fn lower_set_method_2480(
        &mut self,
        recv: Value,
        elem: Elem,
        name: &str,
        args: &[ast::Arg],
    ) -> Result<Option<(Value, Ty)>, LowerError> {
        if args.iter().any(|a| a.name.is_some()) {
            return Err(err(format!(
                "set.{name}() takes no keyword arguments (its arguments are positional-only)"
            )));
        }
        let unit = |s: &mut Self| Ok(Some((s.iconst(NONE_TY, 0), NONE_TY)));
        match name {
            "discard" | "remove" => {
                if args.len() != 1 {
                    return Err(err(format!("set.{name}(x) takes exactly one argument")));
                }
                let v = self.set_probe_arg(&args[0].value, elem, name)?;
                let kfns = self.key_fn_args(elem)?;
                let mut cargs = vec![recv, v];
                cargs.extend_from_slice(&kfns);
                let func = format!("zap_set_{name}_{}", elem.key_suffix());
                if name == "remove" {
                    // A missing member raises a catchable KeyError.
                    self.throwing_call(None, &func, cargs);
                } else {
                    let flag = self.new_value(Ty::I64);
                    self.key_rt_call(Some(flag), func, cargs, elem);
                }
                unit(self)
            }
            "pop" => {
                if !args.is_empty() {
                    return Err(err("set.pop() takes no arguments"));
                }
                let ety = self.elem_ty(elem);
                let d = self.new_value(ety);
                // An empty set raises a catchable KeyError.
                self.throwing_call(
                    Some(d),
                    &format!("zap_set_pop_{}", elem.val_suffix()),
                    vec![recv],
                );
                let (v, t) = self.narrow_read_elem(d, elem);
                Ok(Some((v, t)))
            }
            "clear" => {
                if !args.is_empty() {
                    return Err(err("set.clear() takes no arguments"));
                }
                self.emit(Inst::Call {
                    dest: None,
                    func: "zap_set_clear".to_string(),
                    args: vec![recv],
                });
                unit(self)
            }
            "copy" => {
                if !args.is_empty() {
                    return Err(err("set.copy() takes no arguments"));
                }
                let c = self.set_copy(recv, elem);
                Ok(Some((c, Ty::Set(elem))))
            }
            // In-place: add every member of each operand.
            "update" => {
                for a in args {
                    self.set_add_all(recv, elem, &a.value)?;
                }
                unit(self)
            }
            // A new set: the receiver's members plus each operand's.
            "union" => {
                let r = self.set_copy(recv, elem);
                for a in args {
                    self.set_add_all(r, elem, &a.value)?;
                }
                Ok(Some((r, Ty::Set(elem))))
            }
            "intersection" | "difference" => {
                let mut cur = self.set_copy(recv, elem);
                for a in args {
                    let other = self.set_operand(&a.value, elem)?;
                    cur = self.set_filter(cur, elem, other, name == "intersection")?;
                }
                Ok(Some((cur, Ty::Set(elem))))
            }
            "intersection_update" | "difference_update" => {
                for a in args {
                    let other = self.set_operand(&a.value, elem)?;
                    let keep_present = name == "intersection_update";
                    // Delete from the receiver every member the predicate drops.
                    self.set_for_each(recv, elem, |s, e| {
                        let present = s.set_contains(other, elem, e)?;
                        let drop = if keep_present {
                            s.not_i1(present)
                        } else {
                            present
                        };
                        s.if_then(drop, |s| s.set_discard_word(recv, elem, e))
                    })?;
                }
                unit(self)
            }
            "symmetric_difference" => {
                if args.len() != 1 {
                    return Err(err(
                        "set.symmetric_difference(other) takes exactly one argument",
                    ));
                }
                let other = self.set_operand(&args[0].value, elem)?;
                let r = self.set_filter(recv, elem, other, false)?;
                self.set_for_each(other, elem, |s, e| {
                    let present = s.set_contains(recv, elem, e)?;
                    let missing = s.not_i1(present);
                    s.if_then(missing, |s| s.set_add_word(r, elem, e))
                })?;
                Ok(Some((r, Ty::Set(elem))))
            }
            "symmetric_difference_update" => {
                if args.len() != 1 {
                    return Err(err(
                        "set.symmetric_difference_update(other) takes exactly one argument",
                    ));
                }
                let other = self.set_operand(&args[0].value, elem)?;
                // A snapshot of `other` (taken before the loop mutates the
                // receiver) makes `s.symmetric_difference_update(s)` empty `s`.
                self.set_for_each(other, elem, |s, e| {
                    let present = s.set_contains(recv, elem, e)?;
                    s.if_else(
                        present,
                        |s| s.set_discard_word(recv, elem, e),
                        |s| s.set_add_word(recv, elem, e),
                    )
                })?;
                unit(self)
            }
            "issubset" | "issuperset" | "isdisjoint" => {
                if args.len() != 1 {
                    return Err(err(format!("set.{name}(other) takes exactly one argument")));
                }
                let source = &args[0].value;
                let locate = |mut error: LowerError| {
                    error.span.get_or_insert(expr_span(source));
                    error
                };
                let (other, other_elem) =
                    self.set_predicate_operand(source, elem).map_err(locate)?;
                let recv_ty = self.elem_read_ty(elem);
                // Reverse widening relies on a built-in capability check or
                // a known exception subtype. User interfaces need conformance.
                let reverse_widening = self.set_predicate_key_can_widen(recv_ty, elem, other_elem)
                    && (is_boxable_hashable_primitive(recv_ty)
                        || self.exc_elem_compatible(recv_ty, other_elem));
                let (recv, elem) = if reverse_widening {
                    let (widened, _) = self
                        .collect_set(source, Some(other_elem), |s, add| {
                            s.iterate_value(recv, Ty::Set(elem), add)
                        })
                        .map_err(locate)?;
                    (widened, other_elem)
                } else {
                    (recv, elem)
                };
                let (x, xelem, y, yelem) = if name == "issubset" {
                    (recv, elem, other, other_elem)
                } else {
                    (other, other_elem, recv, elem)
                };
                let len = self.comparison_len(x, "zap_set_len");
                let v = self
                    .set_members_match(x, xelem, len, y, yelem, name != "isdisjoint")
                    .map_err(locate)?;
                Ok(Some((v, Ty::I1)))
            }
            _ => Ok(None),
        }
    }

    /// `l op r` for Python's set operators (#2487) over two already-lowered
    /// sets of the same element kind: `|` union, `&` intersection, `-`
    /// difference, `^` symmetric difference. With `in_place` (`|=` `&=` `-=`
    /// `^=`) the left set is mutated and returned, so every alias of it sees
    /// the change (CPython's `set.__ior__` family); otherwise a fresh set is
    /// returned and both operands are untouched. Every loop walks a snapshot,
    /// so the self-aliased forms (`s |= s`, `s -= s`, `s ^= s`) are
    /// well-defined.
    pub(super) fn set_binop(
        &mut self,
        op: AstBin,
        l: Value,
        r: Value,
        elem: Elem,
        in_place: bool,
    ) -> Result<Value, LowerError> {
        match (op, in_place) {
            (AstBin::BitOr, false) => {
                let out = self.set_copy(l, elem);
                self.set_for_each(r, elem, |s, e| s.set_add_word(out, elem, e))?;
                Ok(out)
            }
            (AstBin::BitOr, true) => {
                self.set_for_each(r, elem, |s, e| s.set_add_word(l, elem, e))?;
                Ok(l)
            }
            (AstBin::BitAnd | AstBin::Sub, false) => {
                self.set_filter(l, elem, r, matches!(op, AstBin::BitAnd))
            }
            (AstBin::BitAnd | AstBin::Sub, true) => {
                let keep_present = matches!(op, AstBin::BitAnd);
                self.set_for_each(l, elem, |s, e| {
                    let present = s.set_contains(r, elem, e)?;
                    let drop = if keep_present {
                        s.not_i1(present)
                    } else {
                        present
                    };
                    s.if_then(drop, |s| s.set_discard_word(l, elem, e))
                })?;
                Ok(l)
            }
            (AstBin::BitXor, false) => {
                let out = self.set_filter(l, elem, r, false)?;
                self.set_for_each(r, elem, |s, e| {
                    let present = s.set_contains(l, elem, e)?;
                    let missing = s.not_i1(present);
                    s.if_then(missing, |s| s.set_add_word(out, elem, e))
                })?;
                Ok(out)
            }
            (AstBin::BitXor, true) => {
                // `s ^= s` empties `s`: the snapshot of `r` is taken before the
                // loop mutates `l`, and each member present in `l` is dropped.
                self.set_for_each(r, elem, |s, e| {
                    let present = s.set_contains(l, elem, e)?;
                    s.if_else(
                        present,
                        |s| s.set_discard_word(l, elem, e),
                        |s| s.set_add_word(l, elem, e),
                    )
                })?;
                Ok(l)
            }
            _ => Err(err("not a set operator")),
        }
    }

    /// Lower the member argument of `discard`/`remove` to the probe word, with
    /// the same element-type check and coercion as `x in s`. A bare `None` takes
    /// the set's element type as context (`set[Optional[T]]`, #704).
    fn set_probe_arg(&mut self, e: &Expr, elem: Elem, name: &str) -> Result<Value, LowerError> {
        if matches!(e, Expr::None(_)) {
            return self.expr_coerced(e, elem.ty(), zapc_diag::ErrorCode::ZAP4021);
        }
        let (v, vt) = self.expr(e)?;
        let (v, vt) = self.lift_optional_member(v, vt, elem);
        if !self.key_member_ok(vt, elem, elem_kind(vt, &self.ctx.nested)?) {
            return Err(err_at(
                format!("set.{name}() argument has the wrong element type for this set"),
                expr_span(e),
            ));
        }
        Ok(self.coerce_probe_key(v, vt, elem))
    }

    /// A bare `T` probed against a `set[Optional[T]]` (`1 in s`, `s.discard(1)`,
    /// #2486) is wrapped in `Some` first, so it hashes and compares like the
    /// stored `Some(1)` member; any other value is returned unchanged.
    pub(super) fn lift_optional_member(&mut self, v: Value, vt: Ty, elem: Elem) -> (Value, Ty) {
        let et = elem.ty();
        if vt == et {
            return (v, vt);
        }
        let Some(opt) = optional_layout(self.ctx, et) else {
            return (v, vt);
        };
        if !self.opt_payload_source(&vt, opt.payload_ty) {
            return (v, vt);
        }
        let inner = self.coerce(v, vt, opt.payload_ty);
        (gen_opt_some(self, &opt, inner), et)
    }

    /// `zap_set_copy(s)`: a new set with the same members, typed `set[elem]`.
    fn set_copy(&mut self, s: Value, elem: Elem) -> Value {
        let c = self.new_value(Ty::Set(elem));
        self.emit(Inst::Call {
            dest: Some(c),
            func: "zap_set_copy".to_string(),
            args: vec![s],
        });
        c
    }

    /// A fresh empty `set[elem]`.
    fn set_new_typed(&mut self, elem: Elem) -> Value {
        let s = self.new_value(Ty::Set(elem));
        self.emit(Inst::Call {
            dest: Some(s),
            func: "zap_set_new".to_string(),
            args: vec![],
        });
        s
    }

    /// Add every element of the iterable `e` to set `s` (`update`/`union`).
    fn set_add_all(&mut self, s: Value, elem: Elem, e: &Expr) -> Result<(), LowerError> {
        let (v, t) = self.expr(e)?;
        if let Ty::Set(oe) = t {
            if oe == elem {
                return self.set_for_each(v, elem, |l, w| l.set_add_word(s, elem, w));
            }
        }
        let span = expr_span(e);
        self.iterate_value(v, t, |l, x, xt| {
            // A bare `T` member of a `set[Optional[T]]` operand is wrapped in
            // `Some` (#2486, #2558).
            let (x, xt) = l.lift_optional_member(x, xt, elem);
            if !l.key_member_ok(xt, elem, elem_kind(xt, &l.ctx.nested)?) {
                return Err(err_at(
                    "set operand element has the wrong type for this set",
                    span,
                ));
            }
            let x = l.coerce_key_member(x, xt, elem);
            l.set_add_word(s, elem, x)
        })
    }

    /// The operand `e` as a `set[elem]`: a set of the same element kind is used
    /// as-is; any other iterable is collected into a temporary set.
    fn set_operand(&mut self, e: &Expr, elem: Elem) -> Result<Value, LowerError> {
        let (v, t) = self.expr(e)?;
        if let Ty::Set(oe) = t {
            if oe == elem {
                return Ok(v);
            }
        }
        let tmp = self.set_new_typed(elem);
        let span = expr_span(e);
        self.iterate_value(v, t, |l, x, xt| {
            // A bare `T` member of a `set[Optional[T]]` operand is wrapped in
            // `Some` (#2486, #2558).
            let (x, xt) = l.lift_optional_member(x, xt, elem);
            if !l.key_member_ok(xt, elem, elem_kind(xt, &l.ctx.nested)?) {
                return Err(err_at(
                    "set operand element has the wrong type for this set",
                    span,
                ));
            }
            let x = l.coerce_key_member(x, xt, elem);
            l.set_add_word(tmp, elem, x)
        })?;
        Ok(tmp)
    }

    /// Preserve numeric key kinds so their probes can check for exact matches.
    fn set_predicate_key_can_widen(&self, ty: Ty, from: Elem, to: Elem) -> bool {
        from != to
            && (self.conforms_to_iface_elem(ty, to, from) || self.exc_elem_compatible(ty, to))
    }

    /// Collect a non-set iterable and widen its keys to the receiver's type
    /// when possible. The caller handles widening in the opposite direction.
    fn set_predicate_operand(
        &mut self,
        source: &Expr,
        elem: Elem,
    ) -> Result<(Value, Elem), LowerError> {
        let (value, ty) = self.expr(source)?;
        if let Ty::Set(other) = ty {
            if !self.set_predicate_key_can_widen(self.elem_read_ty(other), other, elem) {
                return Ok((value, other));
            }
        }
        // An unconstrained empty iterable needs a key-type hint only if
        // comparison against its fallback kind would reject a structured key.
        let declared = (matches!(elem, Elem::Struct(_) | Elem::VarTuple(_))
            && self.untyped_set_iterable(source))
        .then_some(elem);
        let (set, ty) = self.collect_set(source, declared, |s, add| {
            s.iterate_value(value, ty, |s, item, actual_ty| {
                let actual = elem_kind(actual_ty, &s.ctx.nested)?;
                if s.set_predicate_key_can_widen(actual_ty, actual, elem) {
                    let target = s.elem_read_ty(elem);
                    let item = s.coerce(item, actual_ty, target);
                    add(s, item, target)
                } else {
                    add(s, item, actual_ty)
                }
            })
        })?;
        let Ty::Set(elem) = ty else { unreachable!() };
        Ok((set, elem))
    }

    /// A new set of the members of `src` that are (`keep_present`) or are not
    /// in `other` — `intersection` / `difference`.
    fn set_filter(
        &mut self,
        src: Value,
        elem: Elem,
        other: Value,
        keep_present: bool,
    ) -> Result<Value, LowerError> {
        let r = self.set_new_typed(elem);
        self.set_for_each(src, elem, |s, e| {
            let present = s.set_contains(other, elem, e)?;
            let keep = if keep_present {
                present
            } else {
                s.not_i1(present)
            };
            s.if_then(keep, |s| s.set_add_word(r, elem, e))
        })?;
        Ok(r)
    }

    /// Run `body` on every member word of set `s`, over a `zap_set_items`
    /// snapshot taken before the loop (so `body` may mutate `s`). Each member
    /// word is passed exactly as stored (already boxed), ready for
    /// `add`/`contains`/`discard` on another set of the same element kind.
    fn set_for_each(
        &mut self,
        s: Value,
        elem: Elem,
        mut body: impl FnMut(&mut Self, Value) -> Result<(), LowerError>,
    ) -> Result<(), LowerError> {
        let items = self.new_value(Ty::List(elem));
        self.emit(Inst::Call {
            dest: Some(items),
            func: "zap_set_items".to_string(),
            args: vec![s],
        });
        let n = self.new_value(Ty::I64);
        self.emit(Inst::Call {
            dest: Some(n),
            func: "zap_list_len".to_string(),
            args: vec![items],
        });
        let idx = self.alloca(Ty::I64);
        let zero = self.iconst(Ty::I64, 0);
        self.store(idx, zero);
        let cond_bb = self.new_block();
        let body_bb = self.new_block();
        let end_bb = self.new_block();
        self.set_term(Term::Br(cond_bb));

        self.position(cond_bb);
        let cur = self.load(idx, Ty::I64);
        let in_range = self.new_value(Ty::I1);
        self.emit(Inst::ICmp {
            dest: in_range,
            pred: CmpPred::Lt,
            lhs: cur,
            rhs: n,
        });
        self.set_term(Term::BrIf {
            cond: in_range,
            then_bb: body_bb,
            else_bb: end_bb,
        });

        self.position(body_bb);
        let i = self.load(idx, Ty::I64);
        let ety = self.elem_ty(elem);
        let e = self.new_value(ety);
        self.emit(Inst::Call {
            dest: Some(e),
            func: format!("zap_list_get_{}", elem.val_suffix()),
            args: vec![items, i],
        });
        body(self, e)?;
        let cur2 = self.load(idx, Ty::I64);
        let one = self.iconst(Ty::I64, 1);
        let next = self.new_value(Ty::I64);
        self.emit(Inst::Bin {
            dest: next,
            op: BinOp::Add,
            lhs: cur2,
            rhs: one,
        });
        self.store(idx, next);
        self.set_term(Term::Br(cond_bb));

        self.position(end_bb);
        Ok(())
    }

    /// `e ∈ s` as an `i1`, for a stored member word `e`.
    pub(super) fn set_contains(
        &mut self,
        s: Value,
        elem: Elem,
        e: Value,
    ) -> Result<Value, LowerError> {
        let kfns = self.key_fn_args(elem)?;
        let word = self.new_value(Ty::I64);
        let mut cargs = vec![s, e];
        cargs.extend_from_slice(&kfns);
        self.key_rt_call(
            Some(word),
            format!("zap_set_contains_{}", elem.key_suffix()),
            cargs,
            elem,
        );
        let zero = self.iconst(Ty::I64, 0);
        let d = self.new_value(Ty::I1);
        self.emit(Inst::ICmp {
            dest: d,
            pred: CmpPred::Ne,
            lhs: word,
            rhs: zero,
        });
        Ok(d)
    }

    /// Add a stored member word `e` to set `s`.
    fn set_add_word(&mut self, s: Value, elem: Elem, e: Value) -> Result<(), LowerError> {
        let kfns = self.key_fn_args(elem)?;
        let mut cargs = vec![s, e];
        cargs.extend_from_slice(&kfns);
        self.key_rt_call(
            None,
            format!("zap_set_add_{}", elem.key_suffix()),
            cargs,
            elem,
        );
        Ok(())
    }

    /// Discard a stored member word `e` from set `s`.
    fn set_discard_word(&mut self, s: Value, elem: Elem, e: Value) -> Result<(), LowerError> {
        let kfns = self.key_fn_args(elem)?;
        let mut cargs = vec![s, e];
        cargs.extend_from_slice(&kfns);
        let flag = self.new_value(Ty::I64);
        self.key_rt_call(
            Some(flag),
            format!("zap_set_discard_{}", elem.key_suffix()),
            cargs,
            elem,
        );
        Ok(())
    }

    fn not_i1(&mut self, v: Value) -> Value {
        let d = self.new_value(Ty::I1);
        self.emit(Inst::Un {
            dest: d,
            op: UnOp::Not,
            val: v,
        });
        d
    }

    /// `if cond: then` — leaves the builder at the join block.
    fn if_then(
        &mut self,
        cond: Value,
        then: impl FnOnce(&mut Self) -> Result<(), LowerError>,
    ) -> Result<(), LowerError> {
        let then_bb = self.new_block();
        let join_bb = self.new_block();
        self.set_term(Term::BrIf {
            cond,
            then_bb,
            else_bb: join_bb,
        });
        self.position(then_bb);
        then(self)?;
        self.set_term(Term::Br(join_bb));
        self.position(join_bb);
        Ok(())
    }

    /// `if cond: then else: els` — leaves the builder at the join block.
    fn if_else(
        &mut self,
        cond: Value,
        then: impl FnOnce(&mut Self) -> Result<(), LowerError>,
        els: impl FnOnce(&mut Self) -> Result<(), LowerError>,
    ) -> Result<(), LowerError> {
        let then_bb = self.new_block();
        let else_bb = self.new_block();
        let join_bb = self.new_block();
        self.set_term(Term::BrIf {
            cond,
            then_bb,
            else_bb,
        });
        self.position(then_bb);
        then(self)?;
        self.set_term(Term::Br(join_bb));
        self.position(else_bb);
        els(self)?;
        self.set_term(Term::Br(join_bb));
        self.position(join_bb);
        Ok(())
    }
}
