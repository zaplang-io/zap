//! Binary-operator lowering.
//!
//! The core `binop` method (the int/float/str/bytes/overload paths, the single
//! largest method in lowering), user-struct operator-dunder dispatch
//! (`struct_binop`, forward on the left / reflected on the right, #1180),
//! `is None` / `is not None` (`lower_is_none`, #611), and the small literal
//! predicates `binop` uses for division/shift safety. Extracted verbatim from
//! `lower.rs` (#1135); `use super::*` re-exposes the parent scope (including the
//! `struct_has_dunder` helper, which stays in `lower.rs`).

use super::*;

/// The CPython value "kind" of an operand, for cross-type `==` / `!=` (#2179).
///
/// Two operands whose kinds differ can never be equal, so `==` folds to a
/// constant `false` (and `!=` to `true`) rather than erroring or comparing
/// mismatched representations. Every numeric type (`int` family, `bool`,
/// `char`, tier-1 `enum`, `float`, `bigint`, `complex`) shares one kind so the
/// existing by-value numeric path handles `1 == 1.0` / `1 == True`. `bytes` and
/// `bytearray` share a kind (they compare by content, as in CPython). Types
/// with no CPython value-equality meaning here — a user struct (D-0047 dunder
/// dispatch owns it), a borrowed `strview`/`bytesview`, a `heap` (#1328: no
/// value equality), a Python handle, a function value, and the other opaque
/// references — have *no* kind (`None`), so the pair is left for the existing
/// dispatch (a dunder, or a deliberate located error) instead of being folded.
#[derive(Clone, Copy, PartialEq, Eq)]
enum EqKind {
    Numeric,
    Str,
    Bytes,
    List,
    Dict,
    Set,
    OSet,
    Deque,
    VarTuple,
    Tuple,
}

/// A `char` and a `str` (in either order): the pair #2541 compares by value.
fn is_text_pair(a: Ty, b: Ty) -> bool {
    matches!((a, b), (Ty::Char, Ty::Ptr) | (Ty::Ptr, Ty::Char))
}

impl<'a> FnLower<'a> {
    /// The [`EqKind`] of a lowered operand type, or `None` when the type has no
    /// CPython value-equality kind here (a user struct, a borrowed view, a heap,
    /// or an opaque reference) and so must keep its existing dispatch.
    fn eq_kind(&self, t: &Ty) -> Option<EqKind> {
        match t {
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
            | Ty::Complex => Some(EqKind::Numeric),
            // `str` lowers to `Ptr` at this tier (as in the concat/compare paths).
            Ty::Ptr => Some(EqKind::Str),
            // `bytes` and `bytearray` compare by content with each other (CPython
            // `b"a" == bytearray(b"a")` is `True`), so they share one kind.
            Ty::Bytes | Ty::ByteArray => Some(EqKind::Bytes),
            Ty::List(_) => Some(EqKind::List),
            Ty::Dict(..) => Some(EqKind::Dict),
            Ty::Set(_) => Some(EqKind::Set),
            Ty::OSet(_) => Some(EqKind::OSet),
            Ty::Deque(_) => Some(EqKind::Deque),
            Ty::VarTuple(_) => Some(EqKind::VarTuple),
            // A fixed heterogeneous tuple is a struct layout; an `Optional`, a
            // user struct, and a borrowed `strview`/`bytesview` are also
            // `Ty::Struct`, so only genuine tuple layouts get the `Tuple` kind.
            // A view is itself backed by a tuple layout (`{buf, offset, len}`),
            // so it must be excluded explicitly — it has its own equality arm
            // (`view == str`/`bytes`/`view`, #1082) and so takes no kind here.
            // The caller handles `Optional` before this, and a user struct
            // intentionally has no kind so its `__eq__` still runs.
            Ty::Struct(sid)
                if self.ctx.tuples.borrow().is_tuple(*sid) && !self.is_any_view_sid(*sid) =>
            {
                Some(EqKind::Tuple)
            }
            _ => None,
        }
    }

    /// Two DIFFERENT types of one container or tuple kind (`set[char]` and
    /// `set[str]`, two tuple layouts, ...): their `==` compares by value, never
    /// by reinterpreting one as the other (#2559). Numbers, `str` and `bytes`
    /// are not containers: their cross-type `==` already has its own arms.
    fn same_container_kind(&self, a: &Ty, b: &Ty) -> bool {
        a != b
            && match (self.eq_kind(a), self.eq_kind(b)) {
                (Some(x), Some(y)) => {
                    x == y && !matches!(x, EqKind::Numeric | EqKind::Str | EqKind::Bytes)
                }
                _ => false,
            }
    }

    /// `opt == v` where `v` (type `vt`) is a container of the payload's kind
    /// but not the payload type (#2559): `False` when `opt` is `None`, else
    /// the payload compared with `v` through the ordinary `==`.
    fn optional_eq_value(
        &mut self,
        opt: &OptionalLayout,
        o: Value,
        v: Value,
        vt: Ty,
    ) -> Result<Value, LowerError> {
        let none = gen_opt_is_none(self, opt, o);
        let slot = self.alloca(Ty::I1);
        let none_bb = self.new_block();
        let some_bb = self.new_block();
        let end_bb = self.new_block();
        self.set_term(Term::BrIf {
            cond: none,
            then_bb: none_bb,
            else_bb: some_bb,
        });
        self.position(none_bb);
        let f = self.new_value(Ty::I1);
        self.emit(Inst::BConst {
            dest: f,
            val: false,
        });
        self.store(slot, f);
        self.set_term(Term::Br(end_bb));
        self.position(some_bb);
        let p = gen_opt_payload(self, opt, o);
        let (pe, _) = self.binop(AstBin::Eq, p, opt.payload_ty, v, vt)?;
        self.store(slot, pe);
        self.set_term(Term::Br(end_bb));
        self.position(end_bb);
        Ok(self.load(slot, Ty::I1))
    }

    /// `!bit` for `!=`, `bit` for `==`.
    pub(super) fn negate_for_ne(&mut self, op: AstBin, bit: Value) -> (Value, Ty) {
        if matches!(op, AstBin::Ne) {
            let d = self.new_value(Ty::I1);
            self.emit(Inst::Un {
                dest: d,
                op: UnOp::Not,
                val: bit,
            });
            (d, Ty::I1)
        } else {
            (bit, Ty::I1)
        }
    }

    /// A bare `str` / `char` operand brought to an `Optional`'s `char` / `str`
    /// payload type by value (#2541), or `None` when `vt` is not the other
    /// text type.
    fn text_to_payload(&mut self, payload: Ty, v: Value, vt: Ty) -> Option<(Value, Ty)> {
        match (payload, vt) {
            (Ty::Char, Ty::Ptr) => Some((self.text_as_char(v), Ty::Char)),
            (Ty::Ptr, Ty::Char) => Some((self.char_as_str(v), Ty::Ptr)),
            _ => None,
        }
    }

    /// The text of `v` when it is a string literal (`Inst::StrConst`) defined in
    /// the function being lowered, for the #2541 literal fast path.
    fn strconst_text(&self, v: Value) -> Option<String> {
        self.func
            .blocks
            .iter()
            .flat_map(|b| &b.insts)
            .find_map(|i| match i {
                Inst::StrConst { dest, bytes } if *dest == v => {
                    String::from_utf8(bytes.clone()).ok()
                }
                _ => None,
            })
    }

    /// A tuple probe whose layout differs from a hashed collection's tuple key
    /// only in `char`/`str` fields, rebuilt by value in the key's layout so it
    /// hashes like the stored keys (#2559). Any other probe is returned as is.
    fn rekey_text_probe(
        &mut self,
        v: Value,
        vt: Ty,
        want: Elem,
    ) -> Result<(Value, Ty), LowerError> {
        if let (Ty::Struct(_), Elem::Struct(to)) = (vt, want) {
            let from = elem_kind(vt, &self.ctx.nested)?;
            if from != want && self.text_rekeyable(from, want) {
                return Ok((self.rekey_text(v, vt, Ty::Struct(to)), Ty::Struct(to)));
            }
        }
        Ok((v, vt))
    }

    /// `str(c)`: the one-codepoint string a `char` renders to.
    pub(super) fn char_as_str(&mut self, c: Value) -> Value {
        let d = self.new_value(Ty::Ptr);
        self.emit(Inst::Call {
            dest: Some(d),
            func: "zap_char_to_str".to_string(),
            args: vec![c],
        });
        d
    }

    /// The `char` a `str` holds when it is exactly one codepoint, else a value
    /// no `char` equals (#2541). A string literal folds at compile time; any
    /// other string narrows with the non-allocating `zap_str_as_char`.
    pub(super) fn text_as_char(&mut self, s: Value) -> Value {
        if let Some(text) = self.strconst_text(s) {
            let mut it = text.chars();
            let cp = match (it.next(), it.next()) {
                (Some(ch), None) => ch as i64,
                _ => -1,
            };
            return self.iconst(Ty::Char, cp);
        }
        let d = self.new_value(Ty::Char);
        self.emit(Inst::Call {
            dest: Some(d),
            func: "zap_str_as_char".to_string(),
            args: vec![s],
        });
        d
    }

    /// `char` vs `str` comparison and membership with Python value semantics
    /// (#2541, decisions/lang/2541-char-str-value-comparison.md). A `char` is
    /// the one-codepoint `str` it renders to:
    ///
    /// * `==` / `!=` narrow the `str` to a `char` (a literal folds to its
    ///   codepoint, or to a constant when it is not one codepoint) and compare
    ///   codepoints — no allocation;
    /// * `< <= > >=` against a one-codepoint literal compare codepoints (the
    ///   same order as the codepoint-lexicographic `str` order, D-0025);
    ///   otherwise the `char` is widened to a `str` and the strings compared;
    /// * `in`: a `char` in a `str` (or a `str` in a `char`) is a substring test;
    ///   a `char` probing a `str`-element container is widened to a `str`, and a
    ///   `str` probing a `char`-element container is narrowed to a `char`, so
    ///   lists, tuples, sets, dicts, deques, heaps and osets all compare by value.
    ///
    /// Returns `Ok(None)` for any other operand pair. A `char` against an integer
    /// is untouched: it stays a C-style codepoint comparison (the #2541
    /// decision).
    fn char_text_binop(
        &mut self,
        op: AstBin,
        l: Value,
        lt: Ty,
        r: Value,
        rt: Ty,
    ) -> Result<Option<(Value, Ty)>, LowerError> {
        use AstBin::*;
        match op {
            Eq | Ne | Lt | Le | Gt | Ge => {
                let (c, s, char_left) = match (lt, rt) {
                    (Ty::Char, Ty::Ptr) => (l, r, true),
                    (Ty::Ptr, Ty::Char) => (r, l, false),
                    _ => return Ok(None),
                };
                let one_cp = self.strconst_text(s).map(|t| t.chars().count() == 1);
                if matches!(op, Eq | Ne) {
                    if one_cp == Some(false) {
                        return Ok(Some(self.const_eq_result(op)));
                    }
                } else if one_cp != Some(true) {
                    let cs = self.char_as_str(c);
                    let (a, b) = if char_left { (cs, s) } else { (s, cs) };
                    return self.binop(op, a, Ty::Ptr, b, Ty::Ptr).map(Some);
                }
                let n = self.text_as_char(s);
                let (a, b) = if char_left { (c, n) } else { (n, c) };
                self.binop(op, a, Ty::Char, b, Ty::Char).map(Some)
            }
            In => {
                let elem_is = |t: &Ty, want: Elem| match t {
                    Ty::List(e)
                    | Ty::Set(e)
                    | Ty::OSet(e)
                    | Ty::Deque(e)
                    | Ty::Heap(e)
                    | Ty::VarTuple(e)
                    | Ty::Dict(e, _) => *e == want,
                    _ => false,
                };
                match lt {
                    Ty::Char if rt == Ty::Char => self.binop(Eq, l, lt, r, rt).map(Some),
                    Ty::Char if rt == Ty::Ptr || elem_is(&rt, Elem::Ptr) => {
                        let s = self.char_as_str(l);
                        self.binop(In, s, Ty::Ptr, r, rt).map(Some)
                    }
                    Ty::Ptr if rt == Ty::Char => {
                        let s = self.char_as_str(r);
                        self.binop(In, l, lt, s, Ty::Ptr).map(Some)
                    }
                    Ty::Ptr if elem_is(&rt, Elem::Char) => {
                        let n = self.text_as_char(l);
                        self.binop(In, n, Ty::Char, r, rt).map(Some)
                    }
                    _ => Ok(None),
                }
            }
            _ => Ok(None),
        }
    }

    /// Emit the constant result of a provably-unequal cross-type `==` / `!=`:
    /// `false` for `==`, `true` for `!=` (#2179). CPython never raises for such a
    /// pair, and the two operands' kinds guarantee inequality.
    pub(super) fn const_eq_result(&mut self, op: AstBin) -> (Value, Ty) {
        let d = self.new_value(Ty::I1);
        self.emit(Inst::BConst {
            dest: d,
            val: matches!(op, AstBin::Ne),
        });
        (d, Ty::I1)
    }

    /// Two differently-typed `Optional` values (`Optional[int] == Optional[str]`):
    /// equal iff **both** are `None` — no `Some` of one payload kind can equal a
    /// `Some` of the other, and neither can equal the counterpart's `None`
    /// (#2179). Only the empty-variant bits are read, so the mismatched payloads
    /// are never compared.
    fn optional_both_none_eq(
        &mut self,
        op: AstBin,
        lopt: &OptionalLayout,
        l: Value,
        ropt: &OptionalLayout,
        r: Value,
    ) -> (Value, Ty) {
        let l_none = gen_opt_is_none(self, lopt, l);
        let r_none = gen_opt_is_none(self, ropt, r);
        let both = self.new_value(Ty::I1);
        self.emit(Inst::Bin {
            dest: both,
            op: BinOp::And,
            lhs: l_none,
            rhs: r_none,
        });
        if matches!(op, AstBin::Ne) {
            let d = self.new_value(Ty::I1);
            self.emit(Inst::Un {
                dest: d,
                op: UnOp::Not,
                val: both,
            });
            (d, Ty::I1)
        } else {
            (both, Ty::I1)
        }
    }

