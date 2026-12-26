//! Zap's source-level type model (ticket #129).
//!
//! The `Ty` type the checker infers and the `*Info` records it builds for
//! registered enums/structs/interfaces, plus the pure type operations over them
//! (`assignable`/`join`/`num_join`/`default_type` and the operator-dunder
//! tables). Split out of `zapc_sema` so edits to the `Checker` or a per-module
//! type-check twin no longer recompile this stable model. `zapc_sema` re-exports
//! `Ty`, so `zapc_sema::Ty` is unchanged; the records and helpers are `pub` here
//! because the `Checker` (now in a separate crate) builds and reads them.

use std::collections::{HashMap, HashSet};

use zapc_syntax::ast::{BinOp, Type};
use zapc_syntax::span::Span;

/// The closed numeric-array element dtype, re-exported from the ZIR's
/// [`zapc_ir_core::Dtype`] (#2291, RFC #2290). The first-class `array[dtype]`
/// sema type [`Ty::Array`] carries an `Option<Dtype>` over exactly this enum, so
/// the element vocabulary is shared with the lowering rather than duplicated —
/// `array[dtype]`, not an arbitrary `Array[T]` (object sequences stay
/// [`Ty::List`]). Downstream names it as `zapc_sema_types::Dtype`.
pub use zapc_ir_core::Dtype;

pub mod cap;

/// The distinct families of opaque streaming-crypto contexts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CryptoCtxKind {
    /// A streaming message digest.
    Hash,
    /// A foreign-backed message digest borrowed from a with block.
    ScopedHash,
    /// The opening expression of a foreign-backed hash with block.
    HashScope,
    /// A streaming HMAC context.
    Hmac,
    /// An OpenSSL-backed streaming HMAC context (#1947): the `hmac` module's
    /// handle, distinct from the self-contained [`Hmac`] (`crypto.hmac_new`) so
    /// the two cannot be mixed. Backs the full Python `digestmod` breadth
    /// (md5/sha3_256/sha512_256/blake2b) and the `update`/`digest`/`hexdigest`/
    /// `copy` methods + `name`/`digest_size`/`block_size` attributes.
    HmacEvp,
}

/// The distinct kinds of opaque `net` socket handle (#1977). A `net` socket is
/// no longer typed `bytes` (which let a handle be indexed, sliced, concatenated,
/// printed or sent as data, and let any `str`/`bytes`/`int` be passed where a
/// handle is expected — a memory-safety hole, since the runtime casts the value
/// to `ZapSock { int kind; int fd; void *pd; ... }`). It is now one of these
/// distinct opaque handle kinds, so cross-kind misuse (a listener where a
/// connection is expected, or vice versa) and non-handle arguments are compile
/// errors. Both kinds still flow through the `tls` / `http` calls that share a
/// connection handle (those widen their handle argument to accept them).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetHandleKind {
    /// A connected socket: `net.connect`, `net.accept`, the UDP / Unix-domain
    /// sockets, and anything `net.send` / `net.recv` / `net.close_conn` operate
    /// on. Spelled `net.Socket` in source.
    Socket,
    /// A listening socket: `net.listen` / `net.listen_unix`, consumed by
    /// `net.accept`. Spelled `net.Listener` in source.
    Listener,
    /// A buffered stream reader over a socket (#1991): `net.reader(conn)`,
    /// consumed by `net.readline` / `net.read_exact`. Spelled `net.Reader` in
    /// source. A distinct kind (rather than the untyped `bytes` handle io.reader
    /// uses) so a non-reader value cannot be read as a `ZapNetReader` — the same
    /// safety the socket handles gained in #1977.
    Reader,
}

/// The distinct kinds of opaque `io` handle (#1805), modelled on
/// [`NetHandleKind`] (#1977). The buffered reader, the buffered writer, the file
/// object, the standard-output tokens and the in-memory buffers were all typed
/// `bytes`, so a wrong value type-checked and the runtime read it as its own C
/// struct (`io.readline(b"abc")` read 3 bytes as an 8 KiB reader;
/// `for line in sys.stdin()` iterated the reader's internal bytes). Each kind is
/// now a distinct opaque GC reference: passing `bytes` or the wrong kind is a
/// compile error and a handle cannot be indexed, sliced, printed, measured or
/// iterated as data. Sema-only: the `io` / `sys` lowering facets still emit the
/// one GC pointer word (`Ty::Bytes` at the IR level).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IoHandleKind {
    /// A buffered line reader over a descriptor or callback (`io.reader(fd)`,
    /// the `http` streaming bodies, `sys.stdin`'s reader). Spelled `io.Reader`.
    Reader,
    /// The queued-writer handle inside the prelude `Writer`. Spelled
    /// `io.WriterHandle`.
    Writer,
    /// The file handle inside the prelude `File` / `TempFile`. Spelled
    /// `io.FileHandle`.
    File,
    /// The stdout / stderr token inside the prelude `StdStream`. Spelled
    /// `io.StdHandle`.
    Std,
    /// The text buffer inside the prelude `StringIO` (#1809). Spelled
    /// `io.StringBuffer`.
    StringBuffer,
    /// The byte buffer inside the prelude `BytesIO` (#1809). Spelled
    /// `io.BytesBuffer`.
    BytesBuffer,
}

impl IoHandleKind {
    /// The source spelling (`io.Reader`, …).
    pub fn spelling(self) -> &'static str {
        match self {
            IoHandleKind::Reader => "io.Reader",
            IoHandleKind::Writer => "io.WriterHandle",
            IoHandleKind::File => "io.FileHandle",
            IoHandleKind::Std => "io.StdHandle",
            IoHandleKind::StringBuffer => "io.StringBuffer",
            IoHandleKind::BytesBuffer => "io.BytesBuffer",
        }
    }

    /// The kind a source spelling names, if any.
    pub fn from_spelling(name: &str) -> Option<IoHandleKind> {
        Some(match name {
            "io.Reader" => IoHandleKind::Reader,
            "io.WriterHandle" => IoHandleKind::Writer,
            "io.FileHandle" => IoHandleKind::File,
            "io.StdHandle" => IoHandleKind::Std,
            "io.StringBuffer" => IoHandleKind::StringBuffer,
            "io.BytesBuffer" => IoHandleKind::BytesBuffer,
            _ => return None,
        })
    }
}

/// The distinct kinds of opaque native handle owned by the `zlib`, `gzip`,
/// `threading` and `http` modules (#2483), modelled on [`NetHandleKind`] (#1977)
/// and [`TlsHandleKind`] (#2013). Each was typed `bytes`, so a forged `bytes`
/// value (or one module's handle passed to another) type-checked and reached C
/// code that casts it to the module's own struct (`z_stream`, the gzip codec, the
/// thread record, the HTTP response / request / streaming writer). The
/// subprocess and HTTP connection-pool handles were a bare `int64` (a non-GC
/// `malloc` address), so `Popen(_h=12345)` or arithmetic on the handle forged
/// one. Each kind is now a distinct opaque type: passing `bytes` / `int64` or
/// another kind is a compile error, and a handle cannot be indexed, sliced,
/// printed, measured, concatenated or used in arithmetic. Sema-only: the
/// lowering facets still emit the same IR word — the one GC pointer word
/// (`Ty::Bytes`) for the GC-managed kinds, an `I64` for
/// [`NativeHandleKind::is_int_word`] kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeHandleKind {
    /// The deflate stream inside the prelude `zlib.Compress` (`zlib.compressobj`).
    /// Spelled `zlib.CompressHandle`.
    ZlibCompress,
    /// The inflate stream inside the prelude `zlib.Decompress`
    /// (`zlib.decompressobj`). Spelled `zlib.DecompressHandle`.
    ZlibDecompress,
    /// The streaming codec inside the prelude `GzipFile`. Spelled `gzip.Codec`.
    GzipCodec,
    /// The OS-thread record inside the prelude `threading.Thread`. Spelled
    /// `threading.ThreadHandle`.
    Thread,
    /// An HTTP client response (`http.get` / `post` / `request` / `stream` /
    /// `request_from`, `http.Client` methods). Spelled `http.Response`.
    HttpResponse,
    /// An HTTP server request (`http.read_request` / `read_request_stream`).
    /// Spelled `http.Request`.
    HttpRequest,
    /// An incremental server response writer (`http.begin_response`). Spelled
    /// `http.ResponseWriter`.
    HttpWriter,
    /// The keep-alive connection pool inside the prelude `http.Client` (a non-GC
    /// `malloc` address, an `I64` at the IR level). Spelled `http.Pool`.
    HttpPool,
    /// The child-process record inside the prelude `process.Popen` (a non-GC
    /// `malloc` address, an `I64` at the IR level). Spelled
    /// `process.PopenHandle`.
    Popen,
    /// The traced cursor behind XML parsing and incremental input.
    XmlCursor,
}

impl NativeHandleKind {
    /// Every kind, in declaration order (for exhaustive tests).
    pub const ALL: [NativeHandleKind; 10] = [
        NativeHandleKind::ZlibCompress,
        NativeHandleKind::ZlibDecompress,
        NativeHandleKind::GzipCodec,
        NativeHandleKind::Thread,
        NativeHandleKind::HttpResponse,
        NativeHandleKind::HttpRequest,
        NativeHandleKind::HttpWriter,
        NativeHandleKind::HttpPool,
        NativeHandleKind::Popen,
        NativeHandleKind::XmlCursor,
    ];

    /// Whether the handle is a non-GC `malloc` address carried as an `int64`
    /// word at the IR level (`http.Pool`, `process.PopenHandle`) rather than a
    /// GC pointer word (`Ty::Bytes`).
    pub fn is_int_word(self) -> bool {
        matches!(self, NativeHandleKind::HttpPool | NativeHandleKind::Popen)
    }

    /// The source spelling (`zlib.CompressHandle`, `http.Response`, …).
    pub fn spelling(self) -> &'static str {
        match self {
            NativeHandleKind::ZlibCompress => "zlib.CompressHandle",
            NativeHandleKind::ZlibDecompress => "zlib.DecompressHandle",
            NativeHandleKind::GzipCodec => "gzip.Codec",
            NativeHandleKind::Thread => "threading.ThreadHandle",
            NativeHandleKind::HttpResponse => "http.Response",
            NativeHandleKind::HttpRequest => "http.Request",
            NativeHandleKind::HttpWriter => "http.ResponseWriter",
            NativeHandleKind::HttpPool => "http.Pool",
            NativeHandleKind::Popen => "process.PopenHandle",
            NativeHandleKind::XmlCursor => "xml.Cursor",
        }
    }

    /// The kind a source spelling names, if any.
    pub fn from_spelling(name: &str) -> Option<NativeHandleKind> {
        NativeHandleKind::ALL
            .into_iter()
            .find(|k| k.spelling() == name)
    }
}

/// The distinct kinds of opaque `tls` handle (#2013), modelled on
/// [`NetHandleKind`] (#1977). TLS contexts, listeners and connections were all
/// typed `bytes`, so a wrong object or argument reached the runtime unchecked
/// (the runtime casts the value to `ZapTls` / `ZapTlsListener` / `ZapTlsCtx`,
/// and e.g. passing a `bytes` as a context segfaulted inside `SSL_CTX_up_ref`).
/// Each kind is now a distinct opaque GC reference, so cross-kind misuse (a
/// context where a connection is expected, or vice versa) and non-handle
/// arguments are compile errors, and a handle cannot be read as data. Like
/// [`NetHandleKind`] it is sema-only: the `tls` lowering facet still emits the
/// one GC pointer word (`Ty::Bytes` / `Ty::Ptr` at the IR level), so IR /
/// codegen / GC-rooting are unchanged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TlsHandleKind {
    /// A TLS connection: `tls.connect` / `tls.connect_insecure` / `tls.accept`,
    /// and anything `tls.send` / `tls.recv` / `tls.close_conn` operate on. Also
    /// flows through the `net` transport-seam calls and the `http` client that
    /// share a connection handle. Spelled `tls.Conn` in source.
    Conn,
    /// A TLS client/server configuration context: `tls.create_default_context`
    /// / `tls.SSLContext`, consumed by `tls.load_verify_locations` /
    /// `tls.load_cert_chain` and the optional trailing context argument of
    /// `tls.connect` / `tls.listen`. Spelled `tls.Context` in source.
    Context,
    /// A TLS listening socket: `tls.listen`, consumed by `tls.accept` /
    /// `tls.port` / `tls.close_listener`. Spelled `tls.Listener` in source.
    Listener,
    /// A TLS engine over a caller-driven memory transport (#2026 `wrap_bio`): an
    /// `SSL` whose ciphertext flows through two [`MemBio`] handles rather than a
    /// socket fd, so TLS can run over a non-socket transport. Consumed by
    /// `tls.obj_do_handshake` / `obj_read` / `obj_write` / `obj_unwrap`. Spelled
    /// `tls.SSLObject` in source.
    Object,
    /// An in-memory BIO buffer (#2026 `wrap_bio`): the incoming (ciphertext from
    /// the peer) or outgoing (ciphertext to the peer) side of an
    /// [`Object`]. Fed / drained with `tls.membio_write` / `membio_read`.
    /// Spelled `tls.MemBio` in source.
    MemBio,
}

