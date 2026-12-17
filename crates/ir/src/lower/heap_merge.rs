//! A lazy k-way merge using the standard iterator protocol and heap runtime.

use super::*;

const STEPS: u32 = 0;
const QUEUE: u32 = 1;
const REVERSE: u32 = 2;
const STARTED: u32 = 3;
const PENDING: u32 = 4;
const KEY: u32 = 5;

struct MergeLayout {
    state: u32,
    step_sig: u32,
    output: u32,
    priority: u32,
    entry: u32,
    element: Ty,
    key: Option<(u32, Ty)>,
}

impl MergeLayout {
    fn steps(&self) -> Ty {
        Ty::List(Elem::Func(self.step_sig))
    }

    fn queue(&self) -> Ty {
        Ty::Heap(Elem::Struct(self.entry))
    }
}

impl<'a> FnLower<'a> {
    pub(super) fn lower_heap_merge(
        &mut self,
        args: &[ast::Arg],
    ) -> Result<(Value, Ty), LowerError> {
        let mut iterators = Vec::new();
        let mut element = None;
        let mut key = None;
        let mut reverse = self.bconst(false);
        for arg in args {
            match arg.name.as_deref() {
                Some("key") if matches!(&arg.value, Expr::None(_)) => {}
                Some("key") if !iterators.is_empty() => {
                    let elem = list_elem_kind(element.unwrap(), &self.ctx.nested)?;
                    key = Some(self.lower_heap_key(&arg.value, elem, "merge", None)?);
                }
                Some("key") => {
                    // No elements will call the selector. Standalone callback
                    // expressions still evaluate at the call site.
                    if !matches!(
                        &arg.value,
                        Expr::Lambda { .. } | Expr::Name(..) | Expr::Attr { .. }
                    ) {
                        self.expr(&arg.value)?;
                    }
                }
                Some("reverse") => {
                    let (value, ty) = self.expr(&arg.value)?;
                    if ty != Ty::I1 {
                        return Err(err("heap.merge() reverse= must be bool"));
                    }
                    reverse = value;
                }
                Some(name) => return Err(err(format!("unknown heap.merge() keyword '{name}'"))),
                None if matches!(&arg.value, Expr::List(items, _) | Expr::Tuple(items, _) if items.is_empty()) =>
                    {}
                None => {
                    let (value, Ty::Struct(sid)) = self.lower_iter_builtin(&arg.value)? else {
                        return Err(err("heap.merge() needs an iterator"));
                    };
                    let item = match self.next_form(sid)? {
                        NextForm::CommaOk { elem, .. } | NextForm::StopIter { elem } => elem,
                    };
                    if element.is_some_and(|previous| previous != item) {
                        return Err(err(format!(
                            "heap.merge() inputs must have a common element type, found {} and {}",
                            self.render_ty(&element.unwrap()),
                            self.render_ty(&item)
                        )));
                    }
                    element = Some(item);
                    iterators.push((value, sid));
                }
            }
        }
        let element = element.unwrap_or(Ty::I64);
        let key_ty = key.map(|(_, _, _, ret)| ret).unwrap_or(element);
        let output = self.ctx.tuples.borrow_mut().intern(vec![element, Ty::I1]);
        let priority = self.ctx.tuples.borrow_mut().intern(vec![key_ty, Ty::I64]);
        let entry = self
            .ctx
            .tuples
            .borrow_mut()
            .intern(vec![Ty::Struct(priority), element]);
        let step_sig = self
            .ctx
            .fn_sigs
            .borrow_mut()
            .intern(vec![], Ty::Struct(output));
        let mut fields = vec![
            Ty::List(Elem::Func(step_sig)),
            Ty::Heap(Elem::Struct(entry)),
            Ty::I1,
            Ty::I1,
            Ty::I64,
        ];
        if let Some((_, sig, _, _)) = key {
            fields.push(Ty::Func(sig));
        }
        let state = self.ctx.tuples.borrow_mut().push_layout(fields);
        self.ctx.closure_env_sids.borrow_mut().push(state);
        let layout = MergeLayout {
            state,
            step_sig,
            output,
            priority,
            entry,
            element,
            key: key.map(|(_, sig, param, _)| (sig, param)),
        };
        let next = format!("$heap_merge${state}$next");
        let fill = format!("$heap_merge${state}$fill");
        let cmp = format!("$heap_merge${state}$cmp");

        // Empty merges need no ordering (for example merge(key=len)).
        self.build_merge_cmp(&layout, &cmp)?;
        self.build_merge_fill(&layout, &fill)?;
        self.build_merge_next(&layout, &next, &fill);
        self.ctx.genexpr_iters.borrow_mut().insert(
            state,
            GenExprIter {
                next_fn: next,
                next_tuple_sid: output,
                elem: element,
            },
        );

        let steps = self.merge_call(layout.steps(), "zap_list_new", vec![]);
        for (iterator, sid) in iterators {
            let step = self.merge_step(iterator, sid, &layout)?;
            self.emit(Inst::Call {
                dest: None,
                func: "zap_list_push_ptr".into(),
                args: vec![steps, step],
            });
        }
        let cmpfn = self.new_value(Ty::Ptr);
        self.emit(Inst::FuncAddr {
            dest: cmpfn,
            func: cmp,
        });
        let dir = self.coerce(reverse, Ty::I1, Ty::I64);
        let queue = self.merge_call(layout.queue(), "zap_heap_new_cmp", vec![dir, cmpfn]);
        let pending = self.iconst(Ty::I64, -1);
        let started = self.bconst(false);
        let mut fields = vec![steps, queue, reverse, started, pending];
        if let Some((value, ..)) = key {
            fields.push(value);
        }
        Ok((self.merge_record(state, fields), Ty::Struct(state)))
    }