    /// Cross-type `==` / `!=` dispatch (#2179), CPython-matching and total over
    /// the value/reference kinds: numbers, `str`, `bytes`/`bytearray`, `list`,
    /// `dict`, `set`, `oset`, `deque`, tuples, and `Optional[T]` of any of these.
    ///
    /// Returns `Ok(Some(..))` when it resolves the comparison (a constant for a
    /// provably-unequal pair, or an `Optional` payload comparison), and
    /// `Ok(None)` when the pair should fall through to the existing structural /
    /// numeric / dunder arms (a same-kind pair, or a pair where a user struct's
    /// operator overload must decide). A literal `None` operand is intercepted
    /// before `binop`, so neither operand is a bare `None` here.
    fn try_cross_type_eq(
        &mut self,
        op: AstBin,
        l: Value,
        lt: Ty,
        r: Value,
        rt: Ty,
    ) -> Result<Option<(Value, Ty)>, LowerError> {
        let lopt = optional_layout(self.ctx, lt);
        let ropt = optional_layout(self.ctx, rt);
        match (lopt, ropt) {
            (Some(lo), Some(ro)) => {
                if lo.sid == ro.sid {
                    // Same `Optional[T]`: the existing structural path (#1368).
                    Ok(Some(self.optional_binop(op, &lo, l, r, rt)?))
                } else if is_text_pair(lo.payload_ty, ro.payload_ty)
                    || self.same_container_kind(&lo.payload_ty, &ro.payload_ty)
                {
                    // `Optional[char] == Optional[str]` (#2541), and two
                    // `Optional`s of the same container kind with different
                    // element types (`Optional[set[char]] == Optional[set[str]]`,
                    // #2559): both `None`, or both `Some` with payloads equal
                    // by value.
                    let bit = self.optional_eq_pair(&lo, l, &ro, r)?;
                    Ok(Some(self.negate_for_ne(op, bit)))
                } else {
                    // `Optional[T] == Optional[U]`, `T != U`: equal iff both None.
                    Ok(Some(self.optional_both_none_eq(op, &lo, l, &ro, r)))
                }
            }
            (Some(lo), None) => {
                // `Optional[T] == X` where `X` is a non-`Optional`, non-`None`
                // value. `X` can equal the `Optional` only when it matches the
                // payload kind (then compare the payload; a `None` receiver is
                // unequal). A different value kind is never equal; a non-value
                // kind (a user struct) is left to the existing dispatch.
                // `Optional[char] == str` / `Optional[str] == char` (#2541):
                // bring the bare operand to the payload type by value first.
                if let Some((rv, rty)) = self.text_to_payload(lo.payload_ty, r, rt) {
                    return Ok(Some(self.optional_binop(op, &lo, l, rv, rty)?));
                }
                // A container of another element type (`Optional[tuple[char,
                // int64]] == tuple[str, int64]`, #2559) is not the payload type,
                // so it must not be coerced (reinterpreted) to it: compare the
                // payload with it by value instead.
                if self.same_container_kind(&lo.payload_ty, &rt) {
                    let bit = self.optional_eq_value(&lo, l, r, rt)?;
                    return Ok(Some(self.negate_for_ne(op, bit)));
                }
                match (self.eq_kind(&lo.payload_ty), self.eq_kind(&rt)) {
                    (Some(pk), Some(rk)) if pk == rk => {
                        Ok(Some(self.optional_binop(op, &lo, l, r, rt)?))
                    }
                    (Some(_), Some(_)) => Ok(Some(self.const_eq_result(op))),
                    _ => Ok(None),
                }
            }
            (None, Some(ro)) => {
                // Symmetric to the above; route with the `Optional` as receiver
                // (`==` / `!=` are symmetric).
                if let Some((lv, lty)) = self.text_to_payload(ro.payload_ty, l, lt) {
                    return Ok(Some(self.optional_binop(op, &ro, r, lv, lty)?));
                }
                if self.same_container_kind(&ro.payload_ty, &lt) {
                    let bit = self.optional_eq_value(&ro, r, l, lt)?;
                    return Ok(Some(self.negate_for_ne(op, bit)));
                }
                match (self.eq_kind(&ro.payload_ty), self.eq_kind(&lt)) {
                    (Some(pk), Some(lk)) if pk == lk => {
                        Ok(Some(self.optional_binop(op, &ro, r, l, lt)?))
                    }
                    (Some(_), Some(_)) => Ok(Some(self.const_eq_result(op))),
                    _ => Ok(None),
                }
            }
            (None, None) => match (self.eq_kind(&lt), self.eq_kind(&rt)) {
                (Some(lk), Some(rk)) if lk != rk => Ok(Some(self.const_eq_result(op))),
                _ => Ok(None),
            },
        }
    }