/// A resolved type.
#[derive(Clone, Debug, PartialEq)]
pub enum Ty {
    Int64,
    Int32,
    /// Signed fixed-width narrow integers (#1654), first-class scalar value
    /// types completing the signed family below `int32`. Width-stable and
    /// wrapping (two's-complement), inferring literals to context and widening
    /// implicitly up the signed tower (`int8`→`int16`→`int32`→`int64`), exactly
    /// like `int32`/`int64` (ADR `decisions/lang/1654-fixed-width-integer-semantics.md`).
    /// Narrowing is always an explicit `intN(...)` cast (D-0020). They
    /// previously existed only as array `Dtype`s / ZIR `I8`/`I16` types with no
    /// scalar `Ty`, so a scalar annotation `int8 x` resolved to `Ty::Unknown`.
    Int8,
    Int16,
    /// Unsigned fixed-width integers (#552, D-0019 amendment). Reintroduced for
    /// C FFI (#539) and array dtypes. They are a distinct, non-interchangeable
    /// family: there is **no implicit conversion** between signed and unsigned
    /// (mixing them in arithmetic/comparison is a compile error, ZAP4015), and
    /// narrowing always requires an explicit `uintN(...)` / `intN(...)` cast
    /// (D-0020). Implicit *widening* is allowed only up the unsigned tower
    /// (`uint8`→`uint16`→`uint32`→`uint64`). Overflow wraps (two's-complement
    /// modular arithmetic), matching C.
    Uint8,
    Uint16,
    Uint32,
    Uint64,
    /// Pointer-width unsigned integer (`usize`, 64-bit on the supported
    /// x86_64/aarch64 targets). The single canonical name for a size/count at
    /// the C boundary; `size_t` is only the C *mapping target* (future #542
    /// `@repr(c)`), never a Zap-level alias (D-0019 locks "no type aliases").
    /// `usize` takes part in no implicit conversion — every `usize` conversion
    /// is explicit — because its width is platform-dependent.
    Usize,
    Float64,
    Float32,
    Bool,
    Str,
    Bytes,
    /// A **mutable, growable** byte buffer (#1385) — the mutable sibling of the
    /// immutable [`Ty::Bytes`]. Physically a dedicated `ZapByteArray {len, cap,
    /// data}` reference whose `data` is a separate atomic byte buffer, so it maps
    /// to `ptr` in codegen like `bytes`/`list` (no new IR scalar). Supports
    /// indexed get/set (`a[i]` / `a[i] = v`, `int64` bytes 0..=255),
    /// `append`/`extend`/`+=`, `a + b` (a new `bytearray`), `bytes(a)`, `len`,
    /// byte-wise iteration, and content `==`/`!=` against `bytes` and `bytearray`.
    /// `bytearray(b)` copies, so mutating the result never writes the source.
    ByteArray,
    /// A **borrowed, non-owning view** of a `str`'s bytes (#1082, borrowed-bytes
    /// RFC — discussion #1097). A `strview` names an existing string's bytes
    /// `(backing, byte_offset, byte_len)` **without allocating an owned `ZapStr`
    /// or copying**, for read-only consumers (`dict.get`/`in`, `set` membership,
    /// hash, `==`, `startswith`/`endswith`/`contains`, `int()`/`float()`/parse,
    /// write-to-output). It is created explicitly (`s.view()` / `s.view(lo, hi)`,
    /// sub-viewed with `v[lo:hi]`), so `str[a:b]`'s copy semantics (D-0025) are
    /// unchanged — views are opt-in.
    ///
    /// A `strview` is an **affine, non-escaping** value tied to its backing's
    /// lifetime: the checker rejects storing it into a dict/list/field/global,
    /// returning it, or capturing it in a closure/first-class-fn (`ZAP5130`),
    /// reusing the `@scoped` machinery (#876). At the zir level it lowers to a
    /// by-value tuple `(str, int64, int64)`, so the backing pointer is traced and
    /// rewritten on a moving-Immix evacuation via the existing aggregate-root
    /// `(base, desc)` pairs (#586) — the base+offset ("2b") representation the
    /// RFC settled on, with no new GC-root machinery.
    StrView,
    /// A **borrowed, non-owning view** of a `bytes` value's bytes (#1082
    /// follow-up): the `bytes` counterpart of [`Ty::StrView`]. A `bytesview`
    /// names an existing `bytes`'s storage `(backing, byte_offset, byte_len)`
    /// **without allocating or copying**, for the same read-only consumers. It is
    /// created with `b.view()` / `b.view(lo, hi)`; unlike `strview`, its bounds
    /// are **byte** indices (I#337 — `bytes` is byte-indexed, not codepoint-
    /// indexed). It is affine under the identical rule (`ZAP5135`) and lowers to a
    /// by-value tuple `(bytes, int64, int64)`, tracked through evacuation by the
    /// same aggregate-root pairs (#586).
    BytesView,
    Char,
    Bigint,
    Complex,
    /// An untyped integer literal (Go-style), assignable to any numeric type;
    /// defaults to `int64` when it must become concrete.
    UntypedInt,
    /// An untyped float literal; defaults to `float64`.
    UntypedFloat,
    /// No value (void function result / statement).
    Unit,
    /// The result of `range(...)`: an iterable yielding `int64`.
    Range,
    List(Box<Ty>),
    Dict(Box<Ty>, Box<Ty>),
    Set(Box<Ty>),
    /// A built-in `heap[T]` priority queue (D-0057): a min-heap by default, with
    /// an optional `cmp=` selecting max/custom ordering. A GC-managed reference
    /// type, joining `list`/`dict`/`set`/`array`.
    Heap(Box<Ty>),
    /// A built-in `deque[T]` double-ended queue (#983, D-0208): O(1) push/pop at
    /// both ends with an optional bounded `maxlen`. A GC-managed reference type
    /// like `list`; any storable element (no capability bound).
    Deque(Box<Ty>),
    /// A built-in `oset[T]` insertion-ordered set (#983, D-0208): membership like
    /// `set` (element must be `Hashable`) but iteration follows first-add order.
    OSet(Box<Ty>),
    /// The prelude generic enum `Optional[T]` (I#154) with its payload type `T`
    /// preserved (#1452). Previously sema erased the payload — every `Optional[T]`
    /// resolved to the opaque `Named("Optional")` — so a payload-type mismatch was
    /// invisible to the type checker and only caught in IR lowering
    /// (`check_optional_payload`, #1407; `check_numeric_payload`, #1379). Carrying
    /// the payload (like `List`/`Dict`) lets `assignable`/`coercible` be
    /// payload-aware — `Optional[U]` is assignable to `Optional[T]` iff `U == T`
    /// (reject on mismatch, **no new widening**; locked by the #1379/#1407 ADRs) —
    /// so the mismatch surfaces through the sema-only `check_source`/LSP path. A
    /// bare, un-parameterized `Optional` (or an `Optional.None` with no recoverable
    /// payload) carries [`Ty::Unknown`], which is a wildcard on both sides. The
    /// name mangles identically to the old `Named("Optional")`-plus-argument form
    /// (`to_ast_type` → `Optional[T]`), so monomorphization is byte-for-byte
    /// unchanged.
    Optional(Box<Ty>),
    /// A fixed-arity, heterogeneous, immutable tuple (D-0019/D-0049) carrying its
    /// element types in positional order. The empty tuple `()` is the unit value.
    Tuple(Vec<Ty>),
    /// A variadic `tuple[T]` (#1461, RFC #1472): a dynamic-length, immutable,
    /// homogeneous, hashable sequence — Python's `tuple(iterable)` result. The
    /// one-type-argument sibling of the fixed heterogeneous [`Ty::Tuple`]:
    /// `(A, B)` stays fixed, `tuple[T]` / `tuple(iterable)` is this variadic form.
    /// Like `list`/`set` it is a GC-managed reference type, but immutable and
    /// hashable-iff-`T`-is (so usable as a `dict`/`set` key).
    VarTuple(Box<Ty>),
    /// A typed channel `channel[T]` (ticket #25, D-0031): a first-class reference
    /// value over which `T` values are sent (`ch <- v`) and received (`<-ch`).
    Chan(Box<Ty>),
    /// A concurrent `AtomicArray[T]` (#844, D-01xx): a fixed-capacity array of
    /// atomically CAS-able reference/word slots — the pointer-array primitive the
    /// field-based `Atomic[T]` (D-0066) cannot express. A GC-managed reference
    /// type; `@shareable` so it may back a mutable module global (D-0113).
    AtomicArray(Box<Ty>),
    /// A first-class numeric array `array[dtype]` (#2291, RFC #2290, epic #2294),
    /// carrying its element [`Dtype`] **and its rank** precisely at the leaves and
    /// decaying to unknown on flow ("carry at leaves, decay on flow"). The two
    /// payloads are independent `Option`s — `Array(dtype, rank)` — and EACH decays
    /// to `None` on its own when it stops being statically certain:
    ///
    /// - `dtype: Some(d)` — a leaf whose element dtype is certain (an
    ///   `array[d]([...])` literal or a binding/parameter/return annotated
    ///   `array[d]`); `None` — a dtype-unknown array.
    /// - `rank: Some(n)` — the number of axes is statically certain: an N-D array
    ///   **literal** (nesting depth), a rank-**preserving** op (element-wise
    ///   arithmetic / comparison mask / bitwise / unary / a basic slice carry the
    ///   broadcast rank), or a rank-**dropping** op (a scalar index drops one
    ///   axis; a rank-1 scalar index reaches a scalar element). `None` — the rank
    ///   is not statically known: a `reshape` to a runtime shape, a mask/fancy
    ///   gather, a multi-axis subscript, a reduction, or any array whose rank was
    ///   never established. Shape itself is **never** typed (RFC non-goal): rank
    ///   is the axis *count* only, carried where it is certain (#2293, Phase 3).
    ///
    /// Both `None`s together (`Array(None, None)`) are the fully-decayed array and
    /// behave **exactly like the pre-#2291 loose array** (which erased to
    /// [`Ty::Unknown`]).
    ///
    /// The design is **strictly more precise, never more restrictive** than the
    /// erase-to-`Unknown` model it replaces (#24): a more-precise array is
    /// assignable to any less-precise one and to every context that accepted a
    /// loose array. [`assignable`] compares ONLY the dtype (rank never gates
    /// assignability — a known-rank array flows into any array slot), so the sole
    /// new diagnostic stays the dtype **mismatch between two KNOWN leaves**
    /// (`array[f64] a = array[i32]([...])`), never fired inside array arithmetic
    /// (which decays its dtype first). Likewise [`display`] shows only the dtype
    /// (`array[f64]` / `array`), so rank is invisible to every diagnostic string.
    ///
    /// Codegen/runtime are unchanged: the ZIR `zapc_ir_core::Ty::Array(Dtype,
    /// rank)` stays authoritative and the lowering already has both, so this is a
    /// front-end-typing-only refinement. No promotion lattice (Phase 2 #2292) and
    /// no shape in Phase 3.
    Array(Option<Dtype>, Option<u8>),
    /// A coroutine-local execution-context variable `ContextVar[T]` (#1237,
    /// PROVISIONAL): a key under which a typed value is bound for the *current*
    /// coroutine and read by deep callees across suspension/resumption and
    /// worker migration. Isolated per coroutine; a `spawn`ed child inherits a
    /// snapshot of the parent's bindings. A GC-managed reference type (the object
    /// identity is the lookup key); `@shareable` so one `ContextVar` can be a
    /// module global shared across coroutines (D-0113). Zap's `contextvars`.
    ContextVar(Box<Ty>),
    /// The opaque token returned by `ContextVar.set(v)` and consumed by
    /// `reset(token)` to restore the context to the state just before that `set`
    /// (#1237, PROVISIONAL). A GC-managed reference, deliberately non-generic and
    /// opaque so it cannot be forged or inspected.
    CtxToken,
    /// A **first-class type value** `Type[T]` (#1527): the value a bare primitive
    /// type name denotes in value position, so a concrete type can be passed as a
    /// library-decorator argument (`@cli.option("--count", int64, default=1)`).
    /// `T` is the represented type, carried so two type values are **statically
    /// distinguishable** (`Type[int64]` != `Type[str]`) and a non-type argument in
    /// a `Type[T]` position is a precise error. Scoped to the primitive scalar
    /// types in v1 (see [`primitive_type_value_ty`]); user struct/enum type values
    /// are deferred (the type-vs-constructor ambiguity — ADR
    /// `decisions/lang/1527-type-args-to-decorators.md`).
    ///
    /// It bridges to the AST annotation `Type[T]` (`to_ast_type`), so
    /// monomorphization's `unify` binds `T` across the `Named("Type", [..])`
    /// arguments it already recurses. At the IR level it **erases to a plain
    /// `int64` type-id constant** ([`type_value_id`]): no runtime reflection graph
    /// (that is E2, #1250), no new IR type, and no GC root — a scalar token the
    /// library can carry (and, in a later phase, inspect).
    TypeVal(Box<Ty>),
    /// A **first-class runtime `Type` handle** (#1730), the value `type(x)`
    /// yields. Unlike [`Ty::TypeVal`] — the *compile-time* type value `Type[T]`
    /// (#1527) that erases to an `int64` type-id — this is a *runtime* handle
    /// backed by the value's `ZapTypeDesc` (#1726): it carries the live type
    /// descriptor read from an `Any` receiver (`x.desc`) or folded from a static
    /// receiver's known type. It exposes `.name` (the human type name, as `str`),
    /// `==` / `!=` (descriptor **identity**, a pointer compare — ADR
    /// `decisions/lang/1724-any-type.md` #7), and is usable as the second operand
    /// of `isinstance` (reusing #1727's runtime descriptor compare).
    ///
    /// The surface spelling is the bare keyword `Type` (no arguments); `Type[T]`
    /// stays the parameterized #1527 type value. At the IR level it erases to a
    /// synthetic one-field reference struct `$type { const ZapTypeDesc* desc }`
    /// (`Ty::Struct(type_sid)`), the descriptor-carrying counterpart of the `$any`
    /// value. Equality / `isinstance` compare the `desc` field; two type values
    /// are equal iff they name the same type (pointer identity within the
    /// whole-program AOT binary). Construction from a handle (`t(...)`) and fuller
    /// reflection over a `Type` are deliberately out of v1 scope (later #1383
    /// follow-ups); the descriptor substrate leaves a clean seam for them.
    TypeHandle,
    /// A GC-managed streaming-crypto context. Its family is checked at each
    /// seam call. There is no source annotation or byte-buffer interface.
    CryptoCtx(CryptoCtxKind),
    /// A GC-managed opaque `net` socket handle (#1977): a connection
    /// (`net.Socket`) or a listener (`net.Listener`). Previously every socket was
    /// typed `bytes`; the distinct handle kinds make cross-kind and non-handle
    /// misuse a compile error and stop a handle being read as data. Like
    /// [`Ty::CryptoCtx`] it is a sema-only type that lowers to the one GC pointer
    /// word (`Ty::Bytes` at the IR level, chosen by the `net` lowering facet, so
    /// IR / codegen / GC-rooting are unchanged). It is spellable in source as
    /// `net.Socket` / `net.Listener` (resolved in `resolve_type`), but it never
    /// bridges into monomorphization (`to_ast_type` returns `None`): a socket
    /// cannot be a generic type argument.
    NetHandle(NetHandleKind),
    /// A GC-managed opaque `tls` handle (#2013): a connection (`tls.Conn`), a
    /// configuration context (`tls.Context`) or a listener (`tls.Listener`).
    /// Previously every TLS context/listener/connection was typed `bytes`, which
    /// let a handle be read as data and let any value be passed where a handle
    /// was expected (a memory-safety hole — the runtime casts the value to the
    /// `ZapTls*` structs). Like [`Ty::NetHandle`] it is a sema-only type that
    /// lowers to the one GC pointer word (chosen by the `tls` lowering facet, so
    /// IR / codegen / GC-rooting are unchanged). It is spellable in source as
    /// `tls.Conn` / `tls.Context` / `tls.Listener` (resolved in `resolve_type`),
    /// but it never bridges into monomorphization (`to_ast_type` returns `None`).
    TlsHandle(TlsHandleKind),
    /// A GC-managed opaque `io` handle (#1805): see [`IoHandleKind`]. Like
    /// [`Ty::NetHandle`] it is sema-only (one GC pointer word at the IR level),
    /// spellable as `io.Reader` / `io.FileHandle` / … and never bridges into
    /// monomorphization.
    IoHandle(IoHandleKind),
    /// A GC-managed opaque native handle of the `zlib` / `gzip` / `threading` /
    /// `http` modules (#2483): see [`NativeHandleKind`]. Like [`Ty::NetHandle`]
    /// it is sema-only (one GC pointer word at the IR level), spellable as
    /// `http.Response` / `zlib.CompressHandle` / … and never bridges into
    /// monomorphization.
    NativeHandle(NativeHandleKind),
    /// A **raw, non-GC C pointer** `cptr[T]` (C FFI, FFI-2 / #542,
    /// `docs/design/c-ffi.md` §4): the Zap spelling of a C `T*`. Unlike every Zap
    /// reference type (`str`, collections, structs, …) it is **not** a GC-managed
    /// pointer — it addresses memory outside the Zap heap (C's `malloc` arena, a
    /// borrowed payload, a C-owned handle), so the precise collector never traces
    /// it (its IR type [`zapc_ir_core::Ty::CPtr`] is excluded from `is_ptr`). It
    /// carries its pointee type `T` purely for source fidelity and diagnostics;
    /// C pointers are untyped at the ABI, so every `cptr[T]` lowers to the one
    /// untyped machine-word IR pointer. It takes part in **no implicit
    /// conversion** (the `from == to` fast path in [`assignable`] admits only an
    /// identical `cptr[T]`; every cross-type pair falls to `_ => false`), so a
    /// Zap reference can never silently flow into a C pointer or vice versa.
    /// `cptr[cvoid]` is the opaque `void*`. Pinning / marshalling across an actual
    /// `extern "c"` call is the FFI-3 (#543) boundary, not modeled here.
    CPtr(Box<Ty>),
    /// A **C string** `cstr` → `const char*` (C FFI, FFI-2 / #542; §4): a raw,
    /// non-GC, NUL-terminated byte pointer. It is **not** a Zap `str` (a GC object
    /// with a length header, D-0025); the two never implicitly convert — crossing
    /// the boundary copies or borrows a pinned payload through the FFI runtime
    /// (FFI-3). Modeled as its own type (rather than `cptr[c_char]`) so a
    /// diagnostic can name it and a later marshalling layer can special-case it;
    /// it lowers to the same untyped IR pointer as [`Ty::CPtr`].
    CStr,
    /// The C **`void`** type `cvoid` (C FFI, FFI-2 / #542; §4): the opaque,
    /// valueless C type. Meaningful only as `cptr[cvoid]` (the `void*` opaque
    /// pointer) and as a bodyless-extern no-value return; it has no Zap values of
    /// its own. Lowers to the IR unit/void (a bare `cvoid`) or, inside a `cptr`,
    /// to the untyped pointer.
    CVoid,
    /// A **C function pointer** `cfn[(A, B) -> R]` (C FFI, FFI-6 / #546; §6): a bare
    /// C-ABI code address a C library stores and later calls (a callback /
    /// comparator). It carries the callback's call signature (`FnSig`) purely for
    /// coercion checking and diagnostics.
    ///
    /// **Strictly disjoint from [`Ty::Func`]** (the I#163 first-class fn VALUE,
    /// which is a GC-managed fat closure record `{code_ptr, captures…}`): a `cfn`
    /// is NOT a closure record and never participates in the closure-record model.
    /// There is **no implicit conversion in either direction** — `assignable`
    /// rejects every `cfn`↔`Func` pair (and every cross-type pair) via the
    /// `_ => false` default; the only thing coercible to a `cfn` is a bare
    /// top-level `def` reference (non-capturing by construction) or an `extern "c"`
    /// function's own C-ABI address, lowered to a bare code pointer
    /// ([`zapc_ir_core::Ty::CPtr`], excluded from `is_ptr`) — a synthesized C-ABI
    /// reverse-boundary trampoline for a Zap `def`, or the raw symbol for an
    /// `extern` fn. A Zap fn value / lambda / closure can NEVER flow into a `cfn`.
    CFn(Box<FnSig>),
    /// A user-defined type (struct/enum) and, for a generic struct/enum
    /// instance, its type arguments (#2476): `Box[int64]` is
    /// `Named("Box", [Int64])`. A non-generic type, a bare generic name, an
    /// erased generic receiver (`self` inside the type's own methods) and the
    /// other compiler-known nominal types carry no arguments. Empty arguments
    /// (or an `Unknown` argument) are a wildcard in [`assignable`], so an
    /// argument-less spelling stays compatible with every instance, while two
    /// instances with different concrete arguments are distinct types. The
    /// arguments are front-end typing only: [`Ty::to_ast_type`] still bridges the
    /// bare name, so monomorphization is unchanged (ADR
    /// `decisions/lang/2476-generic-instance-type-arguments.md`).
    Named(String, Vec<Ty>),
    /// A **generic interface instantiated at value positions** (#1428):
    /// `SomeIface[Arg, ...]` as a parameter / return / typed-binding type,
    /// carrying the interface name and its concrete type arguments. A bare
    /// (non-generic) interface stays a plain [`Ty::Named`]; only an interface
    /// *with* type arguments resolves here, so the value-position conformance
    /// check can recover `[Arg]` and call `conforms_with_args` with the real
    /// instantiation (otherwise every generic-interface annotation checked
    /// conformance with **no** type arguments, dropping `[Arg]` at resolution —
    /// so a struct that conforms at the right instantiation was wrongly
    /// rejected). An interface-typed *value* then carries its element type
    /// onward, which `next()` / `map` / `filter` need (#1382/#1390). It erases
    /// to the same `{data, itable}` fat pointer a bare `Ty::Named(iface)` does,
    /// so IR lowering / codegen need nothing new (the interface registry lookup
    /// in `resolve_ty` already ignores the arguments). The decision to add a
    /// dedicated variant (vs. extending the pervasive `Ty::Named`) is recorded
    /// in `decisions/lang/1428-iface-value-position-conformance.md`.
    Iface(String, Vec<Ty>),
    /// A regex match object (result of `subject =~ m/.../`, D-0010). Truthy on
    /// success; carries captured groups accessed via `.group(...)`.
    Match,
    /// A Python object/handle (D-0012, `design/0003-python-interop.md`): a
    /// Python module imported with `import python`, or any value produced by a
    /// Python attribute access or call. Python is dynamic, so this type permits
    /// attribute access and calls without further constraint, and — like
    /// [`Ty::Unknown`] — is assignable to and from anything (values marshal at
    /// the boundary). Explicit conversions (`int64(x)`, `float64(x)`) and
    /// `print` marshal it back to a Zap value.
    Py,
    /// The universal **`Any`** type (epic #1724, ADR `decisions/lang/1724-any-type.md`):
    /// a type-erased dynamic-boundary value that carries its type at run time. It
    /// is a two-word `{ const ZapTypeDesc* desc, void* data }` value — the
    /// interface `{data, itable}` fat pointer (D-0016) with the itable slot
    /// repurposed as a type descriptor — so at the IR level it is a synthetic
    /// inline 2-word struct (`$any`), exactly as an interface value is
    /// `Ty::Struct(fat_sid)`.
    ///
    /// `Any` is **not** `Ty::Unknown`/`Ty::Py`: those are dynamic wildcards that
    /// assign to and from anything, whereas `Any` has **no implicit widening**
    /// (ADR locked #4). A concrete `T` reaches `Any` only through an explicit box
    /// (`Any(x)`); `assignable`/`coercible` reject a bare `T → Any`, so every
    /// erasure point is visible in the source. `Any` unifies only with `Any`
    /// (the `from == to` fast path in [`assignable`]; every other pair falls to
    /// the `_ => false` default). `None` is representable via a none-descriptor,
    /// so `Any` spans "no value" and `Optional[Any]` is redundant — rejected at
    /// the checker (ZAP4092).
    Any,
    /// A **first-class function value** `fn(P, …) -> R` (I#163, D-0067): the
    /// resolved type of a `fn(...)->...` annotation, a bare function name used as
    /// a value, or a `lambda`. Carries the call signature (`FnSig`: parameter
    /// types + return) so the value is *distinguishable* from other types — which
    /// is what `callable(f)` and future checking need.
    ///
    /// D-0067 deliberately kept sema permissive by resolving `fn(...)->...` to
    /// `Ty::Unknown`; this variant replaces that modeling with a distinct type.
    /// For now assignability stays permissive (a `Ty::Func` is assignable to and
    /// from anything, exactly as the old `Unknown` was), so no first-class-fn
    /// program regresses — only the *identity* is new. Full signature-compatible
    /// bidirectional checking remains a follow-up. At the IR level a function
    /// value is `zapc_ir_core::Ty::Func(idx)` (signature interned in
    /// `Module::fn_sigs`); this sema type erases to that single-pointer closure
    /// record, so there is no codegen/GC change. Boxed because `FnSig` contains a
    /// `Ty` (the return) by value.
    Func(Box<FnSig>),
    /// Not inferable yet — assignable to and from anything to avoid cascading
    /// errors.
    Unknown,
}

impl Ty {
    pub fn is_numeric(&self) -> bool {
        matches!(
            self,
            Ty::Int64
                | Ty::Int32
                | Ty::Int16
                | Ty::Int8
                | Ty::Uint8
                | Ty::Uint16
                | Ty::Uint32
                | Ty::Uint64
                | Ty::Usize
                | Ty::Float64
                | Ty::Float32
                | Ty::Bigint
                | Ty::Complex
                | Ty::UntypedInt
                | Ty::UntypedFloat
        )
    }

