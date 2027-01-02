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
//! selection, narrowing and inference stay in code. CAP-1 (#2641) covers
//! `len` and `in` / `not in`; CAP-2 (#2642) subscript load, store and `del`,
//! keyed by (container shape, [`IndexShape`]); CAP-3 (#2643) slice load and
//! store, keyed by (container shape, [`SliceForm`], bound [`IndexShape`]);
//! CAP-4 (#2644) iteration ([`iter_cap`]) and collection element support,
//! keyed by ([`ElemShape`], [`ElemPos`]) ([`elem_cap`], [`elem_bound_cap`]).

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

    /// The message for a cell whose template also carries the reason sema
    /// found (`{why}`, the element row's bound half, #2644).
    pub fn render_why(&self, ty: &str, why: &str) -> String {
        self.render(ty).replace("{why}", why)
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
    /// Substring search over a borrowed `strview`, `zap_strview_contains`
    /// (#2641).
    ViewSubstring,
    /// `bytesview`: a byte-value scan of the window for an integer probe,
    /// `zap_bytesview_has_byte` (#2677); `zap_strview_contains` for a `bytes`
    /// / `bytesview` subsequence probe. The `bytes` rule over a window.
    BytesViewProbe,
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
    /// A numeric `array` of any rank (#2667): NumPy's `(a == x).any()`, one
    /// `zap_array_contains` scan over every element for a real scalar probe.
    ArrayScan,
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
        Shape::StrView => Cap::Lower(ViewSubstring),
        Shape::BytesView => Cap::Lower(BytesViewProbe),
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
        Shape::Array => Cap::Lower(ArrayScan),
        Shape::Scalar | Shape::Fn | Shape::Chan | Shape::Handle | Shape::Other => {
            Cap::Reject(IN_NOT_CONTAINER)
        }
        Shape::Iface | Shape::Dynamic => Cap::Defer,
    }
}

/// The shape of the probe `x` in `x in c`, for the strategies whose probe
/// rule is part of the table ([`contains_probe_cap`]): the byte-like
/// containers and `array`. Every other strategy checks its probe in code
/// (assignability to an element or key type).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ProbeShape {
    /// A fixed-width integer or an untyped integer literal (not `bigint`).
    Int,
    /// `bool`: the integer 0 or 1.
    Bool,
    /// A float (`float64`, `float32`, an untyped float literal).
    Float,
    /// `bytes`, `bytearray` or `bytesview`.
    BytesLike,
    /// A numeric `array` of any rank.
    Array,
    /// Anything else: `str`, `char`, `complex`, `bigint`, a collection, ...
    Other,
    /// Not decidable from the shape (`py`, `Any`, a type variable, an earlier
    /// error). Never rejected here.
    Dynamic,
}

impl ProbeShape {
    /// Every probe shape, in declaration order. The generated grid iterates it.
    pub const ALL: [ProbeShape; 7] = [
        ProbeShape::Int,
        ProbeShape::Bool,
        ProbeShape::Float,
        ProbeShape::BytesLike,
        ProbeShape::Array,
        ProbeShape::Other,
        ProbeShape::Dynamic,
    ];
}

/// What a byte-like or array `in` does with an accepted probe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProbeUse {
    /// A byte-value scan (#1355, #2641, #2677). An integer outside 0..=255
    /// raises `ValueError: byte must be in range(0, 256)` before the scan,
    /// as CPython does (#2679); a `bool` or `uint8` is always in range.
    ByteValue,
    /// A subsequence search over the probe's bytes (#2700); the empty probe
    /// is always found.
    Subsequence,
    /// A real scalar compared with every array element by `==` after numeric
    /// promotion (#2667).
    ArrayScalar,
    /// Decided after specialization.
    Dynamic,
}

const PROBE_NOT_BYTE: &str = "requires an int or bool (a byte value) or bytes, bytearray \
                              or a bytesview (a subsequence) on the left";

/// Why the probe rule rejected, rendered by each stage with the container
/// and the probe's type name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProbeReject {
    /// A byte-like container probed with something that is neither a byte
    /// value nor bytes-like.
    NotByte,
    /// An array probed with a non-real scalar.
    NotReal,
    /// An array probed with an array: NumPy's element-wise `(a == b).any()`
    /// is not `in` here.
    ArrayProbe,
}

impl ProbeReject {
    /// The ZAP4021 message for container `kind` (`bytes`, `bytearray`,
    /// `bytesview`, `array`) and probe type `found`.
    pub fn render(self, kind: &str, found: &str) -> String {
        match self {
            ProbeReject::NotByte => format!("'in <{kind}>' {PROBE_NOT_BYTE}, found {found}"),
            ProbeReject::NotReal => format!(
                "'in <array>' requires a real number or bool on the left (`x in a` is \
                 `(a == x).any()`), found {found}"
            ),
            ProbeReject::ArrayProbe => format!(
                "'in <array>' does not take an array on the left (found {found}): compare \
                 element-wise (`a == b`) and reduce with `any(...)`"
            ),
        }
    }
}

/// The probe rule of the byte-like and array `in` strategies (#2667, #2679,
/// #2700). `None` for every other strategy: its probe is checked in code.
pub fn contains_probe_cap(
    strategy: ContainsStrategy,
    probe: ProbeShape,
) -> Option<Result<ProbeUse, ProbeReject>> {
    use ContainsStrategy as C;
    use ProbeShape as P;
    Some(match strategy {
        C::BytesProbe | C::ByteArrayScan | C::BytesViewProbe => match probe {
            P::Int | P::Bool => Ok(ProbeUse::ByteValue),
            P::BytesLike => Ok(ProbeUse::Subsequence),
            P::Dynamic => Ok(ProbeUse::Dynamic),
            P::Float | P::Array | P::Other => Err(ProbeReject::NotByte),
        },
        C::ArrayScan => match probe {
            P::Int | P::Bool | P::Float => Ok(ProbeUse::ArrayScalar),
            P::Array => Err(ProbeReject::ArrayProbe),
            P::Dynamic => Ok(ProbeUse::Dynamic),
            P::BytesLike | P::Other => Err(ProbeReject::NotReal),
        },
        _ => return None,
    })
}

/// The probe shape of a source type (#2667, #2700). `is_type_var` answers
/// whether a `Named` type is a type variable (decided after specialization).
pub fn sema_probe_shape(ty: &crate::Ty, is_type_var: impl Fn(&str) -> bool) -> ProbeShape {
    use crate::Ty as T;
    match ty {
        T::Int64
        | T::Int32
        | T::Int16
        | T::Int8
        | T::Uint8
        | T::Uint16
        | T::Uint32
        | T::Uint64
        | T::Usize
        | T::UntypedInt => ProbeShape::Int,
        T::Bool => ProbeShape::Bool,
        T::Float64 | T::Float32 | T::UntypedFloat => ProbeShape::Float,
        T::Bytes | T::ByteArray | T::BytesView => ProbeShape::BytesLike,
        T::Array(..) => ProbeShape::Array,
        T::Unknown | T::Py | T::Any => ProbeShape::Dynamic,
        T::Named(n, _) if is_type_var(n) => ProbeShape::Dynamic,
        _ => ProbeShape::Other,
    }
}

// --- fixed-tuple constants (#2672, #2699) ---------------------------------