    /// Desugar a binary operator whose left operand is a user struct to the
    /// matching dunder (D-0047). Equality/relational operators derive from
    /// `__eq__` / `__cmp__`; `and`/`or` use truthiness; the rest call their
    /// arithmetic/bitwise dunder directly and take its return type.
    /// The backing name when `sid` is an OrderedDict / defaultdict / ChainMap
    /// instance, whose `==` is expanded on demand (#1753).
    fn lazy_eq_mapping(&self, sid: u32) -> Option<&'static str> {
        let base = self.ctx.names.get(sid as usize)?.split_once('$')?.0;
        ["DefaultDict", "OrderedMap", "ChainMap"]
            .into_iter()
            .find(|name| *name == base)
    }

    /// Whether struct `sid` defines the rich comparison `dunder` and its
    /// parameter takes an `other` of type `other` (#1753).
    fn rich_order_accepts(&self, sid: u32, dunder: &str, other: Ty) -> bool {
        self.ctx
            .names
            .get(sid as usize)
            .and_then(|name| self.sigs.get(&format!("{name}__{dunder}")))
            .is_some_and(|(params, _)| {
                params
                    .get(1)
                    .is_some_and(|&param| self.specialized_arg_compatible(other, param))
            })
    }

    pub(super) fn struct_binop(
        &mut self,
        op: AstBin,
        sid: u32,
        l: Value,
        r: Value,
        rt: Ty,
    ) -> Result<(Value, Ty), LowerError> {
        use AstBin::*;
        let lt = Ty::Struct(sid);
        // `Optional[T]` defines `==`/`!=` (structural) and ordering (a total
        // order with `None` before every `Some`) directly, not via a
        // `__eq__`/`__cmp__` dunder (#1368). Intercept before the dunder dispatch
        // below, which would otherwise bail with "does not define '__eq__'".
        if matches!(op, Eq | Ne | Lt | Le | Gt | Ge) {
            if let Some(opt) = optional_layout(self.ctx, lt) {
                return self.optional_binop(op, &opt, l, r, rt);
            }
        }
        match op {
            Eq | Ne if rt == lt && self.lazy_eq_mapping(sid).is_some() => {
                // OrderedDict / defaultdict / ChainMap equality (#1753), expanded
                // only here where `==` is used: an OrderedDict compares its
                // ordered `items()` (order-sensitive, like CPython between two
                // OrderedDicts); the others compare their entries as plain dicts.
                let (lv, rv, ty) = if self.lazy_eq_mapping(sid) == Some("OrderedMap") {
                    let (lv, ty) = self.call_dunder(sid, "items", vec![(l, lt)])?;
                    let (rv, _) = self.call_dunder(sid, "items", vec![(r, rt)])?;
                    (lv, rv, ty)
                } else {
                    let (lv, ty) = self.call_dunder(sid, "_mapping", vec![(l, lt)])?;
                    let (rv, _) = self.call_dunder(sid, "_mapping", vec![(r, rt)])?;
                    (lv, rv, ty)
                };
                self.binop(op, lv, ty, rv, ty)
            }
            Eq | Ne => {
                // Left `__eq__` by name wins; else reflected `__req__` on the
                // right (`a == b` -> `b.__req__(a)`, symmetric), #1198.
                let rsid = if let Ty::Struct(s) = &rt {
                    Some(*s)
                } else {
                    None
                };
                let use_reflected = !self.struct_has_dunder(sid, "__eq__")
                    && rsid.is_some_and(|s| self.struct_has_dunder(s, "__req__"));
                let (bit, _) = if use_reflected {
                    self.call_dunder(rsid.unwrap(), "__req__", vec![(r, rt), (l, lt)])?
                } else {
                    self.call_dunder(sid, "__eq__", vec![(l, lt), (r, rt)])?
                };
                if matches!(op, Ne) {
                    let d = self.new_value(Ty::I1);
                    self.emit(Inst::Un {
                        dest: d,
                        op: UnOp::Not,
                        val: bit,
                    });
                    Ok((d, Ty::I1))
                } else {
                    Ok((bit, Ty::I1))
                }
            }
            Lt | Le | Gt | Ge => {
                let rich_order = match op {
                    Lt => "__lt__",
                    Le => "__le__",
                    Gt => "__gt__",
                    Ge => "__ge__",
                    _ => unreachable!(),
                };
                // A rich comparison wins over `__cmp__` when one applies to these
                // operand types: the left's own method first, else CPython's
                // reflection onto the right's mirror (`a > b` -> `b.__lt__(a)`),
                // #1753. Both mirror sema's `forward_accepts` choice.
                if self.rich_order_accepts(sid, rich_order, rt) {
                    return self.call_dunder(sid, rich_order, vec![(l, lt), (r, rt)]);
                }
                let mirror = match op {
                    Lt => "__gt__",
                    Le => "__ge__",
                    Gt => "__lt__",
                    _ => "__le__",
                };
                if let Ty::Struct(rsid) = rt {
                    if self.rich_order_accepts(rsid, mirror, lt) {
                        return self.call_dunder(rsid, mirror, vec![(r, rt), (l, lt)]);
                    }
                }
                // `a < b` -> `a.__cmp__(b) < 0`. Left `__cmp__` by name wins; else
                // reflected `__rcmp__` on the right (`b.__rcmp__(a)`, which returns
                // the sign of `a <=> b`, so the derivation is identical), #1198.
                let rsid = if let Ty::Struct(s) = &rt {
                    Some(*s)
                } else {
                    None
                };
                let use_reflected = !self.struct_has_dunder(sid, "__cmp__")
                    && rsid.is_some_and(|s| self.struct_has_dunder(s, "__rcmp__"));
                let (cmp, _) = if use_reflected {
                    self.call_dunder(rsid.unwrap(), "__rcmp__", vec![(r, rt), (l, lt)])?
                } else {
                    self.call_dunder(sid, "__cmp__", vec![(l, lt), (r, rt)])?
                };
                let pred = match op {
                    Lt => CmpPred::Lt,
                    Le => CmpPred::Le,
                    Gt => CmpPred::Gt,
                    Ge => CmpPred::Ge,
                    _ => unreachable!(),
                };
                let zero = self.iconst(Ty::I64, 0);
                let d = self.new_value(Ty::I1);
                self.emit(Inst::ICmp {
                    dest: d,
                    pred,
                    lhs: cmp,
                    rhs: zero,
                });
                Ok((d, Ty::I1))
            }
            And | Or => {
                let lb = self.truthy(l, lt);
                let rb = self.truthy(r, rt);
                let irop = if matches!(op, And) {
                    BinOp::And
                } else {
                    BinOp::Or
                };
                let d = self.new_value(Ty::I1);
                self.emit(Inst::Bin {
                    dest: d,
                    op: irop,
                    lhs: lb,
                    rhs: rb,
                });
                Ok((d, Ty::I1))
            }
            Send => Err(err("'<-' (channel send) is not an overloadable operator")),
            In => unreachable!("'in' dispatches on the right operand"),
            _ => {
                // The shared operator → dunder table (#2640); every operator
                // reaching this arm has a forward dunder (the others are handled
                // above).
                let (dunder, _) = binary_op_dunder(op)
                    .expect("an overloadable binary operator has a forward dunder");
                // Forward on the left, parameter-aware (#1200). The left owns the
                // operator only when it defines the forward dunder AND that
                // dunder's monomorphized parameter accepts the right operand's
                // type. This is where the erased-generic left is resolved
                // concretely: sema could not test a type-variable parameter
                // (`Unknown`, permissive), so it kept the forward commit and left
                // the real accept/reject decision to here, where `self.sigs`
                // holds the monomorphized signature.
                // The left owns the operator when ANY of its forward-dunder
                // overloads accepts the right operand's type (#2270 extends the
                // #1200 single-dunder check to an overload set): pick the first
                // overload symbol whose monomorphized parameter accepts `rt` and
                // call exactly that symbol, so `d * int` and `d * float` — and
                // `d / int` (→ Duration) vs `d / Duration` (→ float) — each reach
                // their own body with their own return type. A single forward
                // dunder reduces to the #1200 behaviour.
                if let Some(sym) = self.forward_overload_sym(sid, dunder, rt) {
                    return self.call_dunder_sym(sid, &sym, dunder, vec![(l, lt), (r, rt)]);
                }
                // Reflected fallback (#1180/#1200/#2270): the right operand's
                // reflected dunder (`a + b` -> `b.__radd__(a)`), reached when the
                // left struct defines no forward dunder OR no forward overload
                // accepts this RHS. `self` is the right operand; the reflected
                // dunder may itself be overloaded by the LEFT operand's type, so
                // select the overload whose parameter accepts `lt`.
                if let (Some(rdunder), Ty::Struct(rsid)) = (reflected_op_dunder(op), rt) {
                    if let Some(sym) = self.forward_overload_sym(rsid, rdunder, lt) {
                        return self.call_dunder_sym(rsid, &sym, rdunder, vec![(r, rt), (l, lt)]);
                    }
                }
                // The left's forward dunder rejects the RHS and no reflected
                // handler applies (#1200). In the normal pipeline sema has
                // already reported this (ZAP4071); the ir crate is also exercised
                // without sema, so emit a clean mismatch error here rather than
                // forming a forward call whose argument `coerce` would reinterpret
                // (the arithmetic dunders are outside `call_dunder`'s index-only
                // representation gate).
                if self.struct_has_dunder(sid, dunder) {
                    return Err(err(format!(
                        "type '{}' does not support operator with operand type '{}': \
                         its '{dunder}' does not accept this operand and no reflected \
                         handler is defined (D-0047/#1200)",
                        self.ctx.names[sid as usize],
                        self.render_ty(&rt),
                    )));
                }
                // The left defines no forward dunder and nothing reflected
                // applies: preserve the original clean "missing forward dunder"
                // error from `call_dunder`.
                self.call_dunder(sid, dunder, vec![(l, lt), (r, rt)])
            }
        }
    }

    /// `==`/`!=`/ordering on `Optional[T]` (#1368). `==`/`!=` are structural
    /// (`None == None`; `Some(x) == Some(y)` iff `x == y`; `Some` never equals
    /// `None`); ordering is a total order with `None` before every `Some`
    /// (`Option<T>`-style). A bare payload on the right (`opt == 7`) is compared
    /// as `opt == Some(7)`. The `Some`/`Some` payload comparison recurses into
    /// the ordinary `binop`, so the payload type's own operator — and its clean
    /// "not equatable/ordered" diagnostic when it lacks one — is reused.
    fn optional_binop(
        &mut self,
        op: AstBin,
        opt: &OptionalLayout,
        l: Value,
        r: Value,
        rt: Ty,
    ) -> Result<(Value, Ty), LowerError> {
        use AstBin::*;
        let optty = Ty::Struct(opt.sid);
        // Normalize the right operand to the Optional type: a bare payload
        // (`opt == 7`) becomes `Some(7)`.
        let r = if rt == optty {
            r
        } else {
            let inner = self.coerce(r, rt, opt.payload_ty);
            gen_opt_some(self, opt, inner)
        };
        match op {
            Eq | Ne => {
                let bit = self.optional_eq(opt, l, r)?;
                if matches!(op, Ne) {
                    let d = self.new_value(Ty::I1);
                    self.emit(Inst::Un {
                        dest: d,
                        op: UnOp::Not,
                        val: bit,
                    });
                    Ok((d, Ty::I1))
                } else {
                    Ok((bit, Ty::I1))
                }
            }
            // `a > b` == `b < a`, `a >= b` == `b <= a` — the operands (both now
            // `Optional[T]`) are swapped and routed through the `<` / `<=` forms.
            Lt => Ok((self.optional_lt(opt, l, r)?, Ty::I1)),
            Le => Ok((self.optional_le(opt, l, r)?, Ty::I1)),
            Gt => Ok((self.optional_lt(opt, r, l)?, Ty::I1)),
            Ge => Ok((self.optional_le(opt, r, l)?, Ty::I1)),
            _ => unreachable!("optional_binop is only called for a comparison operator"),
        }
    }

    /// Structural `Optional[T]` equality (#1368): true iff both are `None`, or
    /// both are `Some` with equal payloads. Payloads are only compared (via the
    /// ordinary `==` lowering) in the both-`Some` block, so a niche `None`'s
    /// absent payload is never read.
    fn optional_eq(
        &mut self,
        opt: &OptionalLayout,
        l: Value,
        r: Value,
    ) -> Result<Value, LowerError> {
        self.optional_eq_pair(opt, l, opt, r)
    }

    /// [`Self::optional_eq`] over two `Optional` layouts whose payloads compare
    /// with the ordinary `==` — the same layout, or an `Optional[char]` against
    /// an `Optional[str]` (#2541).
    fn optional_eq_pair(
        &mut self,
        lopt: &OptionalLayout,
        l: Value,
        ropt: &OptionalLayout,
        r: Value,
    ) -> Result<Value, LowerError> {
        let l_none = gen_opt_is_none(self, lopt, l);
        let r_none = gen_opt_is_none(self, ropt, r);
        let either = self.new_value(Ty::I1);
        self.emit(Inst::Bin {
            dest: either,
            op: BinOp::Or,
            lhs: l_none,
            rhs: r_none,
        });
        let both = self.new_value(Ty::I1);
        self.emit(Inst::Bin {
            dest: both,
            op: BinOp::And,
            lhs: l_none,
            rhs: r_none,
        });
        let slot = self.alloca(Ty::I1);
        let none_bb = self.new_block();
        let some_bb = self.new_block();
        let end_bb = self.new_block();
        self.set_term(Term::BrIf {
            cond: either,
            then_bb: none_bb,
            else_bb: some_bb,
        });
        // At least one operand is `None`: equal iff both are `None`.
        self.position(none_bb);
        self.store(slot, both);
        self.set_term(Term::Br(end_bb));
        // Both are `Some`: compare the payloads with the ordinary `==`.
        self.position(some_bb);
        let lp = gen_opt_payload(self, lopt, l);
        let rp = gen_opt_payload(self, ropt, r);
        let (pe, _) = self.binop(AstBin::Eq, lp, lopt.payload_ty, rp, ropt.payload_ty)?;
        self.store(slot, pe);
        self.set_term(Term::Br(end_bb));
        self.position(end_bb);
        Ok(self.load(slot, Ty::I1))
    }

    /// `l < r` for `Optional[T]`, `None` before every `Some` (#1368):
    /// `r` is `None` -> false (nothing is `< None`); else `l` is `None` -> true
    /// (`None < Some`); else `lp < rp`.
    fn optional_lt(
        &mut self,
        opt: &OptionalLayout,
        l: Value,
        r: Value,
    ) -> Result<Value, LowerError> {
        let slot = self.alloca(Ty::I1);
        let r_none = gen_opt_is_none(self, opt, r);
        let rnone_bb = self.new_block();
        let rsome_bb = self.new_block();
        let ltrue_bb = self.new_block();
        let payload_bb = self.new_block();
        let end_bb = self.new_block();
        self.set_term(Term::BrIf {
            cond: r_none,
            then_bb: rnone_bb,
            else_bb: rsome_bb,
        });
        self.position(rnone_bb);
        let f = self.iconst(Ty::I1, 0);
        self.store(slot, f);
        self.set_term(Term::Br(end_bb));
        self.position(rsome_bb);
        let l_none = gen_opt_is_none(self, opt, l);
        self.set_term(Term::BrIf {
            cond: l_none,
            then_bb: ltrue_bb,
            else_bb: payload_bb,
        });
        self.position(ltrue_bb);
        let t = self.iconst(Ty::I1, 1);
        self.store(slot, t);
        self.set_term(Term::Br(end_bb));
        self.position(payload_bb);
        let lp = gen_opt_payload(self, opt, l);
        let rp = gen_opt_payload(self, opt, r);
        let (pc, _) = self.binop(AstBin::Lt, lp, opt.payload_ty, rp, opt.payload_ty)?;
        self.store(slot, pc);
        self.set_term(Term::Br(end_bb));
        self.position(end_bb);
        Ok(self.load(slot, Ty::I1))
    }

    /// `l <= r` for `Optional[T]`, `None` before every `Some` (#1368):
    /// `l` is `None` -> true (`None <= anything`); else `r` is `None` -> false;
    /// else `lp <= rp`.
    fn optional_le(
        &mut self,
        opt: &OptionalLayout,
        l: Value,
        r: Value,
    ) -> Result<Value, LowerError> {
        let slot = self.alloca(Ty::I1);
        let l_none = gen_opt_is_none(self, opt, l);
        let ltrue_bb = self.new_block();
        let lsome_bb = self.new_block();
        let rnone_bb = self.new_block();
        let payload_bb = self.new_block();
        let end_bb = self.new_block();
        self.set_term(Term::BrIf {
            cond: l_none,
            then_bb: ltrue_bb,
            else_bb: lsome_bb,
        });
        self.position(ltrue_bb);
        let t = self.iconst(Ty::I1, 1);
        self.store(slot, t);
        self.set_term(Term::Br(end_bb));
        self.position(lsome_bb);
        let r_none = gen_opt_is_none(self, opt, r);
        self.set_term(Term::BrIf {
            cond: r_none,
            then_bb: rnone_bb,
            else_bb: payload_bb,
        });
        self.position(rnone_bb);
        let f = self.iconst(Ty::I1, 0);
        self.store(slot, f);
        self.set_term(Term::Br(end_bb));
        self.position(payload_bb);
        let lp = gen_opt_payload(self, opt, l);
        let rp = gen_opt_payload(self, opt, r);
        let (pc, _) = self.binop(AstBin::Le, lp, opt.payload_ty, rp, opt.payload_ty)?;
        self.store(slot, pc);
        self.set_term(Term::Br(end_bb));
        self.position(end_bb);
        Ok(self.load(slot, Ty::I1))
    }

    /// Lower `x is None` / `x is not None` (#611, D18). Exactly one operand is a
    /// literal `None` (the caller guarantees it); the other is lowered and
    /// tested for emptiness. An `Optional[T]` reuses the niche/tagged
    /// empty-variant check (`gen_opt_is_none`); a plain reference `struct` is
    /// None exactly when its pointer is null. `None is None` folds to a
    /// constant. `is not` negates the result.
    pub(super) fn lower_is_none(
        &mut self,
        is_not: bool,
        lhs: &Expr,
        rhs: &Expr,
    ) -> Result<(Value, Ty), LowerError> {
        let l_none = matches!(lhs, Expr::None(_));
        let r_none = matches!(rhs, Expr::None(_));
        if l_none && r_none {
            // `None is None` is True; `None is not None` is False.
            return Ok((self.bconst(!is_not), Ty::I1));
        }
        let other = if l_none { rhs } else { lhs };
        let (v, t) = self.expr(other)?;
        let is_none = if let Some(opt) = optional_layout(self.ctx, t) {
            gen_opt_is_none(self, &opt, v)
        } else {
            // Reference struct (or other reference pointer): null is None. Sema
            // (`is_nullable_ty`) has already rejected non-nullable operands.
            let d = self.new_value(Ty::I1);
            self.emit(Inst::IsNull { dest: d, val: v });
            d
        };
        if is_not {
            let d = self.new_value(Ty::I1);
            self.emit(Inst::Un {
                dest: d,
                op: UnOp::Not,
                val: is_none,
            });
            Ok((d, Ty::I1))
        } else {
            Ok((is_none, Ty::I1))
        }
    }

    /// True when `e` is a numeric literal that is definitely nonzero, so a
    /// `/` by it needs no divide-by-zero guard (#374). Conservative: grouped
    /// (`1_000`), hex, or other forms that don't parse here fall through to the
    /// guarded path rather than being wrongly treated as safe.
    pub(super) fn is_nonzero_numeric_literal(e: &Expr) -> bool {
        match e {
            Expr::Int(s, _) => s.parse::<i128>().map(|n| n != 0).unwrap_or(false),
            Expr::Float(s, _) => s.parse::<f64>().map(|f| f != 0.0).unwrap_or(false),
            _ => false,
        }
    }

    /// True when `e` is an integer literal shift count in `0..=63`, so the shift
    /// needs no range/sign guard (#374). Anything else — negative, `>= 64`,
    /// non-literal, or a form that doesn't parse here — takes the guarded path.
    pub(super) fn is_safe_shift_literal(e: &Expr) -> bool {
        match e {
            Expr::Int(s, _) => s
                .parse::<i64>()
                .map(|n| (0..64).contains(&n))
                .unwrap_or(false),
            _ => false,
        }
    }

    /// True when an integer `base ** exp` has a statically-constant **negative**
    /// exponent (#2177). CPython promotes this to a float (`2 ** -1 == 0.5`), so
    /// the result is typed `f64` and lowered through `zap_ipow_neg` rather than
    /// the integer `zap_ipow`. Only a *fixed-width* integer base/exponent takes
    /// this path (not `bigint`, whose `**` keeps its own lowering), and the sign
    /// must be visible at compile time — a runtime-valued exponent cannot change
    /// the static result type, so a non-constant negative exponent stays on the
    /// integer path and raises `ValueError` as before (sema mirrors this exact
    /// predicate so the inferred type and the lowering always agree).
    pub(super) fn is_int_pow_neg_const(lt: Ty, rt: Ty, exp: &Expr) -> bool {
        fn is_fixed_int(t: Ty) -> bool {
            matches!(
                t,
                Ty::I8 | Ty::I16 | Ty::I32 | Ty::I64 | Ty::U8 | Ty::U16 | Ty::U32 | Ty::U64
            )
        }
        /// Fold a leading-`-`/`+` integer literal to its value; `None` for any
        /// non-constant form (mirrors sema's `const_int_lit`).
        fn const_int(e: &Expr) -> Option<i128> {
            match e {
                Expr::Int(s, _) => s.replace('_', "").parse::<i128>().ok(),
                Expr::Unary {
                    op: ast::UnOp::Neg,
                    expr,
                    ..
                } => const_int(expr).map(|v| -v),
                Expr::Unary {
                    op: ast::UnOp::Pos,
                    expr,
                    ..
                } => const_int(expr),
                _ => None,
            }
        }
        is_fixed_int(lt) && is_fixed_int(rt) && const_int(exp).is_some_and(|v| v < 0)
    }

    pub(super) fn binop(
        &mut self,
        op: AstBin,
        l: Value,
        lt: Ty,
        r: Value,
        rt: Ty,
    ) -> Result<(Value, Ty), LowerError> {
        use AstBin::*;

        // `not in` (#593): negated membership. Reuse the `in` lowering verbatim
        // (the membership probe that dispatches on the right operand) and negate
        // its boolean result, so `x not in xs` lowers identically to
        // `not (x in xs)` — no separate membership path, no codegen surface.
        if matches!(op, NotIn) {
            let (b, bt) = self.binop(In, l, lt, r, rt)?;
            let bi = self.truthy(b, bt);
            let d = self.new_value(Ty::I1);
            self.emit(Inst::Un {
                dest: d,
                op: UnOp::Not,
                val: bi,
            });
            return Ok((d, Ty::I1));
        }

        // `is` / `is not` (#611, D18): reference identity (same allocation).
        // Both operands are reference values — sema (`check_identity`) rejects
        // value types, and a literal `None` operand is handled earlier in the
        // `Expr::Binary` lowerer (it has the static types, so it emits the
        // null/empty-variant check). Reaching here both sides are concrete
        // reference pointers, so compare them directly; this is also the path a
        // chained `a is b` link takes. Codegen's `ICmp` accepts pointer
        // operands (it `ptrtoint`s them), so no element-kind dispatch is needed.
        if matches!(op, Is | IsNot) {
            let d = self.new_value(Ty::I1);
            self.emit(Inst::ICmp {
                dest: d,
                pred: if matches!(op, Is) {
                    CmpPred::Eq
                } else {
                    CmpPred::Ne
                },
                lhs: l,
                rhs: r,
            });
            return Ok((d, Ty::I1));
        }

        // A `char` against a `str` compares by value (#2541): the `char` stands
        // for the one-codepoint string it renders to, as in Python (which has no
        // char type). Normalized here, ahead of the #2179 cross-type rule that
        // would otherwise class the `char` as a number and fold the comparison
        // to a constant.
        if let Some(res) = self.char_text_binop(op, l, lt, r, rt)? {
            return Ok(res);
        }

        // Exception values (#2070). Two exception values compare by identity
        // (Python: an exception defines no `__eq__`). In every other operation an
        // exception value stands for its message string — `"bad" in e`,
        // `"x: " + e`, `e == "bad"` — so handlers written when the binding was
        // the message keep working.
        let (l_exc, r_exc) = (
            self.exc_view_class(lt).is_some(),
            self.exc_view_class(rt).is_some(),
        );
        // `e in <collection>` (#2462) tests the exception value itself — a set
        // or dict key by identity, a sequence element by `==` — so only a
        // string right operand (`e in "text"`) treats a left exception value
        // as its message.
        let exc_member_of_collection = matches!(op, In) && l_exc && !r_exc && rt != Ty::Ptr;
        if (l_exc || r_exc)
            && !exc_member_of_collection
            && matches!(op, Add | Mul | Mod | Eq | Ne | Lt | Le | Gt | Ge | In)
        {
            if l_exc && r_exc && matches!(op, Eq | Ne) {
                let d = self.new_value(Ty::I1);
                self.emit(Inst::ICmp {
                    dest: d,
                    pred: if matches!(op, Eq) {
                        CmpPred::Eq
                    } else {
                        CmpPred::Ne
                    },
                    lhs: l,
                    rhs: r,
                });
                return Ok((d, Ty::I1));
            }
            let (l, lt) = if l_exc {
                (self.exc_message(l), Ty::Ptr)
            } else {
                (l, lt)
            };
            let (r, rt) = if r_exc {
                (self.exc_message(r), Ty::Ptr)
            } else {
                (r, rt)
            };
            return self.binop(op, l, lt, r, rt);
        }

        // Membership `x in c` (#2641): the `in` row of the capability table
        // picks the strategy from the container's shape.
        if matches!(op, In) {
            return self.lower_contains(l, lt, r, rt);
        }

        if zapc_sema_types::decimal_promotes_integer(op) {
            if let Some((l, r, sid)) = self.promote_decimal_pair(l, lt, r, rt) {
                return self.struct_binop(op, sid, l, r, Ty::Struct(sid));
            }
        }

        // Cross-type `==` / `!=` (#2179, part of #2171; spec #1211 scope-point 1):
        // Zap matches CPython — heterogeneous equality is permitted and NEVER
        // raises. Two operands whose value kinds cannot be equal (a number vs a
        // string, a string vs a list, `Optional[int]` vs `str`, …) compare to a
        // constant `false` for `==` / `true` for `!=`, without evaluating a bogus
        // same-type comparison. Numeric-vs-numeric (`1 == 1.0`, `1 == True`) and
        // same-kind pairs fall through to the existing by-value / structural
        // arms; `Optional[T]` is unwrapped to its payload kind (an `Optional`
        // never equals a differently-kinded value, and two differently-typed
        // `Optional`s are equal only when both are `None`). A `None` literal
        // operand is intercepted earlier (`lower_is_none`), and a user struct
        // keeps D-0047 `__eq__`/`__req__` dispatch — so this runs ahead of every
        // structural arm below but defers whenever a dunder could apply. Sema
        // already types every such pair a strict `bool` (D-0022), so this is a
        // lowering-only completion.
        if matches!(op, Eq | Ne) {
            if let Some(res) = self.try_cross_type_eq(op, l, lt, r, rt)? {
                return Ok(res);
            }
        }

        // `==` / `!=` on two variadic `tuple[T]` values (#1474): element-wise
        // equality over the frozen list buffers, by element-kind tag. Ordering /
        // concat (#1475) and dict/set-key use are follow-ups.
        if matches!(op, Eq | Ne) {
            if let (Ty::VarTuple(le), Ty::VarTuple(_)) = (&lt, &rt) {
                let tag = vartuple_elem_tag(*le).ok_or_else(|| {
                    err("tuple[...] of this element type does not support == yet (#1474)")
                })?;
                let kind = self.iconst(Ty::I32, tag);
                let raw = self.new_value(Ty::I64);
                self.emit(Inst::Call {
                    dest: Some(raw),
                    func: "zap_vartuple_eq".to_string(),
                    args: vec![l, r, kind],
                });
                let zero = self.iconst(Ty::I64, 0);
                let d = self.new_value(Ty::I1);
                self.emit(Inst::ICmp {
                    dest: d,
                    pred: if matches!(op, Eq) {
                        CmpPred::Ne
                    } else {
                        CmpPred::Eq
                    },
                    lhs: raw,
                    rhs: zero,
                });
                return Ok((d, Ty::I1));
            }
        }

        // Lexicographic ordering `< <= > >=` on two `tuple[T]` values (#1475):
        // reuse the list comparator over the frozen buffers (shorter-is-less on a
        // common prefix, element-wise otherwise).
        if matches!(op, Lt | Le | Gt | Ge) {
            if let (Ty::VarTuple(le), Ty::VarTuple(re)) = (&lt, &rt) {
                return self.list_order_cmp(op, l, *le, r, *re);
            }
        }

        // `tuple[T] + tuple[T]` concatenation (#1475): a fresh frozen buffer with
        // both operands' elements, by element-kind tag.
        if matches!(op, Add) {
            if let (Ty::VarTuple(le), Ty::VarTuple(_)) = (&lt, &rt) {
                let le = *le;
                let tag = vartuple_elem_tag(le).ok_or_else(|| {
                    err("tuple[...] of this element type does not support + yet (#1475)")
                })?;
                let kind = self.iconst(Ty::I32, tag);
                let d = self.new_value(Ty::VarTuple(le));
                self.emit(Inst::Call {
                    dest: Some(d),
                    func: "zap_vartuple_concat".to_string(),
                    args: vec![l, r, kind],
                });
                return Ok((d, Ty::VarTuple(le)));
            }
        }

        // Channel send `ch <- v` (ticket #25, D-0031): handled before the
        // generic reference-type guard below, since the channel operand is a
        // reference type. Blocks until the value can be delivered; the element
        // kind picks the typed runtime entry point. Used as a statement, so the
        // result is a unit-like `i32 0`.
        if matches!(op, Send) {
            let Ty::Chan(elem) = lt else {
                return Err(err("the left operand of '<-' (send) must be a channel"));
            };
            let v = self.coerce(r, rt, elem.ty());
            // The element word must outlive the sender's frame (#2508): a value
            // struct / inline tuple call result lives in a reused stack spill,
            // and an interface / `Any` pair on a stack alloca, so the channel
            // carries a heap copy exactly as a collection element does.
            let v = self.box_elem_for_store(v, elem.ty());
            self.throwing_call(
                None,
                &format!("zap_chan_send_{}", elem.val_suffix()),
                vec![l, v],
            );
            return Ok((self.iconst(NONE_TY, 0), NONE_TY));
        }

        // `@` matrix multiply / dot product (#509, PEP 465): not element-wise,
        // so it routes to its own runtime kernel rather than `array_binop`.
        if matches!(op, AstBin::MatMul)
            && (matches!(lt, Ty::Array(..)) || matches!(rt, Ty::Array(..)))
        {
            return self.lower_array_matmul(l, lt, r, rt);
        }

        // Element-wise comparison `a > 3` / `a == b` -> array[bool] (#510,
        // D-0175), the mask source for boolean-mask indexing. Must precede the
        // arithmetic `array_binop` (which rejects comparison ops).
        if matches!(op, Eq | Ne | Lt | Le | Gt | Ge)
            && (matches!(lt, Ty::Array(..)) || matches!(rt, Ty::Array(..)))
        {
            return self.lower_array_cmp(op, l, lt, r, rt);
        }
        // `&`/`|`/`^` combine bool masks (and `~` inverts, in the unary lowerer)
        // -> array[bool] (#510). Only bool-dtype array operands are allowed;
        // integer-array bitwise is a separate element-wise op (not indexing).
        if matches!(op, BitAnd | BitOr | BitXor)
            && (matches!(lt, Ty::Array(..)) || matches!(rt, Ty::Array(..)))
        {
            return self.lower_array_logical(op, l, lt, r, rt);
        }

        // Element-wise numeric-array ops (ticket #24): same-shape `a + b` and
        // scalar broadcast `a + 2.0`, lowered to a SIMD kernel in codegen.
        if matches!(lt, Ty::Array(..)) || matches!(rt, Ty::Array(..)) {
            return self.array_binop(op, l, lt, r, rt);
        }

        // Borrowed `strview` equality (#1082): `view == view`, `view == str`, or
        // `str == view`, comparing the borrowed bytes with no owned allocation.
        // Only equality is defined on a view in v1 (ordering → materialize).
        if matches!(op, Eq | Ne) {
            // Borrowed-view equality (#1082): `strview`/`bytesview` vs the same, or
            // vs an owned `str`/`bytes`. Every case is a raw byte compare over the
            // shared `ZapStr` storage, so one pair of entry points serves both view
            // kinds. `l_view`/`r_view` carry the operand's reserved layout id.
            let l_view = match lt {
                Ty::Struct(s) if self.is_any_view_sid(s) => Some(s),
                _ => None,
            };
            let r_view = match rt {
                Ty::Struct(s) if self.is_any_view_sid(s) => Some(s),
                _ => None,
            };
            if l_view.is_some() || r_view.is_some() {
                let raw = self.new_value(Ty::I64);
                match (l_view, r_view) {
                    (Some(ls), Some(rs)) => {
                        let (lb, lo, ll) = self.view_fields(l, ls);
                        let (rb, ro, rl) = self.view_fields(r, rs);
                        self.emit(Inst::Call {
                            dest: Some(raw),
                            func: "zap_strview_eq".to_string(),
                            args: vec![lb, lo, ll, rb, ro, rl],
                        });
                    }
                    (Some(ls), None) if matches!(rt, Ty::Ptr | Ty::Bytes) => {
                        let (lb, lo, ll) = self.view_fields(l, ls);
                        self.emit(Inst::Call {
                            dest: Some(raw),
                            func: "zap_strview_eq_str".to_string(),
                            args: vec![lb, lo, ll, r],
                        });
                    }
                    (None, Some(rs)) if matches!(lt, Ty::Ptr | Ty::Bytes) => {
                        let (rb, ro, rl) = self.view_fields(r, rs);
                        self.emit(Inst::Call {
                            dest: Some(raw),
                            func: "zap_strview_eq_str".to_string(),
                            args: vec![rb, ro, rl, l],
                        });
                    }
                    _ => {
                        return Err(err(
                            "a borrowed view compares for equality only with a str/bytes \
                             or another view",
                        ))
                    }
                }
                let zero = self.iconst(Ty::I64, 0);
                let d = self.new_value(Ty::I1);
                self.emit(Inst::ICmp {
                    dest: d,
                    pred: if matches!(op, Eq) {
                        CmpPred::Ne
                    } else {
                        CmpPred::Eq
                    },
                    lhs: raw,
                    rhs: zero,
                });
                return Ok((d, Ty::I1));
            }
        }

        if lt == Ty::Complex || rt == Ty::Complex {
            let l = self.coerce(l, lt, Ty::Complex);
            let r = self.coerce(r, rt, Ty::Complex);
            if matches!(op, Eq | Ne) {
                let raw = self.new_value(Ty::I64);
                self.emit(Inst::Call {
                    dest: Some(raw),
                    func: "zap_complex_eq".to_string(),
                    args: vec![l, r],
                });
                let zero = self.iconst(Ty::I64, 0);
                let d = self.new_value(Ty::I1);
                self.emit(Inst::ICmp {
                    dest: d,
                    pred: if matches!(op, Eq) {
                        CmpPred::Ne
                    } else {
                        CmpPred::Eq
                    },
                    lhs: raw,
                    rhs: zero,
                });
                return Ok((d, Ty::I1));
            }
            let func = match op {
                Add => "zap_complex_add",
                Sub => "zap_complex_sub",
                Mul => "zap_complex_mul",
                Div => "zap_complex_div",
                Pow => "zap_complex_pow",
                _ => return Err(err("unsupported operation on complex values")),
            };
            let d = self.new_value(Ty::Complex);
            if matches!(op, Div) {
                self.throwing_call(Some(d), func, vec![l, r]);
            } else {
                self.emit(Inst::Call {
                    dest: Some(d),
                    func: func.to_string(),
                    args: vec![l, r],
                });
            }
            return Ok((d, Ty::Complex));
        }

        // A `bigint` operand drives bigint arithmetic, but only between numeric
        // operands. A struct operand owns the operator through its dunder (sema
        // committed to it, e.g. `Fraction.__pow__(self, bigint)`); coercing the
        // struct to `bigint` here would reinterpret it, so defer a struct
        // operand to the operator-overload dispatch below (D-0047/#1200).
        if (lt == Ty::Bigint || rt == Ty::Bigint)
            && !lt.is_float()
            && !rt.is_float()
            && !matches!(lt, Ty::Struct(_))
            && !matches!(rt, Ty::Struct(_))
        {
            if matches!(op, Div) {
                let lf = self.as_f64(l, lt);
                let rf = self.as_f64(r, rt);
                let d = self.new_value(Ty::F64);
                self.emit(Inst::Bin {
                    dest: d,
                    op: BinOp::Div,
                    lhs: lf,
                    rhs: rf,
                });
                return Ok((d, Ty::F64));
            }
            let l = self.coerce(l, lt, Ty::Bigint);
            let r = self.coerce(r, rt, Ty::Bigint);
            if matches!(op, Eq | Ne | Lt | Le | Gt | Ge) {
                let cmp = self.new_value(Ty::I64);
                self.emit(Inst::Call {
                    dest: Some(cmp),
                    func: "zap_bigint_cmp".to_string(),
                    args: vec![l, r],
                });
                let zero = self.iconst(Ty::I64, 0);
                let d = self.new_value(Ty::I1);
                let pred = match op {
                    Eq => CmpPred::Eq,
                    Ne => CmpPred::Ne,
                    Lt => CmpPred::Lt,
                    Le => CmpPred::Le,
                    Gt => CmpPred::Gt,
                    Ge => CmpPred::Ge,
                    _ => unreachable!(),
                };
                self.emit(Inst::ICmp {
                    dest: d,
                    pred,
                    lhs: cmp,
                    rhs: zero,
                });
                return Ok((d, Ty::I1));
            }
            let (func, can_throw) = match op {
                Add => ("zap_bigint_add", false),
                Sub => ("zap_bigint_sub", false),
                Mul => ("zap_bigint_mul", false),
                FloorDiv => ("zap_bigint_floordiv", true),
                Mod => ("zap_bigint_mod", true),
                Pow => ("zap_bigint_pow", true),
                _ => return Err(err("unsupported operation on bigint values")),
            };
            let d = self.new_value(Ty::Bigint);
            if can_throw {
                self.throwing_call(Some(d), func, vec![l, r]);
            } else {
                self.emit(Inst::Call {
                    dest: Some(d),
                    func: func.to_string(),
                    args: vec![l, r],
                });
            }
            return Ok((d, Ty::Bigint));
        }

        // Element-wise tuple comparison (D-0049): `t1 == t2` / `t1 != t2` compares
        // positionally, recursing into each element (so nested tuples compare
        // element-wise too). A tuple is an anonymous struct but not a *user*
        // struct, so this must precede operator-overloading dispatch below (a
        // tuple has no dunder methods); other operators on tuples are unsupported
        // and fall through to the struct path, which reports a clear error.
        if matches!(op, Eq | Ne) {
            if let Ty::Struct(ls) = lt {
                if self.ctx.tuples.borrow().is_tuple(ls) {
                    return self.tuple_cmp(op, l, ls, r, rt);
                }
            }
        }

        // Lexicographic tuple ordering (#1870 / #2059): `t1 < t2` / `<=` / `>` /
        // `>=` compare two fixed tuples element-wise, the first differing element
        // deciding — Python's sequence ordering. Like the `Eq | Ne` interception
        // above, this must precede the operator-overloading dispatch below: a
        // tuple is an anonymous struct with no dunder methods, so without this the
        // operands fall through to that path, which looks the tuple's (interned,
        // out-of-range) struct id up in `ctx.names` and panics. Ordering is not
        // symmetric, so the tuple must be the left operand; a non-tuple left with
        // a tuple right is a type error either way.
        if matches!(op, Lt | Le | Gt | Ge) {
            if let Ty::Struct(ls) = lt {
                if self.ctx.tuples.borrow().is_tuple(ls) {
                    return self.tuple_order_cmp(op, l, ls, r, rt);
                }
            }
        }

        // Ordering a tuple on the RIGHT against a non-tuple left (`5 < t`) is a
        // type error — not a silent scalar/pointer comparison (#2059), matching
        // CPython, which raises `TypeError` for `5 < (1, 2)`. The tuple-left
        // interception above handles every valid tuple/tuple ordering, so a tuple
        // reaching here as the right ordering operand has no comparable left.
        // Before the struct-table lookups were hardened this fell into the
        // reflected-dunder path and panicked on the tuple's out-of-range struct
        // id; without this guard it would instead `ptrtoint`-compare a scalar
        // against the tuple's pointer, a meaningless result. A dynamically-typed
        // (`py`) left stays permissive. `==` / `!=` are NOT included: a tuple and
        // a non-tuple are simply unequal (CPython `5 == (1, 2)` is `False`), which
        // the cross-type equality path (#2179) already lowers correctly. The
        // matching `t < 5` form is rejected inside `tuple_order_cmp`.
        if matches!(op, Lt | Le | Gt | Ge) && !matches!(lt, Ty::Py) {
            if let Ty::Struct(rs) = rt {
                if self.ctx.tuples.borrow().is_tuple(rs) {
                    return Err(err(
                        "a tuple's `< <= > >=` (lexicographic) compares only with another tuple",
                    ));
                }
            }
        }

        // Structural list equality (#1239): `l1 == l2` / `l1 != l2` compares the
        // two lists element-wise (order- and length-sensitive), the Python value
        // semantics for sequences, rather than by pointer identity. Must precede
        // the generic numeric/reference fall-through below, which would otherwise
        // `ptrtoint`-compare the list headers and report two separately allocated
        // but equal lists as unequal. `is` / `is not` keep identity (handled at
        // the top of `binop`). Equality is symmetric, so a list on either side is
        // routed with the list operand on the left; `list_cmp` raises a clear
        // error if the other operand is not itself a list.
        if matches!(op, Eq | Ne) && (matches!(lt, Ty::List(_)) || matches!(rt, Ty::List(_))) {
            if let Ty::List(lelem) = lt {
                return self.list_cmp(op, l, lelem, r, rt);
            }
            let Ty::List(relem) = rt else { unreachable!() };
            return self.list_cmp(op, r, relem, l, lt);
        }

        // Lexicographic list ordering (#1334 sibling): `l1 < l2` / `<=` / `>` /
        // `>=` compare two lists element-wise — the first differing element
        // decides (by element `<`), and a shorter list that is a prefix of the
        // other sorts first — matching Python's sequence ordering. Without this
        // the operands fall through to the generic numeric path below, which
        // `ptrtoint`-compares the two list headers (a meaningless allocation
        // address compare). Ordering is NOT symmetric, so operands are never
        // swapped: the list must be the left operand (a non-list left with a list
        // right is a type error either way).
        if matches!(op, Lt | Le | Gt | Ge)
            && (matches!(lt, Ty::List(_)) || matches!(rt, Ty::List(_)))
        {
            let Ty::List(lelem) = lt else {
                return Err(err(
                    "a list's `< <= > >=` (lexicographic) compares only with another list",
                ));
            };
            let Ty::List(relem) = rt else {
                return Err(err(
                    "a list's `< <= > >=` (lexicographic) compares only with another list",
                ));
            };
            return self.list_order_cmp(op, l, lelem, r, relem);
        }

        // `list[T] + list[T]` concatenation (#2173, part of #2171): a fresh,
        // GC-managed list holding the left operand's elements followed by the
        // right's — CPython sequence `+` semantics (a NEW list, a shallow copy
        // of each element word, never aliasing or mutating either operand).
        // Must precede the generic numeric/reference fall-through below, which
        // lowers `+` as integer arithmetic and `ptrtoint`-adds the two list
        // header pointers — the inkwell codegen ICE in #2173 ("Found
        // PointerValue but expected the IntValue variant"). Reuses
        // `zap_vartuple_concat`, which builds a fresh list buffer by element-
        // kind tag (0 = plain i64 word, 1 = f64, 2 = pointer word) — physically
        // identical storage to a `list`, so the tuple concat runtime applies
        // verbatim. The tag is taken from the element kind's physical word
        // (`val_suffix`), which classifies every list element kind — ints,
        // `bool`/`char`/enum, `f64`, and all pointer-word kinds (`str`, `bytes`,
        // nested collections, structs, `complex`, function values). An empty
        // operand contributes zero elements, so taking the kind from the left
        // operand is correct even when the right is an empty `[]` literal whose
        // own element type is still unresolved; sema (`arith_result`) has
        // already accepted `+` only on two `list[T]` with matching element
        // types. Aug-assign `a += b` reaches this same path via `aug_combine`.
        if matches!(op, Add) && (matches!(lt, Ty::List(_)) || matches!(rt, Ty::List(_))) {
            let Ty::List(le) = lt else {
                return Err(err("a list concatenates with `+` only with another list"));
            };
            if !matches!(rt, Ty::List(_)) {
                return Err(err("a list concatenates with `+` only with another list"));
            }
            let tag = match le.val_suffix() {
                "f64" => 1,
                "ptr" => 2,
                _ => 0,
            };
            let kind = self.iconst(Ty::I32, tag);
            let d = self.new_value(Ty::List(le));
            self.emit(Inst::Call {
                dest: Some(d),
                func: "zap_vartuple_concat".to_string(),
                args: vec![l, r, kind],
            });
            return Ok((d, Ty::List(le)));
        }

        // Sequence repetition `seq * int` / `int * seq` (#2176, part of #2171):
        // CPython's `*` repeats a `str`, `bytes`, or `list[T]` `count` times into
        // a FRESH, GC-managed value — `count <= 0` yields an empty sequence, and
        // the result never aliases or mutates the operand (each element word /
        // payload byte is copied; a reference element copies the reference, a
        // shallow repeat). sema (`arith_result`) has already accepted `*` here
        // only for exactly one sequence operand and one integer count, in either
        // order. Must precede the numeric fall-through below, which would coerce
        // the sequence header pointer to an integer and `mul` it.
        //
        // `str` lowers to `Ty::Ptr` at this tier (as in the `+` concat path),
        // so a `Ptr` operand paired with an integer count is a `str`; `bytes`
        // keeps `Ty::Bytes`. `str` and `bytes` share the one-buffer `ZapStr`
        // layout, so both repeat through `zap_str_repeat`. A `list[T]` repeats
        // through `zap_list_repeat`, which — like `zap_vartuple_concat` — copies
        // by the element-kind tag (0 = plain i64 word, 1 = `f64`, 2 = pointer
        // word), taken from the element's physical word (`Elem::val_suffix`),
        // which classifies every list element kind. The fresh value is an
        // `Inst::Call` with a `dest`, already GC-rooted by `inst_dest`; no new
        // ZIR `Inst`. Aug-assign `s *= n` / `xs *= n` reaches this same path via
        // `aug_combine` and rebinds to the repeated value.
        if matches!(op, Mul) {
            // A genuine integer count — any fixed-width signed/unsigned integer,
            // but not `bool` / `char` / a tier-1 enum word (all of which also
            // carry an `int_width`). sema has already excluded `bigint` (a repeat
            // that large is not materializable; CPython raises `OverflowError`).
            let is_count =
                |t: &Ty| t.int_width().is_some() && !matches!(t, Ty::I1 | Ty::Char | Ty::Enum(_));
            // (sequence value, sequence type, count value, count type), taking
            // the sequence from whichever side it is on.
            let rep = if matches!(lt, Ty::List(_) | Ty::Bytes | Ty::Ptr) && is_count(&rt) {
                Some((l, lt, r, rt))
            } else if matches!(rt, Ty::List(_) | Ty::Bytes | Ty::Ptr) && is_count(&lt) {
                Some((r, rt, l, lt))
            } else {
                None
            };
            if let Some((seqv, seqt, cntv, cntt)) = rep {
                // The runtime repeat helpers take an `i64` count; a narrower or
                // unsigned count widens losslessly, and a negative count yields
                // an empty sequence (the runtime clamps `count <= 0` to zero).
                let count = self.coerce(cntv, cntt, Ty::I64);
                match seqt {
                    Ty::List(le) => {
                        let tag = match le.val_suffix() {
                            "f64" => 1,
                            "ptr" => 2,
                            _ => 0,
                        };
                        let kind = self.iconst(Ty::I32, tag);
                        let d = self.new_value(Ty::List(le));
                        // Raises `MemoryError` if `len * count` overflows (an
                        // unmaterializable repeat), so it must be a throwing call
                        // for a surrounding `try/except` to catch it.
                        self.throwing_call(Some(d), "zap_list_repeat", vec![seqv, count, kind]);
                        return Ok((d, Ty::List(le)));
                    }
                    Ty::Bytes => {
                        let d = self.new_value(Ty::Bytes);
                        self.throwing_call(Some(d), "zap_str_repeat", vec![seqv, count]);
                        return Ok((d, Ty::Bytes));
                    }
                    // `str`, lowered to `Ty::Ptr`.
                    _ => {
                        let d = self.new_value(Ty::Ptr);
                        self.throwing_call(Some(d), "zap_str_repeat", vec![seqv, count]);
                        return Ok((d, Ty::Ptr));
                    }
                }
            }
        }

        // Structural dict equality (#1328): `==` / `!=` on two dicts compares
        // entries, order-independent (Python mapping semantics), rather than by
        // pointer identity (which the generic fall-through would do). Equality is
        // symmetric, so a dict on either side routes with the dict on the left;
        // `dict_cmp` raises a clear error if the other operand is not a dict.
        if matches!(op, Eq | Ne) && (matches!(lt, Ty::Dict(..)) || matches!(rt, Ty::Dict(..))) {
            if let Ty::Dict(lkk, lvk) = lt {
                return self.dict_cmp(op, l, lkk, lvk, r, rt);
            }
            let Ty::Dict(rkk, rvk) = rt else {
                unreachable!()
            };
            return self.dict_cmp(op, r, rkk, rvk, l, lt);
        }

        // Structural set equality (#1328): membership-based, order-independent
        // (Python set semantics), rather than pointer identity.
        if matches!(op, Eq | Ne) && (matches!(lt, Ty::Set(_)) || matches!(rt, Ty::Set(_))) {
            if let Ty::Set(lelem) = lt {
                return self.set_cmp(op, l, lelem, r, rt);
            }
            let Ty::Set(relem) = rt else { unreachable!() };
            return self.set_cmp(op, r, relem, l, lt);
        }

        // PEP 584 dict merge (#2494): `a | b` is a fresh copy of `a` with
        // `b`'s entries merged in, the right side winning on a shared key.
        if matches!(op, BitOr) {
            if let (Ty::Dict(lk, lv), Ty::Dict(..)) = (lt, rt) {
                let out = self.new_value(lt);
                self.emit(Inst::Call {
                    dest: Some(out),
                    func: "zap_dict_copy".to_string(),
                    args: vec![l],
                });
                self.dict_merge_from(out, lk, lv, r, rt)?;
                return Ok((out, lt));
            }
        }
        // Python's set operators (#2487): `| & - ^` over two sets of the same
        // element kind build a fresh set (sema rejects any other operand).
        if matches!(op, BitOr | BitAnd | Sub | BitXor) {
            if let (Ty::Set(le), Ty::Set(re)) = (lt, rt) {
                if le != re {
                    return Err(err(format!(
                        "set operator needs two sets of the same element type, found {} and {}",
                        self.render_ty(&lt),
                        self.render_ty(&rt)
                    )));
                }
                let out = self.set_binop(op, l, r, le, false)?;
                return Ok((out, lt));
            }
        }

        // Structural `oset` equality (#1328): order-SENSITIVE sequence equality
        // (its insertion order is observable and is why `oset` is distinct from
        // `set`), rather than pointer identity.
        if matches!(op, Eq | Ne) && (matches!(lt, Ty::OSet(_)) || matches!(rt, Ty::OSet(_))) {
            let (dl, le, dr, re) = if let Ty::OSet(le) = lt {
                let Ty::OSet(re) = rt else {
                    return Err(err("an oset compares for equality only with another oset"));
                };
                (l, le, r, re)
            } else {
                let Ty::OSet(re) = rt else { unreachable!() };
                let Ty::OSet(le) = lt else {
                    return Err(err("an oset compares for equality only with another oset"));
                };
                (r, re, l, le)
            };
            // Like a list, an `oset` of one element kind compares with an `oset`
            // of another element by element through the ordinary `==` (so an
            // `oset[char]` equals the `oset[str]` of the same one-codepoint
            // strings, #2559, and provably different kinds are simply unequal).
            return self.ordered_seq_cmp(op, dl, le, dr, re, "zap_oset_len", "zap_oset_get");
        }

        if matches!(op, Add) && matches!((lt, rt), (Ty::Deque(_), Ty::Deque(_))) {
            if lt != rt {
                return Err(err(
                    "cannot concatenate deques with different element types",
                ));
            }
            let dest = self.new_value(lt);
            self.throwing_call(Some(dest), "zap_deque_concat", vec![l, r]);
            return Ok((dest, lt));
        }
        if matches!(op, Mul) {
            let repeat = match (lt, rt) {
                (Ty::Deque(_), t) if t.int_width().is_some() => Some((l, lt, r, rt)),
                (t, Ty::Deque(_)) if t.int_width().is_some() => Some((r, rt, l, lt)),
                _ => None,
            };
            if let Some((deque, ty, count, count_ty)) = repeat {
                let count = self.coerce_index(count, count_ty);
                let dest = self.new_value(ty);
                self.throwing_call(Some(dest), "zap_deque_repeat", vec![deque, count]);
                return Ok((dest, ty));
            }
        }

        // Structural `deque` equality (#1328): order-sensitive, length-sensitive,
        // element-wise (Python `collections.deque` semantics), rather than pointer
        // identity.
        if matches!(op, Eq | Ne) && (matches!(lt, Ty::Deque(_)) || matches!(rt, Ty::Deque(_))) {
            let (dl, le, dr, re) = if let Ty::Deque(le) = lt {
                let Ty::Deque(re) = rt else {
                    return Err(err("a deque compares for equality only with another deque"));
                };
                (l, le, r, re)
            } else {
                let Ty::Deque(re) = rt else { unreachable!() };
                let Ty::Deque(le) = lt else {
                    return Err(err("a deque compares for equality only with another deque"));
                };
                (r, re, l, le)
            };
            return self.ordered_seq_cmp(op, dl, le, dr, re, "zap_deque_len", "zap_deque_get");
        }

        // `heap` has no value equality (#1328): a heap's internal array order is
        // implementation-defined (push order changes the layout), so neither a
        // pointer-identity test (the old behaviour) nor an element-wise array
        // compare is meaningful. Reject `==` / `!=` with a clear message; sema
        // (`arith_result`) reports the same in the normal pipeline, but the ir
        // crate is also exercised without sema, so guard here too. `is` / `is not`
        // (identity) remain available and are handled at the top of `binop`.
        if matches!(op, Eq | Ne) && (matches!(lt, Ty::Heap(_)) || matches!(rt, Ty::Heap(_))) {
            return Err(err(
                "a heap has no value equality: its internal order is implementation-defined, \
                 so `==` / `!=` is undefined; compare a snapshot (e.g. `list(h)`) \
                 or use `is` / `is not` for identity",
            ));
        }

        // Ordering (`< <= > >=`) on the core collections (#1328 sibling, #1334).
        // These are reference values but not `Ty::Ptr`, so without an explicit arm
        // they would fall through to the generic numeric path below, which
        // `ptrtoint`-compares the two container headers — a meaningless
        // allocation-address comparison. `set` and `deque` have well-defined
        // Python orderings (subset/superset and lexicographic); `dict`, `heap`,
        // and `oset` have none and are rejected. Sema (`arith_result`) reports the
        // rejections in the normal pipeline; the lowering guards here also serve
        // the ir crate, which is exercised without sema. Ordering is NOT
        // symmetric, so operands are never swapped: the collection must be the
        // left operand for a valid comparison.
        if matches!(op, Lt | Le | Gt | Ge) {
            if matches!(lt, Ty::Dict(..)) || matches!(rt, Ty::Dict(..)) {
                return Err(err(
                    "a dict is not orderable: `< <= > >=` are undefined for dicts \
                     (as in Python); compare values explicitly",
                ));
            }
            if matches!(lt, Ty::Heap(_)) || matches!(rt, Ty::Heap(_)) {
                return Err(err("a heap is not orderable: its internal order is \
                     implementation-defined, so `< <= > >=` are undefined; compare \
                     a snapshot (e.g. `list(h)`)"));
            }
            if matches!(lt, Ty::OSet(_)) || matches!(rt, Ty::OSet(_)) {
                return Err(err(
                    "an oset is not orderable: `< <= > >=` are undefined for osets; \
                     use a set for subset/superset or a list/deque for sequence ordering",
                ));
            }
            if matches!(lt, Ty::Set(_)) || matches!(rt, Ty::Set(_)) {
                let Ty::Set(lelem) = lt else {
                    return Err(err(
                        "a set's `< <= > >=` (subset/superset) compares only with another set",
                    ));
                };
                return self.set_order_cmp(op, l, lelem, r, rt);
            }
            if matches!(lt, Ty::Deque(_)) || matches!(rt, Ty::Deque(_)) {
                let Ty::Deque(lelem) = lt else {
                    return Err(err(
                        "a deque's `< <= > >=` (lexicographic) compares only with another deque",
                    ));
                };
                let Ty::Deque(relem) = rt else {
                    return Err(err(
                        "a deque's `< <= > >=` (lexicographic) compares only with another deque",
                    ));
                };
                return self.deque_order_cmp(op, l, lelem, r, relem);
            }
        }

        // Operator overloading on user structs (D-0047): `a op b` desugars to the
        // matching dunder method, resolved like any struct method call. `in`
        // dispatches on the right operand (`x in a` -> `a.__contains__(x)`); every
        // other operator dispatches on the left.
        if let Ty::Struct(sid) = lt {
            return self.struct_binop(op, sid, l, r, rt);
        }
        // Reflected fallback when the LEFT is a built-in (non-struct) and the
        // RIGHT is a user struct defining the reflected dunder (#1180): e.g.
        // `3.0 * v` -> `v.__rmul__(3.0)`. Mirrors sema's built-in-left reflected
        // path; the left-struct case is handled by `struct_binop` above.
        if let (Some(rdunder), Ty::Struct(rsid)) = (reflected_op_dunder(op), rt) {
            if self.struct_has_dunder(rsid, rdunder) {
                return self.call_dunder(rsid, rdunder, vec![(r, rt), (l, lt)]);
            }
        }
        // Reflected COMPARISON fallback when the LEFT is a built-in (non-struct)
        // and the RIGHT is a user struct defining the reflected comparison dunder
        // (#1198): `1 == v` -> `v.__req__(1)`; `1 < v` -> `v.__rcmp__(1) < 0`.
        if let Ty::Struct(rsid) = &rt {
            let rsid = *rsid;
            match op {
                Eq | Ne if self.struct_has_dunder(rsid, "__req__") => {
                    let (bit, _) = self.call_dunder(rsid, "__req__", vec![(r, rt), (l, lt)])?;
                    if matches!(op, Ne) {
                        let d = self.new_value(Ty::I1);
                        self.emit(Inst::Un {
                            dest: d,
                            op: UnOp::Not,
                            val: bit,
                        });
                        return Ok((d, Ty::I1));
                    }
                    return Ok((bit, Ty::I1));
                }
                Lt | Le | Gt | Ge if self.struct_has_dunder(rsid, "__rcmp__") => {
                    let (cmp, _) = self.call_dunder(rsid, "__rcmp__", vec![(r, rt), (l, lt)])?;
                    let pred = match op {
                        Lt => CmpPred::Lt,
                        Le => CmpPred::Le,
                        Gt => CmpPred::Gt,
                        Ge => CmpPred::Ge,
                        _ => unreachable!(),
                    };
                    let zero = self.iconst(Ty::I64, 0);
                    let d = self.new_value(Ty::I1);
                    self.emit(Inst::ICmp {
                        dest: d,
                        pred,
                        lhs: cmp,
                        rhs: zero,
                    });
                    return Ok((d, Ty::I1));
                }
                _ => {}
            }
        }
        // `bytes` operands (I#337): `+` (concatenation -> bytes), `==`/`!=`
        // (content equality), and ordering `< <= > >=` (byte-wise), reusing the
        // `ZapStr` byte-wise runtime. Both operands share the physical repr, so
        // the comparison helpers are identical to `str`'s; `+` yields `bytes`.
        // Sema has checked that both sides are `bytes`.
        // `bytearray` operands (#1385): `+` concatenates into a NEW `bytearray`
        // (bytearray+bytearray, and bytearray+bytes / bytes+bytearray); `==`/`!=`
        // compare by content against another `bytearray` or `bytes`. `+=` is an
        // in-place extend handled in `aug_combine`, so it never reaches here.
        if matches!(lt, Ty::ByteArray) || matches!(rt, Ty::ByteArray) {
            if matches!(op, Add) {
                if lt == Ty::ByteArray && rt == Ty::ByteArray {
                    let d = self.new_value(Ty::ByteArray);
                    self.emit(Inst::Call {
                        dest: Some(d),
                        func: "zap_bytearray_concat".to_string(),
                        args: vec![l, r],
                    });
                    return Ok((d, Ty::ByteArray));
                }
                if (lt == Ty::ByteArray && rt == Ty::Bytes)
                    || (lt == Ty::Bytes && rt == Ty::ByteArray)
                {
                    // `a_is_ba` flags whether the LEFT operand is the bytearray,
                    // so the runtime concatenates in operand order.
                    let a_is_ba = self.iconst(Ty::I64, if lt == Ty::ByteArray { 1 } else { 0 });
                    let d = self.new_value(Ty::ByteArray);
                    self.emit(Inst::Call {
                        dest: Some(d),
                        func: "zap_bytearray_concat_bytes".to_string(),
                        args: vec![l, r, a_is_ba],
                    });
                    return Ok((d, Ty::ByteArray));
                }
                return Err(err("bytearray `+` expects a bytearray or bytes operand"));
            }
            if matches!(op, Eq | Ne) {
                let raw = self.new_value(Ty::I64);
                if lt == Ty::ByteArray && rt == Ty::ByteArray {
                    self.emit(Inst::Call {
                        dest: Some(raw),
                        func: "zap_bytearray_eq".to_string(),
                        args: vec![l, r],
                    });
                } else if lt == Ty::ByteArray && rt == Ty::Bytes {
                    self.emit(Inst::Call {
                        dest: Some(raw),
                        func: "zap_bytearray_eq_bytes".to_string(),
                        args: vec![l, r],
                    });
                } else if lt == Ty::Bytes && rt == Ty::ByteArray {
                    // Pass the bytearray first (the helper takes ba, bytes).
                    self.emit(Inst::Call {
                        dest: Some(raw),
                        func: "zap_bytearray_eq_bytes".to_string(),
                        args: vec![r, l],
                    });
                } else {
                    return Err(err(
                        "bytearray `==`/`!=` expects a bytearray or bytes operand",
                    ));
                }
                let zero = self.iconst(Ty::I64, 0);
                let d = self.new_value(Ty::I1);
                self.emit(Inst::ICmp {
                    dest: d,
                    pred: if matches!(op, Eq) {
                        CmpPred::Ne
                    } else {
                        CmpPred::Eq
                    },
                    lhs: raw,
                    rhs: zero,
                });
                return Ok((d, Ty::I1));
            }
            return Err(err(
                "unsupported operation on bytearray (bytearray supports +, +=, ==, !=)",
            ));
        }

        if lt == Ty::Bytes && rt == Ty::Bytes {
            if matches!(op, Add) {
                let d = self.new_value(Ty::Bytes);
                self.emit(Inst::Call {
                    dest: Some(d),
                    func: "zap_str_concat".to_string(),
                    args: vec![l, r],
                });
                return Ok((d, Ty::Bytes));
            }
            if matches!(op, Eq | Ne) {
                let raw = self.new_value(Ty::I64);
                self.emit(Inst::Call {
                    dest: Some(raw),
                    func: "zap_str_eq".to_string(),
                    args: vec![l, r],
                });
                let zero = self.iconst(Ty::I64, 0);
                let d = self.new_value(Ty::I1);
                self.emit(Inst::ICmp {
                    dest: d,
                    pred: if matches!(op, Eq) {
                        CmpPred::Ne
                    } else {
                        CmpPred::Eq
                    },
                    lhs: raw,
                    rhs: zero,
                });
                return Ok((d, Ty::I1));
            }
            if matches!(op, Lt | Le | Gt | Ge) {
                let raw = self.new_value(Ty::I64);
                self.emit(Inst::Call {
                    dest: Some(raw),
                    func: "zap_str_cmp".to_string(),
                    args: vec![l, r],
                });
                let zero = self.iconst(Ty::I64, 0);
                let pred = match op {
                    Lt => CmpPred::Lt,
                    Le => CmpPred::Le,
                    Gt => CmpPred::Gt,
                    Ge => CmpPred::Ge,
                    _ => unreachable!(),
                };
                let d = self.new_value(Ty::I1);
                self.emit(Inst::ICmp {
                    dest: d,
                    pred,
                    lhs: raw,
                    rhs: zero,
                });
                return Ok((d, Ty::I1));
            }
            return Err(err(
                "unsupported operation on bytes (bytes supports +, ==, !=, <, <=, >, >=)",
            ));
        }

        // Reference-typed operands: `str` (lowered to `Ptr`) supports `+`
        // (concatenation), `==`/`!=` (content equality), and ordering
        // `< <= > >=` (lexicographic by codepoint == byte-wise for UTF-8,
        // D-0025). Everything else on a reference type is unsupported.
        if matches!(lt, Ty::Ptr) || matches!(rt, Ty::Ptr) {
            if lt == Ty::Ptr && rt == Ty::Ptr {
                if matches!(op, Add) {
                    let d = self.new_value(Ty::Ptr);
                    self.emit(Inst::Call {
                        dest: Some(d),
                        func: "zap_str_concat".to_string(),
                        args: vec![l, r],
                    });
                    return Ok((d, Ty::Ptr));
                }
                if matches!(op, Eq | Ne) {
                    // `zap_str_eq` returns 1/0; `!=` negates via comparing to 0.
                    let raw = self.new_value(Ty::I64);
                    self.emit(Inst::Call {
                        dest: Some(raw),
                        func: "zap_str_eq".to_string(),
                        args: vec![l, r],
                    });
                    let zero = self.iconst(Ty::I64, 0);
                    let d = self.new_value(Ty::I1);
                    self.emit(Inst::ICmp {
                        dest: d,
                        pred: if matches!(op, Eq) {
                            CmpPred::Ne
                        } else {
                            CmpPred::Eq
                        },
                        lhs: raw,
                        rhs: zero,
                    });
                    return Ok((d, Ty::I1));
                }
                if matches!(op, Lt | Le | Gt | Ge) {
                    // `zap_str_cmp` returns -1/0/1; compare it against 0.
                    let raw = self.new_value(Ty::I64);
                    self.emit(Inst::Call {
                        dest: Some(raw),
                        func: "zap_str_cmp".to_string(),
                        args: vec![l, r],
                    });
                    let zero = self.iconst(Ty::I64, 0);
                    let pred = match op {
                        Lt => CmpPred::Lt,
                        Le => CmpPred::Le,
                        Gt => CmpPred::Gt,
                        Ge => CmpPred::Ge,
                        _ => unreachable!(),
                    };
                    let d = self.new_value(Ty::I1);
                    self.emit(Inst::ICmp {
                        dest: d,
                        pred,
                        lhs: raw,
                        rhs: zero,
                    });
                    return Ok((d, Ty::I1));
                }
            }
            return Err(err(
                "unsupported operation on a reference type (str supports +, ==, !=, <, <=, >, >=)",
            ));
        }

        let is_float = lt.is_float() || rt.is_float();
        // Unsigned integer arithmetic/comparison promotes to `uint64` and wraps
        // modulo 2^64 (#552), mirroring the signed tower's promotion to `int64`;
        // a narrower unsigned result comes from an explicit `uintN(...)` cast.
        // `int_ty` is the integer width both operands are widened to, and its
        // signedness is what codegen reads to pick `udiv`/`urem`/`lshr`/unsigned
        // `icmp`. A mixed signed/unsigned pairing was rejected by sema (ZAP4015),
        // so at most one sign is in play here.
        let unsigned = lt.is_unsigned() || rt.is_unsigned();
        let int_ty = if unsigned { Ty::U64 } else { Ty::I64 };

        if matches!(op, Eq | Ne | Lt | Le | Gt | Ge) {
            let pred = match op {
                Eq => CmpPred::Eq,
                Ne => CmpPred::Ne,
                Lt => CmpPred::Lt,
                Le => CmpPred::Le,
                Gt => CmpPred::Gt,
                Ge => CmpPred::Ge,
                _ => unreachable!(),
            };
            let d = self.new_value(Ty::I1);
            if is_float {
                let lf = self.as_f64(l, lt);
                let rf = self.as_f64(r, rt);
                self.emit(Inst::FCmp {
                    dest: d,
                    pred,
                    lhs: lf,
                    rhs: rf,
                });
            } else {
                // Integer comparisons are done at a common 64-bit width so
                // mixed-width operands (e.g. `int32 < int64`, `uint8 < uint32`,
                // or a literal against an int32) share a type. Codegen reads the
                // operand type's sign to choose signed vs unsigned `icmp` (#552).
                let li = self.coerce(l, lt, int_ty);
                let ri = self.coerce(r, rt, int_ty);
                self.emit(Inst::ICmp {
                    dest: d,
                    pred,
                    lhs: li,
                    rhs: ri,
                });
            }
            return Ok((d, Ty::I1));
        }

        match op {
            Add | Sub | Mul => {
                let irop = match op {
                    Add => BinOp::Add,
                    Sub => BinOp::Sub,
                    Mul => BinOp::Mul,
                    _ => unreachable!(),
                };
                if is_float {
                    // Float arithmetic computes at f64 (operands widened), per
                    // the numeric join in sema (any float operand -> float64).
                    let lf = self.as_f64(l, lt);
                    let rf = self.as_f64(r, rt);
                    let d = self.new_value(Ty::F64);
                    self.emit(Inst::Bin {
                        dest: d,
                        op: irop,
                        lhs: lf,
                        rhs: rf,
                    });
                    Ok((d, Ty::F64))
                } else {
                    // Integer arithmetic computes at a 64-bit width (operands
                    // widened), so `int32`/`uint8`/untyped-literal operands share
                    // a width. Add/Sub/Mul are bit-identical for signed and
                    // unsigned; `int_ty` carries the sign onward so a later
                    // narrowing cast or render picks the right behaviour (#552).
                    let li = self.coerce(l, lt, int_ty);
                    let ri = self.coerce(r, rt, int_ty);
                    let d = self.new_value(int_ty);
                    self.emit(Inst::Bin {
                        dest: d,
                        op: irop,
                        lhs: li,
                        rhs: ri,
                    });
                    Ok((d, int_ty))
                }
            }
            Mod => {
                // Modulo (D-0024) takes the sign of the divisor (Python
                // floored modulo), consistent with floored `//` so that
                // `a == (a // b) * b + (a % b)` holds. Both floats and integers
                // go through a runtime helper that corrects C's truncated
                // remainder (`fmod`/`%`), mirroring `zap_ffloordiv`/`zap_ifloordiv`
                // (#374/#751). Modulo by zero is a catchable ZeroDivisionError
                // (EXC-3, D-0007), so the call is a `throwing_call` (an `invoke`
                // inside a `try`) rather than a plain `call` that could not reach
                // the landing pad.
                if is_float {
                    let lf = self.as_f64(l, lt);
                    let rf = self.as_f64(r, rt);
                    let d = self.new_value(Ty::F64);
                    self.throwing_call(Some(d), "zap_ffmod", vec![lf, rf]);
                    Ok((d, Ty::F64))
                } else {
                    let li = self.coerce(l, lt, int_ty);
                    let ri = self.coerce(r, rt, int_ty);
                    let d = self.new_value(int_ty);
                    // Modulo by zero is a catchable built-in fault (EXC-3,
                    // D-0007): the helper raises through `zap_panic`, so this is
                    // a `throwing_call` (an `invoke` inside a `try`) rather than
                    // a plain `call`, which could not reach the landing pad. The
                    // unsigned path uses `urem` (no floored-sign correction —
                    // both operands are non-negative), the signed path the
                    // floored `zap_imod` (#552).
                    let helper = if unsigned { "zap_umod" } else { "zap_imod" };
                    self.throwing_call(Some(d), helper, vec![li, ri]);
                    Ok((d, int_ty))
                }
            }
            FloorDiv => {
                // Floor division (D-0024) rounds toward negative infinity,
                // unlike LLVM `sdiv` (toward zero) / `fdiv` (no rounding). The
                // toward-negative-infinity adjustment lives in a runtime helper
                // so codegen stays mechanical and the semantics are in one place.
                if is_float {
                    let lf = self.as_f64(l, lt);
                    let rf = self.as_f64(r, rt);
                    let d = self.new_value(Ty::F64);
                    self.emit(Inst::Call {
                        dest: Some(d),
                        func: "zap_ffloordiv".to_string(),
                        args: vec![lf, rf],
                    });
                    Ok((d, Ty::F64))
                } else {
                    let li = self.coerce(l, lt, int_ty);
                    let ri = self.coerce(r, rt, int_ty);
                    let d = self.new_value(int_ty);
                    // Divide by zero is a catchable built-in fault (EXC-3,
                    // D-0007): the helper raises through `zap_panic`, so this is
                    // a `throwing_call` (an `invoke` inside a `try`) rather than
                    // a plain `call` that could not reach the pad. Unsigned `//`
                    // is a plain `udiv` (floor == truncation for non-negative
                    // operands); signed `//` floors toward -inf (#552).
                    let helper = if unsigned {
                        "zap_udiv"
                    } else {
                        "zap_ifloordiv"
                    };
                    self.throwing_call(Some(d), helper, vec![li, ri]);
                    Ok((d, int_ty))
                }
            }
            Pow => {
                // `**` over the numeric tower (D-0019). A floating-point base or
                // exponent goes through libm `pow` (f64); the all-integer case
                // uses a binary-exponentiation runtime helper and keeps an
                // integer result per the static type. A negative exponent has no
                // integer result, so `zap_ipow` raises a catchable `ValueError`
                // (#374/B2) rather than silently flooring to 0; use a float base
                // (`2.0 ** -1`) for a real negative power.
                if is_float {
                    let lf = self.as_f64(l, lt);
                    let rf = self.as_f64(r, rt);
                    let d = self.new_value(Ty::F64);
                    self.emit(Inst::Call {
                        dest: Some(d),
                        func: "zap_powf".to_string(),
                        args: vec![lf, rf],
                    });
                    Ok((d, Ty::F64))
                } else {
                    let li = self.coerce(l, lt, int_ty);
                    let ri = self.coerce(r, rt, int_ty);
                    let d = self.new_value(int_ty);
                    // A negative exponent raises a catchable `ValueError`
                    // (zap_ipow -> zap_panic, #374/B2), so this must be an
                    // unwinding `invoke` that reaches the `try` landing pad,
                    // like int()/float() parse and the div/mod faults. The
                    // unsigned exponent is never negative, so `zap_upow` cannot
                    // raise; it wraps modulo 2^64 like the signed path (#552).
                    let helper = if unsigned { "zap_upow" } else { "zap_ipow" };
                    self.throwing_call(Some(d), helper, vec![li, ri]);
                    Ok((d, int_ty))
                }
            }
            Div => {
                let lf = self.as_f64(l, lt);
                let rf = self.as_f64(r, rt);
                let d = self.new_value(Ty::F64);
                // True division by zero raises a catchable ZeroDivisionError
                // (#374). The `Expr::Binary` lowerer emits a plain inline `fdiv`
                // when the divisor is a known-nonzero literal, so reaching here
                // means the divisor is not a safe constant — guard it through
                // the throwing helper (an `invoke` under a handler).
                self.throwing_call(Some(d), "zap_fdiv", vec![lf, rf]);
                Ok((d, Ty::F64))
            }
            BitAnd | BitOr | BitXor => {
                let irop = match op {
                    BitAnd => BinOp::And,
                    BitOr => BinOp::Or,
                    BitXor => BinOp::Xor,
                    _ => unreachable!(),
                };
                let li = self.coerce(l, lt, int_ty);
                let ri = self.coerce(r, rt, int_ty);
                let d = self.new_value(int_ty);
                self.emit(Inst::Bin {
                    dest: d,
                    op: irop,
                    lhs: li,
                    rhs: ri,
                });
                Ok((d, int_ty))
            }
            Shl | Shr => {
                // A shift count that is negative (-> ValueError, CPython) or
                // >= 64 (-> defined "shifted out", not LLVM poison) is validated
                // by a runtime helper (#374/#740). A negative count can raise, so
                // this is a throwing_call. The `Expr::Binary` lowerer emits a
                // plain inline shift when the count is a literal in 0..63.
                let li = self.coerce(l, lt, int_ty);
                let ri = self.coerce(r, rt, int_ty);
                let d = self.new_value(int_ty);
                // Left shift is bit-identical for both signs (`zap_ishl`); right
                // shift differs — unsigned uses a *logical* shift (`zap_ushr`,
                // zero-fill), signed an arithmetic one (`zap_ishr`, sign-fill)
                // (#552). Both validate the count (negative -> ValueError).
                let helper = if matches!(op, Shl) {
                    "zap_ishl"
                } else if unsigned {
                    "zap_ushr"
                } else {
                    "zap_ishr"
                };
                self.throwing_call(Some(d), helper, vec![li, ri]);
                Ok((d, int_ty))
            }
            And | Or => {
                let lb = self.truthy(l, lt);
                let rb = self.truthy(r, rt);
                let irop = if matches!(op, And) {
                    BinOp::And
                } else {
                    BinOp::Or
                };
                let d = self.new_value(Ty::I1);
                self.emit(Inst::Bin {
                    dest: d,
                    op: irop,
                    lhs: lb,
                    rhs: rb,
                });
                Ok((d, Ty::I1))
            }
            // `@` on arrays is intercepted at the top of `binop`; on any other
            // operand type sema has already raised a "no such operator" error.
            MatMul => Err(err(
                "operator '@' (matrix multiply) is only defined for arrays",
            )),
            In => unreachable!("'in' is dispatched by lower_contains"),
            NotIn => unreachable!("'not in' is rewritten to a negated 'in' in binop()"),
            // `Send` is intercepted at the top of `binop` (before the generic
            // reference-type guard), so it never reaches here.
            Send => unreachable!("channel send handled above"),
            // `is` / `is not` (#611) are intercepted at the top of `binop`.
            Is | IsNot => unreachable!("'is'/'is not' handled above"),
            Eq | Ne | Lt | Le | Gt | Ge => unreachable!(),
        }
    }
}