    pub fn is_int(&self) -> bool {
        matches!(
            self,
            Ty::Int64
                | Ty::Int32
                | Ty::Int16
                | Ty::Int8
                | Ty::Uint8
                | Ty::Uint16
                | Ty::Uint32
                | Ty::Uint64
                | Ty::Usize
                | Ty::Bigint
                | Ty::UntypedInt
        )
    }

    /// An unsigned fixed-width integer or `usize` (#552). `UntypedInt` is not
    /// unsigned — a bare literal is sign-agnostic until it takes a concrete type.
    pub fn is_unsigned(&self) -> bool {
        matches!(
            self,
            Ty::Uint8 | Ty::Uint16 | Ty::Uint32 | Ty::Uint64 | Ty::Usize
        )
    }

    /// A concrete *signed* machine integer (`int8`/`int16`/`int32`/`int64`).
    /// Excludes `bigint`,
    /// the untyped literal, and every unsigned type. Used to detect mixed-sign
    /// arithmetic (#552).
    pub fn is_signed_int(&self) -> bool {
        matches!(self, Ty::Int64 | Ty::Int32 | Ty::Int16 | Ty::Int8)
    }

    /// Bit width of a fixed-width unsigned type, for implicit-widening checks
    /// (#552). `usize` reports 64 (its width on supported targets) but is kept
    /// out of implicit widening by [`assignable`].
    pub fn uint_width(&self) -> Option<u32> {
        Some(match self {
            Ty::Uint8 => 8,
            Ty::Uint16 => 16,
            Ty::Uint32 => 32,
            Ty::Uint64 => 64,
            Ty::Usize => 64,
            _ => return None,
        })
    }

    /// Bit width of *any* concrete fixed-width integer type, signed or unsigned
    /// (#1654). Unlike [`Ty::uint_width`], this also covers the signed family
    /// (`int32`→32, `int64`→64). Used by the width-stable [`num_join`] to pick
    /// the result width ("widen to the larger operand"). `usize` reports 64 (its
    /// width on supported targets). Returns `None` for `bigint`, the untyped
    /// literal, and every non-integer type.
    pub fn int_width(&self) -> Option<u32> {
        Some(match self {
            Ty::Int8 => 8,
            Ty::Int16 => 16,
            Ty::Int32 => 32,
            Ty::Int64 => 64,
            Ty::Uint8 => 8,
            Ty::Uint16 => 16,
            Ty::Uint32 => 32,
            Ty::Uint64 => 64,
            Ty::Usize => 64,
            _ => return None,
        })
    }

    pub fn display(&self) -> String {
        match self {
            Ty::Int64 => "int64".into(),
            Ty::Int32 => "int32".into(),
            Ty::Int16 => "int16".into(),
            Ty::Int8 => "int8".into(),
            Ty::Uint8 => "uint8".into(),
            Ty::Uint16 => "uint16".into(),
            Ty::Uint32 => "uint32".into(),
            Ty::Uint64 => "uint64".into(),
            Ty::Usize => "usize".into(),
            Ty::Float64 => "float64".into(),
            Ty::Float32 => "float32".into(),
            Ty::Bool => "bool".into(),
            Ty::Str => "str".into(),
            Ty::Bytes => "bytes".into(),
            Ty::ByteArray => "bytearray".into(),
            Ty::StrView => "strview".into(),
            Ty::BytesView => "bytesview".into(),
            Ty::Char => "char".into(),
            Ty::Bigint => "bigint".into(),
            Ty::Complex => "complex".into(),
            Ty::UntypedInt => "int".into(),
            Ty::UntypedFloat => "float".into(),
            Ty::Unit => "None".into(),
            Ty::Func(sig) => {
                let ps = sig
                    .params
                    .iter()
                    .map(|p| p.ty.display())
                    .collect::<Vec<_>>()
                    .join(", ");
                if matches!(sig.ret, Ty::Unit) {
                    format!("fn({ps})")
                } else {
                    format!("fn({ps}) -> {}", sig.ret.display())
                }
            }
            Ty::Range => "range".into(),
            Ty::List(t) => format!("list[{}]", t.display()),
            Ty::Dict(k, v) => format!("dict[{}, {}]", k.display(), v.display()),
            Ty::Set(t) => format!("set[{}]", t.display()),
            Ty::Heap(t) => format!("heap[{}]", t.display()),
            Ty::Deque(t) => format!("deque[{}]", t.display()),
            Ty::OSet(t) => format!("oset[{}]", t.display()),
            Ty::Optional(t) => format!("Optional[{}]", t.display()),
            Ty::TypeVal(t) => format!("Type[{}]", t.display()),
            // The runtime handle prints as the bare keyword (#1730); `Type[T]`
            // above is the compile-time type value.
            Ty::TypeHandle => "Type".into(),
            Ty::VarTuple(t) => format!("tuple[{}]", t.display()),
            Ty::Tuple(ts) => {
                let inner = ts
                    .iter()
                    .map(|t| t.display())
                    .collect::<Vec<_>>()
                    .join(", ");
                // A 1-tuple prints with the Python-style trailing comma.
                if ts.len() == 1 {
                    format!("({inner},)")
                } else {
                    format!("({inner})")
                }
            }
            Ty::Chan(t) => format!("channel[{}]", t.display()),
            Ty::AtomicArray(t) => format!("AtomicArray[{}]", t.display()),
            // A first-class numeric array (#2291): a known-dtype leaf prints its
            // element spelling (`array[f64]`), a decayed/unknown-dtype array the
            // bare keyword (`array`), exactly the loose array a diagnostic named
            // before #2291.
            // Only the dtype is shown — rank is invisible in diagnostics so the
            // message text is identical to the pre-#2293 (and pre-#2291 loose)
            // array spelling. `array[f64]` for a known leaf, `array` otherwise.
            Ty::Array(Some(d), _) => format!("array[{}]", d.suffix()),
            Ty::Array(None, _) => "array".into(),
            Ty::ContextVar(t) => format!("ContextVar[{}]", t.display()),
            Ty::CtxToken => "ContextToken".into(),
            // The opaque HMAC handle (#1942) names the surface it comes from, so
            // a rejection diagnostic reads "found HMAC context handle" rather
            // than an internal spelling.
            Ty::CryptoCtx(CryptoCtxKind::Hash) => "hash context handle".into(),
            Ty::CryptoCtx(CryptoCtxKind::ScopedHash) => "scoped hash context handle".into(),
            Ty::CryptoCtx(CryptoCtxKind::HashScope) => "hash context manager".into(),
            Ty::CryptoCtx(CryptoCtxKind::Hmac) => "HMAC context handle".into(),
            Ty::CryptoCtx(CryptoCtxKind::HmacEvp) => "hmac context handle".into(),
            // The opaque socket handles (#1977) name their source spelling, so a
            // rejection diagnostic reads "found net.Listener" / "found net.Socket".
            Ty::NetHandle(NetHandleKind::Socket) => "net.Socket".into(),
            Ty::NetHandle(NetHandleKind::Listener) => "net.Listener".into(),
            Ty::NetHandle(NetHandleKind::Reader) => "net.Reader".into(),
            Ty::TlsHandle(TlsHandleKind::Conn) => "tls.Conn".into(),
            Ty::TlsHandle(TlsHandleKind::Context) => "tls.Context".into(),
            Ty::TlsHandle(TlsHandleKind::Listener) => "tls.Listener".into(),
            Ty::TlsHandle(TlsHandleKind::Object) => "tls.SSLObject".into(),
            Ty::TlsHandle(TlsHandleKind::MemBio) => "tls.MemBio".into(),
            Ty::IoHandle(kind) => kind.spelling().into(),
            Ty::NativeHandle(kind) => kind.spelling().into(),
            // C FFI types (#542) print as their Zap source spellings.
            Ty::CPtr(t) => format!("cptr[{}]", t.display()),
            Ty::CStr => "cstr".into(),
            Ty::CVoid => "cvoid".into(),
            // A C function pointer prints `cfn[(A, B) -> R]` (#546), the Zap source
            // spelling a diagnostic names.
            Ty::CFn(sig) => {
                let ps = sig
                    .params
                    .iter()
                    .map(|p| p.ty.display())
                    .collect::<Vec<_>>()
                    .join(", ");
                if matches!(sig.ret, Ty::Unit | Ty::CVoid) {
                    format!("cfn[({ps})]")
                } else {
                    format!("cfn[({ps}) -> {}]", sig.ret.display())
                }
            }
            // An internal synchronization type displays as its source spelling
            // (`$SyncMutex` → `sync.Mutex`, #2478).
            Ty::Named(n, args) => {
                let base = zapc_syntax::seam::sync_source_name(n)
                    .map(str::to_string)
                    .unwrap_or_else(|| n.clone());
                // A generic struct/enum instance prints its arguments
                // (`Box[int64]`, #2476).
                if args.is_empty() {
                    base
                } else {
                    let inner = args.iter().map(Ty::display).collect::<Vec<_>>().join(", ");
                    format!("{base}[{inner}]")
                }
            }
            // A generic interface instantiation prints `Iface[A, B]` (#1428),
            // the spelling a diagnostic names so a conformance failure points at
            // the exact instantiation that was expected.
            Ty::Iface(n, args) => {
                let inner = args
                    .iter()
                    .map(|a| a.display())
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("{n}[{inner}]")
            }
            Ty::Match => "Match".into(),
            Ty::Py => "py".into(),
            Ty::Any => "Any".into(),
            Ty::Unknown => "<unknown>".into(),
        }
    }

    /// Convert this inferred type into the AST [`Type`] the monomorphizer works
    /// with (#1166), so mono can unify sema's inferred argument types against a
    /// generic's parameters and mangle instances — instead of re-deriving the
    /// type with its own partial inferer (epic I#1169).
    ///
    /// Returns `None` for a type with no meaningful concrete AST form as a
    /// generic argument — `Unknown` / `Py` / `Unit` / `Match`, the affine
    /// `strview` / `bytesview` views (which sema forbids storing anyway), and
    /// any composite one of whose elements is itself `None` — so mono leaves
    /// that argument uninferred (fail-closed) rather than mangling a bogus name.
    ///
    /// Untyped literals take their default (`int` → `int64`, `float` →
    /// `float64`, D-0003), matching the type a bare literal pins today. The
    /// named spellings are exactly the source type names (`list`, `dict`,
    /// `channel`, `AtomicArray`, …), so the result mangles identically to a
    /// hand-written annotation. Synthesized nodes carry a default span.
    pub fn to_ast_type(&self) -> Option<Type> {
        fn named(name: &str, args: Vec<Type>) -> Type {
            Type::Named {
                name: name.to_string(),
                args,
                span: Span::default(),
            }
        }
        Some(match self {
            Ty::Int64 | Ty::UntypedInt => named("int64", vec![]),
            Ty::Int32 => named("int32", vec![]),
            Ty::Int16 => named("int16", vec![]),
            Ty::Int8 => named("int8", vec![]),
            Ty::Uint8 => named("uint8", vec![]),
            Ty::Uint16 => named("uint16", vec![]),
            Ty::Uint32 => named("uint32", vec![]),
            Ty::Uint64 => named("uint64", vec![]),
            Ty::Usize => named("usize", vec![]),
            Ty::Float64 | Ty::UntypedFloat => named("float64", vec![]),
            Ty::Float32 => named("float32", vec![]),
            Ty::Bool => named("bool", vec![]),
            Ty::Str => named("str", vec![]),
            Ty::Bytes => named("bytes", vec![]),
            Ty::ByteArray => named("bytearray", vec![]),
            Ty::Char => named("char", vec![]),
            Ty::Bigint => named("bigint", vec![]),
            Ty::Complex => named("complex", vec![]),
            Ty::Range => named("range", vec![]),
            Ty::List(e) => named("list", vec![e.to_ast_type()?]),
            Ty::Set(e) => named("set", vec![e.to_ast_type()?]),
            Ty::Heap(e) => named("heap", vec![e.to_ast_type()?]),
            Ty::Deque(e) => named("deque", vec![e.to_ast_type()?]),
            Ty::OSet(e) => named("oset", vec![e.to_ast_type()?]),
            // The payload must bridge, so a bare `Optional[Unknown]` (`None` /
            // un-parameterized) is left uninferred (fail-closed) exactly like any
            // other composite with an un-bridgeable element. A concrete payload
            // mangles to `Optional$T`, identical to the pre-#1452 `Named("Optional")`
            // + type-argument form, so monomorph names are byte-for-byte unchanged.
            Ty::Optional(e) => named("Optional", vec![e.to_ast_type()?]),
            // A type value bridges to the annotation `Type[T]` so mono's `unify`
            // binds `T` across its argument (#1527). A bare `Type[Unknown]` (a
            // `Type[T]` whose parameter is unresolved) keeps `Unknown` as its
            // argument, matching every other composite's un-bridgeable element.
            Ty::TypeVal(e) => named("Type", vec![e.to_ast_type()?]),
            // The runtime `Type` handle (#1730) bridges to the bare annotation
            // `Type` (no arguments); `resolve_type`/`resolve_ty` map an
            // argument-free `Type` to this handle, while `Type[T]` (above) stays
            // the #1527 type value, so the two round-trip distinctly.
            Ty::TypeHandle => named("Type", vec![]),
            Ty::VarTuple(e) => named("tuple", vec![e.to_ast_type()?]),
            Ty::Chan(e) => named("channel", vec![e.to_ast_type()?]),
            Ty::AtomicArray(e) => named("AtomicArray", vec![e.to_ast_type()?]),
            Ty::ContextVar(e) => named("ContextVar", vec![e.to_ast_type()?]),
            Ty::CtxToken => named("ContextToken", vec![]),
            Ty::Dict(k, v) => named("dict", vec![k.to_ast_type()?, v.to_ast_type()?]),
            Ty::Tuple(elems) => {
                let mut out = Vec::with_capacity(elems.len());
                for e in elems {
                    out.push(e.to_ast_type()?);
                }
                Type::Tuple {
                    elems: out,
                    span: Span::default(),
                }
            }
            // A `$`-prefixed name is a compiler-synthesized, unspellable type —
            // the shared generator-expression iterator `$genexpr`, a generator
            // function's state type `$gen:<name>`, an interface fat-pointer
            // layout `$iface:<name>` (I#67/D-0048, #596). These are not
            // user-nameable nominal types and must never be bridged into
            // monomorphization: taking one down the struct/enum instance path
            // would mint a bogus `Foo$$genexpr`-style instance over an untested,
            // element-erased layout (a miscompile/ICE risk) instead of the
            // intended fail-closed `ZAP6001`. Returning `None` leaves the
            // generic argument `Unknown`, so it is rejected cleanly — exactly as
            // before the #1167 backfill (#1190).
            // The prelude-internal sync handle types (#2478) are real prelude
            // structs under an unspellable `$Sync*` name; they bridge by that
            // name exactly as the old spellable `SyncMutex` did.
            Ty::Named(n, _) if n.starts_with("$Sync") => named(n, vec![]),
            Ty::Named(n, _) if n.starts_with('$') => return None,
            Ty::Named(n, _) => named(n, vec![]),
            // A generic interface instantiation bridges back to the AST
            // annotation `Iface[A, ...]` (#1428). IR `resolve_ty` erases an
            // interface annotation to its fat-pointer `Ty::Struct(fat_sid)`
            // regardless of the arguments (the registry lookup ignores them), so
            // the arguments are carried only for fidelity; a non-bridgeable
            // argument fails closed exactly like any other composite element.
            Ty::Iface(n, args) => {
                let mut out = Vec::with_capacity(args.len());
                for a in args {
                    out.push(a.to_ast_type()?);
                }
                named(n, out)
            }
            // `Any` (#1724) bridges to the bare annotation `Any`, so a generic
            // argument that infers to `Any` mangles identically to a hand-written
            // `Any` annotation (monomorphization treats it like any other nullary
            // named type).
            Ty::Any => named("Any", vec![]),
            // The opaque streaming-crypto handle (#1942) is deliberately
            // **unspellable**: there is no AST annotation for it, and it must
            // never bridge into monomorphization (fail-closed, like `Match` and
            // the affine views). A `crypto.hmac_new` handle can still be bound
            // with `auto` and passed to the HMAC functions — those flows never
            // need an AST form — it simply cannot appear as a generic argument.
            Ty::CryptoCtx(_) => return None,
            // The opaque socket handles (#1977) are spellable as `net.Socket` /
            // `net.Listener` in an annotation, but like the crypto handle they
            // must never bridge into monomorphization (a socket is not a valid
            // generic type argument), so they fail closed here.
            Ty::NetHandle(_) => return None,
            // The opaque TLS handles (#2013) are spellable as `tls.Conn` /
            // `tls.Context` / `tls.Listener`, but like the socket handles they
            // must never bridge into monomorphization, so they fail closed here.
            Ty::TlsHandle(_) => return None,
            // The opaque io handles (#1805) likewise never bridge.
            Ty::IoHandle(_) => return None,
            // The opaque native handles (#2483) likewise never bridge.
            Ty::NativeHandle(_) => return None,
            // C FFI types (#542) bridge back to their source annotations for
            // fidelity. A `cptr[T]` whose pointee cannot bridge fails closed like
            // any other composite element.
            Ty::CPtr(t) => named("cptr", vec![t.to_ast_type()?]),
            Ty::CStr => named("cstr", vec![]),
            Ty::CVoid => named("cvoid", vec![]),
            // A C function pointer (#546) never bridges into generic
            // monomorphization (fail-closed, exactly like `Ty::Func`): it is a
            // C-ABI type confined to `extern "c"` signatures, never a generic
            // argument. Its IR form is reconstructed on the lowering side.
            Ty::CFn(_) => return None,
            // A function value has no spellable generic-argument AST form here and
            // must not bridge into monomorphization (fail-closed, exactly as the
            // old `Ty::Unknown` modeling did). Its IR type is reconstructed from
            // `zapc_ir_core::Ty::Func` on the lowering side, not through this path.
            Ty::Func(_) => return None,
            // A numeric array (#2291) does NOT bridge into monomorphization:
            // before #2291 an array erased to `Ty::Unknown`, which fails closed
            // here, so no mono instance was ever minted over an array element.
            // Returning `None` preserves that exactly (the ZIR carries the dtype
            // on the lowering side), rather than newly minting an untested
            // `Foo$array`-style instance from the leaf dtype. (Phase 1 keeps the
            // old Unknown-array mangling; neither dtype nor rank changes this.)
            Ty::Array(..) => return None,
            Ty::Unit | Ty::StrView | Ty::BytesView | Ty::Match | Ty::Py | Ty::Unknown => {
                return None
            }
        })
    }
}

/// Origin of the locally indexed spans of a linked source module.
#[derive(Clone, Debug)]
pub struct ModuleSource {
    pub prefix: String,
    pub file: String,
    pub source: std::sync::Arc<str>,
}

