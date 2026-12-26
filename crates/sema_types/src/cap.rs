//! The capability table (Discussion #2637, epic #2645, CAP-1 #2641).
//!
//! One table answers "does operation X accept an operand of this shape, and how
//! is it lowered?" for both stages. Sema calls it on the source type
//! ([`sema_shape`]); lowering calls it **again** on its own concrete ZIR type
//! (`FnLower::cap_shape` in `zapc_ir`). Nothing is recorded in the `TypeMap`:
//! a generic body has no sema-time answer, and span keying collides between
//! prelude and user code (#2234). In debug builds lowering asserts that its
//! shape agrees with sema's whenever sema's cell was decided (not
//! [`Cap::Defer`]), so any future drift between the stages fails the
//! sema→lowering gate (#2621) at the exact site.
//!
//! The table is keyed by [`Shape`], a flat vocabulary both type models reach.
//! Payload types (element type, Optional payload) are not part of the key;
//! element-probe rules (`x in set[T]` needs a `T`-convertible probe) stay with
//! the caller. Whether a nominal type defines a dunder is a per-stage callback
//! (sema reads its struct/enum method tables, lowering its signature table),
//! passed in as a `bool`.
//!
//! Scope (decision 1 of #2637): type-shape rules only. Assignability, overload
//! selection, narrowing and inference stay in code. CAP-1 covers `len` and
//! `in` / `not in`; index (#2642), slice (#2643) and iteration / element
//! support (#2644) add their own rows.

use zapc_diag::ErrorCode;

/// The operand-shape vocabulary shared by sema and lowering.
///
/// Every source type maps to exactly one shape ([`sema_shape`]), and every ZIR
/// type plus lowering's struct context maps to one too. A shape names what an
/// operation can see without the payload: `list[int64]` and `list[str]` are
/// both [`Shape::List`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Shape {
    /// `str` (ZIR `Ptr`).
    Str,
    /// `bytes`.
    Bytes,
    /// `bytearray`.
    ByteArray,
    /// A borrowed `strview` (#1082).
    StrView,
    /// A borrowed `bytesview` (#337).
    BytesView,
    /// `list[T]`.
    List,
    /// A variadic `tuple[T, ...]` (#1461): a frozen list buffer.
    VarTuple,
    /// A fixed tuple `(A, B, ...)`.
    Tuple,
    /// `dict[K, V]`.
    Dict,
    /// `set[T]`.
    Set,
    /// `oset[T]` (#983).
    OSet,
    /// `heap[T]`.
    Heap,
    /// `deque[T]`.
    Deque,
    /// A numeric `array[dtype]`.
    Array,
    /// `range(...)`.
    Range,
    /// `Optional[T]`: never a container itself; unwrap first.
    Optional,
    /// A user struct or a data (tier-3) enum: capability decided by its dunders.
    Struct,
    /// An exception value (#2070): stands for its message in text operations.
    Exception,
    /// An interface value (D-0016).
    Iface,
    /// A scalar: every integer / float / `bool` / `char` / `bigint` /
    /// `complex` / `None`, and a tier-1 enum (an unboxed integer, #2190).
    Scalar,
    /// A function value.
    Fn,
    /// A channel.
    Chan,
    /// An opaque runtime handle (socket, TLS, IO, native, crypto, sync).
    Handle,
    /// Not decidable from the shape: `py`, `Any`, an unresolved generic type
    /// variable, or an earlier error (`Unknown`). Decided after specialization.
    Dynamic,
    /// Anything else (C pointers, type values, context variables, …).
    Other,
}

impl Shape {
    /// Every shape, in declaration order. The generated test grid iterates it.
    pub const ALL: [Shape; 25] = [
        Shape::Str,
        Shape::Bytes,
        Shape::ByteArray,
        Shape::StrView,
        Shape::BytesView,
        Shape::List,
        Shape::VarTuple,
        Shape::Tuple,
        Shape::Dict,
        Shape::Set,
        Shape::OSet,
        Shape::Heap,
        Shape::Deque,
        Shape::Array,
        Shape::Range,
        Shape::Optional,
        Shape::Struct,
        Shape::Exception,
        Shape::Iface,
        Shape::Scalar,
        Shape::Fn,
        Shape::Chan,
        Shape::Handle,
        Shape::Dynamic,
        Shape::Other,
    ];