/// Membership `x in c` (#2641): the strategy comes from the `in` row of the
/// capability table (`zapc_sema_types::cap::contains_cap`) on the container's
/// shape; each arm is the emit code of one strategy.
impl<'a> FnLower<'a> {
    pub(super) fn lower_contains(
        &mut self,
        l: Value,
        lt: Ty,
        r: Value,
        rt: Ty,
    ) -> Result<(Value, Ty), LowerError> {
        use zapc_sema_types::cap::{Cap, ContainsStrategy as C, ProbeUse};
        // An array probe into a container other than a byte-like one or an
        // array is element-wise array territory (#2627): unchanged.
        if matches!(lt, Ty::Array(..))
            && !matches!(
                self.contains_cell(lt, rt),
                Cap::Lower(C::ArrayScan | C::BytesProbe | C::ByteArrayScan | C::BytesViewProbe)
            )
        {
            return self.array_binop(AstBin::In, l, lt, r, rt);
        }
        let strategy = match self.contains_cell(lt, rt) {
            Cap::Lower(s) => s,
            // Sema rejects these containers, and the source-level `in`
            // lowerer reports them located (`cap_check_contains`, where the
            // backstop decision is made); a synthesized `in` lands here.
            Cap::Reject(rej) => return Err(err(rej.render(&self.cap_display(rt, None)))),
            Cap::Defer => {
                return Err(err(format!(
                    "'in' on {} is not supported",
                    self.cap_display(rt, None)
                )))
            }
        };
        // The byte-like and array probe rule is part of the table (#2667,
        // #2679, #2700), read on lowering's own probe type.
        if let Some(cell) = zapc_sema_types::cap::contains_probe_cap(strategy, self.probe_shape(lt))
        {
            let kind = match strategy {
                C::BytesProbe => "bytes",
                C::ByteArrayScan => "bytearray",
                C::BytesViewProbe => "bytesview",
                _ => "array",
            };
            let used = match cell {
                Ok(u) => u,
                Err(rej) => return Err(err(rej.render(kind, &self.cap_display(lt, None)))),
            };
            return match (strategy, used) {
                (_, ProbeUse::Dynamic) => Err(err(format!(
                    "'in' on {kind} needs a probe whose type is known"
                ))),
                (C::ArrayScan, _) => self.contains_array(l, lt, r),
                (_, ProbeUse::Subsequence) if lt == Ty::Bytes && rt == Ty::Bytes => {
                    let raw = self.new_value(Ty::I64);
                    self.emit(Inst::Call {
                        dest: Some(raw),
                        func: "zap_str_contains".to_string(),
                        args: vec![r, l],
                    });
                    Ok((self.nonzero(raw), Ty::I1))
                }
                (_, ProbeUse::Subsequence) => self.bytes_like_contains(r, rt, l, lt),
                (C::BytesProbe, _) => {
                    let needle = self.byte_probe(l, lt, kind)?;
                    self.contains_bytes(needle, r)
                }
                (C::ByteArrayScan, _) => {
                    let needle = self.byte_probe(l, lt, kind)?;
                    let result = self.contains_result_slot();
                    self.iterate_bytearray(r, |s, byte, _| {
                        let eq = s.new_value(Ty::I1);
                        s.emit(Inst::ICmp {
                            dest: eq,
                            pred: CmpPred::Eq,
                            lhs: byte,
                            rhs: needle,
                        });
                        s.contains_found_if(eq, result);
                        Ok(())
                    })?;
                    let d = self.load(result, Ty::I1);
                    Ok((d, Ty::I1))
                }
                // `x in <bytesview>` (#2677): a byte-value scan of the window,
                // `zap_bytesview_has_byte` (no copy).
                _ => {
                    let needle = self.byte_probe(l, lt, kind)?;
                    let (base, off, len) = self.text_triple(r, rt);
                    let raw = self.new_value(Ty::I64);
                    self.emit(Inst::Call {
                        dest: Some(raw),
                        func: "zap_bytesview_has_byte".to_string(),
                        args: vec![base, off, len, needle],
                    });
                    Ok((self.nonzero(raw), Ty::I1))
                }
            };
        }
        match strategy {
            C::ExcMessage => {
                let m = self.exc_message(r);
                self.lower_contains(l, lt, m, Ty::Ptr)
            }
            // `x in <deque>`: snapshot it into a list and scan that.
            C::DequeSnapshot => {
                let Ty::Deque(elem) = rt else {
                    unreachable!("deque strategy on a deque")
                };
                let snapshot = self.deque_snapshot(r, elem);
                self.binop(AstBin::In, l, lt, snapshot, Ty::List(elem))
            }
            // Tuple membership: `x in (a, b, c)` (#2172) is the disjunction of
            // the per-field equalities `x == a | x == b | x == c` — CPython's
            // tuple `in`, which compares the probe to each element in order.
            // Each comparison routes through `binop(Eq, ..)`, so elements use
            // the same equality semantics as `==` (numeric joins, `str`/`bytes`
            // by contents, a struct's `__eq__`), and an element whose type
            // cannot be compared with the probe surfaces `binop`'s normal type
            // error — exactly as a direct `x == elem` would. The empty tuple
            // yields a constant `false`.
            C::TupleFields => {
                let Ty::Struct(sid) = rt else {
                    unreachable!("a tuple is a struct layout")
                };
                let fields = self.plain_tuple_fields(sid).unwrap_or_default();
                let mut acc = self.new_value(Ty::I1);
                self.emit(Inst::BConst {
                    dest: acc,
                    val: false,
                });
                for (idx, &fty) in fields.iter().enumerate() {
                    let fv = self.new_value(fty);
                    self.emit(Inst::FieldGet {
                        dest: fv,
                        base: r,
                        sid,
                        idx: idx as u32,
                    });
                    let (eq, _) = self.binop(AstBin::Eq, l, lt, fv, fty)?;
                    let next = self.new_value(Ty::I1);
                    self.emit(Inst::Bin {
                        dest: next,
                        op: BinOp::Or,
                        lhs: acc,
                        rhs: eq,
                    });
                    acc = next;
                }
                Ok((acc, Ty::I1))
            }
            // `x in c` -> `c.__contains__(x)` (D-0047). A `JsonValue` probed
            // with a `str` goes through the prelude adapter that wraps the key.
            C::Dunder => {
                let Ty::Struct(sid) = rt else {
                    unreachable!("a __contains__ owner is a struct layout")
                };
                if self.json_text_probe(lt, sid) {
                    let out = self.new_value(Ty::I1);
                    self.throwing_call(Some(out), "__json_contains_text", vec![r, l]);
                    return Ok((out, Ty::I1));
                }
                self.call_dunder(sid, "__contains__", vec![(r, rt), (l, lt)])
            }
            // No `__contains__`: membership falls back to iterating the
            // container and comparing each element for equality (D-0048).
            C::IterateCompare => {
                let Ty::Struct(sid) = rt else {
                    unreachable!("an iterable container is a struct layout")
                };
                let result = self.contains_result_slot();
                self.drive_iteration(r, sid, |s, ev, ety| {
                    let (eq, _) = s.binop(AstBin::Eq, ev, ety, l, lt)?;
                    s.contains_found_if(eq, result);
                    Ok(())
                })?;
                let d = self.load(result, Ty::I1);
                Ok((d, Ty::I1))
            }
            // Substring membership: `sub in s` -> `zap_str_contains` (ticket
            // #284). A borrowed view probe searches the view's bytes.
            C::Substring => match lt {
                Ty::Ptr => {
                    let raw = self.new_value(Ty::I64);
                    self.emit(Inst::Call {
                        dest: Some(raw),
                        func: "zap_str_contains".to_string(),
                        args: vec![r, l],
                    });
                    Ok((self.nonzero(raw), Ty::I1))
                }
                Ty::Struct(sid) if self.is_strview_sid(sid) => self.view_contains(r, rt, l, lt),
                // Sema checks the probe when it knows the container's type
                // (a builtin exception binding is untyped there).
                _ => Err(err(
                    "'in <str>' requires a str, char or strview on the left",
                )),
            },
            // `sub in view` over a borrowed `strview` / `bytesview` (#2641):
            // `zap_strview_contains` searches the borrowed bytes, with no
            // owned allocation. A `char` probe is its one-codepoint `str`.
            C::ViewSubstring => {
                let (l, lt) = if lt == Ty::Char {
                    (self.char_as_str(l), Ty::Ptr)
                } else {
                    (l, lt)
                };
                self.view_contains(r, rt, l, lt)
            }
            // Key membership: `k in <dict>` -> `zap_dict_contains_*`,
            // normalized to a bool (ticket #299). The key kind selects the
            // entry point; a struct key passes its `__hash__`/`__eq__` as the
            // trailing function pointers.
            C::DictKey => {
                let Ty::Dict(kk, _vk) = rt else {
                    unreachable!("dict strategy on a dict")
                };
                // Borrowed-bytes probe (#1082): `v in d` with a
                // `strview`/`bytesview` key and a str/bytes-keyed dict looks
                // up the borrowed bytes directly — no owned key alloc, no root.
                if matches!(kk, Elem::Ptr | Elem::Bytes) {
                    if let Ty::Struct(sid) = lt {
                        if self.is_any_view_sid(sid) {
                            let (base, off, len) = self.view_fields(l, sid);
                            let word = self.new_value(Ty::I64);
                            self.emit(Inst::Call {
                                dest: Some(word),
                                func: "zap_dict_contains_strview".to_string(),
                                args: vec![r, base, off, len],
                            });
                            return Ok((self.nonzero(word), Ty::I1));
                        }
                    }
                }
                let (l, lt) = self.rekey_text_probe(l, lt, kk)?;
                let l = self.coerce_probe_key(l, lt, kk);
                let kfns = self.key_fn_args(kk)?;
                let word = self.new_value(Ty::I64);
                let mut cargs = vec![r, l];
                cargs.extend_from_slice(&kfns);
                // A float key canonicalizes + NaN-rejects in the runtime
                // (#803), so `k in d` may raise a catchable ValueError on a NaN
                // key.
                self.key_rt_call(
                    Some(word),
                    format!("zap_dict_contains_{}", kk.key_suffix()),
                    cargs,
                    kk,
                );
                Ok((self.nonzero(word), Ty::I1))
            }
            // List membership: `x in <list>` (ticket #399).
            C::ListScan => {
                let Ty::List(elem) = rt else {
                    unreachable!("list strategy on a list")
                };
                self.contains_list_scan(l, lt, r, elem)
            }
            // `x in <tuple[T, ...]>` (#2629): a variadic tuple is a frozen
            // list buffer (#1461), so it is scanned exactly like a list.
            C::VarTupleScan => {
                let Ty::VarTuple(elem) = rt else {
                    unreachable!("variadic-tuple strategy on a variadic tuple")
                };
                self.contains_list_scan(l, lt, r, elem)
            }
            // Membership: `x in <oset>` (#983) -> `zap_oset_contains_*`, bool.
            C::OSetMember => {
                let Ty::OSet(elem) = rt else {
                    unreachable!("oset strategy on an oset")
                };
                let d = self.oset_contains(r, l, lt, elem)?;
                Ok((d, Ty::I1))
            }
            // The byte-like containers and `array` read their probe rule
            // above (`contains_probe_cap`).
            C::BytesProbe | C::ByteArrayScan | C::BytesViewProbe | C::ArrayScan => {
                unreachable!("the probe rule handled {strategy:?}")
            }
            // `x in range(...)` (#2641): an integer probe is O(1) arithmetic in
            // `zap_range_contains`, like CPython; any other number compares
            // with each element by `==` (CPython iterates for a non-int too).
            C::RangeProbe => {
                if matches!(
                    lt,
                    Ty::I8 | Ty::I16 | Ty::I32 | Ty::I64 | Ty::U8 | Ty::U16 | Ty::U32 | Ty::U64
                ) {
                    let x = self.coerce(l, lt, Ty::I64);
                    let unsigned = self.iconst(Ty::I64, i64::from(lt == Ty::U64));
                    let raw = self.new_value(Ty::I64);
                    self.emit(Inst::Call {
                        dest: Some(raw),
                        func: "zap_range_contains".to_string(),
                        args: vec![r, x, unsigned],
                    });
                    return Ok((self.nonzero(raw), Ty::I1));
                }
                let result = self.contains_result_slot();
                self.iterate_i64_indexed(r, Ty::Range, |s, ev, ety| {
                    let (eq, _) = s.binop(AstBin::Eq, ev, ety, l, lt)?;
                    s.contains_found_if(eq, result);
                    Ok(())
                })?;
                let d = self.load(result, Ty::I1);
                Ok((d, Ty::I1))
            }
            C::HeapProbe => {
                let Ty::Heap(elem) = rt else {
                    unreachable!("heap strategy on a heap")
                };
                Ok((self.heap_probe(r, elem, l, lt, false)?, Ty::I1))
            }
            // Membership: `x in <set>` -> `zap_set_contains_*`, normalized to
            // a bool.
            C::SetMember => {
                let Ty::Set(elem) = rt else {
                    unreachable!("set strategy on a set")
                };
                let (l, lt) = self.lift_optional_member(l, lt, elem);
                let (l, lt) = self.rekey_text_probe(l, lt, elem)?;
                if !self.key_member_ok(lt, elem, elem_kind(lt, &self.ctx.nested)?) {
                    return Err(err("'in' element has the wrong type for this set"));
                }
                let l = self.coerce_probe_key(l, lt, elem);
                let kfns = self.key_fn_args(elem)?;
                let word = self.new_value(Ty::I64);
                let mut cargs = vec![r, l];
                cargs.extend_from_slice(&kfns);
                // A float member canonicalizes + NaN-rejects in the runtime
                // (#803), so `x in s` may raise a catchable ValueError on a NaN
                // member.
                self.key_rt_call(
                    Some(word),
                    format!("zap_set_contains_{}", elem.key_suffix()),
                    cargs,
                    elem,
                );
                Ok((self.nonzero(word), Ty::I1))
            }
        }
    }

