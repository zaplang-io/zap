//! The generated capability grid (#2641): every `(construct, Shape)` cell is
//! enumerated and pinned. A change to any cell, or a new `Shape` without a
//! decision, fails here first. The per-cell user-visible behaviour (the
//! diagnostic of each `Reject`, a lowering program for each `Lower`) is pinned
//! in `crates/sema/tests/cap_table.rs` and the `tests/sema_lower` probes.

use super::*;
use crate::{
    CryptoCtxKind, Dtype, FnSig, IoHandleKind, NativeHandleKind, NetHandleKind, TlsHandleKind, Ty,
};

/// An exhaustive index of a shape: adding a `Shape` variant breaks this match,
/// which forces `Shape::ALL` and both grids below to be extended.
fn ordinal(s: Shape) -> usize {
    match s {
        Shape::Str => 0,
        Shape::Bytes => 1,
        Shape::ByteArray => 2,
        Shape::StrView => 3,
        Shape::BytesView => 4,
        Shape::List => 5,
        Shape::VarTuple => 6,
        Shape::Tuple => 7,
        Shape::Dict => 8,
        Shape::Set => 9,
        Shape::OSet => 10,
        Shape::Heap => 11,
        Shape::Deque => 12,
        Shape::Array => 13,
        Shape::Range => 14,
        Shape::Optional => 15,
        Shape::Struct => 16,
        Shape::Exception => 17,
        Shape::Iface => 18,
        Shape::Scalar => 19,
        Shape::Fn => 20,
        Shape::Chan => 21,
        Shape::Handle => 22,
        Shape::Dynamic => 23,
        Shape::Other => 24,
    }
}

#[test]
fn shape_all_lists_every_shape_once_in_order() {
    for (i, s) in Shape::ALL.iter().enumerate() {
        assert_eq!(ordinal(*s), i, "{s:?} is out of place in Shape::ALL");
    }
    let mut seen = std::collections::HashSet::new();
    for s in Shape::ALL {
        assert!(seen.insert(s), "{s:?} listed twice");
    }
    assert_eq!(seen.len(), 25);
}

// --- the len grid ---------------------------------------------------------

/// The expected `len` decision of a shape, written out independently of
/// `len_cap` so the grid documents the intent cell by cell.
fn expected_len(shape: Shape, dunder: bool) -> Cap<LenStrategy> {
    use LenStrategy::*;
    let rt = |func| {
        Cap::Lower(Runtime {
            func,
            throws: false,
        })
    };
    match shape {
        Shape::Str => rt("zap_str_len_cp"),
        Shape::Bytes => rt("zap_str_len"),
        Shape::ByteArray => rt("zap_bytearray_len"),
        Shape::StrView => Cap::Lower(StrViewCodepoints),
        Shape::BytesView => Cap::Lower(ViewLenField),
        Shape::List => rt("zap_list_len"),
        Shape::VarTuple => rt("zap_list_len"),
        Shape::Tuple => Cap::Lower(TupleArity),
        Shape::Dict => rt("zap_dict_len"),
        Shape::Set => rt("zap_set_len"),
        Shape::OSet => rt("zap_oset_len"),
        Shape::Heap => rt("zap_heap_len"),
        Shape::Deque => rt("zap_deque_len"),
        Shape::Array => rt("zap_array_len"),
        Shape::Range => Cap::Lower(Runtime {
            func: "zap_range_len",
            throws: true,
        }),
        Shape::Optional => Cap::Reject(LEN_OPTIONAL),
        Shape::Struct if dunder => Cap::Lower(Dunder),
        Shape::Struct => Cap::Reject(LEN_NO_DUNDER),
        Shape::Exception => Cap::Lower(ExcMessage),
        Shape::Iface => Cap::Defer,
        Shape::Scalar => Cap::Reject(LEN_UNSIZED),
        Shape::Fn => Cap::Reject(LEN_UNSIZED),
        Shape::Chan => Cap::Reject(LEN_UNSIZED),
        Shape::Handle => Cap::Reject(LEN_UNSIZED),
        Shape::Dynamic => Cap::Defer,
        Shape::Other => Cap::Reject(LEN_UNSIZED),
    }
}

#[test]
fn every_shape_has_exactly_one_len_decision() {
    for shape in Shape::ALL {
        for dunder in [false, true] {
            assert_eq!(
                len_cap(shape, dunder),
                expected_len(shape, dunder),
                "len cell for {shape:?} (has __len__ = {dunder})"
            );
        }
    }
}

#[test]
fn len_dunder_flag_only_matters_for_a_struct() {
    for shape in Shape::ALL {
        if shape == Shape::Struct {
            assert_ne!(len_cap(shape, false), len_cap(shape, true));
        } else {
            assert_eq!(len_cap(shape, false), len_cap(shape, true), "{shape:?}");
        }
    }
}

#[test]
fn only_range_len_throws() {
    // `zap_range_len` raises OverflowError for a range longer than int64, so
    // its strategy must keep `throws` (a `throwing_call`); losing it is
    // otherwise caught only by the LLVM legs.
    for shape in Shape::ALL {
        if let Cap::Lower(LenStrategy::Runtime { throws, func }) = len_cap(shape, false) {
            assert_eq!(throws, shape == Shape::Range, "{shape:?} -> {func}");
        }
    }
}

#[test]
fn len_arity_is_one() {
    assert_eq!(LEN_ARITY, 1);
}

// --- the in grid ----------------------------------------------------------

fn expected_contains(shape: Shape, dunder: bool, iterable: bool) -> Cap<ContainsStrategy> {
    use ContainsStrategy::*;
    match shape {
        Shape::Str => Cap::Lower(Substring),
        Shape::Bytes => Cap::Lower(BytesProbe),
        Shape::ByteArray => Cap::Lower(ByteArrayScan),
        Shape::StrView => Cap::Lower(ViewSubstring),
        Shape::BytesView => Cap::Lower(BytesViewProbe),
        Shape::List => Cap::Lower(ListScan),
        Shape::VarTuple => Cap::Lower(VarTupleScan),
        Shape::Tuple => Cap::Lower(TupleFields),
        Shape::Dict => Cap::Lower(DictKey),
        Shape::Set => Cap::Lower(SetMember),
        Shape::OSet => Cap::Lower(OSetMember),
        Shape::Heap => Cap::Lower(HeapProbe),
        Shape::Deque => Cap::Lower(DequeSnapshot),
        // NumPy's `(a == x).any()` (#2667).
        Shape::Array => Cap::Lower(ArrayScan),
        Shape::Range => Cap::Lower(RangeProbe),
        Shape::Optional => Cap::Reject(IN_OPTIONAL),
        // `__contains__` wins over the iteration fallback.
        Shape::Struct if dunder => Cap::Lower(Dunder),
        Shape::Struct if iterable => Cap::Lower(IterateCompare),
        Shape::Struct => Cap::Reject(IN_STRUCT),
        Shape::Exception => Cap::Lower(ExcMessage),
        Shape::Iface => Cap::Defer,
        Shape::Scalar => Cap::Reject(IN_NOT_CONTAINER),
        Shape::Fn => Cap::Reject(IN_NOT_CONTAINER),
        Shape::Chan => Cap::Reject(IN_NOT_CONTAINER),
        Shape::Handle => Cap::Reject(IN_NOT_CONTAINER),
        Shape::Dynamic => Cap::Defer,
        Shape::Other => Cap::Reject(IN_NOT_CONTAINER),
    }
}

#[test]
fn every_shape_has_exactly_one_in_decision() {
    for shape in Shape::ALL {
        for dunder in [false, true] {
            for iterable in [false, true] {
                assert_eq!(
                    contains_cap(shape, dunder, iterable),
                    expected_contains(shape, dunder, iterable),
                    "in cell for {shape:?} (__contains__ = {dunder}, iterable = {iterable})"
                );
            }
        }
    }
}

#[test]
fn in_flags_only_matter_for_a_struct() {
    for shape in Shape::ALL {
        let cells = [
            contains_cap(shape, false, false),
            contains_cap(shape, false, true),
            contains_cap(shape, true, false),
            contains_cap(shape, true, true),
        ];
        if shape == Shape::Struct {
            assert_eq!(cells[0], Cap::Reject(IN_STRUCT));
            assert_eq!(cells[1], Cap::Lower(ContainsStrategy::IterateCompare));
            assert_eq!(cells[2], Cap::Lower(ContainsStrategy::Dunder));
            assert_eq!(cells[3], Cap::Lower(ContainsStrategy::Dunder));
        } else {
            assert!(cells.iter().all(|c| *c == cells[0]), "{shape:?}: {cells:?}");
        }
    }
}

// --- properties shared by every row ---------------------------------------

fn all_len_cells() -> Vec<(Shape, Cap<LenStrategy>)> {
    Shape::ALL
        .iter()
        .flat_map(|&s| [(s, len_cap(s, false)), (s, len_cap(s, true))])
        .collect()
}