/// The compile-time value of a fixed tuple's index `t[k]` or slice bound
/// `t[lo:hi:step]` (#2672, #2699). A tuple is heterogeneous, so the position
/// decides the result type; both stages call this one folder so they cannot
/// disagree. It folds, with Python's integer semantics:
///
/// - an integer literal (any radix, `_` separators) that fits `int64`;
/// - `True` / `False` (1 / 0);
/// - unary `-` / `+`;
/// - `+ - * // % **` over folded operands (floor division and modulo round
///   toward negative infinity; a zero divisor, a negative exponent or an
///   `int64` overflow does not fold);
/// - `len(name)` where `len_of(name)` is the arity of a fixed-tuple binding.
///
/// Everything else (a variable, a call, a shift, ...) is not a constant.
/// The comptime evaluator (#1250) runs after sema, so it is not consulted.
pub fn const_tuple_int(
    e: &zapc_syntax::ast::Expr,
    len_of: &dyn Fn(&str) -> Option<usize>,
) -> Option<i64> {
    use zapc_syntax::ast::{ArgSpread, BinOp, Expr, UnOp};
    match e {
        Expr::Int(s, _) => int_literal_value(s),
        Expr::Bool(b, _) => Some(i64::from(*b)),
        Expr::Unary {
            op: UnOp::Neg,
            expr,
            ..
        } => const_tuple_int(expr, len_of)?.checked_neg(),
        Expr::Unary {
            op: UnOp::Pos,
            expr,
            ..
        } => const_tuple_int(expr, len_of),
        Expr::Binary { op, lhs, rhs, .. } => {
            let a = const_tuple_int(lhs, len_of)?;
            let b = const_tuple_int(rhs, len_of)?;
            match op {
                BinOp::Add => a.checked_add(b),
                BinOp::Sub => a.checked_sub(b),
                BinOp::Mul => a.checked_mul(b),
                BinOp::FloorDiv => {
                    let q = a.checked_div(b)?;
                    if a % b != 0 && ((a < 0) != (b < 0)) {
                        q.checked_sub(1)
                    } else {
                        Some(q)
                    }
                }
                BinOp::Mod => {
                    let r = a.checked_rem(b)?;
                    if r != 0 && ((r < 0) != (b < 0)) {
                        r.checked_add(b)
                    } else {
                        Some(r)
                    }
                }
                BinOp::Pow => a.checked_pow(u32::try_from(b).ok()?),
                _ => None,
            }
        }
        Expr::Call { callee, args, .. } => match (&**callee, args.as_slice()) {
            (Expr::Name(f, _), [arg])
                if f == "len" && arg.name.is_none() && matches!(arg.spread, ArgSpread::None) =>
            {
                match &arg.value {
                    Expr::Name(n, _) => len_of(n).and_then(|n| i64::try_from(n).ok()),
                    _ => None,
                }
            }
            _ => None,
        },
        _ => None,
    }
}

/// The value of an integer literal's text (`0x`, `0o`, `0b` prefixes and `_`
/// separators), if it fits `int64`.
fn int_literal_value(s: &str) -> Option<i64> {
    let clean: String = s.chars().filter(|c| *c != '_').collect();
    let (digits, radix) = if let Some(h) = clean
        .strip_prefix("0x")
        .or_else(|| clean.strip_prefix("0X"))
    {
        (h, 16)
    } else if let Some(o) = clean
        .strip_prefix("0o")
        .or_else(|| clean.strip_prefix("0O"))
    {
        (o, 8)
    } else if let Some(b) = clean
        .strip_prefix("0b")
        .or_else(|| clean.strip_prefix("0B"))
    {
        (b, 2)
    } else {
        (clean.as_str(), 10)
    };
    i64::from_str_radix(digits, radix).ok()
}

/// The field a fixed tuple of `len` fields reads for the folded index `k`
/// (#2699): a negative index counts from the end, as in Python. `None` when
/// it is out of range (ZAP4050).
pub fn static_tuple_index(len: usize, k: i64) -> Option<usize> {
    let n = i64::try_from(len).ok()?;
    let i = if k < 0 { k.checked_add(n)? } else { k };
    (0..n).contains(&i).then_some(i as usize)
}

// --- subscript: load, store, del (CAP-2, #2642) ---------------------------

/// The shape of a subscript's index operand. The index type's *assignability*
/// to a dict key or a dunder parameter stays in code; the table only decides
/// whether a container that takes an integer position (or an array subscript)
/// can take this kind of index at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum IndexShape {
    /// An integer position: any fixed-width integer, an untyped integer
    /// literal, `bool`, or a tier-1 enum (an unboxed integer, #2190).
    Int,
    /// An array-typed index: a boolean mask or an integer gather (#510).
    Array,
    /// A multi-axis subscript `m[i, j]` / `m[:, 1]` (#500): the index is a
    /// tuple expression (or a bare slice spec).
    Axes,
    /// Any other single value: `str`, a float, `char`, `bigint`,
    /// `Optional[int64]`, a struct, …
    Other,
    /// Not decidable from the shape (`py`, `Any`, a type variable, an earlier
    /// error). Never rejected here; decided after specialization.
    Dynamic,
}

impl IndexShape {
    /// Every index shape, in declaration order. The generated grid iterates it.
    pub const ALL: [IndexShape; 5] = [
        IndexShape::Int,
        IndexShape::Array,
        IndexShape::Axes,
        IndexShape::Other,
        IndexShape::Dynamic,
    ];
}

/// What a subscript strategy does with its index operand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IndexPos {
    /// An integer position (`list` / `tuple[T, ...]` / `deque` / `str` /
    /// `bytes` / `bytearray` / `range`): negative counts from the end.
    Integer,
    /// A numeric array subscript (#500, #510): an integer, an array mask or
    /// gather, or a multi-axis tuple.
    ArrayAxes,
    /// A dict key: any type, checked against `K` by assignability in code.
    Key,
    /// A fixed tuple's compile-time-constant field index (D-0049), checked in
    /// code (ZAP4050 / ZAP4051).
    ConstField,
    /// A dunder argument (D-0047), checked against the parameter in code.
    Dunder,
}

/// How lowering reads `c[i]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IndexGetStrategy {
    /// `zap_list_get_<kind>` on a list or a variadic tuple's frozen buffer.
    ListElem,
    /// `zap_deque_get_<kind>` (#983).
    DequeElem,
    /// `zap_dict_index_<key>_<val>`: an absent key raises `KeyError` (#2174).
    DictKey,
    /// `zap_str_index`: the codepoint at a codepoint index, as a `char`.
    StrCodepoint,
    /// `zap_bytes_index`: the byte at a byte index, as an `int64` (I#337).
    BytesByte,
    /// `zap_strview_index`: the `char` at a codepoint index of a `strview`'s
    /// window, read in place (#2668).
    StrViewCodepoint,
    /// `zap_bytesview_index`: the byte at a byte index of a `bytesview`'s
    /// window, as an `int64`, read in place (#2668).
    BytesViewByte,
    /// `zap_bytearray_get` (#1385).
    ByteArrayByte,
    /// `zap_range_get`.
    RangeElem,
    /// A numeric array subscript: a scalar or a rank-reduced view (#500).
    ArrayIndex,
    /// A fixed tuple's field at a constant index (D-0049).
    TupleField,
    /// `c.__getitem__(i)` (D-0047). `JsonValue` probed with a `str` goes
    /// through the prelude adapter `__json_index_key`.
    Dunder,
}

impl IndexGetStrategy {
    /// What this strategy does with the index.
    pub fn index_pos(self) -> IndexPos {
        use IndexGetStrategy::*;
        match self {
            ListElem | DequeElem | StrCodepoint | BytesByte | StrViewCodepoint | BytesViewByte
            | ByteArrayByte | RangeElem => IndexPos::Integer,
            ArrayIndex => IndexPos::ArrayAxes,
            DictKey => IndexPos::Key,
            TupleField => IndexPos::ConstField,
            Dunder => IndexPos::Dunder,
        }
    }
}

/// How lowering writes `c[i] = v`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IndexSetStrategy {
    /// `zap_list_set_<kind>`.
    ListElem,
    /// `zap_deque_set_<kind>`.
    DequeElem,
    /// `zap_dict_set_<key>_<val>`.
    DictKey,
    /// `zap_bytearray_set`: an `int` in 0..=255 (#1385).
    ByteArrayByte,
    /// A numeric array element store, or an advanced-index scatter (#510).
    ArrayIndex,
    /// `c.__setitem__(i, v)` (D-0047).
    Dunder,
}