    /// `raw != 0` as a bool: the runtime membership probes return an int word.
    fn nonzero(&mut self, raw: Value) -> Value {
        let zero = self.iconst(Ty::I64, 0);
        let d = self.new_value(Ty::I1);
        self.emit(Inst::ICmp {
            dest: d,
            pred: CmpPred::Ne,
            lhs: raw,
            rhs: zero,
        });
        d
    }

    /// The `false`-initialized result slot of a scanning membership probe.
    fn contains_result_slot(&mut self) -> Value {
        let result = self.alloca(Ty::I1);
        let f = self.new_value(Ty::I1);
        self.emit(Inst::BConst {
            dest: f,
            val: false,
        });
        self.store(result, f);
        result
    }

    /// Inside a membership scan's loop body: when `eq` holds, store `true` in
    /// `result` and break out of the loop; otherwise continue.
    fn contains_found_if(&mut self, eq: Value, result: Value) {
        let then_bb = self.new_block();
        let cont_bb = self.new_block();
        self.set_term(Term::BrIf {
            cond: eq,
            then_bb,
            else_bb: cont_bb,
        });
        self.position(then_bb);
        let t = self.new_value(Ty::I1);
        self.emit(Inst::BConst { dest: t, val: true });
        self.store(result, t);
        let brk = self.loops.last().expect("in-iteration loop").brk;
        self.set_term(Term::Br(brk));
        self.position(cont_bb);
    }