    fn build_merge_cmp(&self, layout: &MergeLayout, name: &str) -> Result<(), LowerError> {
        let entry = Ty::Struct(layout.entry);
        let mut b = FnLower::new(
            name.into(),
            vec![entry, entry],
            Ty::I64,
            false,
            true,
            self.sigs,
            self.ctx,
        );
        let ty = Ty::Struct(layout.priority);
        let a = b.field_get(0, layout.entry, 0, ty);
        let c = b.field_get(1, layout.entry, 0, ty);
        let order = b.heap_compare(a, c, ty)?;
        b.set_term(Term::Ret(Some(order)));
        self.ctx.generated.borrow_mut().push(b.func);
        Ok(())
    }

    /// Obtain one head from the requested input and cache its projected key.
    fn build_merge_fill(&self, layout: &MergeLayout, name: &str) -> Result<(), LowerError> {
        let state = Ty::Struct(layout.state);
        let mut b = FnLower::new(
            name.into(),
            vec![state, Ty::I64],
            Ty::Void,
            false,
            true,
            self.sigs,
            self.ctx,
        );
        let steps = b.field_get(0, layout.state, STEPS, layout.steps());
        let step = b.merge_call(
            Ty::Func(layout.step_sig),
            "zap_list_get_ptr",
            vec![steps, 1],
        );
        let (result, _) = b.emit_closure_call(step, layout.step_sig, vec![])?;
        let ready = b.field_get(result, layout.output, 1, Ty::I1);
        let append = b.new_block();
        let done = b.new_block();
        b.set_term(Term::BrIf {
            cond: ready,
            then_bb: append,
            else_bb: done,
        });
        b.position(append);
        let item = b.field_get(result, layout.output, 0, layout.element);
        let key = if let Some((sig, param)) = layout.key {
            let selector = b.field_get(0, layout.state, KEY, Ty::Func(sig));
            let arg = b.coerce(item, layout.element, param);
            // The selector's result is held in the priority record past the
            // next call of this site (#2508): an inline tuple key is a stack
            // spill, so the record keeps a heap copy.
            let (k, kt) = b.emit_closure_call(selector, sig, vec![arg])?;
            b.persist_inline_aggregate(k, kt)
        } else {
            item
        };
        let reverse = b.field_get(0, layout.state, REVERSE, Ty::I1);
        // A max heap reverses the whole comparison, so reverse the input
        // index first to keep equal keys in input-argument order.
        let index = b.merge_index(1, reverse);
        let priority = b.merge_record(layout.priority, vec![key, index]);
        let entry = b.merge_record(layout.entry, vec![priority, item]);
        let entry = b.box_elem_for_store(entry, Ty::Struct(layout.entry));
        let queue = b.field_get(0, layout.state, QUEUE, layout.queue());
        b.throwing_call(None, "zap_heap_push_ptr", vec![queue, entry]);
        b.set_term(Term::Br(done));
        b.position(done);
        b.set_term(Term::Ret(None));
        self.ctx.generated.borrow_mut().push(b.func);
        Ok(())
    }

