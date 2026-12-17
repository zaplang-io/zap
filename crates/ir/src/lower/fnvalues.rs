//! First-class function values lowering (I#163).
//!
//! Closures and function values: the shared captureless closure-record struct,
//! per-capture env struct interning, lambda lowering and the lifted-lambda
//! function builder, plus the `fnval`/wrapper plumbing a bare function name
//! lowers to. Extracted verbatim from `lower.rs` (#1126); a child module of
//! `lower`, so these `impl super::FnLower` methods still see its private items
//! for free (`use super::*` re-exposes the parent scope).

use super::*;

pub(super) struct LambdaCaptures {
    names: Vec<String>,
    values: Vec<Value>,
    types: Vec<Ty>,
}

impl<'a> FnLower<'a> {
    /// The shared `{code_ptr}` closure-record struct id for a captureless
    /// function value, interned once and reused.
    fn captureless_env_sid(&self) -> u32 {
        if let Some(sid) = *self.ctx.captureless_env.borrow() {
            return sid;
        }
        let sid = self.ctx.tuples.borrow_mut().push_layout(vec![Ty::Ptr]);
        self.ctx.closure_env_sids.borrow_mut().push(sid);
        *self.ctx.captureless_env.borrow_mut() = Some(sid);
        sid
    }

    /// The closure-record struct id `{code_ptr, cap_tys…}` for a value capturing
    /// `cap_tys` (the captureless one when empty).
    pub(super) fn env_sid_for(&self, cap_tys: &[Ty]) -> u32 {
        if cap_tys.is_empty() {
            return self.captureless_env_sid();
        }
        let mut fields = Vec::with_capacity(cap_tys.len() + 1);
        fields.push(Ty::Ptr);
        fields.extend_from_slice(cap_tys);
        let sid = self.ctx.tuples.borrow_mut().push_layout(fields);
        self.ctx.closure_env_sids.borrow_mut().push(sid);
        sid
    }

    /// A fresh unique name for a compiler-generated closure function (I#163).
    fn fresh_closure_name(&self) -> String {
        let mut c = self.ctx.closure_counter.borrow_mut();
        let n = *c;
        *c += 1;
        format!("$closure${n}")
    }

    /// Build a first-class function value from a bare top-level function
    /// (I#163): generate (once) a wrapper whose code pointer takes the implicit
    /// env and calls the function, then emit the captureless closure record.
    pub(super) fn fnval_of_name(&mut self, fname: &str) -> Result<(Value, Ty), LowerError> {
        let (params, ret) = self
            .sigs
            .get(fname)
            .cloned()
            .ok_or_else(|| err(format!("unknown function '{fname}'")))?;
        let sig_idx = self.ctx.fn_sigs.borrow_mut().intern(params.clone(), ret);
        let (wname, env_sid) = self.make_fnval_wrapper(fname, &params, ret);
        let dest = self.new_value(Ty::Func(sig_idx));
        self.emit(Inst::ClosureMake {
            dest,
            func: wname,
            env_sid,
            captures: Vec::new(),
        });
        Ok((dest, Ty::Func(sig_idx)))
    }

