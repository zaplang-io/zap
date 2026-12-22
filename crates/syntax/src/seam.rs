//! Module-qualified construction of seam-exposed prelude *generic* collections
//! (I#996, D-0202).
//!
//! A handful of prelude collections are real generics (`struct Queue[T]`, …) but
//! are *built* through a bare prelude free function (`new_queue[T]()`), because a
//! module-qualified constructor call carries no type argument and the
//! monomorphizer keys on **bare** names (D-0078). This module lets the natural
//! dotted spelling
//!
//! ```text
//!     concurrent.Queue[int64] q = concurrent.Queue()     # T from the annotation
//!     concurrent.Queue[str]   q = concurrent.Queue[str]()  # explicit
//! ```
//!
//! work as pure **front-end sugar**: the dotted type head `concurrent.Queue` is
//! normalized to the bare prelude type `Queue`, and the dotted constructor callee
//! `concurrent.Queue[T](...)` / `concurrent.Queue(...)` is rewritten to the bare
//! `new_queue[T](...)` / `new_queue(...)`. Everything downstream (the sema
//! generic-call path, the monomorphizer, lowering) then runs unchanged on the
//! bare names it already understands — this adds **no** new keying dimension to
//! the monomorphizer. The bare `new_queue[T]()` form keeps working verbatim
//! (back-compat, D-0202).
//!
//! The table is the single source of truth, shared by the sema facet
//! (`zapc_sema`: type-annotation resolution + the constructor-call type-check)
//! and the monomorphizer (`zapc_mono`: the same two rewrites on the lowering
//! path), mirroring the existing twin-facet idiom (e.g. the `concurrent` module
//! check/lower facets). Adding another seam generic — once its natural dotted
//! spelling is decided (a maintainer design call; the `ConcurrentSet`/
//! `ConcurrentStack` siblings are a documented follow-up, D-0202) — is a single
//! row here.

use crate::ast::{Arg, Expr};