fn all_contains_cells() -> Vec<(Shape, Cap<ContainsStrategy>)> {
    Shape::ALL
        .iter()
        .flat_map(|&s| {
            [(false, false), (false, true), (true, false), (true, true)]
                .map(|(d, i)| (s, contains_cap(s, d, i)))
        })
        .collect()
}

fn rejects() -> Vec<(Shape, Reject)> {
    let mut out = Vec::new();
    for (s, c) in all_len_cells() {
        if let Cap::Reject(r) = c {
            out.push((s, r));
        }
    }
    for (s, c) in all_contains_cells() {
        if let Cap::Reject(r) = c {
            out.push((s, r));
        }
    }
    out
}

#[test]
fn defer_is_only_for_shapes_without_a_static_answer() {
    for (s, c) in all_len_cells() {
        assert_eq!(
            c.is_decided(),
            !matches!(s, Shape::Iface | Shape::Dynamic),
            "len {s:?}"
        );
    }
    for (s, c) in all_contains_cells() {
        assert_eq!(
            c.is_decided(),
            !matches!(s, Shape::Iface | Shape::Dynamic),
            "in {s:?}"
        );
    }
}

#[test]
fn every_reject_names_the_source_type() {
    for (s, r) in rejects() {
        assert!(
            r.template.contains("{ty}"),
            "{s:?}: {:?} has no {{ty}}",
            r.template
        );
        let msg = r.render("Optional[list[int64]]");
        assert!(msg.contains("Optional[list[int64]]"), "{s:?}: {msg}");
        assert!(!msg.contains("{ty}"), "{s:?}: {msg}");
        // No mangled ZIR names in a template.
        assert!(!r.template.contains('$'), "{s:?}: {}", r.template);
    }
}

#[test]
fn reject_codes_are_pinned() {
    for (s, r) in rejects() {
        let want = match s {
            Shape::Optional => ErrorCode::ZAP4102,
            _ if r.template.starts_with("len()") || r.template.ends_with("has no len()") => {
                ErrorCode::ZAP4024
            }
            Shape::Struct if r.template.contains("__len__") => ErrorCode::ZAP4071,
            _ => ErrorCode::ZAP4072,
        };
        assert_eq!(r.code, want, "{s:?}: {}", r.template);
    }
    // The two Optional cells point at unwrapping.
    for r in [LEN_OPTIONAL, IN_OPTIONAL] {
        assert!(r.template.contains("unwrap it first"));
        assert!(r.template.contains("if x is not None:"));
    }
}

#[test]
fn render_replaces_every_placeholder() {
    let r = Reject {
        code: ErrorCode::ZAP4024,
        template: "{ty} and {ty}",
    };
    assert_eq!(r.render("str"), "str and str");
    assert_eq!(LEN_UNSIZED.render("int64"), "int64 has no len()");
    assert_eq!(
        LEN_OPTIONAL.render("Optional[str]"),
        "len() of a possibly-None value of type Optional[str]: unwrap it first \
         (`match`, `.unwrap()`, or narrow with `if x is not None:`)"
    );
}

#[test]
fn optional_is_never_a_container_or_sized() {
    assert_eq!(len_cap(Shape::Optional, true), Cap::Reject(LEN_OPTIONAL));
    assert_eq!(
        contains_cap(Shape::Optional, true, true),
        Cap::Reject(IN_OPTIONAL)
    );
}

#[test]
fn agreement_class_folds_only_nominal_shapes() {
    for s in Shape::ALL {
        let want = match s {
            Shape::Exception | Shape::Iface | Shape::Struct => Shape::Struct,
            other => other,
        };
        assert_eq!(s.agreement_class(), want, "{s:?}");
    }
}

// --- the sema-side mapping ------------------------------------------------

fn unclassified(n: &str) -> Shape {
    panic!("no Ty::Named expected here, got {n}")
}

fn sig() -> FnSig {
    FnSig {
        params: vec![],
        ret: Ty::Int64,
    }
}

#[test]
fn sema_shape_maps_every_builtin_type() {
    let b = |t: Ty| Box::new(t);
    let cases: Vec<(Ty, Shape)> = vec![
        (Ty::Str, Shape::Str),
        (Ty::Bytes, Shape::Bytes),
        (Ty::ByteArray, Shape::ByteArray),
        (Ty::StrView, Shape::StrView),
        (Ty::BytesView, Shape::BytesView),
        (Ty::List(b(Ty::Int64)), Shape::List),
        (Ty::List(b(Ty::Optional(b(Ty::Str)))), Shape::List),
        (Ty::VarTuple(b(Ty::Int64)), Shape::VarTuple),
        (Ty::Tuple(vec![]), Shape::Tuple),
        (Ty::Tuple(vec![Ty::Int64, Ty::Str]), Shape::Tuple),
        (Ty::Dict(b(Ty::Str), b(Ty::Int64)), Shape::Dict),
        (Ty::Set(b(Ty::Int64)), Shape::Set),
        (Ty::OSet(b(Ty::Int64)), Shape::OSet),
        (Ty::Heap(b(Ty::Int64)), Shape::Heap),
        (Ty::Deque(b(Ty::Int64)), Shape::Deque),
        (Ty::Array(Some(Dtype::F64), Some(1)), Shape::Array),
        (Ty::Array(None, None), Shape::Array),
        (Ty::Range, Shape::Range),
        (Ty::Optional(b(Ty::List(b(Ty::Int64)))), Shape::Optional),
        (Ty::Optional(b(Ty::Str)), Shape::Optional),
        (Ty::Iface("Sh".into(), vec![]), Shape::Iface),
        (Ty::Int64, Shape::Scalar),
        (Ty::Int32, Shape::Scalar),
        (Ty::Int16, Shape::Scalar),
        (Ty::Int8, Shape::Scalar),
        (Ty::Uint8, Shape::Scalar),
        (Ty::Uint16, Shape::Scalar),
        (Ty::Uint32, Shape::Scalar),
        (Ty::Uint64, Shape::Scalar),
        (Ty::Usize, Shape::Scalar),
        (Ty::Float64, Shape::Scalar),
        (Ty::Float32, Shape::Scalar),
        (Ty::Bool, Shape::Scalar),
        (Ty::Char, Shape::Scalar),
        (Ty::Bigint, Shape::Scalar),
        (Ty::Complex, Shape::Scalar),
        (Ty::UntypedInt, Shape::Scalar),
        (Ty::UntypedFloat, Shape::Scalar),
        (Ty::Unit, Shape::Scalar),
        (Ty::Func(Box::new(sig())), Shape::Fn),
        (Ty::CFn(Box::new(sig())), Shape::Fn),
        (Ty::Chan(b(Ty::Int64)), Shape::Chan),
        (Ty::CryptoCtx(CryptoCtxKind::Hash), Shape::Handle),
        (Ty::Unknown, Shape::Dynamic),
        (Ty::Py, Shape::Dynamic),
        (Ty::Any, Shape::Dynamic),
        (Ty::AtomicArray(b(Ty::Int64)), Shape::Other),
        (Ty::ContextVar(b(Ty::Int64)), Shape::Other),
        (Ty::CtxToken, Shape::Other),
        (Ty::TypeVal(b(Ty::Int64)), Shape::Other),
        (Ty::TypeHandle, Shape::Other),
        (Ty::CPtr(b(Ty::CVoid)), Shape::Other),
        (Ty::CStr, Shape::Other),
        (Ty::CVoid, Shape::Other),
        (Ty::Match, Shape::Other),
    ];
    for (ty, want) in cases {
        assert_eq!(sema_shape(&ty, unclassified), want, "{ty:?}");
    }
}

#[test]
fn sema_shape_maps_every_handle_family() {
    // Each handle kind's first variant is enough to pin the family's shape;
    // the shape does not look inside the kind.
    for ty in [
        Ty::NetHandle(NetHandleKind::Socket),
        Ty::TlsHandle(TlsHandleKind::Context),
        Ty::IoHandle(IoHandleKind::Reader),
        Ty::NativeHandle(NativeHandleKind::ZlibCompress),
    ] {
        assert_eq!(sema_shape(&ty, unclassified), Shape::Handle, "{ty:?}");
    }
}

#[test]
fn sema_shape_defers_nominal_names_to_the_classifier() {
    for want in Shape::ALL {
        let got = sema_shape(&Ty::Named("N".into(), vec![Ty::Int64]), |n| {
            assert_eq!(n, "N");
            want
        });
        assert_eq!(got, want);
    }
}

// --- the subscript grids (CAP-2, #2642) -------------------------------------

fn idx_ordinal(i: IndexShape) -> usize {
    match i {
        IndexShape::Int => 0,
        IndexShape::Array => 1,
        IndexShape::Axes => 2,
        IndexShape::Other => 3,
        IndexShape::Dynamic => 4,
    }
}