    /// The `(base, offset, byte length)` triple of a text operand: a borrowed
    /// view's fields, or a whole `str` / `bytes` (offset 0, its byte length).
    fn text_triple(&mut self, v: Value, t: Ty) -> (Value, Value, Value) {
        if let Ty::Struct(sid) = t {
            if self.is_any_view_sid(sid) {
                return self.view_fields(v, sid);
            }
        }
        let zero = self.iconst(Ty::I64, 0);
        let len = self.new_value(Ty::I64);
        self.emit(Inst::Call {
            dest: Some(len),
            func: "zap_str_len".to_string(),
            args: vec![v],
        });
        (v, zero, len)
    }

    /// `needle in haystack` where either side is a borrowed view (#2641):
    /// `zap_strview_contains` over the two byte ranges.
    fn view_contains(
        &mut self,
        haystack: Value,
        ht: Ty,
        needle: Value,
        nt: Ty,
    ) -> Result<(Value, Ty), LowerError> {
        let (hb, ho, hl) = self.text_triple(haystack, ht);
        let (nb, no, nl) = self.text_triple(needle, nt);
        let raw = self.new_value(Ty::I64);
        self.emit(Inst::Call {
            dest: Some(raw),
            func: "zap_strview_contains".to_string(),
            args: vec![hb, ho, hl, nb, no, nl],
        });
        Ok((self.nonzero(raw), Ty::I1))
    }