impl IndexSetStrategy {
    /// What this strategy does with the index.
    pub fn index_pos(self) -> IndexPos {
        use IndexSetStrategy::*;
        match self {
            ListElem | DequeElem | ByteArrayByte => IndexPos::Integer,
            ArrayIndex => IndexPos::ArrayAxes,
            DictKey => IndexPos::Key,
            Dunder => IndexPos::Dunder,
        }
    }
}

/// How lowering removes `del c[i]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IndexDelStrategy {
    /// `zap_list_del_at`: an out-of-range index raises `IndexError` (#595).
    ListElem,
    /// `zap_deque_del`.
    DequeElem,
    /// `zap_dict_del_<key>` (a missing key is a no-op today, #595).
    DictKey,
    /// `zap_bytearray_del_at`: removes one byte and shifts the tail left; an
    /// out-of-range index raises `IndexError` (#2669).
    ByteArrayByte,
    /// `c.__delitem__(i)` (D-0047).
    Dunder,
}

impl IndexDelStrategy {
    /// What this strategy does with the index.
    pub fn index_pos(self) -> IndexPos {
        use IndexDelStrategy::*;
        match self {
            ListElem | DequeElem | ByteArrayByte => IndexPos::Integer,
            DictKey => IndexPos::Key,
            Dunder => IndexPos::Dunder,
        }
    }
}

const INDEX_OPTIONAL: Reject = Reject {
    code: ErrorCode::ZAP4102,
    template: "subscript of a possibly-None value of type {ty}: unwrap it first \
               (`match`, `.unwrap()`, or narrow with `if x is not None:`)",
};

const INDEX_NO_GETITEM: Reject = Reject {
    code: ErrorCode::ZAP4071,
    template: "type '{ty}' does not support operator '[]': it must define \
               '__getitem__' (the 'Index' operator interface, D-0047)",
};

const INDEX_NOT_SUBSCRIPTABLE: Reject = Reject {
    code: ErrorCode::ZAP4024,
    template: "a value of type {ty} is not subscriptable",
};

const SET_NO_SETITEM: Reject = Reject {
    code: ErrorCode::ZAP4071,
    template: "type '{ty}' does not support item assignment: it must define \
               '__setitem__' (D-0047)",
};

const SET_IMMUTABLE: Reject = Reject {
    code: ErrorCode::ZAP4024,
    template: "a value of type {ty} is immutable and does not support item \
               assignment (`x[i] = v`)",
};

const SET_UNSUPPORTED: Reject = Reject {
    code: ErrorCode::ZAP4024,
    template: "a value of type {ty} does not support item assignment (`x[i] = v`)",
};

const DEL_NO_DELITEM: Reject = Reject {
    code: ErrorCode::ZAP4071,
    template: "type '{ty}' does not support item deletion: it must define \
               '__delitem__' (D-0047)",
};

const DEL_UNSUPPORTED: Reject = Reject {
    code: ErrorCode::ZAP4024,
    template: "a value of type {ty} does not support item deletion (`del x[i]`)",
};

/// The index operand of an integer-position container is not an integer.
/// `{ty}` is the **index**'s source type; the location is the index.
const INDEX_NOT_INT: Reject = Reject {
    code: ErrorCode::ZAP4024,
    template: "indices must be integers, not {ty}",
};

/// The index operand of an array subscript is not an integer, an array, or a
/// multi-axis tuple. `{ty}` is the index's source type.
const INDEX_ARRAY_NOT_INT: Reject = Reject {
    code: ErrorCode::ZAP4024,
    template: "array indices must be integers (or an array mask / gather), not {ty}",
};

/// The index-operand rule of a subscript cell: whether a strategy that treats
/// its index as `pos` accepts an index of shape `idx`. A rejection is reported
/// at the index with the index's source type name. Keys and dunder arguments
/// are left to assignability in code.
pub fn index_operand_cap(pos: IndexPos, idx: IndexShape) -> Option<Reject> {
    match (pos, idx) {
        (_, IndexShape::Dynamic) => None,
        (IndexPos::Integer, IndexShape::Int) => None,
        (IndexPos::Integer, _) => Some(INDEX_NOT_INT),
        (IndexPos::ArrayAxes, IndexShape::Other) => Some(INDEX_ARRAY_NOT_INT),
        (IndexPos::ArrayAxes, _) => None,
        (IndexPos::Key | IndexPos::ConstField | IndexPos::Dunder, _) => None,
    }
}

/// The container half of the subscript-load row. `has_getitem` is the stage's
/// answer to "does this nominal type define `__getitem__`?" (read for
/// [`Shape::Struct`] and [`Shape::Exception`]).
pub fn index_get_container_cap(shape: Shape, has_getitem: bool) -> Cap<IndexGetStrategy> {
    use IndexGetStrategy::*;
    match shape {
        // A variadic `tuple[T]` (#1461) reads back exactly like a list.
        Shape::List | Shape::VarTuple => Cap::Lower(ListElem),
        Shape::Deque => Cap::Lower(DequeElem),
        Shape::Dict => Cap::Lower(DictKey),
        Shape::Str => Cap::Lower(StrCodepoint),
        Shape::Bytes => Cap::Lower(BytesByte),
        Shape::ByteArray => Cap::Lower(ByteArrayByte),
        Shape::Range => Cap::Lower(RangeElem),
        Shape::Array => Cap::Lower(ArrayIndex),
        Shape::Tuple => Cap::Lower(TupleField),
        Shape::Struct | Shape::Exception if has_getitem => Cap::Lower(Dunder),
        Shape::Struct | Shape::Exception => Cap::Reject(INDEX_NO_GETITEM),
        Shape::Optional => Cap::Reject(INDEX_OPTIONAL),
        // A view reads its window in place, with the owning type's element
        // (#2668). (Its layout is a tuple-like record: reading "field 0" of it
        // was the #2655 miscompile, so a view never falls to `TupleField`.)
        Shape::StrView => Cap::Lower(StrViewCodepoint),
        Shape::BytesView => Cap::Lower(BytesViewByte),
        Shape::Set
        | Shape::OSet
        | Shape::Heap
        | Shape::Scalar
        | Shape::Fn
        | Shape::Chan
        | Shape::Handle
        | Shape::Other => Cap::Reject(INDEX_NOT_SUBSCRIPTABLE),
        Shape::Iface | Shape::Dynamic => Cap::Defer,
    }
}

/// The container half of the subscript-store row (`c[i] = v`, and the write
/// of `c[i] OP= v`). `has_setitem` is read for a struct / exception.
pub fn index_set_container_cap(shape: Shape, has_setitem: bool) -> Cap<IndexSetStrategy> {
    use IndexSetStrategy::*;
    match shape {
        Shape::List => Cap::Lower(ListElem),
        Shape::Deque => Cap::Lower(DequeElem),
        Shape::Dict => Cap::Lower(DictKey),
        Shape::ByteArray => Cap::Lower(ByteArrayByte),
        Shape::Array => Cap::Lower(ArrayIndex),
        Shape::Struct | Shape::Exception if has_setitem => Cap::Lower(Dunder),
        Shape::Struct | Shape::Exception => Cap::Reject(SET_NO_SETITEM),
        Shape::Optional => Cap::Reject(INDEX_OPTIONAL),
        // Immutable sequences (D-0023/D-0025, #1461, #2059).
        Shape::Str
        | Shape::Bytes
        | Shape::Tuple
        | Shape::VarTuple
        | Shape::Range
        | Shape::StrView
        | Shape::BytesView => Cap::Reject(SET_IMMUTABLE),
        Shape::Set
        | Shape::OSet
        | Shape::Heap
        | Shape::Scalar
        | Shape::Fn
        | Shape::Chan
        | Shape::Handle
        | Shape::Other => Cap::Reject(SET_UNSUPPORTED),
        Shape::Iface | Shape::Dynamic => Cap::Defer,
    }
}