#[test]
fn index_shape_all_lists_every_index_shape_once_in_order() {
    for (i, s) in IndexShape::ALL.iter().enumerate() {
        assert_eq!(
            idx_ordinal(*s),
            i,
            "{s:?} is out of place in IndexShape::ALL"
        );
    }
    let set: std::collections::HashSet<_> = IndexShape::ALL.into_iter().collect();
    assert_eq!(set.len(), 5);
}

/// The expected index-operand decision for an integer-position container,
/// written out independently of `index_operand_cap`.
fn expected_int_pos(idx: IndexShape) -> Option<Reject> {
    match idx {
        IndexShape::Int => None,
        IndexShape::Dynamic => None,
        IndexShape::Array => Some(INDEX_NOT_INT),
        IndexShape::Axes => Some(INDEX_NOT_INT),
        IndexShape::Other => Some(INDEX_NOT_INT),
    }
}

fn expected_array_pos(idx: IndexShape) -> Option<Reject> {
    match idx {
        IndexShape::Int => None,
        IndexShape::Array => None,
        IndexShape::Axes => None,
        IndexShape::Dynamic => None,
        IndexShape::Other => Some(INDEX_ARRAY_NOT_INT),
    }
}

fn lower_or_idx<S>(s: S, rule: Option<Reject>) -> IndexCell<S> {
    match rule {
        None => Ok(Cap::Lower(s)),
        Some(r) => Err((At::Index, r)),
    }
}

fn expected_get(shape: Shape, idx: IndexShape, dunder: bool) -> IndexCell<IndexGetStrategy> {
    use IndexGetStrategy::*;
    let int = |s| lower_or_idx(s, expected_int_pos(idx));
    let cont = |r| Err((At::Container, r));
    match shape {
        Shape::Str => int(StrCodepoint),
        Shape::Bytes => int(BytesByte),
        Shape::ByteArray => int(ByteArrayByte),
        Shape::StrView => int(StrViewCodepoint),
        Shape::BytesView => int(BytesViewByte),
        Shape::List => int(ListElem),
        Shape::VarTuple => int(ListElem),
        // A fixed tuple's constant index is checked in code (ZAP4050/4051).
        Shape::Tuple => Ok(Cap::Lower(TupleField)),
        // Any key; its type is checked against `K` by assignability.
        Shape::Dict => Ok(Cap::Lower(DictKey)),
        Shape::Set => cont(INDEX_NOT_SUBSCRIPTABLE),
        Shape::OSet => cont(INDEX_NOT_SUBSCRIPTABLE),
        Shape::Heap => cont(INDEX_NOT_SUBSCRIPTABLE),
        Shape::Deque => int(DequeElem),
        Shape::Array => lower_or_idx(ArrayIndex, expected_array_pos(idx)),
        Shape::Range => int(RangeElem),
        Shape::Optional => cont(INDEX_OPTIONAL),
        Shape::Struct if dunder => Ok(Cap::Lower(Dunder)),
        Shape::Struct => cont(INDEX_NO_GETITEM),
        Shape::Exception if dunder => Ok(Cap::Lower(Dunder)),
        Shape::Exception => cont(INDEX_NO_GETITEM),
        Shape::Iface => Ok(Cap::Defer),
        Shape::Scalar => cont(INDEX_NOT_SUBSCRIPTABLE),
        Shape::Fn => cont(INDEX_NOT_SUBSCRIPTABLE),
        Shape::Chan => cont(INDEX_NOT_SUBSCRIPTABLE),
        Shape::Handle => cont(INDEX_NOT_SUBSCRIPTABLE),
        Shape::Dynamic => Ok(Cap::Defer),
        Shape::Other => cont(INDEX_NOT_SUBSCRIPTABLE),
    }
}

fn expected_set(shape: Shape, idx: IndexShape, dunder: bool) -> IndexCell<IndexSetStrategy> {
    use IndexSetStrategy::*;
    let int = |s| lower_or_idx(s, expected_int_pos(idx));
    let cont = |r| Err((At::Container, r));
    match shape {
        Shape::Str => cont(SET_IMMUTABLE),
        Shape::Bytes => cont(SET_IMMUTABLE),
        Shape::ByteArray => int(ByteArrayByte),
        Shape::StrView => cont(SET_IMMUTABLE),
        Shape::BytesView => cont(SET_IMMUTABLE),
        Shape::List => int(ListElem),
        Shape::VarTuple => cont(SET_IMMUTABLE),
        Shape::Tuple => cont(SET_IMMUTABLE),
        Shape::Dict => Ok(Cap::Lower(DictKey)),
        Shape::Set => cont(SET_UNSUPPORTED),
        Shape::OSet => cont(SET_UNSUPPORTED),
        Shape::Heap => cont(SET_UNSUPPORTED),
        Shape::Deque => int(DequeElem),
        Shape::Array => lower_or_idx(ArrayIndex, expected_array_pos(idx)),
        Shape::Range => cont(SET_IMMUTABLE),
        Shape::Optional => cont(INDEX_OPTIONAL),
        Shape::Struct if dunder => Ok(Cap::Lower(Dunder)),
        Shape::Struct => cont(SET_NO_SETITEM),
        Shape::Exception if dunder => Ok(Cap::Lower(Dunder)),
        Shape::Exception => cont(SET_NO_SETITEM),
        Shape::Iface => Ok(Cap::Defer),
        Shape::Scalar => cont(SET_UNSUPPORTED),
        Shape::Fn => cont(SET_UNSUPPORTED),
        Shape::Chan => cont(SET_UNSUPPORTED),
        Shape::Handle => cont(SET_UNSUPPORTED),
        Shape::Dynamic => Ok(Cap::Defer),
        Shape::Other => cont(SET_UNSUPPORTED),
    }
}

fn expected_del(shape: Shape, idx: IndexShape, dunder: bool) -> IndexCell<IndexDelStrategy> {
    use IndexDelStrategy::*;
    let int = |s| lower_or_idx(s, expected_int_pos(idx));
    let cont = |r| Err((At::Container, r));
    match shape {
        Shape::Str => cont(DEL_UNSUPPORTED),
        Shape::Bytes => cont(DEL_UNSUPPORTED),
        Shape::ByteArray => int(ByteArrayByte),
        Shape::StrView => cont(DEL_UNSUPPORTED),
        Shape::BytesView => cont(DEL_UNSUPPORTED),
        Shape::List => int(ListElem),
        Shape::VarTuple => cont(DEL_UNSUPPORTED),
        Shape::Tuple => cont(DEL_UNSUPPORTED),
        Shape::Dict => Ok(Cap::Lower(DictKey)),
        Shape::Set => cont(DEL_UNSUPPORTED),
        Shape::OSet => cont(DEL_UNSUPPORTED),
        Shape::Heap => cont(DEL_UNSUPPORTED),
        Shape::Deque => int(DequeElem),
        Shape::Array => cont(DEL_UNSUPPORTED),
        Shape::Range => cont(DEL_UNSUPPORTED),
        Shape::Optional => cont(INDEX_OPTIONAL),
        Shape::Struct if dunder => Ok(Cap::Lower(Dunder)),
        Shape::Struct => cont(DEL_NO_DELITEM),
        Shape::Exception if dunder => Ok(Cap::Lower(Dunder)),
        Shape::Exception => cont(DEL_NO_DELITEM),
        Shape::Iface => Ok(Cap::Defer),
        Shape::Scalar => cont(DEL_UNSUPPORTED),
        Shape::Fn => cont(DEL_UNSUPPORTED),
        Shape::Chan => cont(DEL_UNSUPPORTED),
        Shape::Handle => cont(DEL_UNSUPPORTED),
        Shape::Dynamic => Ok(Cap::Defer),
        Shape::Other => cont(DEL_UNSUPPORTED),
    }
}

#[test]
fn every_shape_and_index_has_exactly_one_load_decision() {
    for shape in Shape::ALL {
        for idx in IndexShape::ALL {
            for dunder in [false, true] {
                assert_eq!(
                    index_get_cap(shape, idx, dunder),
                    expected_get(shape, idx, dunder),
                    "load cell for {shape:?}[{idx:?}] (has __getitem__ = {dunder})"
                );
            }
        }
    }
}

#[test]
fn every_shape_and_index_has_exactly_one_store_decision() {
    for shape in Shape::ALL {
        for idx in IndexShape::ALL {
            for dunder in [false, true] {
                assert_eq!(
                    index_set_cap(shape, idx, dunder),
                    expected_set(shape, idx, dunder),
                    "store cell for {shape:?}[{idx:?}] (has __setitem__ = {dunder})"
                );
            }
        }
    }
}