/// A span-keyed lookup of the type the checker inferred for every expression it
/// visited (#1165), folded from `zapc_sema`'s per-expression records. It lives
/// in this low-level crate (which `zapc_sema` and `zapc_ir`/`zapc_mono` both
/// depend on) so monomorphization can read sema's inferred types as *data*,
/// without depending on the sema checker itself (epic I#1169). A generic
/// constructor / call argument's type is `type_at(arg_span)`.
#[derive(Clone, Debug, Default)]
pub struct TypeMap {
    module_sources: Vec<ModuleSource>,
    by_span: HashMap<Span, Ty>,
    /// Compile-time booleans folded by the checker, keyed by the folding
    /// expression's span (#1383, e.g. `issubclass`). Separate from `by_span`
    /// because it carries a *value*, not a type.
    const_bool: HashMap<Span, bool>,
    /// Spans of `Name` uses the checker flow-narrowed from `Optional[T]` to its
    /// payload `T` (#2175, D-0014). Recorded explicitly instead of re-derived in
    /// lowering from "by_span shows a concrete non-Optional type here while the
    /// binding is physically Optional": by_span is span-keyed and the built-in
    /// prelude shares the user source's byte-offset space, so a prelude
    /// occurrence's recorded type can be overwritten by a colliding user
    /// expression (last-write-wins). That collision made a prelude Optional
    /// method's own `self` look narrowed and crashed codegen (#2234); keying the
    /// narrowing on the checker's actual decision takes the inference out of the
    /// collision-prone type lookup. Still span-keyed, so a residual collision is
    /// possible, but only against a genuine user narrowing site (far rarer) and
    /// is superseded by the span-uniqueness hardening tracked in the epic.
    narrowed: HashSet<Span>,
}

impl TypeMap {
    /// Build a map from `(span, ty)` records in visitation order. A span that
    /// repeats keeps the **last** entry, so a re-inference wins; with the
    /// built-in prelude prepended, prelude item bodies are visited before the
    /// user's, so a user expression wins on the rare event its byte span
    /// coincides with a prelude expression's — which is what a consumer keyed on
    /// user source (monomorphization) wants. (A span is only locally unique; a
    /// future hardening may key on a stable node id — tracked in the epic.)
    pub fn from_records<I>(records: I) -> Self
    where
        I: IntoIterator<Item = (Span, Ty)>,
    {
        Self::from_records_with_consts(records, std::iter::empty())
    }

    /// Like [`from_records`](Self::from_records), plus the checker's folded
    /// compile-time booleans (#1383), keyed by the folding expression's span and
    /// following the same last-write-wins contract.
    pub fn from_records_with_consts<I, C>(records: I, consts: C) -> Self
    where
        I: IntoIterator<Item = (Span, Ty)>,
        C: IntoIterator<Item = (Span, bool)>,
    {
        let mut by_span = HashMap::new();
        for (span, ty) in records {
            by_span.insert(span, ty);
        }
        let mut const_bool = HashMap::new();
        for (span, b) in consts {
            const_bool.insert(span, b);
        }
        Self {
            module_sources: Vec::new(),
            by_span,
            const_bool,
            narrowed: HashSet::new(),
        }
    }

    /// Associate the linked files with the qualified symbols that retain their spans.
    pub fn set_module_sources(&mut self, sources: Vec<ModuleSource>) {
        self.module_sources = sources;
    }

    pub fn module_sources(&self) -> &[ModuleSource] {
        &self.module_sources
    }

    /// Replace the set of flow-narrowed `Name`-use spans (#2175, #2234). Called by
    /// the checker when folding its facts into the map; see the `narrowed` field.
    pub fn set_narrowed<I: IntoIterator<Item = Span>>(&mut self, spans: I) {
        self.narrowed = spans.into_iter().collect();
    }

    /// Whether the checker flow-narrowed the `Name` use at `span` from
    /// `Optional[T]` to its payload `T` (#2175, D-0014). Lowering unwraps the
    /// physical `Optional` at exactly these uses; see the `narrowed` field for why
    /// this is an explicit set rather than a `type_at`-derived inference (#2234).
    pub fn is_narrowed(&self, span: Span) -> bool {
        self.narrowed.contains(&span)
    }

    /// The compile-time boolean folded at `span` (#1383), or `None` if the
    /// checker folded none there (or this map carries no analysis facts, e.g. the
    /// bare host lowering path).
    pub fn const_bool_at(&self, span: Span) -> Option<bool> {
        self.const_bool.get(&span).copied()
    }

    /// The inferred type of the expression at `span`, or `None` if no expression
    /// with that span was typed (e.g. a span from a different source, or a node
    /// the checker never reached because an earlier error cut analysis short).
    pub fn type_at(&self, span: Span) -> Option<&Ty> {
        self.by_span.get(&span)
    }

    /// The number of distinct expression spans recorded.
    pub fn len(&self) -> usize {
        self.by_span.len()
    }

    /// Whether no expression types were recorded (the normal non-analysis path,
    /// or an empty module).
    pub fn is_empty(&self) -> bool {
        self.by_span.is_empty()
    }
}

/// Is a value of type `from` assignable where `to` is expected? Implements
/// implicit widening (D-0020); narrowing is rejected.
/// Payload comparison for the **invariant** container arms (`Optional[_]`,
/// `Type[_]`): the payloads must be *identical*, not merely assignable (#1452
/// reject-on-mismatch, #1527 type-value invariance) — with two wildcards.
///
/// `Ty::Unknown` is a wildcard (a bare `Optional`/`Optional.None` and a
/// `Type[T]` parameter carry `Unknown`). A **function value** payload is a
/// wildcard too: function values stay permissively assignable (I#163/D-0067),
/// and that permissiveness must survive being nested in a payload, exactly as
/// it did before `Ty::Func` existed, when a function value was modeled as
/// `Ty::Unknown` and so already matched the `Unknown` wildcard here. Without
/// this, `Optional[fn(..)->..]` built from an annotation (whose inner `FnSig`
/// has empty param names) fails structural equality against one built from a
/// named function value (whose `FnSig` carries real param names) even though
/// the two display identically — the #1383 fn-type-slice regression this
/// restores. The top-level `Ty::Func` early-return in [`assignable`] only
/// covers a *directly* function-typed `from`/`to`, not a nested payload.
#[inline]
fn payload_wildcard_match(a: &Ty, b: &Ty) -> bool {
    a == b || matches!(a, Ty::Unknown | Ty::Func(_)) || matches!(b, Ty::Unknown | Ty::Func(_))
}

/// Directional payload compatibility for a **source** `Optional[A]` assigned to a
/// **target** `Optional[B]` (#2238).
///
/// `Optional` stays INVARIANT on concrete payloads (#1452, Locked, with the
/// #1379/#1407 ADRs; enforced on monomorphized payloads by the IR
/// `check_optional_payload`): a genuinely concrete `A` must equal `B`, so
/// `Optional[list[int32]]` does NOT match `Optional[list[int64]]` and a bare
/// `Optional[int32]` does NOT match `Optional[int64]`. That reject is the whole
/// point of #1452 and must survive — and so must its operational invariant that
/// **sema and lowering accept/reject the identical set**.
///
/// The one widening admitted here is an **untyped numeric literal** leaf of the
/// source payload concretizing to its target counterpart — exactly what lowering
/// already does. A collection literal carries untyped leaves (`[2.0, 1.0]` is
/// `list[float]`, i.e. `list[UntypedFloat]`) because `default_type` does not
/// recurse into `list`/`dict`/`set`, and lowering threads the declared element
/// context into the `Optional.Some(...)` argument's literal (the niche payload is
/// lowered via `expr_coerced` against its type, `enums.rs`), coercing
/// `[2.0, 1.0]`→`list[float64]` and `[1, 2, 3]`→`list[int32]` so
/// `check_optional_payload` sees matching monomorphized payloads. Sema was the
/// sole over-rejecter: it compared the un-concretized `list[float]` payload for
/// EXACT equality. Routing an untyped leaf through [`assignable`] here realigns
/// sema with lowering — `assignable` owns the legal untyped→concrete widenings
/// (`float`→`float32`/`float64`, `int`→any fixed width / unsigned / bigint) and
/// REJECTS the illegal ones (`float`→`int64`), the same set lowering's
/// `expr_coerced` admits one level down. Verified against `zap ir`:
/// `Optional[list[int32]] = Some([1, 2, 3])` and the `float64` forms all lower
/// with no backstop error; `float`-list→`int`-list still rejects.
///
/// The direction matters: the untyped-leaf relaxation is granted only on the
/// SOURCE (`a`) side — a target annotation is always resolved to a concrete type,
/// never untyped — and a concrete `a` leaf still requires exact equality with `b`
/// (so `Optional[list[int32]]` built from a typed local does NOT widen to
/// `Optional[list[int64]]`).
///
/// `Unknown` / `Func` on either side stays a wildcard (as in
/// [`payload_wildcard_match`]): a bare `Optional`/`Optional.None` payload, an
/// empty `[]` literal element (`list[Unknown]`), and a function-value payload all
/// keep matching. Any other structural shape falls through to `a == b` so a
/// non-collection, non-untyped payload behaves exactly as the old exact rule.
fn optional_payload_assignable(a: &Ty, b: &Ty) -> bool {
    // Exact match and the `Unknown`/`Func` wildcard: the prior behaviour.
    if payload_wildcard_match(a, b) {
        return true;
    }
    // An untyped numeric literal leaf adopts its concrete target, through the same
    // `assignable` untyped→concrete widenings lowering's `expr_coerced` admits one
    // level down — so sema accepts exactly the set lowering does (verified via
    // `zap ir`), never the illegal `float`→`int` crossing.
    if matches!(a, Ty::UntypedInt | Ty::UntypedFloat) {
        return assignable(a, b);
    }
    // Structural recursion: descend matching constructors so an untyped leaf
    // nested inside a collection / tuple / nested `Optional` payload still
    // concretizes, while a concrete-vs-concrete leaf mismatch still rejects.
    // Covariant single-element containers mirror the covariant arms of
    // `assignable`; `Optional` recurses (nested `Some(Some(..))`). Everything
    // the recursion does not match has already failed the `a == b` fast path,
    // so it stays rejected — invariance for concrete scalar payloads.
    match (a, b) {
        (Ty::List(x), Ty::List(y))
        | (Ty::Set(x), Ty::Set(y))
        | (Ty::Heap(x), Ty::Heap(y))
        | (Ty::Deque(x), Ty::Deque(y))
        | (Ty::OSet(x), Ty::OSet(y))
        | (Ty::VarTuple(x), Ty::VarTuple(y))
        | (Ty::AtomicArray(x), Ty::AtomicArray(y))
        | (Ty::Chan(x), Ty::Chan(y))
        | (Ty::ContextVar(x), Ty::ContextVar(y))
        | (Ty::Optional(x), Ty::Optional(y)) => optional_payload_assignable(x, y),
        (Ty::Dict(ak, av), Ty::Dict(bk, bv)) => {
            optional_payload_assignable(ak, bk) && optional_payload_assignable(av, bv)
        }
        (Ty::Tuple(xs), Ty::Tuple(ys)) => {
            xs.len() == ys.len()
                && xs
                    .iter()
                    .zip(ys)
                    .all(|(x, y)| optional_payload_assignable(x, y))
        }
        (Ty::Named(a, xs), Ty::Named(b, ys)) => a == b && generic_args_compatible(xs, ys),
        (Ty::Iface(a, xs), Ty::Iface(b, ys)) => a == b && generic_args_compatible(xs, ys),
        _ => false,
    }
}

/// Are two generic struct/enum instances' type arguments compatible (#2476)?
/// Instances are INVARIANT in their arguments, exactly like an `Optional`
/// payload: `Box[int32]` is not a `Box[int64]`. An argument-less side (a bare
/// generic name, an erased receiver, a compiler-known nominal type) and an
/// `Unknown` argument are wildcards, and an untyped numeric-literal leaf adopts
/// its concrete counterpart (`optional_payload_assignable`).
pub fn generic_args_compatible(xs: &[Ty], ys: &[Ty]) -> bool {
    xs.is_empty()
        || ys.is_empty()
        || (xs.len() == ys.len()
            && xs
                .iter()
                .zip(ys)
                .all(|(x, y)| optional_payload_assignable(x, y)))
}

/// Whether two `cptr[...]` pointee types are compatible across the C FFI
/// boundary (#2246, refining #544's blanket raw-pointer interconversion). The
/// outer `cptr[a] == cptr[b]` case is already admitted by [`assignable`]'s
/// `from == to` fast path, so this is consulted only for UNEQUAL pointees:
///
/// - `cvoid` on either side is the universal `void*` sink — compatible with any
///   pointee, in both directions (so `p.ptr : cptr[cvoid]` for a decayed/opaque
///   pin keeps satisfying any typed `extern`, and a C `void*` flows anywhere);
/// - an erased pointee (`Unknown`/`py` — the opaque forward-declared-handle case
///   `cptr[PGconn]` resolves to `cptr[Unknown]`) is a wildcard;
/// - otherwise the pointees are both known-concrete and unequal → REJECT, the
///   one mismatch #2246 adds.
///
/// This is the raw-pointer analogue of the `fn_sigs_compatible` tightening
/// (D-0067): concrete-vs-concrete disagreement rejects; every erased / one-sided
/// pairing stays permissive.
fn cptr_pointee_compatible(a: &Ty, b: &Ty) -> bool {
    matches!(a, Ty::CVoid)
        || matches!(b, Ty::CVoid)
        || matches!(a, Ty::Unknown | Ty::Py)
        || matches!(b, Ty::Unknown | Ty::Py)
        || a == b
}

