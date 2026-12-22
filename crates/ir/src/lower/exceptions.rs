//! First-class exception values (#2070, `decisions/lang/2070-first-class-exceptions.md`).
//!
//! An exception class used as a value type — a built-in exception
//! (`Exception`, `ValueError`, `statistics.StatisticsError`, …) or a user
//! `@exception` struct — lowers to an *exception value type*: an opaque
//! reference layout per class ([`TupleInterner::exc_view_sid`]) whose value is
//! the runtime exception object itself (`ZapException*`). The object carries its
//! dynamic type id, message, cause, group children and `@exception` payload, and
//! is traced precisely through its own descriptor, so an exception kept in a
//! local, a field, a collection or a `Future` stays alive and can be raised
//! again — from any coroutine — with its type, fields and cause intact.
//!
//! The static class only drives lowering: rendering (`str(e)` / `print(e)` is
//! the message), `@exception` payload field reads, and which attributes exist.
//! For compatibility with code written when a handler bound only the message,
//! an exception value is usable where a `str` is expected (it stands for its
//! message).

use super::*;

impl<'a> FnLower<'a> {
    /// The exception class of `ty` when it is an exception value type.
    pub(super) fn exc_view_class(&self, ty: Ty) -> Option<String> {
        match ty {
            Ty::Struct(sid) => self
                .ctx
                .tuples
                .borrow()
                .exc_view_name(sid)
                .map(str::to_string),
            _ => None,
        }
    }

    /// The exception value type of class `class`.
    pub(super) fn exc_view_ty(&self, class: &str) -> Ty {
        Ty::Struct(self.ctx.tuples.borrow_mut().exc_view_sid(class))
    }

    /// Re-type a pointer value without changing it (an exception value used as
    /// a value of one of its base classes, or a raw exception object given its
    /// class). Codegen maps every reference type to the same opaque pointer, so
    /// this is a no-op select.
    pub(super) fn retype_ptr(&mut self, v: Value, to: Ty) -> Value {
        let t = self.new_value(Ty::I1);
        self.emit(Inst::BConst { dest: t, val: true });
        let d = self.new_value(to);
        self.emit(Inst::Select {
            dest: d,
            cond: t,
            a: v,
            b: v,
        });
        d
    }

    /// The message string of exception object `obj`.
    pub(super) fn exc_message(&mut self, obj: Value) -> Value {
        let d = self.new_value(Ty::Ptr);
        self.emit(Inst::Call {
            dest: Some(d),
            func: "zap_exception_message".to_string(),
            args: vec![obj],
        });
        d
    }

    /// Is `name`, used as a callee, a built-in exception class (not shadowed by
    /// a local, a user function or a user type)?
    fn builtin_exception_callee(&self, name: &str) -> Option<i64> {
        if self.lookup(name).is_some()
            || self.sigs.contains_key(name)
            || self.ctx.ids.contains_key(name)
        {
            return None;
        }
        exception_type_id_name(name)
    }

    /// Build a built-in exception object of `type_id` from a constructor's
    /// arguments: no argument (an empty message) or one positional `str`.
    fn new_builtin_exception(
        &mut self,
        name: &str,
        type_id: i64,
        args: &[ast::Arg],
    ) -> Result<Value, LowerError> {
        if type_id == 62 || type_id == 63 {
            return self.new_subprocess_exception(name, type_id == 62, args);
        }
        if type_id == 58 {
            let [msg, doc, pos] = args else {
                return Err(err(
                    "json.JSONDecodeError() takes a message, document, and position",
                ));
            };
            let (msg, _) = self.expr(&msg.value)?;
            let (doc, _) = self.expr(&doc.value)?;
            let (pos, pos_ty) = self.expr(&pos.value)?;
            let pos = self.widen_int_to_i64(pos, &pos_ty);
            let exc = self.new_value(Ty::Ptr);
            self.emit(Inst::Call {
                dest: Some(exc),
                func: "zap_json_error_new".to_string(),
                args: vec![msg, doc, pos],
            });
            return Ok(exc);
        }
        let message = match args {
            [] => self.strconst(""),
            [a] if a.name.is_none() => {
                let (m, t) = self.expr(&a.value)?;
                if t == Ty::Ptr {
                    m
                } else if self.exc_view_class(t).is_some() {
                    self.exc_message(m)
                } else {
                    return Err(err(format!("{name}() message must be a str")));
                }
            }
            _ => return Err(err(format!("{name}() takes one positional message"))),
        };
        if name == "yaml.YAMLError" {
            let zero = self.iconst(Ty::I64, 0);
            let exc = self.new_value(Ty::Ptr);
            self.emit(Inst::Call {
                dest: Some(exc),
                func: "zap_yaml_error_new".to_string(),
                args: vec![message, zero, zero],
            });
            return Ok(exc);
        }
        let id = self.iconst(Ty::I64, type_id);
        let exc = self.new_value(Ty::Ptr);
        self.emit(Inst::Call {
            dest: Some(exc),
            func: "zap_exception_new".to_string(),
            args: vec![id, message],
        });
        Ok(exc)
    }