    /// Lower an argument coerced to a `cfn[(A,B)->R]` C function pointer (C FFI,
    /// FFI-6 / #546) to a bare C-ABI code ADDRESS (`Ty::CPtr`), never a closure
    /// record. Sema (ZAP5160/5161) has already guaranteed `arg` is a bare
    /// top-level `def` name or an `extern "c"` function name of a matching
    /// signature. For an `extern` name the address is the raw C symbol (no
    /// trampoline — it is already a C function). For a Zap `def` the address is a
    /// synthesized `<f>$cfn` reverse-boundary trampoline. Returns the address
    /// value, or `None` if `arg` is not a recognizable bare function name (in
    /// which case the caller falls back to the ordinary coercion path, which will
    /// surface the problem).
    pub(super) fn lower_cfn_arg(
        &mut self,
        arg: &Expr,
        target_sig: Option<&CfnTargetSig>,
    ) -> Option<Value> {
        // Capturing-closure callback (C FFI, FFI-6a / #2259): a `lambda` literal or
        // a local `fn(...) -> ...` value becomes a `cfn` by carrying its captured
        // environment across the C boundary through an FFI-4 rooted handle. Unlike
        // a bare `def` (a static trampoline suffices), a closure has a per-INSTANCE
        // env a static thunk cannot reach, so each such argument is a SITE with its
        // own rooted-slot global and synthesized thunk (`emit_closure_cfn_site`).
        // Checked on the RAW `arg` (a closure is never an `ffi.callback(...)`
        // wrapper — sema keeps `on_uncaught` sentinels a bare-`def` feature in v1),
        // so the ordinary bare-name path below is reached only for a `def`/`extern`
        // name or an `ffi.callback(...)` wrapper, exactly as in FFI-6.
        match arg {
            // A `lambda` is typed from the expected `cfn` signature (sema left it
            // `Unknown`): intern that signature and lower the lambda to a closure
            // record against it (captures resolved in the enclosing scope).
            Expr::Lambda { params, body, .. } => {
                let (ptys, ret) = target_sig?;
                let sig_idx = self.ctx.fn_sigs.borrow_mut().intern(ptys.clone(), *ret);
                let (clo, _) = self.lower_lambda(params, body, sig_idx).ok()?;
                return Some(self.emit_closure_cfn_site(clo, sig_idx));
            }
            // A local binding that holds a first-class function value: load it and
            // root THAT value. Its own interned signature is authoritative (sema
            // ZAP5161 has already proven it matches the `cfn` target). A local of a
            // non-`Func` type, or a bare top-level `def`/`extern` name (never a
            // local), is not matched here and falls through below.
            Expr::Name(n, _) => {
                if let Some((slot, Ty::Func(sig_idx))) = self.lookup(n) {
                    let clo = self.load(slot, Ty::Func(sig_idx));
                    return Some(self.emit_closure_cfn_site(clo, sig_idx));
                }
            }
            _ => {}
        }
        // Unwrap an `ffi.callback(f, on_uncaught=<lit>)` error-return sentinel
        // wrapper (C FFI, FFI-6b / #2260): the callback is the inner bare name and
        // the sentinel decides the landing-pad behaviour. A bare name (no wrapper)
        // keeps the FFI-6 abort-on-uncaught default. Sema (ZAP5169) has already
        // validated the wrapper shape and the sentinel's type vs the return.
        let (name_expr, wrapped, uncaught_lit) = match unwrap_ffi_callback(arg) {
            Some((inner, lit)) => (inner, true, lit),
            None => (arg, false, None),
        };
        let name = match name_expr {
            Expr::Name(n, _) => n.clone(),
            _ => return None,
        };
        // A local binding of the same name is a value, not a top-level function.
        if self.lookup(&name).is_some() {
            return None;
        }
        if !self.sigs.contains_key(&name) {
            return None;
        }
        // An `extern "c"` function's own address is already a C-ABI code pointer:
        // take the raw symbol, no trampoline. A sentinel never applies to an
        // extern (it is raw C, it cannot raise a Zap exception) — sema rejected
        // `ffi.callback(<extern>)`, so `wrapped` is never true here for an extern.
        let symbol = if self.ctx.extern_c.contains(&name) {
            name.clone()
        } else {
            let (params, ret) = self.sigs.get(&name).cloned().unwrap();
            let uncaught = classify_cb_uncaught(&ret, wrapped, uncaught_lit);
            self.make_cfn_trampoline(&name, &params, ret, uncaught)
        };
        let dest = self.new_value(Ty::CPtr);
        self.emit(Inst::FuncAddr { dest, func: symbol });
        Some(dest)
    }