pub fn assignable(from: &Ty, to: &Ty) -> bool {
    if from == to {
        return true;
    }
    // Preserve the context family even through assignment to an inferred
    // binding. Dynamic and erased values cannot acquire a context type.
    if matches!(from, Ty::CryptoCtx(_)) || matches!(to, Ty::CryptoCtx(_)) {
        return false;
    }
    // A `net` socket handle (#1977) is a distinct opaque GC reference. It is
    // assignable only to the SAME handle kind (the `from == to` fast path above
    // already admitted that) or to / from an erased `Unknown` slot (so a handle
    // still flows through an inferred binding or a generic position). It is never
    // assignable to `bytes` or any other concrete type, and `net.Socket` is not
    // assignable to `net.Listener` or vice versa — the whole point of the typed
    // handle is that it cannot be read or written as data, nor confused across
    // kinds. Placed before the structural checks so no later rule can widen it.
    if matches!(from, Ty::NetHandle(_)) || matches!(to, Ty::NetHandle(_)) {
        return matches!(from, Ty::Unknown) || matches!(to, Ty::Unknown);
    }
    // A `tls` handle (#2013) is likewise a distinct opaque GC reference,
    // assignable only to the SAME handle kind (admitted by `from == to` above)
    // or to / from an erased `Unknown` slot. It is never assignable to `bytes`
    // or any other concrete type, and the three kinds (`tls.Conn` / `tls.Context`
    // / `tls.Listener`) are not assignable across kinds.
    if matches!(from, Ty::TlsHandle(_)) || matches!(to, Ty::TlsHandle(_)) {
        return matches!(from, Ty::Unknown) || matches!(to, Ty::Unknown);
    }
    // An `io` handle (#1805) follows the same rule: only the same kind (admitted
    // by `from == to` above) or an erased `Unknown` slot; never `bytes`.
    if matches!(from, Ty::IoHandle(_)) || matches!(to, Ty::IoHandle(_)) {
        return matches!(from, Ty::Unknown) || matches!(to, Ty::Unknown);
    }
    // A native module handle (#2483) follows the same rule: only the same kind
    // (admitted by `from == to` above) or an erased `Unknown` slot; never `bytes`.
    if matches!(from, Ty::NativeHandle(_)) || matches!(to, Ty::NativeHandle(_)) {
        return matches!(from, Ty::Unknown) || matches!(to, Ty::Unknown);
    }
    // Numeric arrays (#2291, RFC #2290). This is the ONLY place #2291 adds a new
    // diagnostic, and it fires in exactly ONE shape: two arrays whose dtypes are
    // BOTH known and DIFFER (`array[f64] a = array[i32]([...])`). The equal-dtype
    // case is already admitted by the `from == to` fast path above, so reaching
    // here with two `Some` means the dtypes differ → reject. Every OTHER array
    // pairing stays as permissive as the pre-#2291 loose (`Unknown`) array was,
    // so no valid program is newly rejected (the strictly-more-precise invariant):
    //   - `Array(None)` on either side is the decay state ≡ the old `Unknown`
    //     array, a wildcard;
    //   - an array paired with ANY non-array type widens in both directions,
    //     exactly as the old `Unknown`-typed array did (`int64 x = <array>` and
    //     an array into a loose slot both type-checked before #2291).
    // Only the two-known-leaf mismatch is new, and only where a concrete dtype
    // was actually requested — never inside array arithmetic, which decays to
    // `Array(None, _)` before any assignability check. RANK NEVER GATES
    // ASSIGNABILITY (#2293): a known-rank array flows into any array slot and
    // vice versa, so a rank-m value is assignable to a rank-n annotation — only
    // the dtype is compared, exactly as before rank was carried.
    match (from, to) {
        (Ty::Array(Some(a), _), Ty::Array(Some(b), _)) => return a == b,
        (Ty::Array(..), _) | (_, Ty::Array(..)) => return true,
        _ => {}
    }
    if matches!(from, Ty::Unknown | Ty::Py) || matches!(to, Ty::Unknown | Ty::Py) {
        // Python handles (D-0012) are dynamic: values marshal across the
        // boundary, so a `py` value fits anywhere and anything fits into `py`.
        return true;
    }
    // A C function pointer `cfn` (#546, FFI-6) is STRICTLY DISJOINT from a Zap fn
    // VALUE (`Ty::Func`, I#163). This guard runs BEFORE the permissive `Ty::Func`
    // wildcard below — which otherwise admits anything to/from a fn value and would
    // silently widen `cfn`↔`Func` in both directions, exactly the hole the FFI-6
    // sign-off forbids. A `cfn` is assignable only to a *structurally identical*
    // `cfn` (already returned `true` by the `from == to` fast path above); every
    // other pairing — most importantly every `cfn`↔`Func` — rejects here. The only
    // way a callable BECOMES a `cfn` is the bare-top-level-def / `extern`-name
    // coercion at the extern-call argument site (ZAP5160/5161), never type
    // assignability. (An `Unknown`/`Py` target stays permissive above, mirroring
    // the `cptr` stance, so an unresolved FFI type does not cascade.)
    if matches!(from, Ty::CFn(_)) || matches!(to, Ty::CFn(_)) {
        return false;
    }
    // Function values stay permissively assignable in both directions (I#163,
    // D-0067): sema does not yet do signature-compatible checking of first-class
    // functions, so a `Ty::Func` behaves exactly like the old `Ty::Unknown`
    // modeling it replaces. This preserves every existing first-class-fn program;
    // the `Ty::Func` variant adds only *identity* (so `callable` can classify a
    // value), not stricter checking. Tightening to real signature compatibility
    // is the deferred follow-up (PR C / D-0067 "full bidirectional checking").
    if matches!(from, Ty::Func(_)) || matches!(to, Ty::Func(_)) {
        return true;
    }
    match (from, to) {
        // Untyped literals fit any appropriate numeric type.
        (
            Ty::UntypedInt,
            Ty::Int8
            | Ty::Int16
            | Ty::Int32
            | Ty::Int64
            | Ty::Float32
            | Ty::Float64
            | Ty::Bigint
            | Ty::Complex
            | Ty::UntypedFloat,
        ) => true,
        (Ty::UntypedFloat, Ty::Float32 | Ty::Float64 | Ty::Complex) => true,
        // An untyped integer literal fits any unsigned target too (#552), so
        // `uint8 x = 5` and `usize n = 0` work without a cast. A *negative*
        // literal into an unsigned target is caught at the checker (it has the
        // literal's value/sign); here the literal is already sign-agnostic.
        (Ty::UntypedInt, t) if t.is_unsigned() => true,
        // Implicit widening *within* the unsigned tower only
        // (`uint8`→`uint16`→`uint32`→`uint64`): always value-preserving
        // (zero-extend). `usize` is deliberately excluded — its width is
        // platform-dependent, so every `usize` conversion is explicit (#552).
        (from, to)
            if from.is_unsigned() && to.is_unsigned() && *from != Ty::Usize && *to != Ty::Usize =>
        {
            from.uint_width() <= to.uint_width()
        }
        // Implicit widening up the signed tower
        // (`int8`→`int16`→`int32`→`int64`): always value-preserving
        // (sign-extend), mirroring the unsigned-tower arm above and the
        // pre-#1654 `int32`→`int64` widening it generalizes. Narrowing
        // (`int64`→`int8`, …) stays explicit (`intN(...)`, D-0020) — this arm
        // returns `false` for it. Signed↔unsigned crossings never reach here
        // (`is_signed_int` excludes the unsigned family and `usize`). (#1654)
        (from, to) if from.is_signed_int() && to.is_signed_int() => {
            from.int_width() <= to.int_width()
        }
        (Ty::Int8 | Ty::Int16 | Ty::Int32 | Ty::Int64, Ty::Float64 | Ty::Float32) => true,
        (Ty::Float32, Ty::Float64) => true,
        (Ty::Int8 | Ty::Int16 | Ty::Int32 | Ty::Int64, Ty::Bigint) => true,
        (
            Ty::Int8 | Ty::Int16 | Ty::Int32 | Ty::Int64 | Ty::Float32 | Ty::Float64 | Ty::Bigint,
            Ty::Complex,
        ) => true,
        (Ty::List(a), Ty::List(b)) => assignable(a, b),
        (Ty::Set(a), Ty::Set(b)) => assignable(a, b),
        (Ty::Heap(a), Ty::Heap(b)) => assignable(a, b),
        (Ty::Deque(a), Ty::Deque(b)) => assignable(a, b),
        (Ty::OSet(a), Ty::OSet(b)) => assignable(a, b),
        (Ty::VarTuple(a), Ty::VarTuple(b)) => assignable(a, b),
        (Ty::AtomicArray(a), Ty::AtomicArray(b)) => assignable(a, b),
        // A channel / context variable is invariant in its payload, with the
        // usual `Unknown` wildcard (#2476: `ContextVar[Unknown]` from an
        // erased generic builds a `ContextVar[Cell[T]]` field).
        (Ty::Chan(a), Ty::Chan(b)) | (Ty::ContextVar(a), Ty::ContextVar(b)) => {
            optional_payload_assignable(a, b)
        }
        // `Optional[U]` is assignable to `Optional[T]` iff the payloads are
        // identical — a reject-on-mismatch rule, NOT a widening (#1452; locked by
        // the #1379/#1407 ADRs, which the IR `check_optional_payload` enforces on
        // monomorphized payloads). An `Unknown` payload on either side is a
        // wildcard: a bare `Optional` annotation and an `Optional.None` carry
        // `Unknown`, so `Optional[int64] x = None`-style flows stay accepted. The
        // `from == to` fast path above already admits identical payloads; this arm
        // exists to REJECT a differing concrete payload (which would otherwise fall
        // through to `false` — the intended behaviour — but is spelled out so the
        // `Unknown` wildcard and the intent are explicit).
        //
        // One widening is admitted (#2238): an UNTYPED numeric-literal leaf of the
        // source payload concretizing to its target counterpart, so a collection
        // literal under `Optional.Some(...)` adopts the declared element width
        // (`Optional[list[float]]` from `Some([2.0])` → `Optional[list[float64]]`)
        // exactly as the unwrapped `list[float64] xs = [2.0]` already does.
        // `optional_payload_assignable` keeps concrete-payload invariance intact —
        // a genuine `Optional[list[int32]]` still does NOT match
        // `Optional[list[int64]]`. The relaxation is SOURCE-directional, so it
        // stays out of the symmetric `TypeVal` invariance below.
        (Ty::Optional(a), Ty::Optional(b)) => optional_payload_assignable(a, b),
        // A type value `Type[U]` is assignable to `Type[T]` iff the represented
        // types are identical — type values are **invariant** (no widening, so
        // `Type[int32]` does NOT fit `Type[int64]`), the distinguishability #1527
        // relies on. An `Unknown` argument on either side is a wildcard: a
        // `Type[T]` parameter resolves to `Type[Unknown]`, so any concrete type
        // value binds to it (and the non-type reject still holds — a non-`TypeVal`
        // `from` never reaches this arm). (#1527)
        (Ty::TypeVal(a), Ty::TypeVal(b)) => payload_wildcard_match(a, b),
        (Ty::Dict(ak, av), Ty::Dict(bk, bv)) => assignable(ak, bk) && assignable(av, bv),
        // A tuple is assignable to a tuple of the same arity when each element is
        // (covariantly) assignable — this covers returning untyped literals into
        // a declared tuple type (`-> (int64, int64)` with `return 1, 2`).
        (Ty::Tuple(a), Ty::Tuple(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| assignable(x, y))
        }
        // C FFI raw pointers (FFI-4, #544; refined by #2246). `cstr` (a
        // `const char*`) stays interconvertible with EVERY raw pointer, and
        // `cptr[cvoid]` (the opaque `void*`) is the universal sink on BOTH sides,
        // so #544's marshalling intent is preserved intact: `ffi.to_cstr(s)` +
        // `with pin(cs) as p:` yields `p.ptr : cptr[cvoid]`, which still passes to
        // a `cstr` parameter and to any typed `cptr[T]` extern, and a C-returned
        // `void*` still flows between raw-pointer parameters (and into
        // `ffi.from_cstr`). A decayed/opaque pin's `cptr[cvoid]` therefore keeps
        // relying on the `extern` decl exactly as before. These types arise ONLY
        // in `extern "c"` signatures and `pin.ptr`, so no non-FFI value is
        // widened; a Zap `str`/`bytes` is still NOT assignable to `cstr`
        // (str->cstr stays explicit via `ffi.to_cstr`, which copies + NUL-checks).
        //
        // THE #2246 REFINEMENT: two raw `cptr[...]` pointees that are BOTH known
        // and concrete and DIFFER now reject (a genuine pointer-type mismatch,
        // e.g. a pinned `array[f64]`'s `p.ptr : cptr[f64]` passed to a `cptr[f32]`
        // extern parameter) — the typed `p.ptr` from #2291 makes this mismatch a
        // hard compile error instead of silently interconverting. `cvoid` on
        // either side and an erased pointee (`cptr[Unknown]`, the opaque
        // forward-declared-handle case `cptr[PGconn]`) stay wildcards. This
        // mirrors the `fn_sigs_compatible` precedent (D-0067): a permissive
        // boundary rule tightened to reject concrete-vs-concrete disagreement
        // while every erased / one-sided pairing stays permissive. (`cptr[d] ==
        // cptr[d]` is already admitted by the `from == to` fast path above, so
        // reaching a `(CPtr, CPtr)` arm here means the pointees are not equal.)
        (Ty::CStr, Ty::CPtr(_)) | (Ty::CPtr(_), Ty::CStr) | (Ty::CStr, Ty::CStr) => true,
        (Ty::CPtr(a), Ty::CPtr(b)) => cptr_pointee_compatible(a, b),
        // Two instances of one generic struct/enum (#2476): the `from == to`
        // fast path admitted identical arguments; differing ones are compatible
        // only through a wildcard (no arguments, an `Unknown` argument) or an
        // untyped literal leaf. `Box[int64]` and `Box[str]` are distinct.
        (Ty::Named(a, xs), Ty::Named(b, ys)) if a == b => generic_args_compatible(xs, ys),
        // A generic interface instantiation is invariant in its arguments, with
        // an erased (`Unknown`) argument a wildcard (#2495): a `Sink[int64]`
        // value binds a generic `Sink[E]` parameter, whose `E` sema erases.
        (Ty::Iface(a, xs), Ty::Iface(b, ys)) if a == b => generic_args_compatible(xs, ys),
        _ => false,
    }
}

/// Exact structural compatibility of two **function-value** signatures, by
/// parameter TYPE sequence and return TYPE only.
///
/// This is the check-time (sema) mirror of the ZIR interned-signature compare
/// in `check_fn_coercion` (`crates/ir/src/lower.rs`), which is the soundness
/// backstop for first-class function values (I#465, D-0067): the `<fn>$fnval`
/// thunk is emitted to the source function's own signature while the indirect
/// call site uses the *expected* `fn`-type, so a differing arity, parameter
/// type, or return type miscompiles under codegen. Now that sema carries the
/// structural [`FnSig`] (the `Ty::Func` slice, #1383), that same rejection can
/// surface at `zap check` time — earlier, and with a source span — instead of
/// only at AST→ZIR lowering.
///
/// Compatibility is **exact** (invariant), not assignability-based: the thunk
/// is a fixed ABI, so `fn(int32) -> R` is *not* compatible with `fn(int64) -> R`
/// even though `int32` is assignable to `int64`. The comparison is over
/// parameter **types** and the return type; parameter **names** and defaults
/// are not part of a callable's shape (an annotation builds empty inner names,
/// a named function value carries real ones, yet the two are the same callable
/// — the nested-`Optional` payload bug this avoids by construction). Nested
/// `Ty::Func` parameter types are themselves name-insensitive here: both an
/// annotation and a `resolve_type`'d parameter build their inner signatures
/// with empty names, so a plain `==` on the parameter type is already
/// name-safe (a function value's own real-name signature only ever appears as
/// a *top-level* operand, never nested inside another type's parameter).
///
/// A component (a parameter type or the return type) is compatible iff it is
/// exactly equal OR either side **mentions `Unknown`/`Py`** anywhere within it.
/// `Unknown` here is an *unresolved generic* — a generic seam's factory
/// parameter is `fn() -> T`, which at check time is `fn() -> <unknown>` while
/// the ZIR backstop compares the *monomorphized* `fn() -> int64`. Treating a
/// dynamic-bearing component as a wildcard defers exactly those cases to the
/// backstop, so this check is only ever *more* permissive than lowering, never
/// less (the cardinal rule: never reject what lowering would accept). Fully
/// concrete components stay **exact** — `int32` is not `int64` even though it
/// is assignable to it, because the `$fnval` thunk is a fixed ABI.
pub fn fn_sigs_compatible(a: &FnSig, b: &FnSig) -> bool {
    fn mentions_dynamic(t: &Ty) -> bool {
        match t {
            Ty::Unknown | Ty::Py => true,
            Ty::List(e)
            | Ty::Set(e)
            | Ty::Heap(e)
            | Ty::Deque(e)
            | Ty::OSet(e)
            | Ty::VarTuple(e)
            | Ty::AtomicArray(e)
            | Ty::Optional(e)
            | Ty::TypeVal(e) => mentions_dynamic(e),
            Ty::Dict(k, v) => mentions_dynamic(k) || mentions_dynamic(v),
            Ty::Tuple(xs) => xs.iter().any(mentions_dynamic),
            Ty::Func(s) => {
                s.params.iter().any(|p| mentions_dynamic(&p.ty)) || mentions_dynamic(&s.ret)
            }
            _ => false,
        }
    }
    fn component_match(a: &Ty, b: &Ty) -> bool {
        a == b || mentions_dynamic(a) || mentions_dynamic(b)
    }
    a.params.len() == b.params.len()
        && a.params
            .iter()
            .zip(&b.params)
            .all(|(x, y)| component_match(&x.ty, &y.ty))
        && component_match(&a.ret, &b.ret)
}

/// The primitive **type value** a bare type name denotes in value position
/// (#1527), or `None` if `name` is not one of the v1 primitive scalar types.
///
/// This is the single source of the canonical type-value name set: every spelling
/// of a primitive scalar (including the Python-facing `int`/`float` and the
/// short `i64`/`u8`/`f32` aliases) maps to its canonical [`Ty`], so `int64` and
/// `int` denote the *same* `Type[int64]`. The composite containers (`list`,
/// `dict`, `set`, …) and user struct/enum names are deliberately excluded in v1
/// — they are a documented follow-up (the type-vs-constructor ambiguity for user
/// types; the container element question). Keeping the set here, rather than in
/// the checker, lets IR lowering agree on exactly which names are type values.
pub fn primitive_type_value_ty(name: &str) -> Option<Ty> {
    Some(match name {
        "int" | "int64" | "i64" => Ty::Int64,
        "int32" | "i32" => Ty::Int32,
        "int16" | "i16" => Ty::Int16,
        "int8" | "i8" => Ty::Int8,
        "uint8" | "u8" => Ty::Uint8,
        "uint16" | "u16" => Ty::Uint16,
        "uint32" | "u32" => Ty::Uint32,
        "uint64" | "u64" => Ty::Uint64,
        "usize" => Ty::Usize,
        "float" | "float64" | "f64" => Ty::Float64,
        "float32" | "f32" => Ty::Float32,
        "bool" => Ty::Bool,
        "str" => Ty::Str,
        "bytes" => Ty::Bytes,
        "char" => Ty::Char,
        "bigint" => Ty::Bigint,
        "complex" => Ty::Complex,
        _ => return None,
    })
}

/// The **stable runtime type-id** a type value lowers to (#1527) — the `int64`
/// token a bare primitive type name becomes at the IR level. Stable and
/// documented (`decisions/lang/1527-type-args-to-decorators.md`) so a later phase
/// can expose it to libraries; v1 carries it without a user-facing reader. `None`
/// for any non-primitive `Ty` (a `Type[T]` whose parameter is still `Unknown`, a
/// container, a user type): such a type value has no concrete id to emit.
pub fn type_value_id(ty: &Ty) -> Option<i64> {
    Some(match ty {
        Ty::Int64 => 1,
        Ty::Int32 => 2,
        Ty::Uint8 => 3,
        Ty::Uint16 => 4,
        Ty::Uint32 => 5,
        Ty::Uint64 => 6,
        Ty::Usize => 7,
        Ty::Float64 => 8,
        Ty::Float32 => 9,
        Ty::Bool => 10,
        Ty::Str => 11,
        Ty::Bytes => 12,
        Ty::Char => 13,
        Ty::Bigint => 14,
        Ty::Complex => 15,
        // New stable ids appended (#1654) — existing ids are never renumbered.
        Ty::Int16 => 16,
        Ty::Int8 => 17,
        _ => return None,
    })
}

/// Does a concrete struct method signature `have` match what an interface
/// requires (`want`) for structural conformance (D-0016)? The receiver (`self`,
/// parameter 0) is ignored — it is the differing concrete/interface type — so
/// the match compares the remaining parameter types pairwise and the return
/// type. Comparison is by exact type identity (no widening) with one exception:
/// an *untyped* interface parameter (`Ty::Unknown`) imposes no constraint and so
/// matches any concrete parameter type. This is what lets the self-referential
/// capability dunders conform — `Equatable`'s `__eq__(self, other)` leaves `other`
/// untyped, and a conforming struct supplies `__eq__(self, other: Self)` whose
/// `other` is its own concrete type (D-0139/#806). An untyped parameter on either
/// side therefore matches; a declared type on both must be identical.
pub fn sigs_match(have: &FnSig, want: &FnSig) -> bool {
    let hp = &have.params.get(1..).unwrap_or(&[]);
    let wp = &want.params.get(1..).unwrap_or(&[]);
    hp.len() == wp.len()
        && hp
            .iter()
            .zip(wp.iter())
            .all(|(a, b)| a.ty == b.ty || a.ty == Ty::Unknown || b.ty == Ty::Unknown)
        && have.ret == want.ret
}

/// A nameless, non-defaulted, non-variadic parameter of the given type — used to
/// synthesize `@derive`d dunder signatures (D-0047).
pub fn param(ty: Ty) -> ParamInfo {
    ParamInfo {
        name: String::new(),
        ty,
        has_default: false,
        variadic: false,
        kwargs: false,
        keyword_only: false,
        positional_only: false,
    }
}

/// The binary operators a user type can overload through a dunder (D-0047):
/// exactly those with a [`binary_op_dunder`], each of which also has a
/// [`reflected_op_dunder`] and an [`inplace_op_dunder`]. This module's three
/// tables are the single operator → dunder map for every compiler stage (#2640):
/// sema, monomorphization and IR lowering all read them, so a new overloadable
/// operator is added here once.
pub const OVERLOADABLE_BINOPS: [BinOp; 13] = [
    BinOp::Add,
    BinOp::Sub,
    BinOp::Mul,
    BinOp::Div,
    BinOp::FloorDiv,
    BinOp::Mod,
    BinOp::MatMul,
    BinOp::Pow,
    BinOp::BitAnd,
    BinOp::BitOr,
    BinOp::BitXor,
    BinOp::Shl,
    BinOp::Shr,
];

/// The compiler-known structural operator interfaces for arithmetic / bitwise /
/// shift operators (D-0047): each maps to the dunder a user struct defines and
/// the interface name that provides it. Comparison (`Eq`/`Ord`), membership
/// (`Contains`), size (`Len`), truthiness (`Bool`), indexing (`Index`), call
/// (`Call`), and repr (`Str`/`Repr`) are handled separately. The result of one
/// of these operators is typed from the dunder's own return type.
pub fn binary_op_dunder(op: BinOp) -> Option<(&'static str, &'static str)> {
    use BinOp::*;
    Some(match op {
        Add => ("__add__", "Add"),
        Sub => ("__sub__", "Sub"),
        Mul => ("__mul__", "Mul"),
        Div => ("__truediv__", "TrueDiv"),
        FloorDiv => ("__floordiv__", "FloorDiv"),
        Mod => ("__mod__", "Mod"),
        MatMul => ("__matmul__", "MatMul"),
        Pow => ("__pow__", "Pow"),
        BitAnd => ("__and__", "BitAnd"),
        BitOr => ("__or__", "BitOr"),
        BitXor => ("__xor__", "BitXor"),
        Shl => ("__lshift__", "LShift"),
        Shr => ("__rshift__", "RShift"),
        // Equality/relational/membership/identity/logical/send are not
        // arithmetic dunders.
        Eq | Ne | Lt | Le | Gt | Ge | And | Or | In | NotIn | Is | IsNot | Send => return None,
    })
}

/// The in-place augmented-assignment dunder for an operator (D-0047): if the
/// LHS type of `a OP= b` defines this, the assignment calls `a.__iOP__(b)`
/// (mutating in place, D-0023) instead of deriving `a = a.__OP__(b)` from the
/// binary operator. Only the operators that can head an augmented assignment
/// have one. Its interface mirrors the binary one (`Add` -> `IAdd`, etc.).
pub fn inplace_op_dunder(op: BinOp) -> Option<&'static str> {
    use BinOp::*;
    Some(match op {
        Add => "__iadd__",
        Sub => "__isub__",
        Mul => "__imul__",
        Div => "__itruediv__",
        FloorDiv => "__ifloordiv__",
        Mod => "__imod__",
        MatMul => "__imatmul__",
        Pow => "__ipow__",
        BitAnd => "__iand__",
        BitOr => "__ior__",
        BitXor => "__ixor__",
        Shl => "__ilshift__",
        Shr => "__irshift__",
        Eq | Ne | Lt | Le | Gt | Ge | And | Or | In | NotIn | Is | IsNot | Send => return None,
    })
}