/// The seam-exposed prelude generic collections that admit module-qualified
/// construction `module.Type[T](...)`, each mapped to the bare prelude free
/// constructor the monomorphizer keys on and to the bare prelude type the
/// surface name stands for.
///
/// `(module, surface Type, bare free constructor, bare prelude type)`.
///
/// The bare type is usually spelled the same as the surface name (`Queue`), but
/// it is a distinct column because the Python-faithful surface name can differ
/// from the backing prelude struct — e.g. `collections.Counter` is backed by
/// `CounterMap` so the Python name does not collide with the already-shipped
/// lock-free `concurrent.Counter` (D-0078). An annotation `module.Type[T]`
/// resolves via [`seam_generic_bare_type`] to this bare type.
pub const SEAM_GENERIC_CTORS: &[(&str, &str, &str, &str)] = &[
    // The lock-free MPSC `Queue[T]` (I#184, D-0078) — built by `new_queue[T]()`.
    ("concurrent", "Queue", "new_queue", "Queue"),
    ("threading", "local", "__threading_local", "ThreadLocal"),
    ("sync", "Atomic", "Atomic", "Atomic"),
    ("sync", "AtomicArray", "AtomicArray", "AtomicArray"),
    // The keep-alive HTTP client `http.Client(...)` (#990) — a non-generic
    // prelude struct built by the prelude factory `__http_client(...)`, which
    // creates the connection pool. Same callee-rewrite sugar: `http.Client(...)`
    // → `__http_client(...)`, args (the config keywords) carried through. Used
    // via `auto client = http.Client(...)`, so the dotted type head is not spelled
    // as an annotation (the bare prelude type is `HttpClient`, not `Client`).
    ("http", "Client", "__http_client", "HttpClient"),
    // The streaming subprocess handle `process.Popen(...)` (#976, D-0237) — a
    // non-generic prelude struct built by the prelude factory `__process_popen`,
    // which spawns the child and returns this struct wrapping the opaque
    // runtime handle. Same callee-rewrite sugar as `http.Client`:
    // `process.Popen(...)` → `__process_popen(...)`, args carried through. A
    // literal `text=True` / `shell=True` selects the `TextPopen` / shell factory
    // ([`process_call_variant`], #2054 #2056).
    ("process", "Popen", "__process_popen", "Popen"),
    ("process", "TextPopen", "__process_popen_text", "TextPopen"),
    // The blocking run family (#2045, #2052, #2057): `process.run(...)` & co.
    // are prelude functions, so the prelude signature type-checks and binds
    // every argument (positional or keyword); `run` / `check_run` /
    // `run_shell` return the generic prelude `CompletedProcess[T]` (`bytes`,
    // or `str` in text mode), which is also constructible and spellable as
    // `process.CompletedProcess`.
    ("process", "run", "__process_run", ""),
    ("process", "check_run", "__process_check_run", ""),
    ("process", "run_shell", "__process_run_shell", ""),
    ("process", "check_output", "__process_check_output", ""),
    ("process", "call", "__process_call", ""),
    ("process", "check_call", "__process_check_call", ""),
    ("process", "getoutput", "__process_getoutput", ""),
    (
        "process",
        "getstatusoutput",
        "__process_getstatusoutput",
        "",
    ),
    (
        "process",
        "CompletedProcess",
        "__process_completed",
        "CompletedProcess",
    ),
    // collections (#972, epic #966) — Python-`collections` conveniences, each a
    // generic prelude struct over the built-in `dict`/`list`. The surface names
    // match Python; the backing prelude structs are renamed so `Counter` does
    // not collide with `concurrent.Counter` (D-0078) and so the whole set is
    // uniform.
    // `concurrent.futures` (#2072-#2076, epic #2068): the executor, the future
    // and the two module functions, each a prelude factory / generic function
    // over the `Futures*` prelude structs (renamed so the Python names stay
    // free for user types). `concurrent.Executor` names the executor type (an
    // alias of the thread pool). `wait` / `as_completed` are functions, not
    // types, so they carry no bare type (empty: never an annotation). The
    // Python spelling `concurrent.futures.X` is canonicalized to `concurrent.X`
    // by the module linker.
    (
        "concurrent",
        "Future",
        "__concurrent_future",
        "FuturesFuture",
    ),
    (
        "concurrent",
        "ThreadPoolExecutor",
        "__concurrent_executor",
        "FuturesThreadPoolExecutor",
    ),
    (
        "concurrent",
        "Executor",
        "__concurrent_executor",
        "FuturesThreadPoolExecutor",
    ),
    ("concurrent", "wait", "__concurrent_wait", ""),
    (
        "concurrent",
        "as_completed",
        "__concurrent_as_completed",
        "",
    ),
    ("xml", "element", "__xml_element", "XmlElement"),
    ("xml", "Element", "__xml_element", "XmlElement"),
    ("xml", "subelement", "__xml_subelement", ""),
    ("xml", "SubElement", "__xml_subelement", ""),
    ("xml", "iselement", "__xml_iselement", ""),
    ("xml", "dumps", "__xml_dumps", ""),
    ("xml", "tostring", "__xml_tostring", ""),
    ("xml", "tostringlist", "__xml_tostringlist", ""),
    ("xml", "dump", "__xml_dump_stdout", ""),
    ("xml", "indent", "__xml_indent", ""),
    ("xml", "escape", "__xml_escape", ""),
    ("xml", "unescape", "__xml_unescape", ""),
    ("xml", "quoteattr", "__xml_quoteattr", ""),
    ("xml", "comment", "__xml_comment", ""),
    ("xml", "Comment", "__xml_comment", ""),
    ("xml", "processing_instruction", "__xml_pi", ""),
    ("xml", "ProcessingInstruction", "__xml_pi", ""),
    ("xml", "PI", "__xml_pi", ""),
    ("xml", "parse_file", "__xml_parse_file", ""),
    ("xml", "load", "__xml_load", ""),
    ("xml", "write", "__xml_write", ""),
    ("xml", "fromstringlist", "__xml_fromstringlist", ""),
    ("xml", "canonicalize", "__xml_canonicalize", ""),
    ("xml", "ElementTree", "__xml_element_tree", "XmlElementTree"),
    ("xml", "XMLParser", "__xml_parser", "XmlParser"),
    ("xml", "TreeBuilder", "__xml_tree_builder", "XmlTreeBuilder"),
    ("xml", "XMLPullParser", "__xml_pull_parser", "XmlPullParser"),
    ("xml", "iterparse", "__xml_iterparse", ""),
    ("collections", "deque", "deque", "deque"),
    ("collections", "ChainMap", "new_chain_map", "ChainMap"),
    ("collections", "Counter", "new_counter", "CounterMap"),
    (
        "collections",
        "defaultdict",
        "new_defaultdict",
        "DefaultDict",
    ),
    (
        "collections",
        "OrderedDict",
        "new_ordered_dict",
        "OrderedMap",
    ),
];