    /// Generate (once per source function) the C-ABI reverse-boundary trampoline
    /// `<f>$cfn(args…)` a C library calls as a callback (C FFI, FFI-6 / #546; §6).
    /// It is the FFI-3 Zap→C boundary run in reverse:
    ///
    /// ```text
    ///   zap_ffi_cb_enter()          ; register this (possibly C-spawned) thread as
    ///                               ; a GC mutator + leave the GC-safe state, BEFORE
    ///                               ; any Zap heap access (§7 reverse boundary)
    ///   r = invoke f(args…) unwind lp   ; run the user callback
    ///   zap_ffi_cb_leave()          ; back to C: mark GC-safe (flush roots, BLOCKED)
    ///   ret r
    /// lp:
    ///   landingpad                  ; an uncaught Zap exception cannot unwind into a
    ///   ...                         ; C frame. With the default (`CbUncaught::Abort`)
    ///                               ; `zap_ffi_cb_abort()` + `unreachable` terminates.
    ///                               ; With a sentinel (FFI-6b / #2260) the pad instead
    ///                               ; balances the catch (`zap_eh_end_catch`), marks
    ///                               ; GC-safe (`zap_ffi_cb_leave`), and returns the
    ///                               ; caller-chosen sentinel to C — the same device
    ///                               ; the coroutine-uncaught path uses (codegen).
    /// ```
    ///
    /// The trampoline's address is handed to C (via `Inst::FuncAddr`), so it is a
    /// bare C code pointer, never a closure record — the I#163 fn-value model is
    /// untouched. Memoized once per `(source def, sentinel)`: the wrapper name
    /// encodes the sentinel, so a `def` used both with and without a sentinel gets
    /// distinct trampolines and the no-sentinel one stays byte-identical to FFI-6.
    fn make_cfn_trampoline(
        &self,
        fname: &str,
        params: &[Ty],
        ret: Ty,
        uncaught: CbUncaught,
    ) -> String {
        let wname = match uncaught {
            CbUncaught::Abort => format!("{fname}$cfn"),
            // `-` is not a C identifier char: a negative sentinel renders as `m`.
            CbUncaught::SwallowInt(n) => format!("{fname}$cfn_i{n}").replace('-', "m"),
            CbUncaught::SwallowNull => format!("{fname}$cfn_null"),
            CbUncaught::SwallowVoid => format!("{fname}$cfn_void"),
        };
        if self.ctx.cfn_trampolines.borrow().contains_key(&wname) {
            return wname;
        }
        let mut lf = FnLower::new(
            wname.clone(),
            params.to_vec(),
            ret,
            false,
            false,
            self.sigs,
            self.ctx,
        );
        // Values 0..n are the incoming callback arguments (C-ABI params; no env).
        let argvals: Vec<Value> = (0..params.len() as u32).collect();
        // Reverse boundary IN: register the thread + become an ACTIVE mutator
        // BEFORE touching any Zap object.
        lf.emit(Inst::Call {
            dest: None,
            func: "zap_ffi_cb_enter".to_string(),
            args: vec![],
        });
        // Call the user callback on the exception edge: an uncaught raise lands in
        // `lp` (abort or sentinel), never unwinding into the C caller's frame.
        let lp = lf.new_block();
        let dest = if ret == Ty::Void {
            None
        } else {
            Some(lf.new_value(ret))
        };
        lf.used_lps.insert(lp);
        lf.emit(Inst::Invoke {
            dest,
            func: fname.to_string(),
            args: argvals,
            unwind: lp,
        });
        // Normal return: reverse boundary OUT (mark GC-safe), then return the
        // callback's result to C.
        lf.emit(Inst::Call {
            dest: None,
            func: "zap_ffi_cb_leave".to_string(),
            args: vec![],
        });
        lf.set_term(Term::Ret(dest));
        // Landing pad: an uncaught exception reaches the C boundary.
        lf.position(lp);
        let exc = lf.new_value(Ty::Ptr);
        lf.emit(Inst::LandingPad { dest: exc });
        match uncaught {
            // v1 default: mid-unwind on a possibly foreign thread we do NOT
            // allocate or re-enter Zap — `zap_ffi_cb_abort` prints a fixed
            // diagnostic and terminates.
            CbUncaught::Abort => {
                lf.emit(Inst::Call {
                    dest: None,
                    func: "zap_ffi_cb_abort".to_string(),
                    args: vec![],
                });
                lf.set_term(Term::Unreachable);
            }
            // FFI-6b (#2260): swallow the exception and return the caller-chosen
            // sentinel to C instead of aborting. `zap_eh_end_catch` balances the
            // `__cxa_begin_catch` the landing pad began (so the caught exception
            // object is released and later GC-collected — v1 drops it silently;
            // surfacing it, by stash/log/retrieve, is a deliberate future option).
            // `zap_ffi_cb_leave` marks the thread GC-safe exactly as on the normal
            // return edge — the reverse-boundary GC re-entry (`zap_ffi_cb_enter`)
            // is unchanged. Then return the typed sentinel constant.
            sentinel => {
                lf.emit(Inst::Call {
                    dest: None,
                    func: "zap_eh_end_catch".to_string(),
                    args: vec![],
                });
                lf.emit(Inst::Call {
                    dest: None,
                    func: "zap_ffi_cb_leave".to_string(),
                    args: vec![],
                });
                let sent = match sentinel {
                    CbUncaught::SwallowInt(n) => {
                        let d = lf.new_value(ret);
                        lf.emit(Inst::IConst { dest: d, val: n });
                        Some(d)
                    }
                    CbUncaught::SwallowNull => {
                        let d = lf.new_value(ret);
                        lf.emit(Inst::NullConst { dest: d });
                        Some(d)
                    }
                    // Void callback: nothing to return — just swallow and return.
                    CbUncaught::SwallowVoid => None,
                    CbUncaught::Abort => unreachable!("handled above"),
                };
                lf.set_term(Term::Ret(sent));
            }
        }
        self.ctx.generated.borrow_mut().push(lf.func);
        self.ctx
            .cfn_trampolines
            .borrow_mut()
            .insert(wname.clone(), wname.clone());
        wname
    }