/// The *reflected* binary-operator dunder for an operator (D-0047, #1180): when
/// the left operand cannot handle `a OP b` itself, the RIGHT operand's reflected
/// dunder is tried as a fallback (`a + b` -> `b.__radd__(a)`). Only the
/// arithmetic / bitwise / shift / matmul operators — those with a
/// [`binary_op_dunder`] — have a reflected form; comparison / membership /
/// logical / send do not. The reflected method's `self` is the right operand and
/// its first non-`self` parameter is the left operand's type.
pub fn reflected_op_dunder(op: BinOp) -> Option<&'static str> {
    use BinOp::*;
    Some(match op {
        Add => "__radd__",
        Sub => "__rsub__",
        Mul => "__rmul__",
        Div => "__rtruediv__",
        FloorDiv => "__rfloordiv__",
        Mod => "__rmod__",
        MatMul => "__rmatmul__",
        Pow => "__rpow__",
        BitAnd => "__rand__",
        BitOr => "__ror__",
        BitXor => "__rxor__",
        Shl => "__rlshift__",
        Shr => "__rrshift__",
        Eq | Ne | Lt | Le | Gt | Ge | And | Or | In | NotIn | Is | IsNot | Send => return None,
    })
}

/// The source symbol for an operator, for diagnostics.
pub fn binop_symbol(op: BinOp) -> &'static str {
    use BinOp::*;
    match op {
        Add => "+",
        Sub => "-",
        Mul => "*",
        Div => "/",
        FloorDiv => "//",
        Mod => "%",
        MatMul => "@",
        Pow => "**",
        And => "and",
        Or => "or",
        BitAnd => "&",
        BitOr => "|",
        BitXor => "^",
        Shl => "<<",
        Shr => ">>",
        Eq => "==",
        Ne => "!=",
        Lt => "<",
        Le => "<=",
        Gt => ">",
        Ge => ">=",
        In => "in",
        NotIn => "not in",
        Is => "is",
        IsNot => "is not",
        Send => "<-",
    }
}

/// Make an untyped literal type concrete (its default).
pub fn default_type(t: Ty) -> Ty {
    match t {
        Ty::UntypedInt => Ty::Int64,
        Ty::UntypedFloat => Ty::Float64,
        // Defaulting is element-wise for tuples, so `auto t = (1, 2.0)` becomes
        // `(int64, float64)` rather than carrying untyped-literal elements.
        Ty::Tuple(ts) => Ty::Tuple(ts.into_iter().map(default_type).collect()),
        // Defaulting is element-wise for an `Optional` payload too, so the payload
        // of `Optional.Some(5)` concretizes to `int64` (never a lingering untyped
        // literal), which is what the payload-aware assignability compares (#1452).
        Ty::Optional(t) => Ty::Optional(Box::new(default_type(*t))),
        Ty::VarTuple(e) => Ty::VarTuple(Box::new(default_type(*e))),
        // Defaulting is element-wise for an interface instantiation's arguments
        // too (#1428), so `Container[1-typed-literal]` never carries a lingering
        // untyped literal into the conformance check.
        Ty::Iface(n, args) => Ty::Iface(n, args.into_iter().map(default_type).collect()),
        other => other,
    }
}

/// The result type of a numeric binary operation.
///
/// Fixed-width integer arithmetic is **width-stable** and wraps at the operand
/// width (two's-complement), superseding the promote-to-64 clause of D-0019 /
/// #552 (ADR `decisions/lang/1654-fixed-width-integer-semantics.md`). The result
/// is a fixed-width type of a definite width, not a silent promotion to 64-bit:
///
/// 1. **Same-width typed operands → that width.** `uint8 + uint8 → uint8`,
///    `int32 + int32 → int32` (each wraps mod 2^width at codegen).
/// 2. **Mixed-width typed operands → the larger operand's width.**
///    `uint8 + uint16 → uint16`, `int32 + int64 → int64`. (Signed↔unsigned
///    mixing is rejected by the checker, ZAP4015, *before* this runs, so a
///    surviving concrete operand pairs only with the same signedness or an
///    untyped-int literal.)
/// 3. **An untyped literal adopts the concrete operand's type.**
///    `uint8 + 5 → uint8`, `int32 + 5 → int32` — the literal infers to its
///    context instead of defaulting to `int64`. The checker range-checks the
///    literal against the adopted type (ZAP4016).
/// 4. **No typed context → `int64` default.** `5 + 3 → int64` (both untyped).
///
/// `float`/`complex`/`bigint` operands still win over the integer families, as
/// before. Untyped operands are made concrete for those non-integer cases, so
/// arithmetic always yields a concrete type.
pub fn num_join(l: &Ty, r: &Ty) -> Ty {
    // Non-integer numeric families take precedence and are unaffected by the
    // width-stable rule. `default_type` collapses `UntypedFloat`→`Float64` so a
    // float literal is detected here; the integer path below reads the
    // *original* types so it can tell an `UntypedInt` literal (rule 3) apart
    // from a concrete `int64`.
    let ld = default_type(l.clone());
    let rd = default_type(r.clone());
    if matches!(ld, Ty::Complex) || matches!(rd, Ty::Complex) {
        return Ty::Complex;
    }
    if matches!(ld, Ty::Float64 | Ty::Float32) || matches!(rd, Ty::Float64 | Ty::Float32) {
        return Ty::Float64;
    }
    if matches!(ld, Ty::Bigint) || matches!(rd, Ty::Bigint) {
        return Ty::Bigint;
    }
    // Both operands are now a fixed-width integer or an `UntypedInt` literal.
    match (l, r) {
        // Rule 4: both untyped → the `int64` default (context-free literal).
        (Ty::UntypedInt, Ty::UntypedInt) => Ty::Int64,
        // Rule 3: an untyped literal adopts the concrete operand's type. `t` is a
        // concrete fixed-width int here — every non-integer case returned above.
        (Ty::UntypedInt, t) | (t, Ty::UntypedInt) => t.clone(),
        // Rules 1 & 2: two concrete fixed-width ints stay width-stable, widening
        // to the larger operand.
        _ => int_widen(l, r),
    }
}

/// The width-stable join of two *concrete* fixed-width integer types (#1654):
/// identical types stay put, otherwise the result is the wider operand's type
/// ("widen to the larger operand, wrap there"). Signed↔unsigned mixing never
/// reaches here (the checker rejects it with ZAP4015 first); the only
/// equal-width-but-distinct pair in the shipped family is `usize` vs `uint64`,
/// both 64-bit unsigned, for which the concrete-width `uint64` is returned.
fn int_widen(l: &Ty, r: &Ty) -> Ty {
    if l == r {
        return l.clone();
    }
    let lw = l.int_width().unwrap_or(64);
    let rw = r.int_width().unwrap_or(64);
    match lw.cmp(&rw) {
        std::cmp::Ordering::Greater => l.clone(),
        std::cmp::Ordering::Less => r.clone(),
        // Equal width, distinct types: `usize`/`uint64` → `uint64`.
        std::cmp::Ordering::Equal => Ty::Uint64,
    }
}

/// The least type both `a` and `b` are assignable to (best-effort).
pub fn join(a: &Ty, b: &Ty) -> Ty {
    if assignable(a, b) {
        b.clone()
    } else if assignable(b, a) {
        a.clone()
    } else {
        Ty::Unknown
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ParamInfo {
    pub name: String,
    pub ty: Ty,
    pub has_default: bool,
    pub variadic: bool,
    /// `true` for a `V **name` keyword-collector parameter (#601): extra keyword
    /// arguments are collected into a `dict[str, V]`. `ty` holds the value type
    /// `V` (not the dict), mirroring how a variadic's `ty` holds its element type.
    pub kwargs: bool,
    /// `true` when the parameter follows the bare `*` separator and is therefore
    /// keyword-only (I#496): it may only be supplied by name at a call site.
    pub keyword_only: bool,
    /// `true` when the parameter precedes the bare `/` separator and is therefore
    /// positional-only (#602): it may only be supplied positionally at a call
    /// site, never by name.
    pub positional_only: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FnSig {
    pub params: Vec<ParamInfo>,
    pub ret: Ty,
}

/// A registered enum type (D-0018 tier-1 / D-0046 tier-3). `is_sum` is true when
/// any variant carries payload fields — then the whole enum is a tagged value
/// and the two tiers do not mix (D-0046).
#[derive(Clone)]
pub struct EnumInfo {
    pub is_sum: bool,
    pub variants: Vec<EnumVariantInfo>,
    /// `true` when the enum carries `@derive(Json)` (ticket #346, D-0086): an
    /// open string-enum codec. Gates recognition of the `Enum.from_json(s)`
    /// associated decode function, mirroring the struct codec.
    pub derives_json: bool,
    /// Source method name -> signature (`self` is the first parameter, typed as
    /// the enum). Enums can carry methods (D-0046, #429/#449); this records their
    /// resolved signatures so an enum can be checked for structural interface
    /// conformance exactly like a struct (D-0016 extension, #731). Empty for an
    /// enum with no methods.
    pub methods: HashMap<String, FnSig>,
}

#[derive(Clone)]
pub struct EnumVariantInfo {
    pub name: String,
    /// Payload fields in declaration order; empty for a tier-1 constant or a
    /// payload-free variant. Enriched from bare `(name, type)` pairs to full
    /// [`FieldInfo`] records (#1257, E1) so compile-time reflection can report a
    /// variant payload with the same shape as a struct field (name, resolved and
    /// declared type, positional index, span). Enum variant payload fields carry
    /// no attribute surface in the grammar today, so `FieldInfo::attrs` is always
    /// empty here.
    pub fields: Vec<FieldInfo>,
    /// Source span of the whole variant declaration (#1257): the reflection
    /// anchor for a per-variant diagnostic once the comptime evaluator (E2/#1250)
    /// can drive `type_info` over variants.
    pub span: Span,
}

impl EnumInfo {
    pub fn variant(&self, name: &str) -> Option<&EnumVariantInfo> {
        self.variants.iter().find(|v| v.name == name)
    }
}

/// A registered struct type. Carries just enough to check operator overloading
/// (D-0047): the method signatures, including the dunders `@derive(...)`
/// generates, so an operator's result is typed from its dunder and the compiler
/// can warn on an `Eq`-without-`Hash` dict/set key.
#[derive(Clone)]
pub struct StructInfo {
    pub is_prelude: bool,
    /// Source method name -> signature (`self` is the first parameter).
    pub methods: HashMap<String, FnSig>,
    /// `true` for a `value struct` (D-0051): value semantics (copied on
    /// assign/pass/return, no shared identity), laid out inline. A plain
    /// `struct` is a reference type (D-0023) with `is_value == false`.
    pub is_value: bool,
    /// Declared data fields in declaration order (D-0139/#808, D-0066 order
    /// preserved per #1066). Enriched from a bare `Vec<Ty>` to full [`FieldInfo`]
    /// records (#1257, E1): each field carries its name, resolved type, declared
    /// (syntactic) type, 0-based positional index, attribute list, and span —
    /// the data compile-time reflection (`reflect.type_info`) reports. The
    /// `value struct` auto-derive check (`Equatable`+`Hashable`, iff every field
    /// is itself hashable) reads `field.ty`. Empty is a legitimate value (a
    /// fieldless struct). Compiler-synthesized types (e.g. a generator state
    /// `$gen:…`) register with no fields.
    pub fields: Vec<FieldInfo>,
    /// Forward/reflected operator-dunder **overload sets**, keyed by dunder name
    /// (#2270). A struct may declare several same-named *operator* dunders — one
    /// per right-operand type — dispatched on the operand's type with a
    /// per-operand return type (the `timedelta` shapes `d * int`/`d * float`,
    /// `d / int` → Duration but `d / Duration` → float, `d // int` → Duration
    /// but `d // Duration` → int). Each entry holds every declaration of that
    /// dunder in source order; [`methods`](Self::methods) still holds the first
    /// declaration so interface conformance, reflection and a direct method call
    /// keep a single stable signature. Only the overloadable operator dunders
    /// (see [`is_overloadable_operator_dunder`]) are recorded here; every other
    /// method is single-definition and lives only in `methods`.
    pub operator_overloads: HashMap<String, Vec<FnSig>>,
}

impl StructInfo {
    /// Does this struct provide `dunder`, either hand-written or `@derive`d?
    pub fn has(&self, dunder: &str) -> bool {
        self.methods.contains_key(dunder)
    }

    /// Every declared signature of an operator dunder, in source order (#2270):
    /// the overload set if `dunder` was declared more than once, otherwise the
    /// single `methods` entry as a one-element list, or empty when the struct
    /// does not define `dunder` at all. This is the forward/reflected operator
    /// dispatch's candidate list — the caller picks the first signature whose
    /// operand parameter accepts the actual operand type.
    pub fn operator_candidates(&self, dunder: &str) -> Vec<&FnSig> {
        if let Some(ovs) = self.operator_overloads.get(dunder) {
            return ovs.iter().collect();
        }
        self.methods.get(dunder).into_iter().collect()
    }
}

/// Whether `name` is an operator dunder that may be **overloaded by operand
/// type** (#2270): the forward binary arithmetic/bitwise/shift/matmul dunders
/// and their reflected forms, the operators with a right-operand type to
/// dispatch on. Comparison (`__eq__`/`__cmp__`), index (`__getitem__`), unary
/// (`__abs__`/`__neg__`), in-place (`__iadd__`, …), and every non-operator
/// method stay single-definition — a second declaration of one of those is not
/// an overload (a later one wins, the pre-#2270 behaviour), only these binary
/// operators overload. Derived from [`binary_op_dunder`] and
/// [`reflected_op_dunder`] over [`OVERLOADABLE_BINOPS`] (#2640), so the name set
/// cannot drift from the dispatch tables.
pub fn is_overloadable_operator_dunder(name: &str) -> bool {
    OVERLOADABLE_BINOPS.iter().any(|&op| {
        binary_op_dunder(op).is_some_and(|(fwd, _)| fwd == name)
            || reflected_op_dunder(op) == Some(name)
    })
}

/// Operators that permit exact integer promotion to the prelude Decimal.
pub fn decimal_promotes_integer(op: BinOp) -> bool {
    use BinOp::*;
    matches!(
        op,
        Add | Sub | Mul | Div | FloorDiv | Mod | Pow | Eq | Ne | Lt | Le | Gt | Ge
    )
}

/// A registered structural interface (D-0016). The method set is the interface's
/// declared signatures, in declaration order (which is the dispatch-table slot
/// order a conforming struct is checked against and lowered to).
#[derive(Clone)]
pub struct InterfaceInfo {
    /// The interface's own generic type-parameter names in declaration order
    /// (#1205): the `T` in `interface Container[T]`. Empty for a plain,
    /// non-generic interface. A method signature that names one of these keeps
    /// it as a `Ty::Named(param)` type variable so structural conformance can
    /// substitute the concrete type arguments (`T := A`) before matching.
    pub generics: Vec<String>,
    /// The interface's associated/output type names in declaration order
    /// (#1207): the `Out` in `interface Producer[In]: type Out`. A method that
    /// names one keeps it as a `Ty::Named(assoc)` type variable; a conformer
    /// binds it structurally, and bounded code projects it as `T.Out`. Empty for
    /// an interface with no associated types.
    pub assoc_types: Vec<String>,
    /// Interface method name -> signature (`self` is the first parameter, typed
    /// as the interface itself), in declaration order.
    pub methods: Vec<(String, FnSig)>,
    /// Refined supertype interface names (D-0139/#806): the `Equatable` in
    /// `interface Hashable: Equatable`. A type conforming to this interface must
    /// conform to every supertype transitively, and a `[T: this]` bound carries
    /// the supertype method requirements. Empty for a plain interface.
    pub supertypes: Vec<String>,
}

impl InterfaceInfo {
    pub fn method(&self, name: &str) -> Option<&FnSig> {
        self.methods.iter().find(|(n, _)| n == name).map(|(_, s)| s)
    }
}

// ---------------------------------------------------------------------------
// Compile-time type introspection — the read-only `reflect.type_info(T)` model
// (#1257, epic #1248 phase E1; design resolved in Discussion #1243).
//
// E1 is the smallest shippable slice of the reflection epic: a read-only
// description of a type's *shape*, assert-tested host-side. There is **no
// comptime evaluator, no codegen, and no runtime materialization** here — the
// comptime-unrolled `for`, typed `reflect.field`, the kind-switch and `@derive`
// are later phases (#1250/#1251/#1252/#1253, E3). This module defines only the
// value model; the resolver that maps a `Ty`/`Type` onto it lives in `zapc_sema`
// (it needs the struct/enum registries and `resolve_type`).
// ---------------------------------------------------------------------------

/// The broad category a type falls into for compile-time introspection
/// (Discussion #1243). Nominal kinds (`Struct`/`Enum`) carry a type name;
/// `Primitive` carries its canonical spelling; the structural container kinds
/// (`Tuple`/`List`/`Dict`/`Optional`) carry element/key/value types but no
/// nominal name. The set is deliberately the one E1 describes; later phases
/// extend it if a consumer needs more (e.g. `set`/`heap`), which is why a
/// container outside this set resolves to the "not available for introspection"
/// [`ReflectError`] rather than silently.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TypeKind {
    Struct,
    Enum,
    Tuple,
    Primitive,
    List,
    Dict,
    Optional,
}

impl TypeKind {
    /// The lowercase spelling used in diagnostics and (eventually) the comptime
    /// `TypeKind` enum surface.
    pub fn as_str(&self) -> &'static str {
        match self {
            TypeKind::Struct => "struct",
            TypeKind::Enum => "enum",
            TypeKind::Tuple => "tuple",
            TypeKind::Primitive => "primitive",
            TypeKind::List => "list",
            TypeKind::Dict => "dict",
            TypeKind::Optional => "optional",
        }
    }
}

/// One argument of a reflected attribute (#1257, HQ9). `name` is set for a
/// keyword argument (`rename="id"` → `name = Some("rename")`), `None` for a bare
/// positional argument. `value` is the argument rendered to a canonical string
/// (a string literal without its quotes, a numeric lexeme, `true`/`false`, a
/// bare name, or `…` for a form E1 does not render). E1 captures attributes as
/// *structured, comptime-queryable data* only — there is no per-attribute
/// compiler semantics; a library layer (E3) decides what an attribute means.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttrArg {
    pub name: Option<String>,
    pub value: String,
}

/// A reflected attribute (decorator) recorded on a struct field (#1257, HQ9):
/// the `@field(rename="id")` / `@default(0)` / `@validate(max_len=3)` metadata
/// already parsed on the field. Name plus its argument list, in source order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttrInfo {
    pub name: String,
    pub args: Vec<AttrArg>,
    pub span: Span,
}

/// A reflected data field — a struct field or an enum-variant payload field
/// (#1257). Carries everything the `@derive`/serde layer (E3) and its
/// diagnostics (HQ4) will need: the field name, its resolved canonical [`Ty`],
/// the declared (syntactic) [`Type`] exactly as written (which, unlike the
/// resolved `Ty`, preserves an `Optional`/container element type), its 0-based
/// positional index, the attribute list, and the source span.
#[derive(Clone, Debug)]
pub struct FieldInfo {
    pub name: String,
    /// The field's resolved, canonical type. This is what the rest of the
    /// compiler (mono/codegen, the auto-hashable check) reads.
    pub ty: Ty,
    /// The declared type exactly as written in source. Retained alongside `ty`
    /// because the resolved `Ty` erases an `Optional[T]`'s element (sema tracks
    /// `T?` opaquely as `Named("Optional")`); the declared `Type` keeps it, so a
    /// later phase can introspect an optional/container field's element.
    pub decl_ty: Type,
    pub index: usize,
    pub attrs: Vec<AttrInfo>,
    pub span: Span,
}