    /// `process.CalledProcessError(returncode, cmd, output=None, stderr=None)`
    /// / `process.TimeoutExpired(cmd, timeout, output=None, stderr=None)`
    /// (#2053): bind CPython's parameters (`stdout=` names `output`), then build
    /// the exception and its payload in the runtime. An omitted or `None`
    /// output is the empty `bytes`. Sema has checked the types.
    fn new_subprocess_exception(
        &mut self,
        name: &str,
        called: bool,
        args: &[ast::Arg],
    ) -> Result<Value, LowerError> {
        let params: [&str; 4] = if called {
            ["returncode", "cmd", "output", "stderr"]
        } else {
            ["cmd", "timeout", "output", "stderr"]
        };
        let mut bound: [Option<&Expr>; 4] = [None; 4];
        let mut pos = 0;
        for a in args {
            let slot = match a.name.as_deref() {
                None => {
                    pos += 1;
                    pos - 1
                }
                Some("stdout") => 2,
                Some(k) => params
                    .iter()
                    .position(|p| *p == k)
                    .ok_or_else(|| err(format!("{name}() has no parameter named '{k}'")))?,
            };
            if slot >= 4 || bound[slot].is_some() {
                return Err(err(format!(
                    "{name}() takes {} arguments",
                    params.join(", ")
                )));
            }
            bound[slot] = Some(&a.value);
        }
        let mut vals = Vec::with_capacity(4);
        for (i, e) in bound.iter().enumerate() {
            let v = match (params[i], e) {
                (p, None) if p == "returncode" || p == "cmd" || p == "timeout" => {
                    return Err(err(format!("{name}() missing required argument '{p}'")));
                }
                (_, None) | (_, Some(Expr::None(_))) => self.strconst(""),
                ("returncode", Some(e)) => {
                    let (v, t) = self.expr(e)?;
                    self.widen_int_to_i64(v, &t)
                }
                ("timeout", Some(e)) => {
                    let (v, t) = self.expr(e)?;
                    if t == Ty::F64 {
                        v
                    } else {
                        self.coerce(v, t, Ty::F64)
                    }
                }
                (_, Some(e)) => self.expr(e)?.0,
            };
            vals.push(v);
        }
        let exc = self.new_value(Ty::Ptr);
        self.emit(Inst::Call {
            dest: Some(exc),
            func: if called {
                "zap_called_process_error_new"
            } else {
                "zap_timeout_expired_new"
            }
            .to_string(),
            args: vals,
        });
        Ok(exc)
    }

    /// Build a user `@exception` object: construct the declared struct (the
    /// payload, with the ordinary constructor machinery), derive the message
    /// from it, and attach it (#1432).
    fn new_custom_exception(
        &mut self,
        name: &str,
        sid: u32,
        args: &[ast::Arg],
    ) -> Result<Value, LowerError> {
        let type_id = custom_exception_type_id(name);
        let (payload, _) = self.construct(sid, args)?;
        let message = self.exception_message_value(sid, payload);
        let id = self.iconst(Ty::I64, type_id);
        let exc = self.new_value(Ty::Ptr);
        self.emit(Inst::Call {
            dest: Some(exc),
            func: "zap_exception_new".to_string(),
            args: vec![id, message],
        });
        self.emit(Inst::Call {
            dest: None,
            func: "zap_exception_set_payload".to_string(),
            args: vec![exc, payload],
        });
        Ok(exc)
    }