    /// Emit a capturing-closure `cfn` coercion SITE (C FFI, FFI-6a / #2259) and
    /// return the bare C-ABI address C receives. `clo` is the already-lowered
    /// closure record (`Ty::Func(sig_idx)`); `sig_idx` its interned signature.
    ///
    /// Each site owns a module-global `int64` slot holding the FFI-4 handle id of
    /// the live closure, plus a synthesized per-site thunk `__zap_cfn_site<K>`
    /// whose address (never the closure record — `cfn` stays disjoint from
    /// `Ty::Func`) is handed to C. At the site, in the GC-ACTIVE caller:
    ///
    /// ```text
    ///   old = load slotK                 ; the previous handle (0 on first use)
    ///   zap_ffi_unroot(old)              ; release it (a safe no-op when old == 0)
    ///   h   = zap_ffi_root(clo)          ; root the closure BEFORE C can call it,
    ///   store slotK = h                  ; so its env survives a forced GC
    ///   &__zap_cfn_site<K>               ; the bare C-ABI address
    /// ```
    ///
    /// The root (scanned by `zap_gc_mark` over the FFI root table) keeps the
    /// closure and its captures alive for as long as the slot holds the id; the
    /// thunk re-derefs the live root on every call. DOCUMENTED LIMITATION
    /// (c-ffi.md §6): exactly ONE live closure per site — re-coercing the same site
    /// (e.g. registering in a loop) releases the prior handle and keeps only the
    /// last. A register-and-keep-many user wants the non-capturing `def` +
    /// `ffi.root(userdata)` pattern instead. At most one inert leaked handle per
    /// site (bounded) when the site is never re-coerced to retire it.
    fn emit_closure_cfn_site(&mut self, clo: Value, sig_idx: u32) -> Value {
        let k = {
            let mut c = self.ctx.cfn_site_counter.borrow_mut();
            let n = *c;
            *c += 1;
            n
        };
        // A plain `int64` slot (the handle id, NOT a GC pointer): zero-initialized
        // by codegen, never registered as a GC root (`is_ptr` is false for I64), so
        // the closure is kept alive only by the FFI root table — exactly the intent.
        let slot_idx = self
            .ctx
            .add_global(&format!("__zap_cfn_slot{k}"), Ty::I64, false);
        let slotaddr = self.new_value(Ty::Ptr);
        self.emit(Inst::GlobalAddr {
            dest: slotaddr,
            idx: slot_idx,
        });
        let old = self.load(slotaddr, Ty::I64);
        self.emit(Inst::Call {
            dest: None,
            func: "zap_ffi_unroot".to_string(),
            args: vec![old],
        });
        let h = self.new_value(Ty::I64);
        self.emit(Inst::Call {
            dest: Some(h),
            func: "zap_ffi_root".to_string(),
            args: vec![clo],
        });
        self.store(slotaddr, h);
        let thunk = self.make_closure_cfn_thunk(k, sig_idx, slot_idx);
        let dest = self.new_value(Ty::CPtr);
        self.emit(Inst::FuncAddr { dest, func: thunk });
        dest
    }