/// If the dotted type head `dotted` (`"concurrent.Queue"`) names a seam generic,
/// the bare prelude type name it stands for (`"Queue"`;
/// `"collections.Counter"` → `"CounterMap"`). A non-dotted or unrecognized name
/// yields `None`, so callers fall through to ordinary resolution unchanged.
pub fn seam_generic_bare_type(dotted: &str) -> Option<&'static str> {
    let (module, ty) = dotted.split_once('.')?;
    SEAM_GENERIC_CTORS
        .iter()
        .find(|(m, t, _, bare)| *m == module && *t == ty && !bare.is_empty())
        .map(|(_, _, _, bare)| *bare)
}

/// The source spelling `module.Type` of a seam prelude type whose bare prelude
/// name differs from the type's own name (`FuturesFuture` → `concurrent.Future`),
/// for diagnostics that name a type the user wrote module-qualified (#2467).
/// `None` for a type whose bare name is already its surface name.
pub fn seam_source_type_name(bare: &str) -> Option<String> {
    SEAM_GENERIC_CTORS
        .iter()
        .find(|(_, t, _, b)| *b == bare && *t != bare)
        .map(|(m, t, _, _)| format!("{m}.{t}"))
}

/// The source spelling `module.name` of a call to an internal prelude factory
/// (`__process_run` → `process.run`, `__process_popen` → `process.Popen`),
/// for argument diagnostics on a call the user wrote module-qualified (#2045).
/// Only `__`-prefixed factories map: a bare public constructor such as `deque`
/// keeps its own name. The first row for a factory wins (`concurrent.Executor`
/// and `concurrent.ThreadPoolExecutor` share one).
pub fn seam_source_callee_name(factory: &str) -> Option<String> {
    if !factory.starts_with("__") {
        return None;
    }
    // `Popen(..., text=True)` reports as the `process.Popen` the user wrote.
    if factory.starts_with("__process_popen_") {
        return seam_source_callee_name("__process_popen");
    }
    let found = SEAM_GENERIC_CTORS
        .iter()
        .find(|(_, _, ctor, _)| *ctor == factory)
        .map(|(m, t, _, _)| format!("{m}.{t}"));
    if found.is_some() {
        return found;
    }
    // A `process` variant (`__process_run_shell_text`, #2054 #2056) is reported
    // under the function the user called.
    let stem = factory.strip_suffix("_text").unwrap_or(factory);
    let stem = stem.strip_suffix("_shell").unwrap_or(stem);
    if stem != factory && stem.starts_with("__process_") {
        return seam_source_callee_name(stem);
    }
    None
}

/// The Python spelling `concurrent.futures.<rest>` of the `concurrent` futures
/// surface (#2072): `Some("concurrent.<rest>")` for a dotted type or attribute
/// path under `concurrent.futures`, else `None`. The module linker rewrites the
/// Python spelling to the flat one, so the rest of the compiler sees only
/// `concurrent.X`.
pub fn canonical_futures_path(dotted: &str) -> Option<String> {
    dotted
        .strip_prefix("concurrent.futures.")
        .filter(|rest| !rest.is_empty() && !rest.contains('.'))
        .map(|rest| format!("concurrent.{rest}"))
}

/// If `module.ty` names a seam generic, its bare prelude free constructor
/// (`("concurrent", "Queue") -> "new_queue"`).
pub fn seam_generic_ctor(module: &str, ty: &str) -> Option<&'static str> {
    SEAM_GENERIC_CTORS
        .iter()
        .find(|(m, t, _, _)| *m == module && *t == ty)
        .map(|(_, _, ctor, _)| *ctor)
}