#[test]
fn every_shape_and_index_has_exactly_one_del_decision() {
    for shape in Shape::ALL {
        for idx in IndexShape::ALL {
            for dunder in [false, true] {
                assert_eq!(
                    index_del_cap(shape, idx, dunder),
                    expected_del(shape, idx, dunder),
                    "del cell for {shape:?}[{idx:?}] (has __delitem__ = {dunder})"
                );
            }
        }
    }
}

#[test]
fn subscript_dunder_flag_only_matters_for_nominal_shapes() {
    for shape in Shape::ALL {
        let nominal = matches!(shape, Shape::Struct | Shape::Exception);
        for idx in IndexShape::ALL {
            let pairs = [
                (index_get_cap(shape, idx, false) == index_get_cap(shape, idx, true)),
                (index_set_cap(shape, idx, false) == index_set_cap(shape, idx, true)),
                (index_del_cap(shape, idx, false) == index_del_cap(shape, idx, true)),
            ];
            for same in pairs {
                assert_eq!(same, !nominal, "{shape:?}[{idx:?}]");
            }
        }
    }
}

#[test]
fn a_dunder_cell_never_rejects_its_index() {
    // A dunder's parameter type is assignability, checked in code: no index
    // shape is rejected by the table for `__getitem__` / `__setitem__` /
    // `__delitem__`, nor for a dict key or a fixed tuple's constant index.
    for idx in IndexShape::ALL {
        for pos in [IndexPos::Dunder, IndexPos::Key, IndexPos::ConstField] {
            assert_eq!(index_operand_cap(pos, idx), None, "{pos:?} {idx:?}");
        }
    }
}

#[test]
fn a_dynamic_index_is_never_rejected() {
    for pos in [
        IndexPos::Integer,
        IndexPos::ArrayAxes,
        IndexPos::Key,
        IndexPos::ConstField,
        IndexPos::Dunder,
    ] {
        assert_eq!(index_operand_cap(pos, IndexShape::Dynamic), None, "{pos:?}");
    }
}

#[test]
fn store_and_del_are_subsets_of_load() {
    // Anything writable or deletable by position is also readable: no shape
    // lowers a store or a `del` whose load the table rejects.
    for shape in Shape::ALL {
        for idx in IndexShape::ALL {
            for d in [false, true] {
                let load_ok = matches!(index_get_cap(shape, idx, d), Ok(Cap::Lower(_)));
                if shape != Shape::Struct && shape != Shape::Exception {
                    if matches!(index_set_cap(shape, idx, d), Ok(Cap::Lower(_))) {
                        assert!(load_ok, "store without load: {shape:?}[{idx:?}]");
                    }
                    if matches!(index_del_cap(shape, idx, d), Ok(Cap::Lower(_))) {
                        assert!(load_ok, "del without load: {shape:?}[{idx:?}]");
                    }
                }
            }
        }
    }
}

#[test]
fn strategy_index_positions_are_pinned() {
    use IndexGetStrategy as G;
    for (s, p) in [
        (G::ListElem, IndexPos::Integer),
        (G::DequeElem, IndexPos::Integer),
        (G::StrCodepoint, IndexPos::Integer),
        (G::BytesByte, IndexPos::Integer),
        (G::ByteArrayByte, IndexPos::Integer),
        (G::RangeElem, IndexPos::Integer),
        (G::ArrayIndex, IndexPos::ArrayAxes),
        (G::DictKey, IndexPos::Key),
        (G::TupleField, IndexPos::ConstField),
        (G::Dunder, IndexPos::Dunder),
    ] {
        assert_eq!(s.index_pos(), p, "{s:?}");
    }
    use IndexSetStrategy as S;
    for (s, p) in [
        (S::ListElem, IndexPos::Integer),
        (S::DequeElem, IndexPos::Integer),
        (S::ByteArrayByte, IndexPos::Integer),
        (S::ArrayIndex, IndexPos::ArrayAxes),
        (S::DictKey, IndexPos::Key),
        (S::Dunder, IndexPos::Dunder),
    ] {
        assert_eq!(s.index_pos(), p, "{s:?}");
    }
    use IndexDelStrategy as D;
    for (s, p) in [
        (D::ListElem, IndexPos::Integer),
        (D::DequeElem, IndexPos::Integer),
        (D::DictKey, IndexPos::Key),
        (D::ByteArrayByte, IndexPos::Integer),
        (D::Dunder, IndexPos::Dunder),
    ] {
        assert_eq!(s.index_pos(), p, "{s:?}");
    }
}

fn subscript_rejects() -> Vec<(Shape, IndexShape, At, Reject)> {
    let mut out = Vec::new();
    for shape in Shape::ALL {
        for idx in IndexShape::ALL {
            for d in [false, true] {
                for r in [
                    index_get_cap(shape, idx, d).err(),
                    index_set_cap(shape, idx, d).err(),
                    index_del_cap(shape, idx, d).err(),
                ]
                .into_iter()
                .flatten()
                {
                    out.push((shape, idx, r.0, r.1));
                }
            }
        }
    }
    out
}

#[test]
fn subscript_rejects_name_a_source_type_and_pin_their_codes() {
    for (s, i, at, r) in subscript_rejects() {
        assert!(r.template.contains("{ty}"), "{s:?}[{i:?}]: {}", r.template);
        assert!(!r.template.contains('$'), "{s:?}[{i:?}]: {}", r.template);
        let want = match (s, at) {
            (_, At::Index) => ErrorCode::ZAP4024,
            (Shape::Optional, _) => ErrorCode::ZAP4102,
            (Shape::Struct | Shape::Exception, _) => ErrorCode::ZAP4071,
            _ => ErrorCode::ZAP4024,
        };
        assert_eq!(r.code, want, "{s:?}[{i:?}] at {at:?}: {}", r.template);
        if at == At::Index {
            // An index rejection only ever comes from a container the table
            // otherwise lowers by position.
            assert!(
                matches!(
                    s,
                    Shape::Str
                        | Shape::Bytes
                        | Shape::StrView
                        | Shape::BytesView
                        | Shape::ByteArray
                        | Shape::List
                        | Shape::VarTuple
                        | Shape::Deque
                        | Shape::Range
                        | Shape::Array
                ),
                "{s:?}[{i:?}]"
            );
        }
    }
}

#[test]
fn subscript_defer_is_only_for_shapes_without_a_static_answer() {
    for shape in Shape::ALL {
        for idx in IndexShape::ALL {
            for d in [false, true] {
                let undecided = matches!(shape, Shape::Iface | Shape::Dynamic);
                assert_eq!(index_get_cap(shape, idx, d) == Ok(Cap::Defer), undecided);
                assert_eq!(index_set_cap(shape, idx, d) == Ok(Cap::Defer), undecided);
                assert_eq!(index_del_cap(shape, idx, d) == Ok(Cap::Defer), undecided);
            }
        }
    }
}

#[test]
fn optional_is_never_subscriptable() {
    for idx in IndexShape::ALL {
        for d in [false, true] {
            assert_eq!(
                index_get_cap(Shape::Optional, idx, d),
                Err((At::Container, INDEX_OPTIONAL))
            );
            assert_eq!(
                index_set_cap(Shape::Optional, idx, d),
                Err((At::Container, INDEX_OPTIONAL))
            );
            assert_eq!(
                index_del_cap(Shape::Optional, idx, d),
                Err((At::Container, INDEX_OPTIONAL))
            );
        }
    }
    assert!(INDEX_OPTIONAL.template.contains("unwrap it first"));
}

#[test]
fn subscript_reject_messages_render() {
    assert_eq!(
        INDEX_NOT_INT.render("str"),
        "indices must be integers, not str"
    );
    assert_eq!(
        INDEX_ARRAY_NOT_INT.render("str"),
        "array indices must be integers (or an array mask / gather), not str"
    );
    assert_eq!(
        INDEX_NO_GETITEM.render("P"),
        "type 'P' does not support operator '[]': it must define '__getitem__' \
         (the 'Index' operator interface, D-0047)"
    );
    assert_eq!(
        SET_IMMUTABLE.render("str"),
        "a value of type str is immutable and does not support item assignment (`x[i] = v`)"
    );
}

fn tier1(n: &str) -> Option<bool> {
    match n {
        "Color" => Some(true),
        "P" => Some(false),
        _ => None,
    }
}