    fn build_merge_next(&self, layout: &MergeLayout, name: &str, fill: &str) {
        let state = Ty::Struct(layout.state);
        let mut b = FnLower::new(
            name.into(),
            vec![state],
            Ty::Struct(layout.output),
            false,
            true,
            self.sigs,
            self.ctx,
        );
        let zero = b.iconst(Ty::I64, 0);
        let minus_one = b.iconst(Ty::I64, -1);
        let cursor = b.alloca(Ty::I64);
        let initialize = b.new_block();
        let condition = b.new_block();
        let load_head = b.new_block();
        let resume = b.new_block();
        let refill = b.new_block();
        let ready = b.new_block();
        let emit = b.new_block();
        let done = b.new_block();
        let started = b.field_get(0, layout.state, STARTED, Ty::I1);
        b.set_term(Term::BrIf {
            cond: started,
            then_bb: resume,
            else_bb: initialize,
        });

        b.position(initialize);
        let yes = b.bconst(true);
        b.emit(Inst::FieldSet {
            base: 0,
            sid: layout.state,
            idx: STARTED,
            val: yes,
        });
        let steps = b.field_get(0, layout.state, STEPS, layout.steps());
        let length = b.merge_call(Ty::I64, "zap_list_len", vec![steps]);
        b.store(cursor, zero);
        b.set_term(Term::Br(condition));
        b.position(condition);
        let index = b.load(cursor, Ty::I64);
        let more = b.merge_test(CmpPred::Lt, index, length);
        b.set_term(Term::BrIf {
            cond: more,
            then_bb: load_head,
            else_bb: ready,
        });
        b.position(load_head);
        b.throwing_call(None, fill, vec![0, index]);
        let one = b.iconst(Ty::I64, 1);
        let following = b.new_value(Ty::I64);
        b.emit(Inst::Bin {
            dest: following,
            op: BinOp::Add,
            lhs: index,
            rhs: one,
        });
        b.store(cursor, following);
        b.set_term(Term::Br(condition));

        b.position(resume);
        let pending = b.field_get(0, layout.state, PENDING, Ty::I64);
        let has_pending = b.merge_test(CmpPred::Ge, pending, zero);
        b.set_term(Term::BrIf {
            cond: has_pending,
            then_bb: refill,
            else_bb: ready,
        });
        b.position(refill);
        b.emit(Inst::FieldSet {
            base: 0,
            sid: layout.state,
            idx: PENDING,
            val: minus_one,
        });
        b.throwing_call(None, fill, vec![0, pending]);
        b.set_term(Term::Br(ready));

        b.position(ready);
        let queue = b.field_get(0, layout.state, QUEUE, layout.queue());
        let length = b.merge_call(Ty::I64, "zap_heap_len", vec![queue]);
        let available = b.merge_test(CmpPred::Gt, length, zero);
        b.set_term(Term::BrIf {
            cond: available,
            then_bb: emit,
            else_bb: done,
        });
        b.position(emit);
        let entry = b.new_value(Ty::Struct(layout.entry));
        b.throwing_call(Some(entry), "zap_heap_pop_ptr", vec![queue]);
        let priority = b.field_get(entry, layout.entry, 0, Ty::Struct(layout.priority));
        let index = b.field_get(priority, layout.priority, 1, Ty::I64);
        let reverse = b.field_get(0, layout.state, REVERSE, Ty::I1);
        let index = b.merge_index(index, reverse);
        b.emit(Inst::FieldSet {
            base: 0,
            sid: layout.state,
            idx: PENDING,
            val: index,
        });
        let item = b.field_get(entry, layout.entry, 1, layout.element);
        let yes = b.bconst(true);
        let result = b.merge_record(layout.output, vec![item, yes]);
        b.set_term(Term::Ret(Some(result)));

        b.position(done);
        let result = b.merge_record(layout.output, vec![]);
        b.set_term(Term::Ret(Some(result)));
        self.ctx.generated.borrow_mut().push(b.func);
    }