    /// The class the debug agreement assertion compares (#2641). Lowering's
    /// sema-side view of a nominal name cannot tell an exception or an
    /// interface from a struct without the checker's tables, so those three
    /// compare as one class; every other shape compares exactly.
    pub fn agreement_class(self) -> Shape {
        match self {
            Shape::Exception | Shape::Iface => Shape::Struct,
            s => s,
        }
    }
}

/// A rejection cell: the diagnostic code and its message template. `{ty}` in
/// the template is replaced with the operand's **source-level** type name
/// (`Ty::display()`), never a mangled ZIR name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reject {
    pub code: ErrorCode,
    pub template: &'static str,
}

impl Reject {
    /// The message for an operand whose source type renders as `ty`.
    pub fn render(&self, ty: &str) -> String {
        self.template.replace("{ty}", ty)
    }
}

/// One cell of the table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cap<S> {
    /// Supported, lowered with strategy `S`.
    Lower(S),
    /// Rejected with a located, source-named diagnostic.
    Reject(Reject),
    /// Not decidable from the shape alone (an interface, `py`, an erased type
    /// variable). Sema accepts; lowering re-runs the cell on the concrete type
    /// and reports a located error if that is a rejection.
    Defer,
}

impl<S> Cap<S> {
    /// Whether this cell is a decision (not [`Cap::Defer`]). The agreement
    /// assertion only runs on decided cells.
    pub fn is_decided(&self) -> bool {
        !matches!(self, Cap::Defer)
    }
}

// --- len ------------------------------------------------------------------

/// `len()` takes exactly one argument (#2622).
pub const LEN_ARITY: usize = 1;

/// How lowering computes `len(x)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LenStrategy {
    /// One runtime call `func(x) -> int64`. `throws` marks a call that can
    /// raise (it must be a `throwing_call`, e.g. `zap_range_len`'s
    /// OverflowError), which only the LLVM legs would otherwise catch.
    Runtime { func: &'static str, throws: bool },
    /// A fixed tuple's static arity (#2172).
    TupleArity,
    /// A `strview`'s codepoint count over the borrowed range (#1082).
    StrViewCodepoints,
    /// A `bytesview`'s length field (#337).
    ViewLenField,
    /// `x.__len__()` (D-0047).
    Dunder,
    /// The length of an exception's message (#2070).
    ExcMessage,
}

const LEN_OPTIONAL: Reject = Reject {
    code: ErrorCode::ZAP4102,
    template: "len() of a possibly-None value of type {ty}: unwrap it first \
               (`match`, `.unwrap()`, or narrow with `if x is not None:`)",
};

const LEN_NO_DUNDER: Reject = Reject {
    code: ErrorCode::ZAP4071,
    template: "type '{ty}' has no len(): it must define '__len__' (D-0047)",
};

const LEN_UNSIZED: Reject = Reject {
    code: ErrorCode::ZAP4024,
    template: "{ty} has no len()",
};