    /// Generate the per-site C-ABI reverse-boundary thunk `__zap_cfn_site<K>` for a
    /// capturing-closure `cfn` coercion (C FFI, FFI-6a / #2259). It is the FFI-6
    /// `<f>$cfn` trampoline with the static callee replaced by the LIVE closure the
    /// site's rooted slot names:
    ///
    /// ```text
    ///   zap_ffi_cb_enter()               ; register this (possibly C-spawned)
    ///                                    ; thread as a GC mutator FIRST
    ///   h   = load slotK                 ; the current handle id
    ///   clo = zap_ffi_deref(h)           ; the rooted closure record (Ty::Func)
    ///   r   = invoke clo(args…) unwind lp ; call the closure (reloads captures)
    ///   zap_ffi_cb_leave()               ; mark GC-safe on the way back to C
    ///   ret r
    /// lp:
    ///   landingpad; zap_ffi_cb_abort(); unreachable   ; an uncaught raise aborts
    /// ```
    ///
    /// `zap_ffi_deref` is a plain (non-throwing) call here: the site stores a valid
    /// handle immediately before handing C the address and keeps it valid for the
    /// slot's lifetime, so the deref never hits the stale/released error path (a
    /// `from_handle` on a user-supplied token stays a `throwing_call`). The closure
    /// call uses the exception edge so an uncaught raise lands at `lp` (abort in
    /// v1), never unwinding into the C caller's frame — capturing-closure callbacks
    /// keep the FFI-6 abort-on-uncaught default (catch inside the closure).
    fn make_closure_cfn_thunk(&self, k: u32, sig_idx: u32, slot_idx: u32) -> String {
        let wname = format!("__zap_cfn_site{k}");
        let sig = self.ctx.fn_sigs.borrow().get(sig_idx).clone();
        let params = sig.params.clone();
        let ret = sig.ret;
        let mut lf = FnLower::new(
            wname.clone(),
            params.clone(),
            ret,
            false,
            false,
            self.sigs,
            self.ctx,
        );
        // Values 0..n are the incoming callback arguments (C-ABI params; no env).
        let argvals: Vec<Value> = (0..params.len() as u32).collect();
        // Reverse boundary IN: become an ACTIVE mutator BEFORE touching any heap.
        lf.emit(Inst::Call {
            dest: None,
            func: "zap_ffi_cb_enter".to_string(),
            args: vec![],
        });
        // Recover the live closure the site rooted (slot -> handle id -> record).
        let slotaddr = lf.new_value(Ty::Ptr);
        lf.emit(Inst::GlobalAddr {
            dest: slotaddr,
            idx: slot_idx,
        });
        let h = lf.load(slotaddr, Ty::I64);
        let clo = lf.new_value(Ty::Func(sig_idx));
        lf.emit(Inst::Call {
            dest: Some(clo),
            func: "zap_ffi_deref".to_string(),
            args: vec![h],
        });
        // Invoke the closure on the exception edge (reloads its captures).
        let lp = lf.new_block();
        lf.used_lps.insert(lp);
        let dest = if ret == Ty::Void {
            None
        } else {
            Some(lf.new_value(ret))
        };
        lf.emit(Inst::CallClosure {
            dest,
            callee: clo,
            args: argvals,
            params: params.clone(),
            ret,
            unwind: Some(lp),
        });
        // Normal return: reverse boundary OUT, then hand the result back to C.
        lf.emit(Inst::Call {
            dest: None,
            func: "zap_ffi_cb_leave".to_string(),
            args: vec![],
        });
        lf.set_term(Term::Ret(dest));
        // Landing pad: an uncaught exception reaches the C boundary — abort (v1).
        lf.position(lp);
        let exc = lf.new_value(Ty::Ptr);
        lf.emit(Inst::LandingPad { dest: exc });
        lf.emit(Inst::Call {
            dest: None,
            func: "zap_ffi_cb_abort".to_string(),
            args: vec![],
        });
        lf.set_term(Term::Unreachable);
        self.ctx.generated.borrow_mut().push(lf.func);
        wname
    }