    /// If `e` constructs an exception — `ValueError("m")`, `ValueError()`, a
    /// module-qualified built-in (`statistics.StatisticsError("m")`,
    /// `tls.SSLError("m")`) or a user `@exception` struct (`MyErr("m", 3)`) —
    /// build the exception object (not raised) and return it with its class.
    ///
    /// `raise_operand` widens the user-exception test to the historical raise
    /// rule (any struct name the checker allowed to be raised, #1278).
    pub(super) fn build_exception_ctor(
        &mut self,
        e: &Expr,
        raise_operand: bool,
    ) -> Result<Option<(Value, String)>, LowerError> {
        let Expr::Call { callee, args, .. } = e else {
            return Ok(None);
        };
        match callee.as_ref() {
            Expr::Attr { base, name, .. } => {
                let Expr::Name(module, _) = base.as_ref() else {
                    return Ok(None);
                };
                if self.lookup(module).is_some() {
                    return Ok(None);
                }
                let namespace = self
                    .ctx
                    .module_aliases
                    .get(module)
                    .map_or(module.as_str(), String::as_str)
                    .to_string();
                let qualified = format!("{namespace}.{name}");
                let Some(type_id) = exception_type_id_name(&qualified) else {
                    return Ok(None);
                };
                let exc = self.new_builtin_exception(&qualified, type_id, args)?;
                Ok(Some((exc, qualified)))
            }
            Expr::Name(name, _) => {
                if self.lookup(name).is_some() {
                    return Ok(None);
                }
                let custom = if raise_operand {
                    self.ctx.ids.contains_key(name)
                        && !self.ctx.enums.contains_key(name)
                        && !self.sigs.contains_key(name)
                } else {
                    self.ctx.exception_structs.contains(name)
                };
                if custom {
                    if let Some(&sid) = self.ctx.ids.get(name) {
                        let exc = self.new_custom_exception(name, sid, args)?;
                        return Ok(Some((exc, name.clone())));
                    }
                }
                if let Some(type_id) = self.builtin_exception_callee(name) {
                    let exc = self.new_builtin_exception(name, type_id, args)?;
                    return Ok(Some((exc, name.clone())));
                }
                Ok(None)
            }
            _ => Ok(None),
        }
    }

    /// Lower an exception constructor in value position: the object, typed as
    /// its class's exception value type.
    pub(super) fn lower_exception_ctor_value(
        &mut self,
        e: &Expr,
    ) -> Result<Option<(Value, Ty)>, LowerError> {
        match self.build_exception_ctor(e, false)? {
            Some((obj, class)) => {
                let ty = self.exc_view_ty(&class);
                Ok(Some((self.retype_ptr(obj, ty), ty)))
            }
            None => Ok(None),
        }
    }

    /// Is `class` the exception class `ancestor` or one of its built-in
    /// subclasses? (User families are checked by the runtime; this only gates
    /// which built-in attributes a value exposes.)
    fn exc_class_under(&self, class: &str, ancestor: &str) -> bool {
        let (Some(mut id), Some(want)) = (
            exception_type_id_name(class),
            exception_type_id_name(ancestor),
        ) else {
            return false;
        };
        for _ in 0..16 {
            if id == want {
                return true;
            }
            match builtin_exception_parent_id(id) {
                Some(p) => id = p,
                None => return false,
            }
        }
        false
    }