/// The `len` row. `has_len_dunder` is the stage's answer to "does this nominal
/// type define `__len__`?" (only read for [`Shape::Struct`]).
pub fn len_cap(shape: Shape, has_len_dunder: bool) -> Cap<LenStrategy> {
    use LenStrategy::*;
    let rt = |func| {
        Cap::Lower(Runtime {
            func,
            throws: false,
        })
    };
    match shape {
        // A variadic `tuple[T]` (#1461) is a frozen list buffer.
        Shape::List | Shape::VarTuple => rt("zap_list_len"),
        Shape::Dict => rt("zap_dict_len"),
        Shape::Set => rt("zap_set_len"),
        Shape::Heap => rt("zap_heap_len"),
        Shape::Deque => rt("zap_deque_len"),
        Shape::OSet => rt("zap_oset_len"),
        Shape::Array => rt("zap_array_len"),
        // `len(str)` is the codepoint count (D-0025), `len(bytes)` the byte
        // count (I#337), `len(bytearray)` the byte count (#1385).
        Shape::Str => rt("zap_str_len_cp"),
        Shape::Bytes => rt("zap_str_len"),
        Shape::ByteArray => rt("zap_bytearray_len"),
        // A range longer than int64 raises OverflowError.
        Shape::Range => Cap::Lower(Runtime {
            func: "zap_range_len",
            throws: true,
        }),
        Shape::Tuple => Cap::Lower(TupleArity),
        Shape::StrView => Cap::Lower(StrViewCodepoints),
        Shape::BytesView => Cap::Lower(ViewLenField),
        Shape::Exception => Cap::Lower(ExcMessage),
        Shape::Struct if has_len_dunder => Cap::Lower(Dunder),
        Shape::Struct => Cap::Reject(LEN_NO_DUNDER),
        Shape::Optional => Cap::Reject(LEN_OPTIONAL),
        Shape::Scalar | Shape::Fn | Shape::Chan | Shape::Handle | Shape::Other => {
            Cap::Reject(LEN_UNSIZED)
        }
        // An interface value needs its method set; a dynamic value its
        // specialization.
        Shape::Iface | Shape::Dynamic => Cap::Defer,
    }
}

// --- in / not in ----------------------------------------------------------

/// How lowering computes `x in c` (dispatched on the container `c`, the right
/// operand). `not in` reuses the same strategy and negates the result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContainsStrategy {
    /// Substring search `zap_str_contains` (#284). A `char` probe is first
    /// normalized to its one-codepoint `str` (#2541).
    Substring,
    /// Substring search over a borrowed view, `zap_strview_contains` (#2641).
    ViewSubstring,
    /// `bytes`: a byte-value scan for an integer probe, `zap_str_contains`
    /// for a `bytes` subsequence probe (#1355).
    BytesProbe,
    /// `bytearray`: a byte-value scan for an integer probe (#2641).
    ByteArrayScan,
    /// `range`: `zap_range_contains` for an integer probe, otherwise an
    /// equality scan (#2641).
    RangeProbe,
    /// A linear `==` scan of a list (#399).
    ListScan,
    /// A linear `==` scan of a variadic tuple's frozen buffer (#2629).
    VarTupleScan,
    /// Snapshot the deque into a list, then [`ContainsStrategy::ListScan`].
    DequeSnapshot,
    /// Key membership `zap_dict_contains_*` (#299).
    DictKey,
    /// Member probe `zap_set_contains_*`.
    SetMember,
    /// Member probe `zap_oset_contains_*` (#983).
    OSetMember,
    /// Heap probe (linear over the heap array).
    HeapProbe,
    /// A fixed tuple: the disjunction of per-field `==` (#2172).
    TupleFields,
    /// `c.__contains__(x)` (D-0047).
    Dunder,
    /// No `__contains__`: iterate `c` and compare each element (D-0048).
    IterateCompare,
    /// An exception container stands for its message (#2070).
    ExcMessage,
}

const IN_OPTIONAL: Reject = Reject {
    code: ErrorCode::ZAP4102,
    template: "'in' on a possibly-None value of type {ty}: unwrap it first \
               (`match`, `.unwrap()`, or narrow with `if x is not None:`)",
};

const IN_STRUCT: Reject = Reject {
    code: ErrorCode::ZAP4072,
    template: "type '{ty}' does not support operator 'in': define '__contains__' \
               or make it iterable ('__iter__', D-0048)",
};

const IN_NOT_CONTAINER: Reject = Reject {
    code: ErrorCode::ZAP4072,
    template: "argument of type {ty} is not a container: 'in' needs a str, bytes, \
               bytearray, list, tuple, dict, set, oset, heap, deque, range, or a type \
               defining '__contains__' / '__iter__'",
};

const IN_ARRAY: Reject = Reject {
    code: ErrorCode::ZAP4072,
    template: "'in' on {ty} is not supported yet: compare element-wise and \
               reduce (`any(x == v for v in a)`) (#2627)",
};