    /// An integer or `bool` byte-value probe widened to `int64` (#2641,
    /// #2700). A probe that can hold a value outside 0..=255 is range-checked
    /// first by `zap_byte_probe_check`, which raises CPython's `ValueError:
    /// byte must be in range(0, 256)` (#2679); a `bool` or `uint8` always
    /// fits. Any other probe type is rejected (sema reports it first).
    fn byte_probe(&mut self, l: Value, lt: Ty, what: &str) -> Result<Value, LowerError> {
        match lt {
            Ty::I1 | Ty::U8 => Ok(self.coerce(l, lt, Ty::I64)),
            Ty::I8 | Ty::I16 | Ty::I32 | Ty::I64 | Ty::U16 | Ty::U32 | Ty::U64 => {
                let v = self.coerce(l, lt, Ty::I64);
                let checked = self.new_value(Ty::I64);
                self.throwing_call(Some(checked), "zap_byte_probe_check", vec![v]);
                Ok(checked)
            }
            _ => Err(err(format!(
                "'in' on {what} expects an int or bool (a byte value) on the left"
            ))),
        }
    }

    /// `needle in haystack` over two bytes-like values (#2700): a subsequence
    /// search of the probe's bytes, `zap_strview_contains` over the two byte
    /// ranges. A `bytearray` side is read through a `bytes` snapshot
    /// (`zap_bytearray_to_bytes`), since its buffer is not a `ZapStr`.
    fn bytes_like_contains(
        &mut self,
        haystack: Value,
        ht: Ty,
        needle: Value,
        nt: Ty,
    ) -> Result<(Value, Ty), LowerError> {
        let (haystack, ht) = self.bytes_like_text(haystack, ht);
        let (needle, nt) = self.bytes_like_text(needle, nt);
        self.view_contains(haystack, ht, needle, nt)
    }