    /// `v.<name>` on an exception value of class `class` (#2070): the cause's
    /// message (`.cause`), a group's member messages (`.exceptions`), an
    /// `@exception` payload field, the OS-error / TLS-error metadata. `None`
    /// when the attribute is not an exception attribute (the caller then treats
    /// the value as its message string).
    pub(super) fn lower_exc_attr(
        &mut self,
        obj: Value,
        class: &str,
        name: &str,
    ) -> Result<Option<(Value, Ty)>, LowerError> {
        match name {
            "cause" => {
                let d = self.new_value(Ty::Ptr);
                self.emit(Inst::Call {
                    dest: Some(d),
                    func: "zap_exception_cause_message".to_string(),
                    args: vec![obj],
                });
                return Ok(Some((d, Ty::Ptr)));
            }
            "exceptions" => {
                let d = self.new_value(Ty::List(Elem::Ptr));
                self.emit(Inst::Call {
                    dest: Some(d),
                    func: "zap_exception_exceptions".to_string(),
                    args: vec![obj],
                });
                return Ok(Some((d, Ty::List(Elem::Ptr))));
            }
            _ => {}
        }
        if self.ctx.exception_structs.contains(class) {
            if let Some(&sid) = self.ctx.ids.get(class) {
                if let Some((idx, fty)) = self.ctx.field(sid, name) {
                    let payload = self.new_value(Ty::Struct(sid));
                    self.emit(Inst::Call {
                        dest: Some(payload),
                        func: "zap_exception_payload".to_string(),
                        args: vec![obj],
                    });
                    let d = self.new_value(fty);
                    self.emit(Inst::FieldGet {
                        dest: d,
                        base: payload,
                        sid,
                        idx,
                    });
                    return Ok(Some((d, fty)));
                }
            }
        }
        if class == "xml.ParseError" {
            let (getter, ty) = match name {
                "message" => return Ok(Some((self.exc_message(obj), Ty::Ptr))),
                "msg" => ("zap_xml_error_msg", Ty::Ptr),
                "line" => ("zap_xml_error_line", Ty::I64),
                "column" => ("zap_xml_error_column", Ty::I64),
                "code" => ("zap_xml_error_code", Ty::I64),
                "position" => {
                    let sid = self.ctx.tuples.borrow_mut().intern(vec![Ty::I64, Ty::I64]);
                    let dest = self.new_value(Ty::Struct(sid));
                    self.emit(Inst::StructNew { dest, sid });
                    for (idx, func) in ["zap_xml_error_line", "zap_xml_error_column"]
                        .into_iter()
                        .enumerate()
                    {
                        let value = self.new_value(Ty::I64);
                        self.emit(Inst::Call {
                            dest: Some(value),
                            func: func.into(),
                            args: vec![obj],
                        });
                        self.emit(Inst::FieldSet {
                            base: dest,
                            sid,
                            idx: idx as u32,
                            val: value,
                        });
                    }
                    return Ok(Some((dest, Ty::Struct(sid))));
                }
                _ => return Ok(None),
            };
            let dest = self.new_value(ty);
            self.emit(Inst::Call {
                dest: Some(dest),
                func: getter.into(),
                args: vec![obj],
            });
            return Ok(Some((dest, ty)));
        }
        if class == "process.CalledProcessError" || class == "process.TimeoutExpired" {
            let called = class == "process.CalledProcessError";
            let (getter, ty) = match name {
                "cmd" => ("zap_subprocess_error_cmd", Ty::List(Elem::Ptr)),
                "output" | "stdout" => ("zap_subprocess_error_output", Ty::Bytes),
                "stderr" => ("zap_subprocess_error_stderr", Ty::Bytes),
                "returncode" if called => ("zap_subprocess_error_returncode", Ty::I64),
                "timeout" if !called => ("zap_subprocess_error_timeout", Ty::F64),
                _ => return Ok(None),
            };
            let d = self.new_value(ty);
            self.emit(Inst::Call {
                dest: Some(d),
                func: getter.to_string(),
                args: vec![obj],
            });
            return Ok(Some((d, ty)));
        }
        if class == "yaml.YAMLError" {
            let (func, ty) = match name {
                "problem" | "msg" => ("zap_yaml_error_problem", Ty::Ptr),
                "lineno" => ("zap_yaml_error_line", Ty::I64),
                "colno" => ("zap_yaml_error_column", Ty::I64),
                _ => return Ok(None),
            };
            let dest = self.new_value(ty);
            self.emit(Inst::Call {
                dest: Some(dest),
                func: func.to_string(),
                args: vec![obj],
            });
            return Ok(Some((dest, ty)));
        }
        if class == "json.JSONDecodeError" {
            let (getter, ty) = match name {
                "msg" => ("zap_json_error_msg", Ty::Ptr),
                "doc" => ("zap_json_error_doc", Ty::Ptr),
                "pos" => ("zap_json_error_pos", Ty::I64),
                "lineno" => ("zap_json_error_lineno", Ty::I64),
                "colno" => ("zap_json_error_colno", Ty::I64),
                _ => return Ok(None),
            };
            let d = self.new_value(ty);
            self.emit(Inst::Call {
                dest: Some(d),
                func: getter.to_string(),
                args: vec![obj],
            });
            return Ok(Some((d, ty)));
        }
        let os_field = match name {
            "errno" => Some(("zap_exception_errno", Ty::I64, "Optional$int64")),
            "strerror" => Some(("zap_exception_strerror", Ty::Ptr, "Optional$str")),
            "filename" => Some(("zap_exception_filename", Ty::Ptr, "Optional$str")),
            "filename2" => Some(("zap_exception_filename2", Ty::Ptr, "Optional$str")),
            _ => None,
        };
        if let Some((getter, payload, optional_name)) = os_field {
            if self.exc_class_under(class, "OSError") {
                return self
                    .lower_caught_os_error_field(obj, getter, payload, optional_name)
                    .map(Some);
            }
        }
        let ssl_field = match name {
            "verify_code" => Some(("zap_exception_errno", Ty::I64, "Optional$int64")),
            "verify_message" | "reason" => {
                Some(("zap_exception_strerror", Ty::Ptr, "Optional$str"))
            }
            _ => None,
        };
        if let Some((getter, payload, optional_name)) = ssl_field {
            if self.exc_class_under(class, "tls.SSLError") {
                return self
                    .lower_caught_os_error_field(obj, getter, payload, optional_name)
                    .map(Some);
            }
        }
        Ok(None)
    }