/// The `in` row. `has_contains_dunder` / `iterable` are the stage's answers for
/// a nominal type (only read for [`Shape::Struct`]): does it define
/// `__contains__`, and is it iterable (D-0048)?
pub fn contains_cap(
    shape: Shape,
    has_contains_dunder: bool,
    iterable: bool,
) -> Cap<ContainsStrategy> {
    use ContainsStrategy::*;
    match shape {
        Shape::Str => Cap::Lower(Substring),
        Shape::StrView | Shape::BytesView => Cap::Lower(ViewSubstring),
        Shape::Bytes => Cap::Lower(BytesProbe),
        Shape::ByteArray => Cap::Lower(ByteArrayScan),
        Shape::Range => Cap::Lower(RangeProbe),
        Shape::List => Cap::Lower(ListScan),
        Shape::VarTuple => Cap::Lower(VarTupleScan),
        Shape::Deque => Cap::Lower(DequeSnapshot),
        Shape::Dict => Cap::Lower(DictKey),
        Shape::Set => Cap::Lower(SetMember),
        Shape::OSet => Cap::Lower(OSetMember),
        Shape::Heap => Cap::Lower(HeapProbe),
        Shape::Tuple => Cap::Lower(TupleFields),
        Shape::Exception => Cap::Lower(ExcMessage),
        Shape::Struct if has_contains_dunder => Cap::Lower(Dunder),
        Shape::Struct if iterable => Cap::Lower(IterateCompare),
        Shape::Struct => Cap::Reject(IN_STRUCT),
        Shape::Optional => Cap::Reject(IN_OPTIONAL),
        Shape::Array => Cap::Reject(IN_ARRAY),
        Shape::Scalar | Shape::Fn | Shape::Chan | Shape::Handle | Shape::Other => {
            Cap::Reject(IN_NOT_CONTAINER)
        }
        Shape::Iface | Shape::Dynamic => Cap::Defer,
    }
}

// --- sema-side shape ------------------------------------------------------

/// The sema-side shape of a source type. `classify_named` decides a nominal
/// `Ty::Named` (struct, data enum, tier-1 enum, exception, interface, or type
/// variable) with the checker's tables.
///
/// The match is exhaustive on purpose: a new `Ty` variant must pick a shape.
pub fn sema_shape(ty: &crate::Ty, classify_named: impl Fn(&str) -> Shape) -> Shape {
    use crate::Ty as T;
    match ty {
        T::Str => Shape::Str,
        T::Bytes => Shape::Bytes,
        T::ByteArray => Shape::ByteArray,
        T::StrView => Shape::StrView,
        T::BytesView => Shape::BytesView,
        T::List(_) => Shape::List,
        T::VarTuple(_) => Shape::VarTuple,
        T::Tuple(_) => Shape::Tuple,
        T::Dict(..) => Shape::Dict,
        T::Set(_) => Shape::Set,
        T::OSet(_) => Shape::OSet,
        T::Heap(_) => Shape::Heap,
        T::Deque(_) => Shape::Deque,
        T::Array(..) => Shape::Array,
        T::Range => Shape::Range,
        T::Optional(_) => Shape::Optional,
        T::Named(n, _) => classify_named(n),
        T::Iface(..) => Shape::Iface,
        T::Int64
        | T::Int32
        | T::Int16
        | T::Int8
        | T::Uint8
        | T::Uint16
        | T::Uint32
        | T::Uint64
        | T::Usize
        | T::Float64
        | T::Float32
        | T::Bool
        | T::Char
        | T::Bigint
        | T::Complex
        | T::UntypedInt
        | T::UntypedFloat
        | T::Unit => Shape::Scalar,
        T::Func(_) | T::CFn(_) => Shape::Fn,
        T::Chan(_) => Shape::Chan,
        T::NetHandle(_)
        | T::TlsHandle(_)
        | T::IoHandle(_)
        | T::NativeHandle(_)
        | T::CryptoCtx(_) => Shape::Handle,
        T::Unknown | T::Py | T::Any => Shape::Dynamic,
        T::AtomicArray(_)
        | T::ContextVar(_)
        | T::CtxToken
        | T::TypeVal(_)
        | T::TypeHandle
        | T::CPtr(_)
        | T::CStr
        | T::CVoid
        | T::Match => Shape::Other,
    }
}

#[cfg(test)]
mod tests;