/// Rewrite a seam module-qualified generic *constructor callee* to its bare
/// prelude free constructor, or `None` if `callee` is not such a form:
///
/// - `concurrent.Queue`      → `new_queue`        (T inferred from the sink)
/// - `concurrent.Queue[T]`   → `new_queue[T]`     (explicit type argument)
///
/// Only the callee shape is matched here; the value arguments and the explicit
/// type-argument subscript are carried through verbatim, so argument type-checks
/// and the existing generic-call machinery apply unchanged.
pub fn desugar_seam_ctor_callee(callee: &Expr) -> Option<Expr> {
    match callee {
        // `concurrent.Queue(...)` — the module-qualified constructor, no explicit
        // type argument (T is inferred from the binding's annotation).
        Expr::Attr { base, name, span } => {
            if let Expr::Name(module, _) = base.as_ref() {
                let ctor = seam_generic_ctor(module, name)?;
                return Some(Expr::Name(ctor.to_string(), *span));
            }
            None
        }
        // `concurrent.Queue[T](...)` — explicit type argument on the dotted
        // constructor; preserve the `[T]` subscript onto the bare constructor.
        Expr::Index { base, index, span } => {
            if let Expr::Attr {
                base: mbase,
                name,
                span: aspan,
            } = base.as_ref()
            {
                if let Expr::Name(module, _) = mbase.as_ref() {
                    let ctor = seam_generic_ctor(module, name)?;
                    return Some(Expr::Index {
                        base: Box::new(Expr::Name(ctor.to_string(), *aspan)),
                        index: index.clone(),
                        span: *span,
                    });
                }
            }
            None
        }
        _ => None,
    }
}

/// The `str`-returning XML serializer for a literal Unicode encoding. Nonliteral
/// encodings use the byte-returning entry point, so they return `None` here.
fn xml_unicode_callee(callee: &Expr, args: &[Arg]) -> Option<Expr> {
    if let Expr::Attr { base, name, span } = callee {
        if matches!(base.as_ref(), Expr::Name(module, _) if module == "xml")
            && matches!(name.as_str(), "tostring" | "tostringlist")
        {
            let encoding = args
                .iter()
                .find(|arg| arg.name.as_deref() == Some("encoding"))
                .or_else(|| args.iter().filter(|arg| arg.name.is_none()).nth(1));
            if encoding.is_some_and(|arg| matches!(
                &arg.value,
                Expr::Str { value, bytes: false, fstring: false, .. } if value.eq_ignore_ascii_case("unicode")
            )) {
                let helper = if name == "tostring" {
                    "__xml_tostring_unicode"
                } else {
                    "__xml_tostringlist_unicode"
                };
                return Some(Expr::Name(helper.into(), *span));
            }
        }
    }
    None
}

/// Is keyword argument `name` present as the literal `True`?
fn kwarg_true(args: &[Arg], name: &str) -> bool {
    args.iter()
        .any(|a| a.name.as_deref() == Some(name) && matches!(a.value, Expr::Bool(true, _)))
}

/// Is keyword argument `name` present with a value other than the literal
/// `None`?
fn kwarg_given(args: &[Arg], name: &str) -> bool {
    args.iter()
        .any(|a| a.name.as_deref() == Some(name) && !matches!(a.value, Expr::None(_)))
}

/// The `process` keyword arguments whose value selects the called variant
/// (#2054 #2056): they must be the literal `True` or `False`, because the
/// variant (and so the result type: `bytes` or `str`) is chosen at compile
/// time.
pub const PROCESS_LITERAL_KWARGS: &[&str] = &["text", "universal_newlines", "shell"];

/// The prelude factory a `process` run-family / `Popen` call reaches, given its
/// arguments (#2054 #2056 #2057): CPython selects text mode with `text=True`,
/// `universal_newlines=True` or an `encoding=` / `errors=` argument, and a
/// shell command with `shell=True`. Each combination is its own prelude
/// function (`__process_run_shell_text`, …), generated by
/// `parser::process_prelude_src`. `None` for any other factory.
pub fn process_call_variant(factory: &str, args: &[Arg]) -> Option<String> {
    let (stem, always_shell, text_capable) = match factory {
        "__process_run" | "__process_check_run" | "__process_check_output" | "__process_popen" => {
            (factory, false, true)
        }
        "__process_run_shell" => ("__process_run", true, true),
        "__process_call" | "__process_check_call" => (factory, false, false),
        _ => return None,
    };
    let shell = always_shell || kwarg_true(args, "shell");
    let text = text_capable
        && (kwarg_true(args, "text")
            || kwarg_true(args, "universal_newlines")
            || kwarg_given(args, "encoding")
            || kwarg_given(args, "errors"));
    Some(format!(
        "{stem}{}{}",
        if shell { "_shell" } else { "" },
        if text { "_text" } else { "" }
    ))
}

