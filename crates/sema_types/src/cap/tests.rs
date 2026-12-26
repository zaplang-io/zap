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
        Shape::BytesView => Cap::Lower(ViewSubstring),
        Shape::List => Cap::Lower(ListScan),
        Shape::VarTuple => Cap::Lower(VarTupleScan),
        Shape::Tuple => Cap::Lower(TupleFields),
        Shape::Dict => Cap::Lower(DictKey),
        Shape::Set => Cap::Lower(SetMember),
        Shape::OSet => Cap::Lower(OSetMember),
        Shape::Heap => Cap::Lower(HeapProbe),
        Shape::Deque => Cap::Lower(DequeSnapshot),
        Shape::Array => Cap::Reject(IN_ARRAY),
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