#[test]
fn sema_index_shape_maps_every_index_type() {
    let b = |t: Ty| Box::new(t);
    for (ty, want) in [
        (Ty::Int64, IndexShape::Int),
        (Ty::Int32, IndexShape::Int),
        (Ty::Int16, IndexShape::Int),
        (Ty::Int8, IndexShape::Int),
        (Ty::Uint8, IndexShape::Int),
        (Ty::Uint16, IndexShape::Int),
        (Ty::Uint32, IndexShape::Int),
        (Ty::Uint64, IndexShape::Int),
        (Ty::Usize, IndexShape::Int),
        (Ty::Bool, IndexShape::Int),
        (Ty::UntypedInt, IndexShape::Int),
        (Ty::Named("Color".into(), vec![]), IndexShape::Int),
        (Ty::Named("P".into(), vec![]), IndexShape::Other),
        (Ty::Named("T".into(), vec![]), IndexShape::Dynamic),
        (Ty::Array(Some(Dtype::Bool), Some(1)), IndexShape::Array),
        (Ty::Array(None, None), IndexShape::Array),
        (Ty::Unknown, IndexShape::Dynamic),
        (Ty::Py, IndexShape::Dynamic),
        (Ty::Any, IndexShape::Dynamic),
        (Ty::Str, IndexShape::Other),
        (Ty::Char, IndexShape::Other),
        (Ty::Bigint, IndexShape::Other),
        (Ty::Float64, IndexShape::Other),
        (Ty::Float32, IndexShape::Other),
        (Ty::UntypedFloat, IndexShape::Other),
        (Ty::Complex, IndexShape::Other),
        (Ty::Bytes, IndexShape::Other),
        (Ty::Optional(b(Ty::Int64)), IndexShape::Other),
        (Ty::List(b(Ty::Int64)), IndexShape::Other),
        (Ty::Tuple(vec![Ty::Int64, Ty::Int64]), IndexShape::Other),
    ] {
        assert_eq!(sema_index_shape(&ty, false, tier1), want, "{ty:?}");
    }
    // A tuple / slice-spec index expression is a multi-axis subscript,
    // whatever its type.
    for ty in [Ty::Int64, Ty::Tuple(vec![Ty::Int64]), Ty::Unknown, Ty::Str] {
        assert_eq!(
            sema_index_shape(&ty, true, tier1),
            IndexShape::Axes,
            "{ty:?}"
        );
    }
}

// --- the slice grid (CAP-3, #2643) ----------------------------------------

fn form_ordinal(f: SliceForm) -> usize {
    match f {
        SliceForm::Unit => 0,
        SliceForm::Stepped => 1,
    }
}

#[test]
fn slice_form_all_lists_every_form_once_in_order() {
    for (i, f) in SliceForm::ALL.iter().enumerate() {
        assert_eq!(
            form_ordinal(*f),
            i,
            "{f:?} is out of place in SliceForm::ALL"
        );
    }
    let set: std::collections::HashSet<_> = SliceForm::ALL.into_iter().collect();
    assert_eq!(set.len(), 2);
}

/// The expected bound decision, written out independently of
/// `slice_bound_cap`: every strategy takes integer bounds only.
fn expected_bound(bound: IndexShape) -> Option<Reject> {
    match bound {
        IndexShape::Int => None,
        IndexShape::Dynamic => None,
        IndexShape::Array => Some(SLICE_BOUND_NOT_INT),
        IndexShape::Axes => Some(SLICE_BOUND_NOT_INT),
        IndexShape::Other => Some(SLICE_BOUND_NOT_INT),
    }
}

fn expected_slice_get(
    shape: Shape,
    form: SliceForm,
    bound: IndexShape,
) -> IndexCell<SliceGetStrategy> {
    use SliceGetStrategy::*;
    let ok = |s| lower_or_idx(s, expected_bound(bound));
    let cont = |r| Err((At::Container, r));
    let unit = form == SliceForm::Unit;
    match shape {
        Shape::Str => ok(StrCodepoints),
        Shape::Bytes => ok(BytesBytes),
        Shape::ByteArray => ok(ByteArrayBytes),
        Shape::StrView if unit => ok(StrViewSub),
        Shape::StrView => ok(StrViewCopy),
        Shape::BytesView if unit => ok(BytesViewSub),
        Shape::BytesView => ok(BytesViewCopy),
        Shape::List => ok(ListCopy),
        Shape::VarTuple => ok(VarTupleCopy),
        Shape::Tuple => ok(TupleStatic),
        Shape::Dict => cont(SLICE_NOT_SLICEABLE),
        Shape::Set => cont(SLICE_NOT_SLICEABLE),
        Shape::OSet => cont(SLICE_NOT_SLICEABLE),
        Shape::Heap => cont(SLICE_NOT_SLICEABLE),
        Shape::Deque => cont(SLICE_NOT_SLICEABLE),
        Shape::Array => ok(ArrayView),
        Shape::Range => ok(RangeSub),
        Shape::Optional => cont(SLICE_OPTIONAL),
        Shape::Struct => cont(SLICE_STRUCT),
        Shape::Exception => cont(SLICE_STRUCT),
        Shape::Iface => Ok(Cap::Defer),
        Shape::Scalar => cont(SLICE_NOT_SLICEABLE),
        Shape::Fn => cont(SLICE_NOT_SLICEABLE),
        Shape::Chan => cont(SLICE_NOT_SLICEABLE),
        Shape::Handle => cont(SLICE_NOT_SLICEABLE),
        Shape::Dynamic => Ok(Cap::Defer),
        Shape::Other => cont(SLICE_NOT_SLICEABLE),
    }
}

fn expected_slice_set(
    shape: Shape,
    _form: SliceForm,
    bound: IndexShape,
) -> IndexCell<SliceSetStrategy> {
    let cont = |r| Err((At::Container, r));
    match shape {
        Shape::Str => cont(SLICE_SET_IMMUTABLE),
        Shape::Bytes => cont(SLICE_SET_IMMUTABLE),
        Shape::ByteArray => lower_or_idx(SliceSetStrategy::ByteArraySplice, expected_bound(bound)),
        Shape::StrView => cont(SLICE_SET_IMMUTABLE),
        Shape::BytesView => cont(SLICE_SET_IMMUTABLE),
        Shape::List => lower_or_idx(SliceSetStrategy::ListSplice, expected_bound(bound)),
        Shape::VarTuple => cont(SLICE_SET_IMMUTABLE),
        Shape::Tuple => cont(SLICE_SET_IMMUTABLE),
        Shape::Dict => cont(SLICE_SET_UNSUPPORTED),
        Shape::Set => cont(SLICE_SET_UNSUPPORTED),
        Shape::OSet => cont(SLICE_SET_UNSUPPORTED),
        Shape::Heap => cont(SLICE_SET_UNSUPPORTED),
        Shape::Deque => cont(SLICE_SET_UNSUPPORTED),
        Shape::Array => lower_or_idx(SliceSetStrategy::ArrayRegion, expected_bound(bound)),
        Shape::Range => cont(SLICE_SET_IMMUTABLE),
        Shape::Optional => cont(SLICE_OPTIONAL),
        Shape::Struct => cont(SLICE_STRUCT),
        Shape::Exception => cont(SLICE_STRUCT),
        Shape::Iface => Ok(Cap::Defer),
        Shape::Scalar => cont(SLICE_SET_UNSUPPORTED),
        Shape::Fn => cont(SLICE_SET_UNSUPPORTED),
        Shape::Chan => cont(SLICE_SET_UNSUPPORTED),
        Shape::Handle => cont(SLICE_SET_UNSUPPORTED),
        Shape::Dynamic => Ok(Cap::Defer),
        Shape::Other => cont(SLICE_SET_UNSUPPORTED),
    }
}

fn expected_slice_del(
    shape: Shape,
    _form: SliceForm,
    bound: IndexShape,
) -> IndexCell<SliceDelStrategy> {
    let cont = |r| Err((At::Container, r));
    match shape {
        Shape::Str => cont(SLICE_DEL_IMMUTABLE),
        Shape::Bytes => cont(SLICE_DEL_IMMUTABLE),
        Shape::ByteArray => lower_or_idx(SliceDelStrategy::ByteArrayDel, expected_bound(bound)),
        Shape::StrView => cont(SLICE_DEL_IMMUTABLE),
        Shape::BytesView => cont(SLICE_DEL_IMMUTABLE),
        Shape::List => lower_or_idx(SliceDelStrategy::ListDel, expected_bound(bound)),
        Shape::VarTuple => cont(SLICE_DEL_IMMUTABLE),
        Shape::Tuple => cont(SLICE_DEL_IMMUTABLE),
        Shape::Dict => cont(SLICE_DEL_UNSUPPORTED),
        Shape::Set => cont(SLICE_DEL_UNSUPPORTED),
        Shape::OSet => cont(SLICE_DEL_UNSUPPORTED),
        Shape::Heap => cont(SLICE_DEL_UNSUPPORTED),
        Shape::Deque => cont(SLICE_DEL_UNSUPPORTED),
        Shape::Array => cont(SLICE_DEL_UNSUPPORTED),
        Shape::Range => cont(SLICE_DEL_IMMUTABLE),
        Shape::Optional => cont(SLICE_OPTIONAL),
        Shape::Struct => cont(SLICE_STRUCT),
        Shape::Exception => cont(SLICE_STRUCT),
        Shape::Iface => Ok(Cap::Defer),
        Shape::Scalar => cont(SLICE_DEL_UNSUPPORTED),
        Shape::Fn => cont(SLICE_DEL_UNSUPPORTED),
        Shape::Chan => cont(SLICE_DEL_UNSUPPORTED),
        Shape::Handle => cont(SLICE_DEL_UNSUPPORTED),
        Shape::Dynamic => Ok(Cap::Defer),
        Shape::Other => cont(SLICE_DEL_UNSUPPORTED),
    }
}