/// [`desugar_seam_ctor_callee`] plus the variant selections that need the call's
/// arguments: XML text output ([`xml_unicode_callee`]) and the `process` family
/// ([`process_call_variant`]).
pub fn desugar_seam_call_callee(callee: &Expr, args: &[Arg]) -> Option<Expr> {
    if let Some(xml) = xml_unicode_callee(callee, args) {
        return Some(xml);
    }
    let desugared = desugar_seam_ctor_callee(callee)?;
    if let Expr::Name(factory, span) = &desugared {
        if let Some(variant) = process_call_variant(factory, args) {
            return Some(Expr::Name(variant, *span));
        }
    }
    Some(desugared)
}

/// Implementation names for the opaque synchronization types.
///
/// Each is an unspellable internal name (`$SyncMutex`, #2478): the prelude
/// source declares the backing structs as `SyncMutex`, … and
/// [`prelude_internal_type`] renames those identifier tokens before the prelude
/// is parsed, so a user type named `SyncMutex` is an ordinary user type and
/// never hijacks a `sync.Mutex` annotation inside the prelude.
pub fn sync_type(name: &str) -> Option<&'static str> {
    Some(match name {
        "sync.Mutex" => "$SyncMutex",
        "sync.RWMutex" => "$SyncRWMutex",
        "sync.WaitGroup" => "$SyncWaitGroup",
        "sync.Once" => "$SyncOnce",
        "sync.RLock" => "$SyncRLock",
        "sync.Event" => "$SyncEvent",
        "sync.Semaphore" => "$SyncSemaphore",
        "sync.Condition" => "$SyncCondition",
        _ => return None,
    })
}

pub fn is_sync_type(name: &str) -> bool {
    matches!(
        name,
        "$SyncMutex"
            | "$SyncWaitGroup"
            | "$SyncOnce"
            | "$SyncRLock"
            | "$SyncEvent"
            | "$SyncSemaphore"
            | "$SyncCondition"
            | "$SyncRWMutex"
    )
}

/// The source spelling of an internal synchronization type (`$SyncMutex` →
/// `sync.Mutex`), for diagnostics (#2478). `None` for any other name.
pub fn sync_source_name(name: &str) -> Option<&'static str> {
    Some(match name {
        "$SyncMutex" => "sync.Mutex",
        "$SyncRWMutex" => "sync.RWMutex",
        "$SyncWaitGroup" => "sync.WaitGroup",
        "$SyncOnce" => "sync.Once",
        "$SyncRLock" => "sync.RLock",
        "$SyncEvent" => "sync.Event",
        "$SyncSemaphore" => "sync.Semaphore",
        "$SyncCondition" => "sync.Condition",
        "$SyncReadGuard" => "sync.RWMutex read guard",
        "$SyncWriteGuard" => "sync.RWMutex write guard",
        _ => return None,
    })
}

/// The prelude-internal type names that are renamed to an unspellable `$Name`
/// when the prelude source is tokenized (#2478): the opaque synchronization
/// handles and the `RWMutex` guards. The prelude spells them as ordinary
/// identifiers (`SyncMutex`); a user program never can, so a user type of the
/// same name stays distinct. `Some("$SyncMutex")` for `"SyncMutex"`, else `None`.
pub fn prelude_internal_type(name: &str) -> Option<&'static str> {
    Some(match name {
        "SyncMutex" => "$SyncMutex",
        "SyncRWMutex" => "$SyncRWMutex",
        "SyncWaitGroup" => "$SyncWaitGroup",
        "SyncOnce" => "$SyncOnce",
        "SyncRLock" => "$SyncRLock",
        "SyncEvent" => "$SyncEvent",
        "SyncSemaphore" => "$SyncSemaphore",
        "SyncCondition" => "$SyncCondition",
        "SyncReadGuard" => "$SyncReadGuard",
        "SyncWriteGuard" => "$SyncWriteGuard",
        _ => return None,
    })
}