    /// Normalize both forms of __next__ to the comma-ok closure interface.
    fn merge_step(
        &mut self,
        iterator: Value,
        sid: u32,
        layout: &MergeLayout,
    ) -> Result<Value, LowerError> {
        let iter_ty = Ty::Struct(sid);
        let env = self.env_sid_for(&[iter_ty]);
        let sym = format!("$heap_merge${}$step${env}", layout.state);
        let mut b = FnLower::new(
            sym.clone(),
            vec![Ty::Struct(env)],
            Ty::Struct(layout.output),
            false,
            true,
            self.sigs,
            self.ctx,
        );
        let iter = b.field_get(0, env, 1, iter_ty);
        let next = self
            .ctx
            .genexpr_iters
            .borrow()
            .get(&sid)
            .map(|it| it.next_fn.clone())
            .unwrap_or_else(|| format!("{}____next__", self.ctx.names[sid as usize]));
        match self.next_form(sid)? {
            NextForm::CommaOk { .. } => {
                let value = b.new_value(Ty::Struct(layout.output));
                b.throwing_call(Some(value), &next, vec![iter]);
                b.set_term(Term::Ret(Some(value)));
            }
            NextForm::StopIter { elem } => {
                let catch = b.new_block();
                let done = b.new_block();
                let rethrow = b.new_block();
                b.landing_pads.push(catch);
                let value = b.new_value(elem);
                b.throwing_call(Some(value), &next, vec![iter]);
                b.landing_pads.pop();
                let yes = b.bconst(true);
                let tup = b.merge_record(layout.output, vec![value, yes]);
                b.set_term(Term::Ret(Some(tup)));

                b.position(catch);
                let exception = b.new_value(Ty::Ptr);
                b.emit(Inst::LandingPad { dest: exception });
                let stop_iteration = b.iconst(Ty::I64, 11);
                let is_stop = b.merge_call(
                    Ty::I64,
                    "zap_exception_is_a",
                    vec![exception, stop_iteration],
                );
                let zero = b.iconst(Ty::I64, 0);
                let stopped = b.merge_test(CmpPred::Ne, is_stop, zero);
                b.emit_end_catch();
                b.set_term(Term::BrIf {
                    cond: stopped,
                    then_bb: done,
                    else_bb: rethrow,
                });
                b.position(rethrow);
                b.throwing_call(None, "zap_raise", vec![exception]);
                b.set_term(Term::Unreachable);
                b.position(done);
                let tup = b.merge_record(layout.output, vec![]);
                b.set_term(Term::Ret(Some(tup)));
            }
        }
        self.ctx.generated.borrow_mut().push(b.func);
        let step = self.new_value(Ty::Func(layout.step_sig));
        self.emit(Inst::ClosureMake {
            dest: step,
            func: sym,
            env_sid: env,
            captures: vec![iterator],
        });
        Ok(step)
    }

    fn merge_call(&mut self, ty: Ty, func: &str, args: Vec<Value>) -> Value {
        let dest = self.new_value(ty);
        self.emit(Inst::Call {
            dest: Some(dest),
            func: func.into(),
            args,
        });
        dest
    }

    fn merge_record(&mut self, sid: u32, values: Vec<Value>) -> Value {
        let dest = self.new_value(Ty::Struct(sid));
        self.emit(Inst::StructNew { dest, sid });
        for (index, val) in values.into_iter().enumerate() {
            self.emit(Inst::FieldSet {
                base: dest,
                sid,
                idx: index as u32,
                val,
            });
        }
        dest
    }

    fn merge_test(&mut self, pred: CmpPred, lhs: Value, rhs: Value) -> Value {
        let dest = self.new_value(Ty::I1);
        self.emit(Inst::ICmp {
            dest,
            pred,
            lhs,
            rhs,
        });
        dest
    }

    fn merge_index(&mut self, index: Value, reverse: Value) -> Value {
        let negative = self.new_value(Ty::I64);
        self.emit(Inst::Un {
            dest: negative,
            op: UnOp::Neg,
            val: index,
        });
        let dest = self.new_value(Ty::I64);
        self.emit(Inst::Select {
            dest,
            cond: reverse,
            a: negative,
            b: index,
        });
        dest
    }
}