#[test]
fn every_shape_form_and_bound_has_exactly_one_slice_del_decision() {
    for shape in Shape::ALL {
        for form in SliceForm::ALL {
            for bound in IndexShape::ALL {
                assert_eq!(
                    slice_del_cap(shape, form, bound),
                    expected_slice_del(shape, form, bound),
                    "slice del cell for {shape:?}[{bound:?}] ({form:?})"
                );
            }
        }
    }
}

#[test]
fn slice_del_lowers_exactly_where_slice_store_lowers() {
    // #2683: every container that splices a slice also deletes one (a
    // deletion is the splice of an empty right-hand side, plus the extended
    // form), and no other container does.
    for shape in Shape::ALL {
        for form in SliceForm::ALL {
            for bound in IndexShape::ALL {
                let del = matches!(slice_del_cap(shape, form, bound), Ok(Cap::Lower(_)));
                let set = matches!(slice_set_cap(shape, form, bound), Ok(Cap::Lower(_)));
                let array = shape == Shape::Array;
                assert_eq!(del, set && !array, "{shape:?}[{bound:?}] ({form:?})");
            }
        }
    }
}

#[test]
fn mutable_byte_and_list_sequences_take_every_mutation_row() {
    // #2669 / #2671 / #2683: `list` and `bytearray` lower element store,
    // element del, slice store and slice del; the immutable byte sequences
    // lower none of them. A numeric array stores into a fixed-shape region
    // but never deletes (NumPy).
    for shape in [Shape::List, Shape::ByteArray] {
        assert!(matches!(
            index_set_container_cap(shape, false),
            Cap::Lower(_)
        ));
        assert!(matches!(
            index_del_container_cap(shape, false),
            Cap::Lower(_)
        ));
        for form in SliceForm::ALL {
            assert!(matches!(
                slice_set_container_cap(shape, form),
                Cap::Lower(_)
            ));
            assert!(matches!(
                slice_del_container_cap(shape, form),
                Cap::Lower(_)
            ));
        }
    }
    assert!(matches!(
        index_set_container_cap(Shape::Array, false),
        Cap::Lower(_)
    ));
    assert!(matches!(
        index_del_container_cap(Shape::Array, false),
        Cap::Reject(_)
    ));
    for form in SliceForm::ALL {
        assert_eq!(
            slice_set_container_cap(Shape::Array, form),
            Cap::Lower(SliceSetStrategy::ArrayRegion)
        );
        assert!(matches!(
            slice_del_container_cap(Shape::Array, form),
            Cap::Reject(_)
        ));
    }
    for shape in [Shape::Bytes, Shape::BytesView, Shape::Str, Shape::StrView] {
        assert!(matches!(
            index_set_container_cap(shape, false),
            Cap::Reject(_)
        ));
        assert!(matches!(
            index_del_container_cap(shape, false),
            Cap::Reject(_)
        ));
        for form in SliceForm::ALL {
            assert!(matches!(
                slice_set_container_cap(shape, form),
                Cap::Reject(_)
            ));
            assert!(matches!(
                slice_del_container_cap(shape, form),
                Cap::Reject(_)
            ));
        }
    }
}

#[test]
fn every_shape_form_and_bound_has_exactly_one_slice_load_decision() {
    for shape in Shape::ALL {
        for form in SliceForm::ALL {
            for bound in IndexShape::ALL {
                assert_eq!(
                    slice_get_cap(shape, form, bound),
                    expected_slice_get(shape, form, bound),
                    "slice load cell for {shape:?}[{bound:?}] ({form:?})"
                );
            }
        }
    }
}

#[test]
fn every_shape_form_and_bound_has_exactly_one_slice_store_decision() {
    for shape in Shape::ALL {
        for form in SliceForm::ALL {
            for bound in IndexShape::ALL {
                assert_eq!(
                    slice_set_cap(shape, form, bound),
                    expected_slice_set(shape, form, bound),
                    "slice store cell for {shape:?}[{bound:?}] ({form:?})"
                );
            }
        }
    }
}

#[test]
fn the_slice_form_only_matters_for_a_view() {
    for shape in Shape::ALL {
        let view = matches!(shape, Shape::StrView | Shape::BytesView);
        for bound in IndexShape::ALL {
            let same_get = slice_get_cap(shape, SliceForm::Unit, bound)
                == slice_get_cap(shape, SliceForm::Stepped, bound);
            // A view's unit slice is a sub-view and its stepped slice a copy
            // (#2670); a rejected bound is rejected the same in both forms.
            let differs = view && expected_bound(bound).is_none();
            assert_eq!(same_get, !differs, "{shape:?}[{bound:?}]");
            // A stepped list store is an extended-slice assignment, lowered
            // by the same runtime call; no store cell reads the form.
            assert_eq!(
                slice_set_cap(shape, SliceForm::Unit, bound),
                slice_set_cap(shape, SliceForm::Stepped, bound),
                "{shape:?}[{bound:?}]"
            );
            assert_eq!(
                slice_del_cap(shape, SliceForm::Unit, bound),
                slice_del_cap(shape, SliceForm::Stepped, bound),
                "{shape:?}[{bound:?}]"
            );
        }
    }
}

#[test]
fn slice_bounds_are_integers_for_every_strategy() {
    for pos in [SliceBoundPos::Integer, SliceBoundPos::ConstInteger] {
        for bound in IndexShape::ALL {
            assert_eq!(
                slice_bound_cap(pos, bound),
                expected_bound(bound),
                "{pos:?} {bound:?}"
            );
        }
    }
}

#[test]
fn slice_strategy_bound_positions_are_pinned() {
    use SliceGetStrategy as G;
    for (s, p) in [
        (G::StrCodepoints, SliceBoundPos::Integer),
        (G::BytesBytes, SliceBoundPos::Integer),
        (G::ByteArrayBytes, SliceBoundPos::Integer),
        (G::ListCopy, SliceBoundPos::Integer),
        (G::VarTupleCopy, SliceBoundPos::Integer),
        (G::ArrayView, SliceBoundPos::Integer),
        (G::TupleStatic, SliceBoundPos::ConstInteger),
        (G::StrViewSub, SliceBoundPos::Integer),
        (G::BytesViewSub, SliceBoundPos::Integer),
        (G::StrViewCopy, SliceBoundPos::Integer),
        (G::BytesViewCopy, SliceBoundPos::Integer),
    ] {
        assert_eq!(s.bound_pos(), p, "{s:?}");
    }
    for s in [
        SliceSetStrategy::ListSplice,
        SliceSetStrategy::ByteArraySplice,
        SliceSetStrategy::ArrayRegion,
    ] {
        assert_eq!(s.bound_pos(), SliceBoundPos::Integer, "{s:?}");
    }
    for s in [SliceDelStrategy::ListDel, SliceDelStrategy::ByteArrayDel] {
        assert_eq!(s.bound_pos(), SliceBoundPos::Integer, "{s:?}");
    }
}

#[test]
fn slice_store_is_a_subset_of_slice_load() {
    for shape in Shape::ALL {
        for form in SliceForm::ALL {
            for bound in IndexShape::ALL {
                if matches!(slice_set_cap(shape, form, bound), Ok(Cap::Lower(_))) {
                    assert!(
                        matches!(slice_get_cap(shape, form, bound), Ok(Cap::Lower(_))),
                        "slice store without slice load: {shape:?}[{bound:?}] ({form:?})"
                    );
                }
            }
        }
    }
}

#[test]
fn slice_load_lowers_exactly_where_index_load_lowers_by_position() {
    // Every shape that slices is a sequence: it reads an element by position
    // (a borrowed view too, since #2668) or is a fixed tuple. Nothing slices
    // that is not a sequence.
    for shape in Shape::ALL {
        if matches!(
            slice_get_cap(shape, SliceForm::Unit, IndexShape::Int),
            Ok(Cap::Lower(_))
        ) {
            let by_pos = matches!(
                index_get_container_cap(shape, false),
                Cap::Lower(s) if matches!(s.index_pos(), IndexPos::Integer
                    | IndexPos::ArrayAxes | IndexPos::ConstField)
            );
            assert!(by_pos, "{shape:?} slices but is not a sequence");
        }
    }
}