    /// Is value type `t` an exception value usable as an element of kind `e`
    /// (another exception value type — a subclass upcast, checked by sema)?
    pub(super) fn exc_elem_compatible(&self, t: Ty, e: Elem) -> bool {
        self.exc_view_class(t).is_some() && self.exc_view_class(self.elem_ty(e)).is_some()
    }

    /// A `*spread` element of type `t` stored into a display whose element is
    /// `e` by a per-element conversion `coerce` performs (#2493): the `Some`
    /// lift of a bare payload into an `Optional` element, or an integer into a
    /// `float64` element. The display is a fresh build, so this converts each
    /// element rather than reinterpreting the source collection.
    pub(super) fn spread_elem_convertible(&self, t: Ty, e: Elem) -> bool {
        let et = self.elem_ty(e);
        if let Some(layout) = optional_layout(self.ctx, et) {
            return optional_layout(self.ctx, t).is_none()
                && (layout.payload_ty == t
                    || (layout.payload_ty.int_width().is_some() && t.int_width().is_some()));
        }
        et == Ty::F64 && (t.int_width().is_some() || t == Ty::F32)
    }

    /// The payload struct id of an `@exception` class, when `class` is one and
    /// declares method `method` (so `err.describe()` on an exception value
    /// dispatches to the payload's method).
    pub(super) fn exc_payload_method_sid(&self, class: &str) -> Option<u32> {
        if !self.ctx.exception_structs.contains(class) {
            return None;
        }
        self.ctx.ids.get(class).copied()
    }

    /// The base of a field assignment: an `@exception` value's fields live on
    /// its payload struct (`err.code = 5`); anything else is unchanged.
    pub(super) fn exc_field_target(&mut self, v: Value, ty: Ty) -> (Value, Ty) {
        match self.exc_view_class(ty) {
            Some(class) => match self.exc_payload_method_sid(&class) {
                Some(sid) => (self.exc_payload(v, sid), Ty::Struct(sid)),
                None => (v, ty),
            },
            None => (v, ty),
        }
    }