    /// Generate (once per source function) the wrapper `<f>$fnval(env, args…)`
    /// that ignores the env and calls `f(args…)` — the code pointer for a bare
    /// top-level function used as a value. Returns `(wrapper_name, env_sid)`.
    fn make_fnval_wrapper(&self, fname: &str, params: &[Ty], ret: Ty) -> (String, u32) {
        let env_sid = self.captureless_env_sid();
        if let Some(w) = self.ctx.fnval_wrappers.borrow().get(fname) {
            return (w.clone(), env_sid);
        }
        let wname = format!("{fname}$fnval");
        let mut params_z = Vec::with_capacity(params.len() + 1);
        params_z.push(Ty::Struct(env_sid));
        params_z.extend_from_slice(params);
        let mut lf = FnLower::new(
            wname.clone(),
            params_z,
            ret,
            false,
            false,
            self.sigs,
            self.ctx,
        );
        // Values 1..=n are the incoming args (value 0 is the ignored env).
        let argvals: Vec<Value> = (1..=params.len() as u32).collect();
        let dest = if ret == Ty::Void {
            None
        } else {
            Some(lf.new_value(ret))
        };
        lf.emit(Inst::Call {
            dest,
            func: fname.to_string(),
            args: argvals,
        });
        lf.set_term(Term::Ret(dest));
        self.ctx.generated.borrow_mut().push(lf.func);
        self.ctx
            .fnval_wrappers
            .borrow_mut()
            .insert(fname.to_string(), wname.clone());
        (wname, env_sid)
    }

    /// Lower a `lambda` to a first-class function value (I#163), given the
    /// expected signature `sig_idx` (the lambda's parameter types come from it —
    /// Zap lambdas are untyped on the surface, like Python's). Free variables
    /// bound in the enclosing scope are captured into a GC-managed closure
    /// record; the body becomes a lifted top-level function that reloads them.
    pub(super) fn lower_lambda(
        &mut self,
        lam_params: &[String],
        body: &Expr,
        sig_idx: u32,
    ) -> Result<(Value, Ty), LowerError> {
        let sig = self.ctx.fn_sigs.borrow().get(sig_idx).clone();
        if lam_params.len() != sig.params.len() {
            return Err(err(format!(
                "this lambda has {} parameter(s) but its expected type takes {}",
                lam_params.len(),
                sig.params.len()
            )));
        }
        let captures = self.capture_lambda(lam_params, body);
        self.finish_lambda(lam_params, body, &sig.params, Some(sig.ret), captures)
    }