/// The container half of the `del c[i]` row. `has_delitem` is read for a
/// struct / exception.
pub fn index_del_container_cap(shape: Shape, has_delitem: bool) -> Cap<IndexDelStrategy> {
    use IndexDelStrategy::*;
    match shape {
        Shape::List => Cap::Lower(ListElem),
        Shape::Deque => Cap::Lower(DequeElem),
        Shape::Dict => Cap::Lower(DictKey),
        Shape::ByteArray => Cap::Lower(ByteArrayByte),
        Shape::Struct | Shape::Exception if has_delitem => Cap::Lower(Dunder),
        Shape::Struct | Shape::Exception => Cap::Reject(DEL_NO_DELITEM),
        Shape::Optional => Cap::Reject(INDEX_OPTIONAL),
        // Immutable sequences, and containers without element removal by
        // position (a numeric `array` has a fixed shape, as in NumPy; `set`
        // has `discard`).
        Shape::Str
        | Shape::Bytes
        | Shape::Tuple
        | Shape::VarTuple
        | Shape::Range
        | Shape::Array
        | Shape::StrView
        | Shape::BytesView
        | Shape::Set
        | Shape::OSet
        | Shape::Heap
        | Shape::Scalar
        | Shape::Fn
        | Shape::Chan
        | Shape::Handle
        | Shape::Other => Cap::Reject(DEL_UNSUPPORTED),
        Shape::Iface | Shape::Dynamic => Cap::Defer,
    }
}

/// Which side of a subscript a rejection is reported at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum At {
    /// The container (the subscript's base), named by the container's type.
    Container,
    /// The index operand, named by the index's type.
    Index,
}

/// A full subscript cell keyed by (container shape, index shape): the
/// container half, then the index-operand rule of the chosen strategy.
pub type IndexCell<S> = Result<Cap<S>, (At, Reject)>;

fn combine<S: Copy>(c: Cap<S>, idx: IndexShape, pos: impl Fn(S) -> IndexPos) -> IndexCell<S> {
    match c {
        Cap::Reject(r) => Err((At::Container, r)),
        Cap::Defer => Ok(Cap::Defer),
        Cap::Lower(s) => match index_operand_cap(pos(s), idx) {
            Some(r) => Err((At::Index, r)),
            None => Ok(Cap::Lower(s)),
        },
    }
}

/// The subscript-load row `c[i]`, keyed by (container shape, index shape).
pub fn index_get_cap(
    shape: Shape,
    idx: IndexShape,
    has_getitem: bool,
) -> IndexCell<IndexGetStrategy> {
    combine(
        index_get_container_cap(shape, has_getitem),
        idx,
        IndexGetStrategy::index_pos,
    )
}

/// The subscript-store row `c[i] = v`, keyed by (container shape, index shape).
pub fn index_set_cap(
    shape: Shape,
    idx: IndexShape,
    has_setitem: bool,
) -> IndexCell<IndexSetStrategy> {
    combine(
        index_set_container_cap(shape, has_setitem),
        idx,
        IndexSetStrategy::index_pos,
    )
}

/// The `del c[i]` row, keyed by (container shape, index shape).
pub fn index_del_cap(
    shape: Shape,
    idx: IndexShape,
    has_delitem: bool,
) -> IndexCell<IndexDelStrategy> {
    combine(
        index_del_container_cap(shape, has_delitem),
        idx,
        IndexDelStrategy::index_pos,
    )
}

/// The sema-side index shape of an index operand of source type `ty`.
/// `axes` is true when the index expression is a tuple (or a bare slice spec):
/// `m[i, j]`. `is_tier1_enum` decides a nominal name.
pub fn sema_index_shape(
    ty: &crate::Ty,
    axes: bool,
    is_tier1_enum: impl Fn(&str) -> Option<bool>,
) -> IndexShape {
    use crate::Ty as T;
    if axes {
        return IndexShape::Axes;
    }
    match ty {
        T::Int64
        | T::Int32
        | T::Int16
        | T::Int8
        | T::Uint8
        | T::Uint16
        | T::Uint32
        | T::Uint64
        | T::Usize
        | T::Bool
        | T::UntypedInt => IndexShape::Int,
        T::Array(..) => IndexShape::Array,
        T::Unknown | T::Py | T::Any => IndexShape::Dynamic,
        // `Some(true)`: a tier-1 enum; `Some(false)`: another known nominal
        // type; `None`: a type variable (decided after specialization).
        T::Named(n, _) => match is_tier1_enum(n) {
            Some(true) => IndexShape::Int,
            Some(false) => IndexShape::Other,
            None => IndexShape::Dynamic,
        },
        _ => IndexShape::Other,
    }
}

// --- slice: load and store (CAP-3, #2643) ---------------------------------

/// Whether a slice is a contiguous window or a stepped one. A step that is
/// absent, the literal `None`, or the literal `1` is [`SliceForm::Unit`];
/// any other written step (a negative or non-unit constant, or a runtime
/// value) is [`SliceForm::Stepped`]. Only a borrowed view tells the two apart:
/// it is a contiguous window of its backing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SliceForm {
    /// `c[lo:hi]`, `c[lo:hi:1]`, `c[lo:hi:None]`.
    Unit,
    /// `c[lo:hi:k]` for any other `k`.
    Stepped,
}

impl SliceForm {
    /// Every slice form, in declaration order. The generated grid iterates it.
    pub const ALL: [SliceForm; 2] = [SliceForm::Unit, SliceForm::Stepped];
}

/// What a slice strategy does with its bounds (`lo`, `hi`, `step`). Each
/// written bound is keyed by its [`IndexShape`]; an absent bound and the
/// literal `None` are "omitted" and never reach the table (Python's
/// `s[None:2]` is `s[:2]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SliceBoundPos {
    /// A runtime integer, clamped Python-style by the runtime (negatives count
    /// from the end; a zero step raises a catchable `ValueError`).
    Integer,
    /// A compile-time-constant integer (a fixed tuple's slice, whose result
    /// type depends on the bounds). Constness is checked in code (ZAP4051).
    ConstInteger,
}

/// How lowering reads `c[lo:hi:step]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SliceGetStrategy {
    /// `zap_str_slice`: a fresh `str`, by codepoint (D-0025).
    StrCodepoints,
    /// `zap_bytes_slice`: a fresh `bytes`, by byte (I#337).
    BytesBytes,
    /// `zap_bytearray_slice`: a fresh `bytearray` (#1385).
    ByteArrayBytes,
    /// `zap_list_slice`: a new list, a copy (D-0030).
    ListCopy,
    /// `zap_list_slice` over a variadic tuple's frozen buffer, relabelled as a
    /// `tuple[T, ...]` (#1475).
    VarTupleCopy,
    /// A view sharing the buffer (D-0030, #502): `zap_array_slice` for a 1-D
    /// unit slice, else the rank-preserving `zap_array_slice_axis`.
    ArrayView,
    /// A fixed tuple's slice with constant bounds: a new tuple of the
    /// selected fields, chosen at compile time ([`static_slice_indices`]).
    TupleStatic,
    /// A narrower `strview` over the same backing, by codepoint (#1082):
    /// `v[lo:hi]` is `v.view(lo, hi)`.
    StrViewSub,
    /// A narrower `bytesview` over the same backing, by byte (#337).
    BytesViewSub,
    /// `zap_strview_slice`: a stepped slice of a `strview`'s window, an owned
    /// `str` copy by codepoint (#2670). A view has no stride.
    StrViewCopy,
    /// `zap_bytesview_slice`: a stepped slice of a `bytesview`'s window, an
    /// owned `bytes` copy by byte (#2670).
    BytesViewCopy,
    /// `zap_range_slice`: a new `range` (#2662), CPython's `compute_slice`:
    /// `range(10)[2:8:2]` is `range(2, 8, 2)`. Lazy, like the source range.
    RangeSub,
}

impl SliceGetStrategy {
    /// What this strategy does with its bounds.
    pub fn bound_pos(self) -> SliceBoundPos {
        match self {
            SliceGetStrategy::TupleStatic => SliceBoundPos::ConstInteger,
            _ => SliceBoundPos::Integer,
        }
    }
}