/// A reflected enum variant (#1257, HQ8): its name, 0-based declaration index,
/// payload fields (empty for a unit/tier-1 variant), attributes (always empty in
/// E1 — the grammar has no variant-level attribute surface yet), and span.
#[derive(Clone, Debug)]
pub struct VariantInfo {
    pub name: String,
    pub index: usize,
    pub fields: Vec<FieldInfo>,
    pub attrs: Vec<AttrInfo>,
    pub span: Span,
}

/// The kind-specific payload of a [`TypeInfo`] (#1257). An enum rather than a
/// bag of optional fields so each kind carries exactly — and only — the data it
/// can have, and a `match` over it is exhaustive.
#[derive(Clone, Debug)]
pub enum TypeShape {
    /// A user struct: nominal, with its declared data fields in declaration
    /// order (#1066).
    Struct {
        name: String,
        fields: Vec<FieldInfo>,
    },
    /// A user enum: nominal, with its variants in declaration order.
    Enum {
        name: String,
        variants: Vec<VariantInfo>,
    },
    /// A tuple: structural, positional element types (the empty tuple `()` has
    /// no elements).
    Tuple { elems: Vec<Ty> },
    /// A primitive scalar/string type, carrying its canonical spelling
    /// (`int64`, `bool`, `str`, `char`, `float64`, …).
    Primitive { name: String },
    /// `list[T]`: structural, element type `T`.
    List { elem: Ty },
    /// `dict[K, V]`: structural, key type `K` and value type `V`.
    Dict { key: Ty, value: Ty },
    /// `T?` / `Optional[T]`: structural, element type `T`. `elem` is
    /// [`Ty::Unknown`] only for a bare, un-parameterized `Optional`.
    Optional { elem: Ty },
}

/// The read-only introspection record `reflect.type_info(T)` yields (#1257): a
/// type's shape as a compile-time value. Produced by the resolver in
/// `zapc_sema`; consumed (indexed / iterated) only by the later comptime
/// evaluator (E2). The thin accessors mirror the eventual comptime surface
/// (`ti.kind`, `ti.name`, `ti.fields`, `ti.variants`).
#[derive(Clone, Debug)]
pub struct TypeInfo {
    pub shape: TypeShape,
}

impl TypeInfo {
    pub fn kind(&self) -> TypeKind {
        match &self.shape {
            TypeShape::Struct { .. } => TypeKind::Struct,
            TypeShape::Enum { .. } => TypeKind::Enum,
            TypeShape::Tuple { .. } => TypeKind::Tuple,
            TypeShape::Primitive { .. } => TypeKind::Primitive,
            TypeShape::List { .. } => TypeKind::List,
            TypeShape::Dict { .. } => TypeKind::Dict,
            TypeShape::Optional { .. } => TypeKind::Optional,
        }
    }

    /// The nominal name — `Some` for a struct/enum (the type name) and for a
    /// primitive (its canonical spelling); `None` for the structural container
    /// kinds (tuple/list/dict/optional).
    pub fn name(&self) -> Option<&str> {
        match &self.shape {
            TypeShape::Struct { name, .. } | TypeShape::Enum { name, .. } => Some(name),
            TypeShape::Primitive { name } => Some(name),
            TypeShape::Tuple { .. }
            | TypeShape::List { .. }
            | TypeShape::Dict { .. }
            | TypeShape::Optional { .. } => None,
        }
    }

    /// The struct's declared data fields, in declaration order; empty for any
    /// non-struct kind.
    pub fn fields(&self) -> &[FieldInfo] {
        match &self.shape {
            TypeShape::Struct { fields, .. } => fields,
            _ => &[],
        }
    }

    /// The enum's variants, in declaration order; empty for any non-enum kind.
    pub fn variants(&self) -> &[VariantInfo] {
        match &self.shape {
            TypeShape::Enum { variants, .. } => variants,
            _ => &[],
        }
    }
}

/// The failure of a `type_info(T)` resolution (#1257): `T` is a type E1 does not
/// describe — an unsupported container (`set`/`heap`/`channel`/…), a function
/// type, a Python handle, or an un-inferable/opaque type. `message` is the exact
/// "not available for introspection" diagnostic and `span` points at the type as
/// written, so a later phase (E2's comptime call site) can surface it as a real,
/// span-attributed compile error instead of a panic.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReflectError {
    pub message: String,
    pub span: Span,
}

impl ReflectError {
    /// Build the canonical "not available for introspection" error for a type
    /// rendered as `display`, anchored at `span`.
    pub fn unsupported(display: &str, span: Span) -> Self {
        ReflectError {
            message: format!("`{display}` is not available for introspection"),
            span,
        }
    }
}