    pub(super) fn capture_lambda(&mut self, params: &[String], body: &Expr) -> LambdaCaptures {
        let mut captures = LambdaCaptures {
            names: Vec::new(),
            values: Vec::new(),
            types: Vec::new(),
        };
        for name in free_names_of(params, body) {
            if let Some((slot, ty)) = self.lookup(&name) {
                captures.names.push(name);
                // A closure captures by value and may outlive this frame or be
                // built again by a later loop iteration (#2508): an inline value
                // struct / tuple local can point at a call's reused stack spill,
                // so the closure record keeps a heap copy.
                let cur = self.load(slot, ty);
                let cur = self.persist_inline_aggregate(cur, ty);
                captures.values.push(cur);
                captures.types.push(ty);
            }
        }
        captures
    }

    /// Complete a lambda given its parameter types, inferring its result when
    /// the caller supplies no return context (for example, a bisect key).
    pub(super) fn finish_lambda(
        &mut self,
        params: &[String],
        body: &Expr,
        param_tys: &[Ty],
        ret: Option<Ty>,
        captures: LambdaCaptures,
    ) -> Result<(Value, Ty), LowerError> {
        let env_sid = self.env_sid_for(&captures.types);
        let name = self.fresh_closure_name();
        let lifted = self.build_lifted_lambda(
            &name,
            env_sid,
            &captures.names,
            &captures.types,
            params,
            param_tys,
            ret,
            body,
        )?;
        let sig = self
            .ctx
            .fn_sigs
            .borrow_mut()
            .intern(param_tys.to_vec(), lifted.ret);
        self.ctx.generated.borrow_mut().push(lifted);
        let ty = Ty::Func(sig);
        let dest = self.new_value(ty);
        self.emit(Inst::ClosureMake {
            dest,
            func: name,
            env_sid,
            captures: captures.values,
        });
        Ok((dest, ty))
    }

    /// Build the lifted top-level function for a lambda body (I#163): its ZIR
    /// param 0 is the closure record, from which the captured variables are
    /// reloaded; params 1.. are the lambda's parameters. The body expression is
    /// lowered and returned (coerced to the declared return type).
    #[allow(clippy::too_many_arguments)]
    fn build_lifted_lambda(
        &self,
        name: &str,
        env_sid: u32,
        captured: &[String],
        cap_tys: &[Ty],
        lam_params: &[String],
        param_tys: &[Ty],
        ret: Option<Ty>,
        body: &Expr,
    ) -> Result<Func, LowerError> {
        let mut params_z = Vec::with_capacity(param_tys.len() + 1);
        params_z.push(Ty::Struct(env_sid));
        params_z.extend_from_slice(param_tys);
        let mut lf = FnLower::new(
            name.to_string(),
            params_z,
            ret.unwrap_or(Ty::Void),
            false,
            false,
            self.sigs,
            self.ctx,
        );
        // Reload captured free variables from the closure record (param 0,
        // fields 1..) into fresh locals under their source names.
        let env_val: Value = 0;
        for (i, (cname, cty)) in captured.iter().zip(cap_tys).enumerate() {
            let got = lf.new_value(*cty);
            lf.emit(Inst::FieldGet {
                dest: got,
                base: env_val,
                sid: env_sid,
                idx: (i + 1) as u32,
            });
            let slot = lf.alloca(*cty);
            lf.store(slot, got);
            lf.declare(cname, slot, *cty);
        }
        // Bind the lambda parameters (ZIR values 1..=n).
        for (i, pname) in lam_params.iter().enumerate() {
            let pty = param_tys[i];
            let slot = lf.alloca(pty);
            lf.store(slot, (i + 1) as Value);
            lf.declare(pname, slot, pty);
        }
        let (v, vt) = lf.expr(body)?;
        let ret = ret.unwrap_or(vt);
        lf.func.ret = ret;
        if ret == Ty::Void {
            lf.set_term(Term::Ret(None));
        } else {
            let rv = lf.coerce(v, vt, ret);
            lf.set_term(Term::Ret(Some(rv)));
        }
        Ok(lf.func)
    }
}