/// How lowering writes `c[lo:hi:step] = ys` (#1005).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SliceSetStrategy {
    /// `zap_list_set_slice`: a unit slice splices (grow / shrink); an
    /// extended slice needs a same-length right-hand list (a catchable
    /// `ValueError` at run time).
    ListSplice,
    /// `zap_bytearray_set_slice` (#2671): the same splice / extended-slice
    /// rule by byte, from a `bytes`, `bytearray` or `list[int]` right-hand
    /// side (a `list[int]` element outside 0..=255 is a `ValueError`).
    ByteArraySplice,
    /// A numeric array's region store (#2671, NumPy): the axis-0
    /// `zap_array_slice_axis` view a read shares, written by
    /// `zap_array_assign_scalar` (a scalar fills it) or
    /// `zap_array_assign_array` (an array broadcasts to it; a shape that does
    /// not broadcast is a `ValueError`). The shape never changes.
    ArrayRegion,
}

impl SliceSetStrategy {
    /// What this strategy does with its bounds.
    pub fn bound_pos(self) -> SliceBoundPos {
        SliceBoundPos::Integer
    }
}

/// How lowering removes `del c[lo:hi:step]` (#2683). A unit slice removes a
/// contiguous range and an extended slice every selected index; there is no
/// length rule, and a zero step is a `ValueError` at run time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SliceDelStrategy {
    /// `zap_list_del_slice`.
    ListDel,
    /// `zap_bytearray_del_slice`.
    ByteArrayDel,
}

impl SliceDelStrategy {
    /// What this strategy does with its bounds.
    pub fn bound_pos(self) -> SliceBoundPos {
        SliceBoundPos::Integer
    }
}

const SLICE_OPTIONAL: Reject = Reject {
    code: ErrorCode::ZAP4102,
    template: "slice of a possibly-None value of type {ty}: unwrap it first \
               (`match`, `.unwrap()`, or narrow with `if x is not None:`)",
};

/// A user struct or an exception, with or without `__getitem__`: a dunder
/// takes an index value, and there is no slice object to pass it yet (#1391).
const SLICE_STRUCT: Reject = Reject {
    code: ErrorCode::ZAP4071,
    template: "type '{ty}' does not support slicing: a slice cannot be passed to \
               '__getitem__' / '__setitem__' yet (no slice objects, #1391)",
};

const SLICE_NOT_SLICEABLE: Reject = Reject {
    code: ErrorCode::ZAP4024,
    template: "a value of type {ty} cannot be sliced",
};

const SLICE_SET_IMMUTABLE: Reject = Reject {
    code: ErrorCode::ZAP4024,
    template: "a value of type {ty} is immutable and does not support slice \
               assignment (`x[a:b] = ys`)",
};

const SLICE_DEL_IMMUTABLE: Reject = Reject {
    code: ErrorCode::ZAP4024,
    template: "a value of type {ty} is immutable and does not support slice \
               deletion (`del x[a:b]`)",
};

const SLICE_DEL_UNSUPPORTED: Reject = Reject {
    code: ErrorCode::ZAP4024,
    template: "a value of type {ty} does not support slice deletion (`del x[a:b]`)",
};

const SLICE_SET_UNSUPPORTED: Reject = Reject {
    code: ErrorCode::ZAP4024,
    template: "a value of type {ty} does not support slice assignment (`x[a:b] = ys`)",
};

/// A written slice bound that is not an integer. `{ty}` is the bound's source
/// type; the location is the bound.
const SLICE_BOUND_NOT_INT: Reject = Reject {
    code: ErrorCode::ZAP4024,
    template: "slice indices must be integers or None, not {ty}",
};

/// The bound rule of a slice cell: whether a strategy that treats its bounds
/// as `pos` accepts a written bound of shape `bound`. Every strategy takes
/// integer bounds (a `bool` and a tier-1 enum are integers); a dynamic bound is
/// decided after specialization. A rejection is reported at the bound.
pub fn slice_bound_cap(pos: SliceBoundPos, bound: IndexShape) -> Option<Reject> {
    match (pos, bound) {
        (_, IndexShape::Int | IndexShape::Dynamic) => None,
        (
            SliceBoundPos::Integer | SliceBoundPos::ConstInteger,
            IndexShape::Array | IndexShape::Axes | IndexShape::Other,
        ) => Some(SLICE_BOUND_NOT_INT),
    }
}

/// The container half of the slice-load row `c[lo:hi:step]`.
pub fn slice_get_container_cap(shape: Shape, form: SliceForm) -> Cap<SliceGetStrategy> {
    use SliceGetStrategy::*;
    match shape {
        Shape::Str => Cap::Lower(StrCodepoints),
        Shape::Bytes => Cap::Lower(BytesBytes),
        Shape::ByteArray => Cap::Lower(ByteArrayBytes),
        Shape::List => Cap::Lower(ListCopy),
        Shape::VarTuple => Cap::Lower(VarTupleCopy),
        Shape::Array => Cap::Lower(ArrayView),
        Shape::Tuple => Cap::Lower(TupleStatic),
        Shape::StrView if form == SliceForm::Unit => Cap::Lower(StrViewSub),
        Shape::BytesView if form == SliceForm::Unit => Cap::Lower(BytesViewSub),
        // A view is one contiguous window with no stride, so a stepped slice
        // copies the selected elements out (#2670).
        Shape::StrView => Cap::Lower(StrViewCopy),
        Shape::BytesView => Cap::Lower(BytesViewCopy),
        Shape::Optional => Cap::Reject(SLICE_OPTIONAL),
        Shape::Struct | Shape::Exception => Cap::Reject(SLICE_STRUCT),
        Shape::Range => Cap::Lower(RangeSub),
        // Python does not slice a deque, a dict or a set either.
        Shape::Deque
        | Shape::Dict
        | Shape::Set
        | Shape::OSet
        | Shape::Heap
        | Shape::Scalar
        | Shape::Fn
        | Shape::Chan
        | Shape::Handle
        | Shape::Other => Cap::Reject(SLICE_NOT_SLICEABLE),
        Shape::Iface | Shape::Dynamic => Cap::Defer,
    }
}

/// The container half of the slice-store row `c[lo:hi:step] = ys`.
pub fn slice_set_container_cap(shape: Shape, _form: SliceForm) -> Cap<SliceSetStrategy> {
    match shape {
        Shape::List => Cap::Lower(SliceSetStrategy::ListSplice),
        Shape::ByteArray => Cap::Lower(SliceSetStrategy::ByteArraySplice),
        Shape::Array => Cap::Lower(SliceSetStrategy::ArrayRegion),
        Shape::Optional => Cap::Reject(SLICE_OPTIONAL),
        Shape::Struct | Shape::Exception => Cap::Reject(SLICE_STRUCT),
        // Immutable sequences (D-0023/D-0025, #1461, #2059).
        Shape::Str
        | Shape::Bytes
        | Shape::Tuple
        | Shape::VarTuple
        | Shape::Range
        | Shape::StrView
        | Shape::BytesView => Cap::Reject(SLICE_SET_IMMUTABLE),
        Shape::Deque
        | Shape::Dict
        | Shape::Set
        | Shape::OSet
        | Shape::Heap
        | Shape::Scalar
        | Shape::Fn
        | Shape::Chan
        | Shape::Handle
        | Shape::Other => Cap::Reject(SLICE_SET_UNSUPPORTED),
        Shape::Iface | Shape::Dynamic => Cap::Defer,
    }
}