    /// The payload struct instance of an `@exception` exception value.
    pub(super) fn exc_payload(&mut self, obj: Value, sid: u32) -> Value {
        let payload = self.new_value(Ty::Struct(sid));
        self.emit(Inst::Call {
            dest: Some(payload),
            func: "zap_exception_payload".to_string(),
            args: vec![obj],
        });
        payload
    }

    /// The runtime type id an `isinstance(v, Class)` / clause test checks for.
    pub(super) fn exception_class_type_id(&self, class: &str) -> i64 {
        if self.ctx.exception_structs.contains(class) {
            custom_exception_type_id(class)
        } else {
            exception_type_id_name(class).unwrap_or_else(|| custom_exception_type_id(class))
        }
    }
}

/// The direct parent of a built-in exception type id, mirroring the runtime's
/// `zap_exception_parent` for the built-in range (ids < 1024).
pub(super) fn builtin_exception_parent_id(id: i64) -> Option<i64> {
    let parent_name = match id {
        1 => return None,
        2 | 12 => "BaseException",
        _ => {
            let name = builtin_exception_name_of_id(id)?;
            return exception_type_id_name(builtin_exception_parent_name(name)?);
        }
    };
    exception_type_id_name(parent_name)
}

/// The built-in exception name of a type id (first spelling).
fn builtin_exception_name_of_id(id: i64) -> Option<&'static str> {
    BUILTIN_EXCEPTION_NAMES
        .iter()
        .copied()
        .find(|n| exception_type_id_name(n) == Some(id))
}

/// Every built-in exception class name the lowering knows an id for.
const BUILTIN_EXCEPTION_NAMES: &[&str] = &[
    "BaseException",
    "Exception",
    "ValueError",
    "TypeError",
    "LookupError",
    "IndexError",
    "KeyError",
    "ArithmeticError",
    "ZeroDivisionError",
    "OverflowError",
    "BrokenBarrierError",
    "RuntimeError",
    "StopIteration",
    "Cancelled",
    "ExceptionGroup",
    "ScopeTimeout",
    "TimeoutError",
    "AssertionError",
    "EOFError",
    "MemoryError",
    "OSError",
    "FileNotFoundError",
    "FileExistsError",
    "PermissionError",
    "IsADirectoryError",
    "NotADirectoryError",
    "ResponseTooLargeError",
    "NullReferenceError",
    "RegexError",
    "AttributeError",
    "zlib.error",
    "linalg.LinAlgError",
    "crypto.InvalidTag",
    "StatisticsError",
    "HTTPError",
    "ConnectionError",
    "BrokenPipeError",
    "ConnectionAbortedError",
    "ConnectionRefusedError",
    "ConnectionResetError",
    "gaierror",
    "tls.SSLError",
    "tls.SSLCertVerificationError",
    "tls.SSLEOFError",
    "tls.SSLWantReadError",
    "tls.SSLWantWriteError",
    "ItimerError",
    "gzip.BadGzipFile",
    "fs.SameFileError",
    "fs.SpecialFileError",
    "UnicodeDecodeError",
    "UnsupportedOperation",
    "concurrent.CancelledError",
    "concurrent.InvalidStateError",
    "concurrent.BrokenExecutor",
    "concurrent.BrokenThreadPool",
    "argparse.ArgumentError",
    "json.JSONDecodeError",
    "yaml.YAMLError",
    "UnicodeEncodeError",
    "xml.ParseError",
    "process.SubprocessError",
    "process.CalledProcessError",
    "process.TimeoutExpired",
];