/// What a `cfn` reverse-boundary trampoline does when the callback body raises an
/// uncaught Zap exception (C FFI, FFI-6 / FFI-6b, #546 / #2260). The exception
/// cannot unwind across the C caller's frame, so the trampoline's landing pad
/// either aborts the process (the FFI-6 default) or swallows it and returns a
/// caller-chosen sentinel to C (FFI-6b, via `ffi.callback(f, on_uncaught=…)`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CbUncaught {
    /// FFI-6 default: `zap_ffi_cb_abort` — print a diagnostic and terminate.
    Abort,
    /// Return this integer sentinel to C (an integer-returning callback).
    SwallowInt(i64),
    /// Return NULL to C (a pointer-returning callback).
    SwallowNull,
    /// Return (nothing) to C (a `void`/`cvoid` callback): swallow and return.
    SwallowVoid,
}

/// Classify the landing-pad behaviour for a `cfn` coercion. `wrapped` is whether
/// the coercion came through an `ffi.callback(...)` wrapper (vs a bare name, which
/// always keeps the abort default); `lit` is the `on_uncaught=<lit>` value expr
/// when present. Sema (ZAP5169) has already validated the sentinel against `ret`,
/// so this trusts the shapes and only maps them to the behaviour.
pub(super) fn classify_cb_uncaught(ret: &Ty, wrapped: bool, lit: Option<&Expr>) -> CbUncaught {
    if !wrapped {
        return CbUncaught::Abort;
    }
    match lit {
        // A void callback requests swallow by the wrapper's presence alone (there
        // is nothing to return); sema ensured no `on_uncaught` value here.
        None => CbUncaught::SwallowVoid,
        Some(e) => {
            // A C-ABI pointer return (`cptr`/`cstr`/`void*`) lowers to `Ty::CPtr`;
            // sema restricted `on_uncaught` to integer or pointer returns.
            if matches!(ret, Ty::CPtr) {
                CbUncaught::SwallowNull
            } else {
                CbUncaught::SwallowInt(int_literal_value(e).unwrap_or(0))
            }
        }
    }
}

/// The signed value of an integer literal expression (`5`, `0`, `-1`), the only
/// shape an `on_uncaught=` sentinel takes for an integer-returning callback.
fn int_literal_value(e: &Expr) -> Option<i64> {
    match e {
        Expr::Int(s, _) => s.parse::<i64>().ok(),
        Expr::Unary {
            op: AstUn::Neg,
            expr,
            ..
        } => match &**expr {
            Expr::Int(s, _) => s.parse::<i64>().ok().map(|v| -v),
            _ => None,
        },
        _ => None,
    }
}

/// Recognize an `ffi.callback(f [, on_uncaught=<lit>])` sentinel wrapper (C FFI,
/// FFI-6b / #2260) around a `cfn` coercion. Returns the inner callback expression
/// (the first positional argument) and the `on_uncaught` value expr when present.
/// `None` when `e` is not an `ffi.callback(...)` call.
fn unwrap_ffi_callback(e: &Expr) -> Option<(&Expr, Option<&Expr>)> {
    let Expr::Call { callee, args, .. } = e else {
        return None;
    };
    let Expr::Attr { base, name, .. } = &**callee else {
        return None;
    };
    if name != "callback" || !matches!(&**base, Expr::Name(n, _) if n == "ffi") {
        return None;
    }
    let inner = &args.iter().find(|a| a.name.is_none())?.value;
    let uncaught = args
        .iter()
        .find(|a| a.name.as_deref() == Some("on_uncaught"))
        .map(|a| &a.value);
    Some((inner, uncaught))
}