fn slice_rejects() -> Vec<(Shape, SliceForm, IndexShape, At, Reject)> {
    let mut out = Vec::new();
    for shape in Shape::ALL {
        for form in SliceForm::ALL {
            for bound in IndexShape::ALL {
                for r in [
                    slice_get_cap(shape, form, bound).err(),
                    slice_set_cap(shape, form, bound).err(),
                    slice_del_cap(shape, form, bound).err(),
                ]
                .into_iter()
                .flatten()
                {
                    out.push((shape, form, bound, r.0, r.1));
                }
            }
        }
    }
    out
}

#[test]
fn slice_rejects_name_a_source_type_and_pin_their_codes() {
    let all = slice_rejects();
    assert!(!all.is_empty());
    for (s, f, b, at, r) in all {
        assert!(
            r.template.contains("{ty}"),
            "{s:?}[{b:?}] {f:?}: {}",
            r.template
        );
        assert!(
            !r.template.contains('$'),
            "{s:?}[{b:?}] {f:?}: {}",
            r.template
        );
        let want = match (s, at) {
            (_, At::Index) => ErrorCode::ZAP4024,
            (Shape::Optional, _) => ErrorCode::ZAP4102,
            (Shape::Struct | Shape::Exception, _) => ErrorCode::ZAP4071,
            _ => ErrorCode::ZAP4024,
        };
        assert_eq!(r.code, want, "{s:?}[{b:?}] {f:?} at {at:?}: {}", r.template);
        if at == At::Index {
            assert_eq!(r, SLICE_BOUND_NOT_INT, "{s:?}[{b:?}]");
        }
    }
}

#[test]
fn slice_defer_is_only_for_shapes_without_a_static_answer() {
    for shape in Shape::ALL {
        let undecided = matches!(shape, Shape::Iface | Shape::Dynamic);
        for form in SliceForm::ALL {
            for bound in IndexShape::ALL {
                assert_eq!(
                    slice_get_cap(shape, form, bound) == Ok(Cap::Defer),
                    undecided
                );
                assert_eq!(
                    slice_set_cap(shape, form, bound) == Ok(Cap::Defer),
                    undecided
                );
                assert_eq!(
                    slice_del_cap(shape, form, bound) == Ok(Cap::Defer),
                    undecided
                );
            }
        }
    }
}

#[test]
fn optional_is_never_sliceable() {
    for form in SliceForm::ALL {
        for bound in IndexShape::ALL {
            assert_eq!(
                slice_get_cap(Shape::Optional, form, bound),
                Err((At::Container, SLICE_OPTIONAL))
            );
            assert_eq!(
                slice_set_cap(Shape::Optional, form, bound),
                Err((At::Container, SLICE_OPTIONAL))
            );
            assert_eq!(
                slice_del_cap(Shape::Optional, form, bound),
                Err((At::Container, SLICE_OPTIONAL))
            );
        }
    }
    assert!(SLICE_OPTIONAL.template.contains("unwrap it first"));
}

#[test]
fn slice_reject_messages_render() {
    assert_eq!(
        SLICE_BOUND_NOT_INT.render("float64"),
        "slice indices must be integers or None, not float64"
    );
    assert_eq!(
        SLICE_NOT_SLICEABLE.render("dict[str, int64]"),
        "a value of type dict[str, int64] cannot be sliced"
    );
    assert_eq!(
        SLICE_STRUCT.render("P"),
        "type 'P' does not support slicing: a slice cannot be passed to \
         '__getitem__' / '__setitem__' yet (no slice objects, #1391)"
    );
    assert_eq!(
        SLICE_SET_IMMUTABLE.render("str"),
        "a value of type str is immutable and does not support slice assignment (`x[a:b] = ys`)"
    );
    assert_eq!(
        SLICE_DEL_IMMUTABLE.render("bytes"),
        "a value of type bytes is immutable and does not support slice deletion (`del x[a:b]`)"
    );
    assert_eq!(
        SLICE_DEL_UNSUPPORTED.render("deque[int64]"),
        "a value of type deque[int64] does not support slice deletion (`del x[a:b]`)"
    );
}

#[test]
fn a_view_reads_like_its_owning_type() {
    // #2668 / #2670 / #2676 / #2677: on every read row a `strview` takes the
    // `str` cell's view twin and a `bytesview` the `bytes` cell's, with the
    // same index position, bound position and element type. Writes stay
    // rejected (a view is read-only).
    use IndexGetStrategy as I;
    use IterStrategy as It;
    use SliceGetStrategy as G;
    for (view, owner, idx, it) in [
        (
            Shape::StrView,
            Shape::Str,
            I::StrViewCodepoint,
            It::StrViewCodepoints,
        ),
        (
            Shape::BytesView,
            Shape::Bytes,
            I::BytesViewByte,
            It::BytesViewBytes,
        ),
    ] {
        let Cap::Lower(owner_idx) = index_get_container_cap(owner, false) else {
            panic!("{owner:?} indexes")
        };
        assert_eq!(index_get_container_cap(view, false), Cap::Lower(idx));
        assert_eq!(idx.index_pos(), owner_idx.index_pos(), "{view:?}");
        for i in IndexShape::ALL {
            assert_eq!(
                index_get_cap(view, i, false).map(|c| matches!(c, Cap::Lower(_))),
                index_get_cap(owner, i, false).map(|c| matches!(c, Cap::Lower(_))),
                "{view:?}[{i:?}]"
            );
        }
        let Cap::Lower(owner_it) = iter_cap(owner, false) else {
            panic!("{owner:?} iterates")
        };
        assert_eq!(iter_cap(view, false), Cap::Lower(it));
        assert_eq!(it.elem(), owner_it.elem(), "{view:?}");
        let copy = if view == Shape::StrView {
            G::StrViewCopy
        } else {
            G::BytesViewCopy
        };
        assert_eq!(
            slice_get_container_cap(view, SliceForm::Stepped),
            Cap::Lower(copy)
        );
        for form in SliceForm::ALL {
            assert!(matches!(
                slice_set_container_cap(view, form),
                Cap::Reject(_)
            ));
        }
        assert!(matches!(
            index_set_container_cap(view, false),
            Cap::Reject(_)
        ));
        assert!(matches!(
            index_del_container_cap(view, false),
            Cap::Reject(_)
        ));
    }
}

// --- static tuple slices --------------------------------------------------

/// CPython's `range(len)[slice(lo, hi, step)]`, the reference the static
/// tuple slice must reproduce.
fn python_slice(len: usize, lo: Option<i64>, hi: Option<i64>, step: Option<i64>) -> Vec<usize> {
    let n = len as i64;
    let step = step.unwrap_or(1);
    assert_ne!(step, 0);
    let norm = |v: i64| if v < 0 { v + n } else { v };
    let (start, stop) = if step > 0 {
        (
            lo.map(|v| norm(v).clamp(0, n)).unwrap_or(0),
            hi.map(|v| norm(v).clamp(0, n)).unwrap_or(n),
        )
    } else {
        (
            lo.map(|v| norm(v).clamp(-1, n - 1)).unwrap_or(n - 1),
            hi.map(|v| norm(v).clamp(-1, n - 1)).unwrap_or(-1),
        )
    };
    let mut out = Vec::new();
    let mut i = start;
    while (step > 0 && i < stop) || (step < 0 && i > stop) {
        out.push(i as usize);
        i += step;
    }
    out
}

#[test]
fn static_slice_indices_pins_python_cases() {
    let s = static_slice_indices;
    assert_eq!(s(3, None, None, None), Some(vec![0, 1, 2]));
    assert_eq!(s(3, Some(1), None, None), Some(vec![1, 2]));
    assert_eq!(s(3, None, Some(2), None), Some(vec![0, 1]));
    assert_eq!(s(3, Some(-2), None, None), Some(vec![1, 2]));
    assert_eq!(s(3, None, Some(-1), None), Some(vec![0, 1]));
    assert_eq!(s(3, None, None, Some(-1)), Some(vec![2, 1, 0]));
    assert_eq!(s(5, None, None, Some(2)), Some(vec![0, 2, 4]));
    assert_eq!(s(5, Some(4), Some(0), Some(-2)), Some(vec![4, 2]));
    assert_eq!(s(3, Some(10), Some(20), None), Some(vec![]));
    assert_eq!(s(3, Some(-10), Some(10), None), Some(vec![0, 1, 2]));
    assert_eq!(s(3, Some(2), Some(1), None), Some(vec![]));
    assert_eq!(s(0, None, None, None), Some(vec![]));
    assert_eq!(s(0, None, None, Some(-1)), Some(vec![]));
    assert_eq!(s(3, None, None, Some(0)), None);
    assert_eq!(s(3, Some(1), Some(2), Some(0)), None);
    // Extreme constants clamp instead of overflowing.
    assert_eq!(
        s(3, Some(i64::MIN), Some(i64::MAX), None),
        Some(vec![0, 1, 2])
    );
    assert_eq!(
        s(3, Some(i64::MAX), Some(i64::MIN), Some(-1)),
        Some(vec![2, 1, 0])
    );
    assert_eq!(s(3, None, None, Some(i64::MAX)), Some(vec![0]));
    assert_eq!(s(3, None, None, Some(i64::MIN)), Some(vec![2]));
}