/// The direct parent class of a built-in exception (by name), mirroring the
/// runtime hierarchy (`zap_exception_parent` in zaprt.c).
fn builtin_exception_parent_name(name: &str) -> Option<&'static str> {
    Some(match name {
        "BaseException" => return None,
        "Exception" | "Cancelled" => "BaseException",
        "IndexError" | "KeyError" => "LookupError",
        "FileNotFoundError"
        | "ResponseTooLargeError"
        | "FileExistsError"
        | "PermissionError"
        | "IsADirectoryError"
        | "NotADirectoryError"
        | "TimeoutError"
        | "HTTPError"
        | "ConnectionError"
        | "gaierror"
        | "tls.SSLError"
        | "ItimerError"
        | "gzip.BadGzipFile"
        | "fs.SameFileError"
        | "fs.SpecialFileError" => "OSError",
        "tls.SSLCertVerificationError"
        | "tls.SSLEOFError"
        | "tls.SSLWantReadError"
        | "tls.SSLWantWriteError" => "tls.SSLError",
        "yaml.YAMLError" => "Exception",
        "BrokenPipeError"
        | "ConnectionAbortedError"
        | "ConnectionRefusedError"
        | "ConnectionResetError" => "ConnectionError",
        "RegexError"
        | "linalg.LinAlgError"
        | "crypto.InvalidTag"
        | "StatisticsError"
        | "argparse.ArgumentError"
        | "json.JSONDecodeError"
        | "xml.ParseError"
        | "UnicodeDecodeError"
        | "UnicodeEncodeError"
        | "UnsupportedOperation" => "ValueError",
        "BrokenBarrierError" | "concurrent.BrokenExecutor" | "process.SubprocessError" => {
            "RuntimeError"
        }
        "concurrent.BrokenThreadPool" => "concurrent.BrokenExecutor",
        // #2053: `TimeoutExpired` also counts as a `TimeoutError` at runtime
        // (a second edge in zap_exception_is_a).
        "process.CalledProcessError" | "process.TimeoutExpired" => "process.SubprocessError",
        "ZeroDivisionError" | "OverflowError" => "ArithmeticError",
        _ => "Exception",
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every built-in exception type id the lowering knows is listed in
    /// `BUILTIN_EXCEPTION_NAMES`, so its parent chain is known (#2070). A new
    /// built-in exception added to `exception_type_id_name` without updating
    /// the hierarchy table fails here.
    #[test]
    fn every_builtin_exception_id_is_in_the_hierarchy_table() {
        let mut names_by_id = std::collections::BTreeMap::new();
        for &name in BUILTIN_EXCEPTION_NAMES {
            let id = exception_type_id_name(name).unwrap_or_else(|| panic!("{name} has no id"));
            let previous = names_by_id.insert(id, name);
            assert!(
                previous.is_none(),
                "{name} and {} both use exception id {id}",
                previous.unwrap_or_default()
            );
        }
        let probe = [
            "UnicodeDecodeError",
            "io.UnsupportedOperation",
            "statistics.StatisticsError",
            "signal.ItimerError",
        ];
        for n in probe {
            let id = exception_type_id_name(n).unwrap();
            assert!(
                builtin_exception_name_of_id(id).is_some(),
                "{n} ({id}) missing"
            );
        }
        for id in 1..1024 {
            if !names_by_id.contains_key(&id) {
                assert!(
                    builtin_exception_parent_id(id).is_none(),
                    "id {id} has a parent but no name"
                );
            }
        }
    }

    #[test]
    fn hierarchy_matches_the_runtime() {
        let under = |c: &str, a: &str| {
            let (mut id, want) = (
                exception_type_id_name(c).unwrap(),
                exception_type_id_name(a).unwrap(),
            );
            for _ in 0..16 {
                if id == want {
                    return true;
                }
                match builtin_exception_parent_id(id) {
                    Some(p) => id = p,
                    None => return false,
                }
            }
            false
        };
        assert!(under("UnicodeDecodeError", "ValueError"));
        assert!(under("UnicodeEncodeError", "ValueError"));
        assert!(!under("UnicodeEncodeError", "UnicodeDecodeError"));
        assert!(under("argparse.ArgumentError", "ValueError"));
        assert!(under("xml.ParseError", "ValueError"));
        assert!(exception_type_id_name("ParseError").is_none());
        assert!(!under("ValueError", "argparse.ArgumentError"));
        assert!(under("io.UnsupportedOperation", "ValueError"));
        assert!(under("KeyError", "LookupError"));
        assert!(under("ConnectionResetError", "OSError"));
        assert!(under("tls.SSLEOFError", "OSError"));
        assert!(under("ZeroDivisionError", "Exception"));
        assert!(!under("Cancelled", "Exception"));
        assert!(under("Cancelled", "BaseException"));
    }
}