/// The container half of the slice-`del` row `del c[lo:hi:step]` (#2683).
pub fn slice_del_container_cap(shape: Shape, _form: SliceForm) -> Cap<SliceDelStrategy> {
    match shape {
        Shape::List => Cap::Lower(SliceDelStrategy::ListDel),
        Shape::ByteArray => Cap::Lower(SliceDelStrategy::ByteArrayDel),
        Shape::Optional => Cap::Reject(SLICE_OPTIONAL),
        Shape::Struct | Shape::Exception => Cap::Reject(SLICE_STRUCT),
        // Immutable sequences (D-0023/D-0025, #1461, #2059).
        Shape::Str
        | Shape::Bytes
        | Shape::Tuple
        | Shape::VarTuple
        | Shape::Range
        | Shape::StrView
        | Shape::BytesView => Cap::Reject(SLICE_DEL_IMMUTABLE),
        // A numeric array has a fixed shape (NumPy has no slice deletion);
        // Python does not slice a deque, a dict or a set.
        Shape::Array
        | Shape::Deque
        | Shape::Dict
        | Shape::Set
        | Shape::OSet
        | Shape::Heap
        | Shape::Scalar
        | Shape::Fn
        | Shape::Chan
        | Shape::Handle
        | Shape::Other => Cap::Reject(SLICE_DEL_UNSUPPORTED),
        Shape::Iface | Shape::Dynamic => Cap::Defer,
    }
}

fn combine_slice<S: Copy>(
    c: Cap<S>,
    bound: IndexShape,
    pos: impl Fn(S) -> SliceBoundPos,
) -> IndexCell<S> {
    match c {
        Cap::Reject(r) => Err((At::Container, r)),
        Cap::Defer => Ok(Cap::Defer),
        Cap::Lower(s) => match slice_bound_cap(pos(s), bound) {
            Some(r) => Err((At::Index, r)),
            None => Ok(Cap::Lower(s)),
        },
    }
}

/// The slice-load row, keyed by (container shape, slice form, the shape of
/// one written bound). A slice with several written bounds checks each; one
/// with none checks `IndexShape::Int` (an omitted bound is always accepted).
pub fn slice_get_cap(
    shape: Shape,
    form: SliceForm,
    bound: IndexShape,
) -> IndexCell<SliceGetStrategy> {
    combine_slice(
        slice_get_container_cap(shape, form),
        bound,
        SliceGetStrategy::bound_pos,
    )
}

/// The slice-store row, keyed like [`slice_get_cap`].
pub fn slice_set_cap(
    shape: Shape,
    form: SliceForm,
    bound: IndexShape,
) -> IndexCell<SliceSetStrategy> {
    combine_slice(
        slice_set_container_cap(shape, form),
        bound,
        SliceSetStrategy::bound_pos,
    )
}

/// The slice-`del` row, keyed like [`slice_get_cap`] (#2683).
pub fn slice_del_cap(
    shape: Shape,
    form: SliceForm,
    bound: IndexShape,
) -> IndexCell<SliceDelStrategy> {
    combine_slice(
        slice_del_container_cap(shape, form),
        bound,
        SliceDelStrategy::bound_pos,
    )
}

/// The field positions a fixed tuple of `len` fields keeps for the constant
/// slice `[lo:hi:step]` (`None` = omitted), with Python's slice semantics:
/// negative bounds count from the end, bounds clamp, and the defaults depend
/// on the step's sign. `None` for a zero step (Python's `ValueError: slice
/// step cannot be zero`). Sema types the result from it and lowering builds
/// the same fields from it, so the two stages cannot disagree.
pub fn static_slice_indices(
    len: usize,
    lo: Option<i64>,
    hi: Option<i64>,
    step: Option<i64>,
) -> Option<Vec<usize>> {
    let n = len as i64;
    let step = step.unwrap_or(1);
    if step == 0 {
        return None;
    }
    // `PySlice_AdjustIndices`: clamp into [0, n] for a positive step and
    // [-1, n - 1] for a negative one.
    let adjust = |b: Option<i64>, default: i64| -> i64 {
        match b {
            None => default,
            Some(v) => {
                let v = if v < 0 { v.saturating_add(n) } else { v };
                if step > 0 {
                    v.clamp(0, n)
                } else {
                    v.clamp(-1, n - 1)
                }
            }
        }
    };
    let (start, stop) = if step > 0 {
        (adjust(lo, 0), adjust(hi, n))
    } else {
        (adjust(lo, n - 1), adjust(hi, -1))
    };
    let mut out = Vec::new();
    let mut i = start;
    while (step > 0 && i < stop) || (step < 0 && i > stop) {
        out.push(i as usize);
        i = match i.checked_add(step) {
            Some(v) => v,
            None => break,
        };
    }
    Some(out)
}

// --- iteration (CAP-4, #2644) ---------------------------------------------

/// How lowering iterates a value: statement `for`, a comprehension or
/// generator expression, and every builtin that consumes an iterable
/// (`list(...)`, `set(...)`, `sum`, `sorted`, a `*` splat, …) all read this
/// one row. The two lowering dispatchers (`lower_for` and `iterate_value`)
/// emit a different loop shape for some strategies (the statement `for`
/// walks a list in place; a comprehension walks a snapshot), but they agree
/// on which strategy a shape takes. The header-only forms `for x in
/// range(...)`, `enumerate(...)`, `zip(...)` and `for m in Enum` are syntax,
/// not values, and stay outside the table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IterStrategy {
    /// Walk a `list[T]` by index (`zap_list_len` / `zap_list_get_*`).
    ListIndexed,
    /// Walk a variadic `tuple[T, ...]`'s frozen list buffer by index (#1461).
    VarTupleIndexed,
    /// Snapshot a `set[T]` into a list (`zap_set_items`), then walk it.
    SetSnapshot,
    /// Snapshot a `heap[T]`'s array, then walk it (heap order).
    HeapSnapshot,
    /// Snapshot a `deque[T]` left to right (`zap_deque_items`, #983).
    DequeSnapshot,
    /// Snapshot an `oset[T]` in insertion order (`zap_oset_items`, #983).
    OSetSnapshot,
    /// A `dict[K, V]` iterates its keys (`zap_dict_keys_*`, #299, #1154).
    DictKeys,
    /// A `str` iterates its codepoints as `char`s, walking the UTF-8 buffer
    /// once (D-0025).
    StrCodepoints,
    /// `bytes` iterates its bytes as `int64`s in 0..=255 (#1349).
    BytesBytes,
    /// A `strview` iterates the `char`s of its window, walking the backing's
    /// UTF-8 in place from the window's start to its end (#2676).
    StrViewCodepoints,
    /// A `bytesview` iterates the bytes of its window as `int64`s, in place
    /// (#2676).
    BytesViewBytes,
    /// `bytearray` iterates its bytes as `int64`s in 0..=255 (#1385).
    ByteArrayBytes,
    /// A `range` value: `zap_range_len` / `zap_range_get` by index.
    RangeIndexed,
    /// A fixed tuple iterates its fields in order (#2172), materialized into
    /// a list. Only a homogeneous tuple has one element type; a mixed tuple
    /// is rejected where the element type is derived ([`IterElem::Fields`]).
    TupleFields,
    /// The iteration protocol (D-0048): `__iter__` then `__next__`, or
    /// `__next__` on a value that is its own iterator (a generator, a
    /// generator expression, a user iterator). Both `__next__` forms, comma-ok
    /// `-> (T, bool)` and `StopIteration` `-> T`, yield `T`.
    Protocol,
}

/// Where a strategy's element type comes from. Payload types are not part of
/// the table's key, so each stage reads the element off its own type model;
/// this says which part of the type to read, so the two stages agree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IterElem {
    /// The container's single type argument (`list[T]` -> `T`).
    Payload,
    /// A dict's key type `K`.
    DictKey,
    /// Always `int64` (a byte, or a `range` element).
    Int64,
    /// Always `char` (a codepoint).
    Char,
    /// The tuple's field type, when every field shares it.
    Fields,
    /// The iterator's `__next__` return (the `T` of `(T, bool)` or of `T`).
    Next,
}