#[test]
fn static_slice_indices_matches_python_on_every_small_case() {
    let bounds: Vec<Option<i64>> = std::iter::once(None).chain((-6..=6).map(Some)).collect();
    for len in 0..=5usize {
        for &lo in &bounds {
            for &hi in &bounds {
                for step in [
                    None,
                    Some(1),
                    Some(2),
                    Some(3),
                    Some(-1),
                    Some(-2),
                    Some(-4),
                ] {
                    assert_eq!(
                        static_slice_indices(len, lo, hi, step),
                        Some(python_slice(len, lo, hi, step)),
                        "len {len} [{lo:?}:{hi:?}:{step:?}]"
                    );
                }
            }
        }
    }
}

// --- the in probe rule (#2667, #2679, #2700) ------------------------------

fn expected_probe(s: ContainsStrategy, p: ProbeShape) -> Option<Result<ProbeUse, ProbeReject>> {
    use ContainsStrategy as C;
    use ProbeShape as P;
    let byte_like = matches!(s, C::BytesProbe | C::ByteArrayScan | C::BytesViewProbe);
    if byte_like {
        return Some(match p {
            P::Int | P::Bool => Ok(ProbeUse::ByteValue),
            P::BytesLike => Ok(ProbeUse::Subsequence),
            P::Dynamic => Ok(ProbeUse::Dynamic),
            P::Float => Err(ProbeReject::NotByte),
            P::Array => Err(ProbeReject::NotByte),
            P::Other => Err(ProbeReject::NotByte),
        });
    }
    if s == C::ArrayScan {
        return Some(match p {
            P::Int | P::Bool | P::Float => Ok(ProbeUse::ArrayScalar),
            P::Array => Err(ProbeReject::ArrayProbe),
            P::Dynamic => Ok(ProbeUse::Dynamic),
            P::BytesLike => Err(ProbeReject::NotReal),
            P::Other => Err(ProbeReject::NotReal),
        });
    }
    None
}

#[test]
fn every_in_strategy_has_exactly_one_probe_decision() {
    for shape in Shape::ALL {
        for dunder in [false, true] {
            for iterable in [false, true] {
                let Cap::Lower(s) = contains_cap(shape, dunder, iterable) else {
                    continue;
                };
                for p in ProbeShape::ALL {
                    assert_eq!(
                        contains_probe_cap(s, p),
                        expected_probe(s, p),
                        "probe cell ({s:?}, {p:?})"
                    );
                }
            }
        }
    }
}

#[test]
fn every_byte_like_container_takes_the_same_probes() {
    use ContainsStrategy as C;
    for p in ProbeShape::ALL {
        let cells =
            [C::BytesProbe, C::ByteArrayScan, C::BytesViewProbe].map(|s| contains_probe_cap(s, p));
        assert!(cells.iter().all(|c| *c == cells[0]), "{p:?}: {cells:?}");
    }
}

#[test]
fn probe_rejects_render_the_container_and_the_probe() {
    let m = ProbeReject::NotByte.render("bytearray", "str");
    assert!(m.starts_with("'in <bytearray>'"), "{m}");
    assert!(m.contains("bytes, bytearray or a bytesview"), "{m}");
    assert!(m.ends_with("found str"), "{m}");
    let m = ProbeReject::NotReal.render("array", "complex");
    assert!(
        m.contains("'in <array>'") && m.contains("(a == x).any()"),
        "{m}"
    );
    assert!(m.ends_with("found complex"), "{m}");
    let m = ProbeReject::ArrayProbe.render("array", "array[f64]");
    assert!(
        m.contains("found array[f64]") && m.contains("a == b"),
        "{m}"
    );
    assert!(m.contains("any("), "{m}");
}

// --- fixed-tuple constants (#2672, #2699) ---------------------------------

fn fold(src: &str) -> Option<i64> {
    fold_with(src, &|n| match n {
        "t" => Some(4),
        "e" => Some(0),
        _ => None,
    })
}

fn fold_with(src: &str, len_of: &dyn Fn(&str) -> Option<usize>) -> Option<i64> {
    let (e, perrs) = zapc_syntax::parser::parse_expr_fragment(src, 0);
    assert!(perrs.is_empty(), "{src}: {perrs:?}");
    const_tuple_int(&e, len_of)
}

#[test]
fn const_tuple_int_folds_python_integer_arithmetic() {
    for (src, want) in [
        ("0", 0),
        ("7", 7),
        ("1_000", 1000),
        ("0x1f", 31),
        ("0X1F", 31),
        ("0o17", 15),
        ("0b101", 5),
        ("9223372036854775807", i64::MAX),
        ("True", 1),
        ("False", 0),
        ("-1", -1),
        ("+2", 2),
        ("-(3)", -3),
        ("--3", 3),
        ("-+3", -3),
        ("1 + 2", 3),
        ("1 - 5", -4),
        ("3 * -2", -6),
        ("7 // 2", 3),
        ("-7 // 2", -4),
        ("7 // -2", -4),
        ("-7 // -2", 3),
        ("6 // 3", 2),
        ("-6 // 3", -2),
        ("7 % 3", 1),
        ("-7 % 3", 2),
        ("7 % -3", -2),
        ("-7 % -3", -1),
        ("6 % -3", 0),
        ("2 ** 10", 1024),
        ("(-2) ** 3", -8),
        ("5 ** 0", 1),
        ("True + True", 2),
        ("True * 5", 5),
        ("len(t)", 4),
        ("len(t) - 1", 3),
        ("-len(t)", -4),
        ("len(e)", 0),
        ("len(t) // 2 + len(e)", 2),
        ("(1 + 2) * (3 - 1)", 6),
        ("-9223372036854775807 - 1", i64::MIN),
    ] {
        assert_eq!(fold(src), Some(want), "{src}");
    }
}

#[test]
fn const_tuple_int_does_not_fold_the_rest() {
    for src in [
        "k",
        "k + 1",
        "-k",
        "len(xs)",
        "len(t, e)",
        "len(*t)",
        "len()",
        "len(\"ab\")",
        "f()",
        "f(t)",
        "1 // 0",
        "1 % 0",
        "2 ** -1",
        "2 ** 64",
        "9223372036854775808",
        "9223372036854775807 + 1",
        "-9223372036854775807 - 2",
        "3037000500 * 3037000500",
        "1 << 1",
        "1 | 2",
        "1 & 1",
        "~1",
        "not True",
        "1 / 1",
        "1.0",
        "None",
        "\"1\"",
        "t[0]",
        "1 if True else 2",
    ] {
        assert_eq!(fold(src), None, "{src}");
    }
    // `i64::MIN // -1` overflows.
    assert_eq!(fold("(-9223372036854775807 - 1) // -1"), None);
    assert_eq!(fold("(-9223372036854775807 - 1) % -1"), None);
}

#[test]
fn const_tuple_int_floor_ops_match_python_on_a_grid() {
    for a in -9i64..=9 {
        for b in -4i64..=4 {
            if b == 0 {
                continue;
            }
            let q = (a as f64 / b as f64).floor() as i64;
            let r = a - b * q;
            assert_eq!(fold(&format!("({a}) // ({b})")), Some(q), "{a} // {b}");
            assert_eq!(fold(&format!("({a}) % ({b})")), Some(r), "{a} % {b}");
        }
    }
}

#[test]
fn const_tuple_int_len_reads_only_a_fixed_tuple_binding() {
    let none = |_: &str| None;
    assert_eq!(fold_with("len(t)", &none), None);
    assert_eq!(fold_with("len(t)", &|_| Some(usize::MAX)), None);
    assert_eq!(fold_with("len(u)", &|n| (n == "u").then_some(2)), Some(2));
}

#[test]
fn static_tuple_index_counts_negative_from_the_end() {
    let s = static_tuple_index;
    assert_eq!(s(4, 0), Some(0));
    assert_eq!(s(4, 3), Some(3));
    assert_eq!(s(4, 4), None);
    assert_eq!(s(4, -1), Some(3));
    assert_eq!(s(4, -4), Some(0));
    assert_eq!(s(4, -5), None);
    assert_eq!(s(0, 0), None);
    assert_eq!(s(0, -1), None);
    assert_eq!(s(1, -1), Some(0));
    assert_eq!(s(4, i64::MAX), None);
    assert_eq!(s(4, i64::MIN), None);
    // Python: every in-range k, positive or negative, picks k mod len.
    for len in 0usize..6 {
        for k in -8i64..8 {
            let n = len as i64;
            let want = (-n..n)
                .contains(&k)
                .then(|| k.rem_euclid(n.max(1)) as usize);
            assert_eq!(s(len, k), want, "len {len}, k {k}");
        }
    }
}