/// Classify a resolved [`Ty`] as an introspectable primitive, returning its
/// canonical spelling (#1257). These are the leaf scalar/string value types that
/// have no further sub-structure to reflect. Collections, views, user types,
/// and un-inferable types are not primitives (they are other kinds, or
/// unsupported). An untyped literal reports its concrete default.
pub fn primitive_name(ty: &Ty) -> Option<&'static str> {
    Some(match ty {
        Ty::Int64 | Ty::UntypedInt => "int64",
        Ty::Int32 => "int32",
        Ty::Int16 => "int16",
        Ty::Int8 => "int8",
        Ty::Uint8 => "uint8",
        Ty::Uint16 => "uint16",
        Ty::Uint32 => "uint32",
        Ty::Uint64 => "uint64",
        Ty::Usize => "usize",
        Ty::Float64 | Ty::UntypedFloat => "float64",
        Ty::Float32 => "float32",
        Ty::Bool => "bool",
        Ty::Str => "str",
        Ty::Bytes => "bytes",
        Ty::Char => "char",
        Ty::Bigint => "bigint",
        Ty::Complex => "complex",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every `BinOp` variant, in declaration order. The exhaustive `match` makes
    /// adding a variant a compile error here, so the table test below must be
    /// extended to say whether the new operator has dunders.
    fn all_binops() -> Vec<BinOp> {
        use BinOp::*;
        let all = vec![
            Add, Sub, Mul, Div, FloorDiv, Mod, MatMul, Pow, And, Or, BitAnd, BitOr, BitXor, Shl,
            Shr, Eq, Ne, Lt, Le, Gt, Ge, In, NotIn, Is, IsNot, Send,
        ];
        for op in &all {
            match op {
                Add | Sub | Mul | Div | FloorDiv | Mod | MatMul | Pow | And | Or | BitAnd
                | BitOr | BitXor | Shl | Shr | Eq | Ne | Lt | Le | Gt | Ge | In | NotIn | Is
                | IsNot | Send => {}
            }
        }
        all
    }

    /// The full operator → (forward dunder, interface, reflected dunder,
    /// in-place dunder) table (#2640). Sema, mono and IR lowering all read these
    /// three functions, so this pins what every stage dispatches to — Python's
    /// data model names (`__truediv__` for `/`, `__and__` for `&`, …) plus
    /// `@` (PEP 465), whose in-place `__imatmul__` was once missing from
    /// lowering's private copy (#2646).
    #[test]
    fn operator_dunder_table_is_pinned_2640() {
        use BinOp::*;
        type Row = (
            BinOp,
            Option<(&'static str, &'static str)>,
            Option<&'static str>,
            Option<&'static str>,
        );
        let table: Vec<Row> = vec![
            (
                Add,
                Some(("__add__", "Add")),
                Some("__radd__"),
                Some("__iadd__"),
            ),
            (
                Sub,
                Some(("__sub__", "Sub")),
                Some("__rsub__"),
                Some("__isub__"),
            ),
            (
                Mul,
                Some(("__mul__", "Mul")),
                Some("__rmul__"),
                Some("__imul__"),
            ),
            (
                Div,
                Some(("__truediv__", "TrueDiv")),
                Some("__rtruediv__"),
                Some("__itruediv__"),
            ),
            (
                FloorDiv,
                Some(("__floordiv__", "FloorDiv")),
                Some("__rfloordiv__"),
                Some("__ifloordiv__"),
            ),
            (
                Mod,
                Some(("__mod__", "Mod")),
                Some("__rmod__"),
                Some("__imod__"),
            ),
            (
                MatMul,
                Some(("__matmul__", "MatMul")),
                Some("__rmatmul__"),
                Some("__imatmul__"),
            ),
            (
                Pow,
                Some(("__pow__", "Pow")),
                Some("__rpow__"),
                Some("__ipow__"),
            ),
            (
                BitAnd,
                Some(("__and__", "BitAnd")),
                Some("__rand__"),
                Some("__iand__"),
            ),
            (
                BitOr,
                Some(("__or__", "BitOr")),
                Some("__ror__"),
                Some("__ior__"),
            ),
            (
                BitXor,
                Some(("__xor__", "BitXor")),
                Some("__rxor__"),
                Some("__ixor__"),
            ),
            (
                Shl,
                Some(("__lshift__", "LShift")),
                Some("__rlshift__"),
                Some("__ilshift__"),
            ),
            (
                Shr,
                Some(("__rshift__", "RShift")),
                Some("__rrshift__"),
                Some("__irshift__"),
            ),
            // The gaps: logical, comparison, membership, identity and channel
            // send have no binary-operator dunder here. Equality/ordering go
            // through `__eq__`/`__cmp__`, membership through `__contains__` on
            // the RIGHT operand, `and`/`or` short-circuit on truthiness, and
            // `is`/`<-` are not overloadable at all.
            (And, None, None, None),
            (Or, None, None, None),
            (Eq, None, None, None),
            (Ne, None, None, None),
            (Lt, None, None, None),
            (Le, None, None, None),
            (Gt, None, None, None),
            (Ge, None, None, None),
            (In, None, None, None),
            (NotIn, None, None, None),
            (Is, None, None, None),
            (IsNot, None, None, None),
            (Send, None, None, None),
        ];
        let all = all_binops();
        assert_eq!(table.len(), all.len(), "every BinOp has exactly one row");
        for op in &all {
            let rows: Vec<&Row> = table.iter().filter(|r| r.0 == *op).collect();
            assert_eq!(rows.len(), 1, "{op:?} must appear exactly once");
            let (_, fwd, refl, inplace) = rows[0];
            assert_eq!(binary_op_dunder(*op), *fwd, "forward dunder of {op:?}");
            assert_eq!(
                reflected_op_dunder(*op),
                *refl,
                "reflected dunder of {op:?}"
            );
            assert_eq!(
                inplace_op_dunder(*op),
                *inplace,
                "in-place dunder of {op:?}"
            );
        }
    }

    #[test]
    fn overloadable_binops_are_exactly_the_dunder_operators_2640() {
        // An operator has a forward dunder iff it has a reflected one iff it has
        // an in-place one iff it is in OVERLOADABLE_BINOPS: the three tables
        // agree on which operators are overloadable.
        for op in all_binops() {
            let listed = OVERLOADABLE_BINOPS.contains(&op);
            assert_eq!(binary_op_dunder(op).is_some(), listed, "{op:?}");
            assert_eq!(reflected_op_dunder(op).is_some(), listed, "{op:?}");
            assert_eq!(inplace_op_dunder(op).is_some(), listed, "{op:?}");
        }
        for (i, op) in OVERLOADABLE_BINOPS.iter().enumerate() {
            assert!(
                !OVERLOADABLE_BINOPS[i + 1..].contains(op),
                "{op:?} listed twice"
            );
        }
    }

    #[test]
    fn overloadable_operator_dunder_names_2640() {
        // #2270's overload-by-operand-type set: forward + reflected binary
        // dunders only, pinned by name.
        for name in [
            "__add__",
            "__sub__",
            "__mul__",
            "__truediv__",
            "__floordiv__",
            "__mod__",
            "__matmul__",
            "__pow__",
            "__and__",
            "__or__",
            "__xor__",
            "__lshift__",
            "__rshift__",
            "__radd__",
            "__rsub__",
            "__rmul__",
            "__rtruediv__",
            "__rfloordiv__",
            "__rmod__",
            "__rmatmul__",
            "__rpow__",
            "__rand__",
            "__ror__",
            "__rxor__",
            "__rlshift__",
            "__rrshift__",
        ] {
            assert!(is_overloadable_operator_dunder(name), "{name}");
        }
        // In-place, comparison, unary, index and non-operator methods are not.
        for name in [
            "__iadd__",
            "__imatmul__",
            "__irshift__",
            "__eq__",
            "__cmp__",
            "__lt__",
            "__contains__",
            "__neg__",
            "__abs__",
            "__invert__",
            "__getitem__",
            "__div__",
            "__call__",
            "add",
            "",
            "__add",
            "Add",
        ] {
            assert!(!is_overloadable_operator_dunder(name), "{name}");
        }
    }

    #[test]
    fn is_narrowed_is_explicit_not_type_derived_2234() {
        // #2234 invariant: `is_narrowed` reflects ONLY the spans the checker
        // explicitly recorded as flow-narrowed (#2175), never "a concrete
        // non-`Optional` type happens to sit at this span". Lowering used to infer
        // the latter, but `by_span` is keyed by a raw byte offset and the built-in
        // prelude shares that offset space with user source (last-write-wins), so a
        // colliding user type could make a prelude `Optional` method's own `self`
        // look narrowed and crash codegen (inkwell "expected PointerValue"). The two
        // notions must stay strictly separate.
        let sp = Span::new(10, 14);
        let other = Span::new(20, 24);
        let mut m = TypeMap::from_records(vec![(sp, Ty::Bool), (other, Ty::Int64)]);
        // A concrete non-`Optional` type at a span is NOT on its own a narrowing.
        assert!(!m.is_narrowed(sp));
        assert!(!m.is_narrowed(other));
        // Only the explicit set marks a span narrowed.
        m.set_narrowed(vec![sp]);
        assert!(m.is_narrowed(sp));
        assert!(!m.is_narrowed(other));
        // The narrowed set does not perturb the type table.
        assert_eq!(m.type_at(sp), Some(&Ty::Bool));
        assert_eq!(m.type_at(other), Some(&Ty::Int64));
    }

    fn fn_ty(params: Vec<Ty>, ret: Ty) -> Ty {
        Ty::Func(Box::new(FnSig {
            params: params
                .into_iter()
                .map(|t| ParamInfo {
                    name: String::new(),
                    ty: t,
                    has_default: false,
                    variadic: false,
                    kwargs: false,
                    keyword_only: false,
                    positional_only: false,
                })
                .collect(),
            ret,
        }))
    }

    #[test]
    fn func_type_display() {
        // #163/#1383: a function value renders as `fn(P, ...) -> R`; a void
        // return drops the arrow.
        assert_eq!(
            fn_ty(vec![Ty::Int64, Ty::Str], Ty::Bool).display(),
            "fn(int64, str) -> bool"
        );
        assert_eq!(fn_ty(vec![], Ty::Int64).display(), "fn() -> int64");
        assert_eq!(fn_ty(vec![Ty::Int64], Ty::Unit).display(), "fn(int64)");
    }

    #[test]
    fn func_type_assignability_is_permissive_both_ways() {
        // D-0067 interim: `Ty::Func` behaves like the old `Unknown` for
        // assignability (no signature-compatible checking yet), so no
        // first-class-fn program regresses. It is assignable to/from anything,
        // including a differently-signed function.
        let f = fn_ty(vec![Ty::Int64], Ty::Bool);
        let g = fn_ty(vec![Ty::Str], Ty::Int64);
        assert!(assignable(&f, &g) && assignable(&g, &f));
        assert!(assignable(&f, &Ty::Int64) && assignable(&Ty::Int64, &f));
        assert!(assignable(&f, &Ty::Str) && assignable(&Ty::Str, &f));
    }

    #[test]
    fn func_type_equality_is_structural() {
        // Identity (what `callable`/matching rely on) is structural over the
        // signature, unlike the old all-`Unknown` collapse.
        assert_eq!(
            fn_ty(vec![Ty::Int64], Ty::Bool),
            fn_ty(vec![Ty::Int64], Ty::Bool)
        );
        assert_ne!(
            fn_ty(vec![Ty::Int64], Ty::Bool),
            fn_ty(vec![Ty::Str], Ty::Bool)
        );
    }

    #[test]
    fn func_type_does_not_bridge_to_an_ast_generic_argument() {
        // Fail-closed, exactly as the old `Unknown` modeling: a function value is
        // not a spellable generic-argument AST type here (its IR form is rebuilt
        // from `ir_core::Ty::Func` on the lowering side).
        assert!(fn_ty(vec![Ty::Int64], Ty::Bool).to_ast_type().is_none());
    }

    fn named_fn_ty(params: Vec<(&str, Ty)>, ret: Ty) -> Ty {
        Ty::Func(Box::new(FnSig {
            params: params
                .into_iter()
                .map(|(n, t)| ParamInfo {
                    name: n.to_string(),
                    ty: t,
                    has_default: false,
                    variadic: false,
                    kwargs: false,
                    keyword_only: false,
                    positional_only: false,
                })
                .collect(),
            ret,
        }))
    }

    #[test]
    fn optional_of_func_payload_is_a_wildcard_regardless_of_param_names() {
        // Regression (#1383 fn-type slice): `Optional[fn(..)->..]` built from an
        // annotation (empty inner param names) must stay assignable to/from one
        // built from a *named* function value — they display identically and were
        // both `Optional[Unknown]` before `Ty::Func` existed. The `Optional` arm
        // compares payloads by identity (invariance, #1452), so without the
        // function-value wildcard the differing `ParamInfo.name`s would reject a
        // valid first-class-fn call (the exact `datetime_tzresolver_box_1400`
        // golden failure: `fn(Optional[str], Optional[int64]) -> Optional[...]`).
        let anon = fn_ty(vec![Ty::Str, Ty::Int64], Ty::Bool);
        let named = named_fn_ty(vec![("name", Ty::Str), ("offset", Ty::Int64)], Ty::Bool);
        assert_ne!(anon, named, "param names make the bare FnSigs unequal");

        let opt_anon = Ty::Optional(Box::new(anon.clone()));
        let opt_named = Ty::Optional(Box::new(named.clone()));
        assert!(assignable(&opt_anon, &opt_named));
        assert!(assignable(&opt_named, &opt_anon));

        // A differently-*signed* nested function is admitted too (permissive,
        // D-0067) — the payload wildcard is signature-agnostic, like top level.
        let opt_other = Ty::Optional(Box::new(fn_ty(vec![Ty::Float64], Ty::Str)));
        assert!(assignable(&opt_anon, &opt_other));
        assert!(assignable(&opt_other, &opt_anon));

        // The wildcard is symmetric with the `None`/bare-`Optional` `Unknown`
        // wildcard it mirrors.
        let opt_unknown = Ty::Optional(Box::new(Ty::Unknown));
        assert!(assignable(&opt_anon, &opt_unknown));
        assert!(assignable(&opt_unknown, &opt_named));

        // `Type[fn..]` gets the same treatment (the other invariant arm), faithful
        // to the old `Type[Unknown]` modeling of a function type value.
        let ty_anon = Ty::TypeVal(Box::new(anon));
        let ty_named = Ty::TypeVal(Box::new(named));
        assert!(assignable(&ty_anon, &ty_named) && assignable(&ty_named, &ty_anon));
    }

    #[test]
    fn fn_sigs_compatible_is_exact_over_types_and_name_insensitive() {
        let Ty::Func(a) = fn_ty(vec![Ty::Int64, Ty::Str], Ty::Bool) else {
            unreachable!()
        };
        // Identical shape, different parameter NAMES → compatible (names and
        // defaults are not part of a callable's shape; this is what keeps a
        // named function value assignable to an anonymous `fn(..)->..`).
        let Ty::Func(named) = named_fn_ty(vec![("x", Ty::Int64), ("s", Ty::Str)], Ty::Bool) else {
            unreachable!()
        };
        assert!(fn_sigs_compatible(&a, &named));

        // Arity, a parameter type, or the return type differing → incompatible.
        let Ty::Func(arity) = fn_ty(vec![Ty::Int64], Ty::Bool) else {
            unreachable!()
        };
        let Ty::Func(ptype) = fn_ty(vec![Ty::Int32, Ty::Str], Ty::Bool) else {
            unreachable!()
        };
        let Ty::Func(rtype) = fn_ty(vec![Ty::Int64, Ty::Str], Ty::Int64) else {
            unreachable!()
        };
        assert!(!fn_sigs_compatible(&a, &arity), "arity differs");
        assert!(
            !fn_sigs_compatible(&a, &ptype),
            "a parameter type differs — exact, so int32 != int64 even though \
             int32 is *assignable* to int64"
        );
        assert!(!fn_sigs_compatible(&a, &rtype), "return type differs");
    }

    #[test]
    fn cfn_is_strictly_disjoint_from_a_fn_value() {
        // FFI-6 (#546) hard requirement: a C function pointer `cfn` and a Zap fn
        // VALUE `Ty::Func` never convert in EITHER direction, and the permissive
        // `Ty::Func` wildcard in `assignable` must NOT leak a `cfn` through. A
        // `cfn` is assignable only to a structurally identical `cfn`.
        let sig = |ps: Vec<Ty>, r: Ty| FnSig {
            params: ps
                .into_iter()
                .map(|t| ParamInfo {
                    name: String::new(),
                    ty: t,
                    has_default: false,
                    variadic: false,
                    kwargs: false,
                    keyword_only: false,
                    positional_only: false,
                })
                .collect(),
            ret: r,
        };
        let cfn = Ty::CFn(Box::new(sig(
            vec![Ty::Int32, Ty::CPtr(Box::new(Ty::CVoid))],
            Ty::Int32,
        )));
        let func = Ty::Func(Box::new(sig(
            vec![Ty::Int32, Ty::CPtr(Box::new(Ty::CVoid))],
            Ty::Int32,
        )));
        // Neither direction: this is the lock the FFI-6 sign-off demands. Without
        // the explicit guard the `Ty::Func` wildcard would make BOTH `true`.
        assert!(!assignable(&cfn, &func), "cfn must NOT widen to a fn value");
        assert!(
            !assignable(&func, &cfn),
            "a fn value must NOT widen to a cfn"
        );
        // A `cfn` is assignable to a structurally identical `cfn` (the `from == to`
        // fast path), and not to a differently-shaped one.
        let cfn2 = Ty::CFn(Box::new(sig(
            vec![Ty::Int32, Ty::CPtr(Box::new(Ty::CVoid))],
            Ty::Int32,
        )));
        let cfn_other = Ty::CFn(Box::new(sig(vec![Ty::Int64], Ty::Int32)));
        assert!(
            assignable(&cfn, &cfn2),
            "identical cfn signatures are assignable"
        );
        assert!(
            !assignable(&cfn, &cfn_other),
            "a differing cfn signature is not"
        );
        // A `cfn` is also not assignable to/from an unrelated scalar / pointer.
        assert!(!assignable(&cfn, &Ty::CPtr(Box::new(Ty::CVoid))));
        assert!(!assignable(&Ty::Int32, &cfn));
    }

    #[test]
    fn optional_invariance_still_rejects_a_differing_concrete_payload() {
        // The function-value wildcard must NOT relax `Optional` invariance for
        // ordinary payloads: `Optional[int32]` still does not fit
        // `Optional[int64]` (#1452 reject-on-mismatch), and a non-`Optional`
        // never masquerades as one.
        let a = Ty::Optional(Box::new(Ty::Int32));
        let b = Ty::Optional(Box::new(Ty::Int64));
        assert!(!assignable(&a, &b) && !assignable(&b, &a));
        assert!(!assignable(
            &Ty::TypeVal(Box::new(Ty::Int32)),
            &Ty::TypeVal(Box::new(Ty::Int64))
        ));
    }

    #[test]
    fn unsigned_classification() {
        for t in [Ty::Uint8, Ty::Uint16, Ty::Uint32, Ty::Uint64, Ty::Usize] {
            assert!(t.is_unsigned(), "{t:?} should be unsigned");
            assert!(t.is_int(), "{t:?} should be an int");
            assert!(t.is_numeric(), "{t:?} should be numeric");
            assert!(!t.is_signed_int(), "{t:?} is not a signed int");
        }
        assert!(Ty::Int64.is_signed_int() && !Ty::Int64.is_unsigned());
        // An untyped literal is sign-agnostic, not unsigned.
        assert!(!Ty::UntypedInt.is_unsigned());
    }

    #[test]
    fn unsigned_assignability() {
        // Widening up the fixed-width unsigned tower is implicit.
        assert!(assignable(&Ty::Uint8, &Ty::Uint16));
        assert!(assignable(&Ty::Uint8, &Ty::Uint64));
        assert!(assignable(&Ty::Uint32, &Ty::Uint64));
        // Narrowing and sign crossings are not.
        assert!(!assignable(&Ty::Uint64, &Ty::Uint8));
        assert!(!assignable(&Ty::Int64, &Ty::Uint64));
        assert!(!assignable(&Ty::Uint64, &Ty::Int64));
        assert!(!assignable(&Ty::Int32, &Ty::Uint32));
        // `usize` is isolated from implicit conversion in both directions.
        assert!(!assignable(&Ty::Uint64, &Ty::Usize));
        assert!(!assignable(&Ty::Usize, &Ty::Uint64));
        assert!(!assignable(&Ty::Uint8, &Ty::Usize));
        // An untyped literal still fits any unsigned type.
        assert!(assignable(&Ty::UntypedInt, &Ty::Uint8));
        assert!(assignable(&Ty::UntypedInt, &Ty::Usize));
    }

    #[test]
    fn reflect_primitive_name_classification() {
        // Scalars / string value types are primitives; untyped literals report
        // their concrete default.
        assert_eq!(primitive_name(&Ty::Int64), Some("int64"));
        assert_eq!(primitive_name(&Ty::UntypedInt), Some("int64"));
        assert_eq!(primitive_name(&Ty::UntypedFloat), Some("float64"));
        assert_eq!(primitive_name(&Ty::Char), Some("char"));
        assert_eq!(primitive_name(&Ty::Bigint), Some("bigint"));
        assert_eq!(primitive_name(&Ty::Bytes), Some("bytes"));
        // Collections, user types, and un-inferable types are not primitives.
        assert_eq!(primitive_name(&Ty::List(Box::new(Ty::Int64))), None);
        assert_eq!(primitive_name(&Ty::Named("Point".into(), vec![])), None);
        assert_eq!(primitive_name(&Ty::Unknown), None);
        assert_eq!(primitive_name(&Ty::Unit), None);
    }

    #[test]
    fn reflect_typeinfo_accessors_per_shape() {
        let s = TypeInfo {
            shape: TypeShape::Struct {
                name: "Point".into(),
                fields: vec![FieldInfo {
                    name: "x".into(),
                    ty: Ty::Int64,
                    decl_ty: Type::Named {
                        name: "int64".into(),
                        args: vec![],
                        span: Span::default(),
                    },
                    index: 0,
                    attrs: vec![],
                    span: Span::default(),
                }],
            },
        };
        assert_eq!(s.kind(), TypeKind::Struct);
        assert_eq!(s.name(), Some("Point"));
        assert_eq!(s.fields().len(), 1);
        assert!(s.variants().is_empty());

        let list = TypeInfo {
            shape: TypeShape::List { elem: Ty::Str },
        };
        assert_eq!(list.kind(), TypeKind::List);
        assert_eq!(list.name(), None, "a container is structural");
        assert!(list.fields().is_empty());

        let prim = TypeInfo {
            shape: TypeShape::Primitive {
                name: "bool".into(),
            },
        };
        assert_eq!(prim.kind(), TypeKind::Primitive);
        assert_eq!(prim.name(), Some("bool"));
    }

    #[test]
    fn reflect_error_message_is_the_exact_phrase() {
        let e = ReflectError::unsupported("set[int64]", Span::new(3, 9));
        assert_eq!(e.message, "`set[int64]` is not available for introspection");
        assert_eq!(e.span, Span::new(3, 9));
    }

    #[test]
    fn num_join_is_width_stable() {
        // #1654 / ADR `decisions/lang/1654-fixed-width-integer-semantics.md`:
        // fixed-width integer arithmetic is width-stable and wraps at the
        // operand width, superseding the promote-to-64 clause of D-0019 / #552.

        // Rule 1: same-width typed operands stay that width (no promote-to-64).
        assert_eq!(num_join(&Ty::Uint8, &Ty::Uint8), Ty::Uint8);
        assert_eq!(num_join(&Ty::Uint16, &Ty::Uint16), Ty::Uint16);
        assert_eq!(num_join(&Ty::Uint32, &Ty::Uint32), Ty::Uint32);
        assert_eq!(num_join(&Ty::Uint64, &Ty::Uint64), Ty::Uint64);
        assert_eq!(num_join(&Ty::Int32, &Ty::Int32), Ty::Int32);
        assert_eq!(num_join(&Ty::Int64, &Ty::Int64), Ty::Int64);
        assert_eq!(num_join(&Ty::Usize, &Ty::Usize), Ty::Usize);

        // Rule 2: mixed-width typed operands widen to the larger operand.
        assert_eq!(num_join(&Ty::Uint8, &Ty::Uint16), Ty::Uint16);
        assert_eq!(num_join(&Ty::Uint16, &Ty::Uint8), Ty::Uint16);
        assert_eq!(num_join(&Ty::Uint8, &Ty::Uint32), Ty::Uint32);
        assert_eq!(num_join(&Ty::Uint16, &Ty::Uint64), Ty::Uint64);
        assert_eq!(num_join(&Ty::Uint32, &Ty::Uint64), Ty::Uint64);
        assert_eq!(num_join(&Ty::Int32, &Ty::Int64), Ty::Int64);
        assert_eq!(num_join(&Ty::Int64, &Ty::Int32), Ty::Int64);
        // `usize` widens the narrow unsigned types just like `uint64` does, and
        // the equal-width `usize`/`uint64` pair resolves to the concrete width.
        assert_eq!(num_join(&Ty::Uint8, &Ty::Usize), Ty::Usize);
        assert_eq!(num_join(&Ty::Usize, &Ty::Uint64), Ty::Uint64);
        assert_eq!(num_join(&Ty::Uint64, &Ty::Usize), Ty::Uint64);

        // Rule 3: an untyped literal adopts the concrete operand's type instead
        // of defaulting to `int64`/`uint64` (order-independent).
        assert_eq!(num_join(&Ty::Uint8, &Ty::UntypedInt), Ty::Uint8);
        assert_eq!(num_join(&Ty::UntypedInt, &Ty::Uint8), Ty::Uint8);
        assert_eq!(num_join(&Ty::Uint32, &Ty::UntypedInt), Ty::Uint32);
        assert_eq!(num_join(&Ty::Int32, &Ty::UntypedInt), Ty::Int32);
        assert_eq!(num_join(&Ty::UntypedInt, &Ty::Int32), Ty::Int32);
        assert_eq!(num_join(&Ty::Uint64, &Ty::UntypedInt), Ty::Uint64);
        assert_eq!(num_join(&Ty::UntypedInt, &Ty::Usize), Ty::Usize);
        assert_eq!(num_join(&Ty::Int64, &Ty::UntypedInt), Ty::Int64);

        // Rule 4: no typed context → the `int64` default (unchanged).
        assert_eq!(num_join(&Ty::UntypedInt, &Ty::UntypedInt), Ty::Int64);

        // The non-integer families still win and are unaffected by rules 1–4.
        assert_eq!(num_join(&Ty::Uint8, &Ty::Float64), Ty::Float64);
        assert_eq!(num_join(&Ty::Int32, &Ty::Float32), Ty::Float64);
        assert_eq!(num_join(&Ty::UntypedInt, &Ty::UntypedFloat), Ty::Float64);
        assert_eq!(num_join(&Ty::Int64, &Ty::Complex), Ty::Complex);
        assert_eq!(num_join(&Ty::Int32, &Ty::Bigint), Ty::Bigint);
        assert_eq!(num_join(&Ty::UntypedInt, &Ty::Bigint), Ty::Bigint);
    }

    #[test]
    fn int8_int16_are_first_class_signed_scalars() {
        // #1654: the narrow signed scalars classify exactly like `int32` —
        // numeric, integer, signed; not unsigned.
        for t in [Ty::Int8, Ty::Int16] {
            assert!(t.is_numeric(), "{t:?} should be numeric");
            assert!(t.is_int(), "{t:?} should be an int");
            assert!(t.is_signed_int(), "{t:?} should be a signed int");
            assert!(!t.is_unsigned(), "{t:?} is not unsigned");
            // The signed family is excluded from `uint_width`, included in the
            // universal `int_width`.
            assert_eq!(t.uint_width(), None, "{t:?} is not an unsigned width");
        }
        assert_eq!(Ty::Int8.int_width(), Some(8));
        assert_eq!(Ty::Int16.int_width(), Some(16));
        // Display + reflection spellings.
        assert_eq!(Ty::Int8.display(), "int8");
        assert_eq!(Ty::Int16.display(), "int16");
        assert_eq!(primitive_name(&Ty::Int8), Some("int8"));
        assert_eq!(primitive_name(&Ty::Int16), Some("int16"));
    }

    #[test]
    fn int8_int16_type_values_and_ast_bridge() {
        // Every spelling denotes the same canonical type value (#1527).
        assert_eq!(primitive_type_value_ty("int8"), Some(Ty::Int8));
        assert_eq!(primitive_type_value_ty("i8"), Some(Ty::Int8));
        assert_eq!(primitive_type_value_ty("int16"), Some(Ty::Int16));
        assert_eq!(primitive_type_value_ty("i16"), Some(Ty::Int16));
        // New stable type-ids, appended without renumbering the shipped ones.
        assert_eq!(type_value_id(&Ty::Int16), Some(16));
        assert_eq!(type_value_id(&Ty::Int8), Some(17));
        assert_eq!(type_value_id(&Ty::Int64), Some(1), "shipped ids unchanged");
        // The AST bridge mangles to the canonical source spelling.
        assert_eq!(
            Ty::Int8.to_ast_type().and_then(|t| match t {
                Type::Named { name, .. } => Some(name),
                _ => None,
            }),
            Some("int8".to_string())
        );
        assert_eq!(
            Ty::Int16.to_ast_type().and_then(|t| match t {
                Type::Named { name, .. } => Some(name),
                _ => None,
            }),
            Some("int16".to_string())
        );
    }

    #[test]
    fn int8_int16_assignability_signed_tower() {
        // Implicit widening runs up the whole signed tower (sign-extend,
        // value-preserving) — int8 → int16 → int32 → int64.
        assert!(assignable(&Ty::Int8, &Ty::Int16));
        assert!(assignable(&Ty::Int8, &Ty::Int32));
        assert!(assignable(&Ty::Int8, &Ty::Int64));
        assert!(assignable(&Ty::Int16, &Ty::Int32));
        assert!(assignable(&Ty::Int16, &Ty::Int64));
        // Narrowing is NOT implicit (requires an explicit `intN(...)` cast).
        assert!(!assignable(&Ty::Int16, &Ty::Int8));
        assert!(!assignable(&Ty::Int64, &Ty::Int8));
        assert!(!assignable(&Ty::Int32, &Ty::Int16));
        // Into the wider numeric families, like int32/int64.
        assert!(assignable(&Ty::Int8, &Ty::Float64));
        assert!(assignable(&Ty::Int16, &Ty::Float32));
        assert!(assignable(&Ty::Int8, &Ty::Bigint));
        assert!(assignable(&Ty::Int16, &Ty::Complex));
        // An untyped literal still fits either narrow signed type.
        assert!(assignable(&Ty::UntypedInt, &Ty::Int8));
        assert!(assignable(&Ty::UntypedInt, &Ty::Int16));
        // No implicit signed<->unsigned crossing (ZAP4015 territory).
        assert!(!assignable(&Ty::Int8, &Ty::Uint8));
        assert!(!assignable(&Ty::Uint8, &Ty::Int8));
        assert!(!assignable(&Ty::Uint8, &Ty::Int16));
    }

    #[test]
    fn int8_int16_num_join_is_width_stable() {
        // Rule 1: same-width stays that width.
        assert_eq!(num_join(&Ty::Int8, &Ty::Int8), Ty::Int8);
        assert_eq!(num_join(&Ty::Int16, &Ty::Int16), Ty::Int16);
        // Rule 2: mixed-width widens to the larger operand.
        assert_eq!(num_join(&Ty::Int8, &Ty::Int16), Ty::Int16);
        assert_eq!(num_join(&Ty::Int16, &Ty::Int8), Ty::Int16);
        assert_eq!(num_join(&Ty::Int8, &Ty::Int32), Ty::Int32);
        assert_eq!(num_join(&Ty::Int16, &Ty::Int64), Ty::Int64);
        assert_eq!(num_join(&Ty::Int8, &Ty::Int64), Ty::Int64);
        // Rule 3: an untyped literal adopts the narrow concrete type.
        assert_eq!(num_join(&Ty::Int8, &Ty::UntypedInt), Ty::Int8);
        assert_eq!(num_join(&Ty::UntypedInt, &Ty::Int8), Ty::Int8);
        assert_eq!(num_join(&Ty::Int16, &Ty::UntypedInt), Ty::Int16);
        // The non-integer families still win.
        assert_eq!(num_join(&Ty::Int8, &Ty::Float64), Ty::Float64);
        assert_eq!(num_join(&Ty::Int16, &Ty::Bigint), Ty::Bigint);
        assert_eq!(num_join(&Ty::Int8, &Ty::Complex), Ty::Complex);
    }

    #[test]
    fn int_width_covers_the_whole_fixed_width_family() {
        // The width-stable join keys off `int_width`, which (unlike
        // `uint_width`) must report the signed family too (#1654).
        assert_eq!(Ty::Int32.int_width(), Some(32));
        assert_eq!(Ty::Int64.int_width(), Some(64));
        assert_eq!(Ty::Uint8.int_width(), Some(8));
        assert_eq!(Ty::Uint16.int_width(), Some(16));
        assert_eq!(Ty::Uint32.int_width(), Some(32));
        assert_eq!(Ty::Uint64.int_width(), Some(64));
        assert_eq!(Ty::Usize.int_width(), Some(64));
        // Not a fixed-width machine integer.
        assert_eq!(Ty::Bigint.int_width(), None);
        assert_eq!(Ty::UntypedInt.int_width(), None);
        assert_eq!(Ty::Float64.int_width(), None);
    }
}