/// Opaque logging types nameable in callback signatures and annotations.
pub fn logging_handle_type(name: &str) -> Option<&'static str> {
    Some(match name {
        "logging.Logger" => "$logging_logger",
        "logging.Handler" => "$logging_handler",
        "logging.Formatter" => "$logging_formatter",
        "logging.Filter" => "$logging_filter",
        "logging.LogRecord" => "$logging_record",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::span::Span;

    fn name(s: &str) -> Expr {
        Expr::Name(s.to_string(), Span::empty_at(0))
    }

    #[test]
    fn bare_type_lookup() {
        assert_eq!(seam_generic_bare_type("concurrent.Queue"), Some("Queue"));
        assert_eq!(seam_generic_bare_type("concurrent.Counter"), None);
        assert_eq!(seam_generic_bare_type("Queue"), None);
        assert_eq!(seam_generic_bare_type("other.Queue"), None);
        assert_eq!(seam_generic_bare_type("a.b.Queue"), None);
        // The collections surface names resolve to their distinct backing
        // prelude structs (#972), so `collections.Counter` does NOT collide with
        // the `concurrent.Counter` prelude struct (D-0078).
        assert_eq!(
            seam_generic_bare_type("collections.Counter"),
            Some("CounterMap")
        );
        assert_eq!(
            seam_generic_bare_type("collections.defaultdict"),
            Some("DefaultDict")
        );
        assert_eq!(
            seam_generic_bare_type("collections.OrderedDict"),
            Some("OrderedMap")
        );
    }

    #[test]
    fn ctor_lookup() {
        assert_eq!(seam_generic_ctor("concurrent", "Queue"), Some("new_queue"));
        assert_eq!(seam_generic_ctor("concurrent", "Counter"), None);
        assert_eq!(seam_generic_ctor("other", "Queue"), None);
        assert_eq!(
            seam_generic_ctor("collections", "Counter"),
            Some("new_counter")
        );
        assert_eq!(
            seam_generic_ctor("collections", "defaultdict"),
            Some("new_defaultdict")
        );
        assert_eq!(
            seam_generic_ctor("collections", "OrderedDict"),
            Some("new_ordered_dict")
        );
    }

    #[test]
    fn desugar_inferred_form() {
        // concurrent.Queue  ->  new_queue
        let callee = Expr::Attr {
            base: Box::new(name("concurrent")),
            name: "Queue".to_string(),
            span: Span::empty_at(0),
        };
        match desugar_seam_ctor_callee(&callee) {
            Some(Expr::Name(n, _)) => assert_eq!(n, "new_queue"),
            other => panic!("expected bare new_queue, got {other:?}"),
        }
    }

    #[test]
    fn desugar_explicit_form() {
        // concurrent.Queue[str]  ->  new_queue[str]
        let callee = Expr::Index {
            base: Box::new(Expr::Attr {
                base: Box::new(name("concurrent")),
                name: "Queue".to_string(),
                span: Span::empty_at(0),
            }),
            index: Box::new(name("str")),
            span: Span::empty_at(0),
        };
        match desugar_seam_ctor_callee(&callee) {
            Some(Expr::Index { base, index, .. }) => {
                assert!(matches!(base.as_ref(), Expr::Name(n, _) if n == "new_queue"));
                assert!(matches!(index.as_ref(), Expr::Name(n, _) if n == "str"));
            }
            other => panic!("expected new_queue[str], got {other:?}"),
        }
    }

    #[test]
    fn non_seam_callees_untouched() {
        // A non-seam module attribute, and a bare name, are left alone.
        let counter = Expr::Attr {
            base: Box::new(name("concurrent")),
            name: "Counter".to_string(),
            span: Span::empty_at(0),
        };
        assert!(desugar_seam_ctor_callee(&counter).is_none());
        assert!(desugar_seam_ctor_callee(&name("new_queue")).is_none());
    }
}