impl IterStrategy {
    /// Where this strategy's element type comes from.
    pub fn elem(self) -> IterElem {
        use IterStrategy::*;
        match self {
            ListIndexed | VarTupleIndexed | SetSnapshot | HeapSnapshot | DequeSnapshot
            | OSetSnapshot => IterElem::Payload,
            DictKeys => IterElem::DictKey,
            BytesBytes | BytesViewBytes | ByteArrayBytes | RangeIndexed => IterElem::Int64,
            StrCodepoints | StrViewCodepoints => IterElem::Char,
            TupleFields => IterElem::Fields,
            Protocol => IterElem::Next,
        }
    }
}

const ITER_NOT_ITERABLE: Reject = Reject {
    code: ErrorCode::ZAP4070,
    template: "type '{ty}' is not iterable: it must define '__iter__' \
               (the 'Iterable' interface, D-0048)",
};

const ITER_OPTIONAL: Reject = Reject {
    code: ErrorCode::ZAP4070,
    template: "type '{ty}' is not iterable: the value may be None, so unwrap it \
               first (`match`, `.unwrap()`, or narrow with `if x is not None:`)",
};

const ITER_EXCEPTION: Reject = Reject {
    code: ErrorCode::ZAP4070,
    template: "type '{ty}' is not iterable: an exception value is not a \
               container (iterate its message, `str(e)`)",
};

/// The message lowering reports for an array iterated where the decision is
/// still open (#2627): sema accepts it loosely (`Unknown` element), lowering
/// has no strategy.
pub const ITER_ARRAY_UNDECIDED: &str =
    "iterating an array is not supported yet (undecided, #2627): index it \
     (`a[i]` over `range(len(a))`) or reduce it (`a.sum()`, `a.min()`, `a.max()`)";

/// The iteration row. `iterable` is the stage's answer to "does this nominal
/// type (a struct, a data enum, an interface value) take part in the
/// iteration protocol?" — it defines `__iter__`, or `__next__` itself, or it
/// is an `Iterator[T]` / `Iterable[T]` interface value. Only read for
/// [`Shape::Struct`] and [`Shape::Iface`].
///
/// [`Shape::Array`] is [`Cap::Defer`] on purpose: whether (and how) a numeric
/// array iterates is undecided (#2627). Sema accepts it with an `Unknown`
/// element as before; lowering reports [`ITER_ARRAY_UNDECIDED`].
pub fn iter_cap(shape: Shape, iterable: bool) -> Cap<IterStrategy> {
    use IterStrategy::*;
    match shape {
        Shape::List => Cap::Lower(ListIndexed),
        Shape::VarTuple => Cap::Lower(VarTupleIndexed),
        Shape::Set => Cap::Lower(SetSnapshot),
        Shape::Heap => Cap::Lower(HeapSnapshot),
        Shape::Deque => Cap::Lower(DequeSnapshot),
        Shape::OSet => Cap::Lower(OSetSnapshot),
        Shape::Dict => Cap::Lower(DictKeys),
        Shape::Str => Cap::Lower(StrCodepoints),
        Shape::Bytes => Cap::Lower(BytesBytes),
        Shape::ByteArray => Cap::Lower(ByteArrayBytes),
        Shape::Range => Cap::Lower(RangeIndexed),
        Shape::Tuple => Cap::Lower(TupleFields),
        Shape::Struct | Shape::Iface if iterable => Cap::Lower(Protocol),
        Shape::Struct | Shape::Iface => Cap::Reject(ITER_NOT_ITERABLE),
        Shape::Optional => Cap::Reject(ITER_OPTIONAL),
        // A view iterates its window in place, like its owning type (#2676).
        Shape::StrView => Cap::Lower(StrViewCodepoints),
        Shape::BytesView => Cap::Lower(BytesViewBytes),
        // An exception value's layout is a tuple-table record, not a struct
        // with an iterator: before the table, lowering indexed past the end of
        // its struct names and panicked (#2664).
        Shape::Exception => Cap::Reject(ITER_EXCEPTION),
        Shape::Scalar | Shape::Fn | Shape::Chan | Shape::Handle | Shape::Other => {
            Cap::Reject(ITER_NOT_ITERABLE)
        }
        Shape::Array | Shape::Dynamic => Cap::Defer,
    }
}

// --- collection element support (CAP-4, #2644) ----------------------------

/// The shape of a collection *element* type. Finer than [`Shape`]: the
/// element row distinguishes the scalars, because every scalar is stored in
/// the same uniform 8-byte element word (RUNTIME-ABI "Collection layout") and
/// which ones can be read back correctly is exactly what the row decides.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ElemShape {
    /// `bool`.
    Bool,
    /// `char`.
    Char,
    /// A signed fixed-width integer (`int8`..`int64`, an untyped integer
    /// literal).
    Int,
    /// A tier-1 enum (an unboxed integer, #2190).
    Enum,
    /// `float64` (and an untyped float literal).
    F64,
    /// `float32` (#49).
    F32,
    /// `uint8`..`uint64` and `usize` (#552, #2518).
    Unsigned,
    /// `bigint`.
    Bigint,
    /// `complex` (#928).
    Complex,
    /// `str`.
    Str,
    /// `bytes` (#1074).
    Bytes,
    /// A nested collection or runtime container: `list`, `dict`, `set`,
    /// `oset`, `heap`, `deque`, `channel`, `bytearray`, `range`, an atomic
    /// array, a context variable.
    Collection,
    /// A variadic `tuple[T, ...]` (#1474).
    VarTuple,
    /// A struct-backed value: a user struct, a data enum, a fixed tuple, an
    /// `Optional`, an interface value, an exception, a view.
    Struct,
    /// A function value (#1348).
    Fn,
    /// A raw C pointer `cptr[T]` / `cstr` (#542).
    CPtr,
    /// C `void` (`cvoid`): no storage. (`None` is a one-value word, stored
    /// like a tier-1 enum.)
    Void,
    /// A value stored as an untyped pointer word: a numeric array, `py`,
    /// `Any`, a match object, a context token, an earlier error.
    Opaque,
}

impl ElemShape {
    /// Every element shape, in declaration order. The generated grid
    /// iterates it.
    pub const ALL: [ElemShape; 18] = [
        ElemShape::Bool,
        ElemShape::Char,
        ElemShape::Int,
        ElemShape::Enum,
        ElemShape::F64,
        ElemShape::F32,
        ElemShape::Unsigned,
        ElemShape::Bigint,
        ElemShape::Complex,
        ElemShape::Str,
        ElemShape::Bytes,
        ElemShape::Collection,
        ElemShape::VarTuple,
        ElemShape::Struct,
        ElemShape::Fn,
        ElemShape::CPtr,
        ElemShape::Void,
        ElemShape::Opaque,
    ];
}

/// The position an element type occupies.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ElemPos {
    /// A `list` / `deque` / `tuple[T, ...]` element or a `dict` value.
    Value,
    /// A `channel` element (#800). The same cells as [`ElemPos::Value`]; kept
    /// apart so the grid documents it.
    Channel,
    /// A hashed position: a `dict` key, a `set` / `oset` member.
    Key,
    /// A `heap` element: hashed-position representation, plus an order.
    Heap,
    /// A field of a fixed tuple that is itself stored in a collection. The
    /// field lives in the tuple's own struct layout, not in an element word,
    /// so only the #928 rule applies: no `bigint` and no `complex` there.
    TupleField,
}

impl ElemPos {
    /// Every position, in declaration order.
    pub const ALL: [ElemPos; 5] = [
        ElemPos::Value,
        ElemPos::Channel,
        ElemPos::Key,
        ElemPos::Heap,
        ElemPos::TupleField,
    ];
}