    /// A `bytearray` as a `bytes` snapshot; `bytes` / `bytesview` unchanged.
    fn bytes_like_text(&mut self, v: Value, t: Ty) -> (Value, Ty) {
        if t != Ty::ByteArray {
            return (v, t);
        }
        let b = self.new_value(Ty::Bytes);
        self.emit(Inst::Call {
            dest: Some(b),
            func: "zap_bytearray_to_bytes".to_string(),
            args: vec![v],
        });
        (b, Ty::Bytes)
    }

    /// The probe shape of a ZIR type (#2667, #2700), the lowering twin of
    /// `cap::sema_probe_shape`.
    fn probe_shape(&self, t: Ty) -> zapc_sema_types::cap::ProbeShape {
        use zapc_sema_types::cap::ProbeShape as P;
        match t {
            Ty::I8 | Ty::I16 | Ty::I32 | Ty::I64 | Ty::U8 | Ty::U16 | Ty::U32 | Ty::U64 => P::Int,
            Ty::I1 => P::Bool,
            Ty::F32 | Ty::F64 => P::Float,
            Ty::Bytes | Ty::ByteArray => P::BytesLike,
            Ty::Struct(sid) if self.is_bytesview_sid(sid) => P::BytesLike,
            Ty::Array(..) => P::Array,
            Ty::Py => P::Dynamic,
            _ => P::Other,
        }
    }

    /// `x in <array>` (#2667): NumPy's `(a == x).any()`, one
    /// `zap_array_contains(a, kind, iv, fv)` scan over every element. `kind`
    /// is 0 for a signed integer or `bool` (in `iv`), 1 for a `uint64` (its
    /// bits in `iv`), 2 for a float (in `fv`). It never raises.
    fn contains_array(&mut self, l: Value, lt: Ty, r: Value) -> Result<(Value, Ty), LowerError> {
        let (kind, iv, fv) = match lt {
            Ty::F32 | Ty::F64 => {
                let f = self.coerce(l, lt, Ty::F64);
                (2, self.iconst(Ty::I64, 0), f)
            }
            Ty::U64 => (1, self.coerce(l, lt, Ty::I64), self.fconst(Ty::F64, 0.0)),
            Ty::I1 | Ty::I8 | Ty::I16 | Ty::I32 | Ty::I64 | Ty::U8 | Ty::U16 | Ty::U32 => {
                (0, self.coerce(l, lt, Ty::I64), self.fconst(Ty::F64, 0.0))
            }
            _ => {
                return Err(err(
                    "'in <array>' requires a real number or bool on the left",
                ))
            }
        };
        let kind = self.iconst(Ty::I64, kind);
        let raw = self.new_value(Ty::I64);
        self.emit(Inst::Call {
            dest: Some(raw),
            func: "zap_array_contains".to_string(),
            args: vec![r, kind, iv, fv],
        });
        Ok((self.nonzero(raw), Ty::I1))
    }

    /// List membership: `x in <list>` — a list has no hash index, so this is
    /// a linear scan comparing each element to `x` for equality (ticket #399).
    /// The comparison routes through `binop(Eq, ..)`, so elements use the same
    /// equality semantics as `==` (numeric joins, `str` by contents, a
    /// struct's `__eq__`). Lowered in-IR like a `for` loop, breaking on the
    /// first match. A variadic tuple's frozen buffer is scanned the same way.
    fn contains_list_scan(
        &mut self,
        l: Value,
        lt: Ty,
        r: Value,
        elem: Elem,
    ) -> Result<(Value, Ty), LowerError> {
        let result = self.alloca(Ty::I1);
        let f = self.new_value(Ty::I1);
        self.emit(Inst::BConst {
            dest: f,
            val: false,
        });
        self.store(result, f);
        let idx = self.alloca(Ty::I64);
        let zero = self.iconst(Ty::I64, 0);
        self.store(idx, zero);

        let cond_bb = self.new_block();
        let body_bb = self.new_block();
        let incr_bb = self.new_block();
        let end_bb = self.new_block();

        self.set_term(Term::Br(cond_bb));
        self.position(cond_bb);
        let cur = self.load(idx, Ty::I64);
        let len = self.new_value(Ty::I64);
        self.emit(Inst::Call {
            dest: Some(len),
            func: "zap_list_len".to_string(),
            args: vec![r],
        });
        let c = self.new_value(Ty::I1);
        self.emit(Inst::ICmp {
            dest: c,
            pred: CmpPred::Lt,
            lhs: cur,
            rhs: len,
        });
        self.set_term(Term::BrIf {
            cond: c,
            then_bb: body_bb,
            else_bb: end_bb,
        });

        self.position(body_bb);
        let i = self.load(idx, Ty::I64);
        // Read the element back at its full type: a nested collection or
        // tuple element read as a bare `ptr` (a `str`) made `[1] in [[1]]`
        // a constant `False` (#2559).
        let ety = self.elem_ty(elem);
        let e = self.new_value(ety);
        self.emit(Inst::Call {
            dest: Some(e),
            func: format!("zap_list_get_{}", elem.val_suffix()),
            args: vec![r, i],
        });
        let (eq, _) = self.binop(AstBin::Eq, e, ety, l, lt)?;
        let found_bb = self.new_block();
        self.set_term(Term::BrIf {
            cond: eq,
            then_bb: found_bb,
            else_bb: incr_bb,
        });

        self.position(found_bb);
        let t = self.new_value(Ty::I1);
        self.emit(Inst::BConst { dest: t, val: true });
        self.store(result, t);
        self.set_term(Term::Br(end_bb));

        self.position(incr_bb);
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
        let d = self.load(result, Ty::I1);
        Ok((d, Ty::I1))
    }

    /// Membership `x in <bytes>` for a byte value (#1355): a linear scan
    /// reading each byte with `zap_bytes_index`, for the `needle` that
    /// [`Self::byte_probe`] checked (so `85 in b"UTC"` is true, `0 in b"UTC"`
    /// false). A subsequence probe is [`Self::bytes_like_contains`].
    fn contains_bytes(&mut self, needle: Value, r: Value) -> Result<(Value, Ty), LowerError> {
        let result = self.alloca(Ty::I1);
        let f = self.new_value(Ty::I1);
        self.emit(Inst::BConst {
            dest: f,
            val: false,
        });
        self.store(result, f);
        let idx = self.alloca(Ty::I64);
        let zero = self.iconst(Ty::I64, 0);
        self.store(idx, zero);

        let cond_bb = self.new_block();
        let body_bb = self.new_block();
        let incr_bb = self.new_block();
        let end_bb = self.new_block();

        self.set_term(Term::Br(cond_bb));
        self.position(cond_bb);
        let cur = self.load(idx, Ty::I64);
        let len = self.new_value(Ty::I64);
        self.emit(Inst::Call {
            dest: Some(len),
            func: "zap_str_len".to_string(),
            args: vec![r],
        });
        let c = self.new_value(Ty::I1);
        self.emit(Inst::ICmp {
            dest: c,
            pred: CmpPred::Lt,
            lhs: cur,
            rhs: len,
        });
        self.set_term(Term::BrIf {
            cond: c,
            then_bb: body_bb,
            else_bb: end_bb,
        });

        self.position(body_bb);
        let i = self.load(idx, Ty::I64);
        let byte = self.new_value(Ty::I64);
        self.emit(Inst::Call {
            dest: Some(byte),
            func: "zap_bytes_index".to_string(),
            args: vec![r, i],
        });
        let eq = self.new_value(Ty::I1);
        self.emit(Inst::ICmp {
            dest: eq,
            pred: CmpPred::Eq,
            lhs: byte,
            rhs: needle,
        });
        let found_bb = self.new_block();
        self.set_term(Term::BrIf {
            cond: eq,
            then_bb: found_bb,
            else_bb: incr_bb,
        });

        self.position(found_bb);
        let t = self.new_value(Ty::I1);
        self.emit(Inst::BConst { dest: t, val: true });
        self.store(result, t);
        self.set_term(Term::Br(end_bb));

        self.position(incr_bb);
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
        let d = self.load(result, Ty::I1);
        Ok((d, Ty::I1))
    }
}