/// How an element is stored: the ZIR `Elem` kind lowering builds (the
/// variant names match `zapc_ir::Elem`; payloads such as a struct id or an
/// interned nested type are filled in by lowering).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ElemStrategy {
    /// `Elem::Bool`: an `i64` word read back as `bool` (#274).
    Bool,
    /// `Elem::Char`: an `i64` word read back as `char` (#709).
    Char,
    /// `Elem::I64`: a plain signed `i64` word.
    Word,
    /// `Elem::Enum`: a tier-1 enum's discriminant word.
    Enum,
    /// `Elem::F64`: the reinterpreted `double` word (#569, #803).
    F64,
    /// `Elem::Complex`: a `ZapComplex` pointer word (#928, value positions).
    Complex,
    /// `Elem::Ptr`: a `str` (or opaque) pointer word.
    Ptr,
    /// `Elem::Bytes`: a `ZapStr` pointer word read back as `bytes` (#1074).
    Bytes,
    /// `Elem::Nested`: a pointer word with its full type interned (#625).
    Nested,
    /// `Elem::VarTuple`: a hashable frozen-list pointer word (#1474).
    VarTuple,
    /// `Elem::Struct`: a struct pointer word (hashed via `__hash__`).
    Struct,
    /// `Elem::Func`: a closure-record word with its signature (#1348).
    Func,
    /// Stored in the enclosing tuple's struct layout ([`ElemPos::TupleField`]).
    Field,
}

const ELEM_BIGINT_COMPLEX: Reject = Reject {
    code: ErrorCode::ZAP4024,
    template: "bigint is not supported as a collection element, and complex only as a list \
               element / dict value / channel element (not a dict/set key, heap element, or \
               array dtype), yet",
};

const ELEM_F32: Reject = Reject {
    code: ErrorCode::ZAP4027,
    template: "'f32'/'float32' is not supported as a collection element yet (only 'f64' \
               is); use 'array[f32]' for dense f32 data",
};

const ELEM_UNSIGNED: Reject = Reject {
    code: ErrorCode::ZAP4024,
    template: "{ty} is not supported as a collection element yet: an element word reads \
               back as a signed int64 (use int64, a struct / tuple field, or array[{ty}] \
               for dense data)",
};

/// #2666: sema had no check, lowering's was unlocated.
const ELEM_CPTR: Reject = Reject {
    code: ErrorCode::ZAP4024,
    template: "a raw C pointer ({ty}) cannot be stored in a Zap collection (it would be \
               traced as a GC reference); keep it in a `cptr` binding or a `@repr(c)` \
               struct field",
};

const ELEM_VOID: Reject = Reject {
    code: ErrorCode::ZAP4024,
    template: "{ty} cannot be a collection element: it has no storage",
};

/// The element-support row: whether an element of shape `e` can be stored in
/// position `pos`, and how. This is the representation half — what the
/// uniform element word can hold and read back. Lowering's `elem_kind` reads
/// it with [`ElemPos::Key`] (its strictest position: no `complex`), and
/// `value_elem_kind` with [`ElemPos::Value`].
pub fn elem_cap(e: ElemShape, pos: ElemPos) -> Cap<ElemStrategy> {
    use ElemStrategy::*;
    if pos == ElemPos::TupleField {
        // A tuple field lives in the tuple's struct layout. Only the #928
        // rule applies to it (no bigint, no complex).
        return match e {
            ElemShape::Bigint | ElemShape::Complex => Cap::Reject(ELEM_BIGINT_COMPLEX),
            _ => Cap::Lower(Field),
        };
    }
    let value = matches!(pos, ElemPos::Value | ElemPos::Channel);
    match e {
        ElemShape::Bool => Cap::Lower(Bool),
        ElemShape::Char => Cap::Lower(Char),
        ElemShape::Int => Cap::Lower(Word),
        ElemShape::Enum => Cap::Lower(Enum),
        ElemShape::F64 => Cap::Lower(F64),
        ElemShape::Str | ElemShape::Opaque => Cap::Lower(Ptr),
        ElemShape::Bytes => Cap::Lower(Bytes),
        ElemShape::Collection => Cap::Lower(Nested),
        ElemShape::VarTuple => Cap::Lower(VarTuple),
        ElemShape::Struct => Cap::Lower(Struct),
        ElemShape::Fn => Cap::Lower(Func),
        ElemShape::Complex if value => Cap::Lower(Complex),
        ElemShape::Complex | ElemShape::Bigint => Cap::Reject(ELEM_BIGINT_COMPLEX),
        ElemShape::F32 => Cap::Reject(ELEM_F32),
        ElemShape::Unsigned => Cap::Reject(ELEM_UNSIGNED),
        ElemShape::CPtr => Cap::Reject(ELEM_CPTR),
        ElemShape::Void => Cap::Reject(ELEM_VOID),
    }
}

const ELEM_UNHASHABLE: Reject = Reject {
    code: ErrorCode::ZAP4024,
    template: "{ty} cannot be a dict key or a set / oset element: {why}",
};

const ELEM_UNORDERED: Reject = Reject {
    code: ErrorCode::ZAP4024,
    template: "heap[{ty}] is not supported: a heap element must be orderable — an int, \
               float, str, bytes, char, bool, tier-1 enum, a tuple of those, or a struct \
               with @derive(Ord) / __cmp__",
};

/// The bound half of the element row (D-0139): a hashed position needs a
/// `Hashable` element, a heap an orderable one. `hashable` / `orderable` are
/// sema's answers (its struct method tables, #2516 / #2517); lowering's
/// `elem_kind` has no method tables and never reads this half, so sema is
/// its only authority. A rejection's `{why}` is the reason sema found.
pub fn elem_bound_cap(pos: ElemPos, hashable: bool, orderable: bool) -> Option<Reject> {
    match pos {
        ElemPos::Key if !hashable => Some(ELEM_UNHASHABLE),
        ElemPos::Heap if !orderable => Some(ELEM_UNORDERED),
        _ => None,
    }
}

/// The sema-side element shape of a source type. `is_tier1_enum` decides a
/// nominal name (`true`: a tier-1 enum, an unboxed integer).
pub fn sema_elem_shape(ty: &crate::Ty, is_tier1_enum: impl Fn(&str) -> bool) -> ElemShape {
    use crate::Ty as T;
    match ty {
        T::Bool => ElemShape::Bool,
        T::Char => ElemShape::Char,
        T::Int64 | T::Int32 | T::Int16 | T::Int8 | T::UntypedInt => ElemShape::Int,
        // `usize` is unsigned (pointer width, `Ty::is_unsigned`).
        T::Uint8 | T::Uint16 | T::Uint32 | T::Uint64 | T::Usize => ElemShape::Unsigned,
        T::Float64 | T::UntypedFloat => ElemShape::F64,
        T::Float32 => ElemShape::F32,
        T::Bigint => ElemShape::Bigint,
        T::Complex => ElemShape::Complex,
        T::Str => ElemShape::Str,
        T::Bytes => ElemShape::Bytes,
        T::List(_)
        | T::Dict(..)
        | T::Set(_)
        | T::OSet(_)
        | T::Heap(_)
        | T::Deque(_)
        | T::Chan(_)
        | T::ByteArray
        | T::Range
        | T::AtomicArray(_)
        | T::ContextVar(_) => ElemShape::Collection,
        T::VarTuple(_) => ElemShape::VarTuple,
        T::Named(n, _) if is_tier1_enum(n) => ElemShape::Enum,
        T::Named(..)
        | T::Tuple(_)
        | T::Optional(_)
        | T::Iface(..)
        | T::StrView
        | T::BytesView
        | T::NetHandle(_)
        | T::TlsHandle(_)
        | T::IoHandle(_)
        | T::NativeHandle(_)
        | T::CryptoCtx(_) => ElemShape::Struct,
        T::Func(_) | T::CFn(_) => ElemShape::Fn,
        T::CPtr(_) | T::CStr => ElemShape::CPtr,
        // `None` as an element is a tier-1-enum-shaped word whose only value
        // is 0 (lowering's `NONE_TY`): `list[None]` stores and prints.
        T::Unit => ElemShape::Enum,
        T::CVoid => ElemShape::Void,
        T::Array(..)
        | T::Py
        | T::Any
        | T::Unknown
        | T::Match
        | T::CtxToken
        | T::TypeVal(_)
        | T::TypeHandle => ElemShape::Opaque,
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
#[cfg(test)]
mod tests_iter_elem;
