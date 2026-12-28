//! The generated grid of the CAP-4 rows (#2644): iteration, and collection
//! element support. Every `(Shape, iterable)` iteration cell and every
//! `(ElemShape, ElemPos)` element cell is enumerated against an expected
//! decision written out independently of the table, so any change to a cell,
//! or a new shape without a decision, fails here first. The user-visible
//! behaviour of each cell is pinned in `crates/sema/tests/cap_table_2644.rs`
//! (sema) and `crates/ir/tests/cap_table_2644.rs` (lowering).

use super::*;
use crate::{Dtype, FnSig, Ty};

fn b(t: Ty) -> Box<Ty> {
    Box::new(t)
}

// --- iteration ------------------------------------------------------------

/// The expected iteration decision of a shape, cell by cell.
fn expected_iter(shape: Shape, iterable: bool) -> Cap<IterStrategy> {
    use IterStrategy::*;
    match shape {
        Shape::Str => Cap::Lower(StrCodepoints),
        Shape::Bytes => Cap::Lower(BytesBytes),
        Shape::ByteArray => Cap::Lower(ByteArrayBytes),
        Shape::StrView | Shape::BytesView => Cap::Reject(ITER_VIEW),
        Shape::List => Cap::Lower(ListIndexed),
        Shape::VarTuple => Cap::Lower(VarTupleIndexed),
        Shape::Tuple => Cap::Lower(TupleFields),
        Shape::Dict => Cap::Lower(DictKeys),
        Shape::Set => Cap::Lower(SetSnapshot),
        Shape::OSet => Cap::Lower(OSetSnapshot),
        Shape::Heap => Cap::Lower(HeapSnapshot),
        Shape::Deque => Cap::Lower(DequeSnapshot),
        // Undecided (#2627): sema accepts loosely, lowering reports it.
        Shape::Array => Cap::Defer,
        Shape::Range => Cap::Lower(RangeIndexed),
        Shape::Optional => Cap::Reject(ITER_OPTIONAL),
        Shape::Struct if iterable => Cap::Lower(Protocol),
        Shape::Struct => Cap::Reject(ITER_NOT_ITERABLE),
        Shape::Exception => Cap::Reject(ITER_EXCEPTION),
        Shape::Iface if iterable => Cap::Lower(Protocol),
        Shape::Iface => Cap::Reject(ITER_NOT_ITERABLE),
        Shape::Scalar => Cap::Reject(ITER_NOT_ITERABLE),
        Shape::Fn => Cap::Reject(ITER_NOT_ITERABLE),
        Shape::Chan => Cap::Reject(ITER_NOT_ITERABLE),
        Shape::Handle => Cap::Reject(ITER_NOT_ITERABLE),
        Shape::Dynamic => Cap::Defer,
        Shape::Other => Cap::Reject(ITER_NOT_ITERABLE),
    }
}

/// The construct that consumes the iterable: the table's cell does not depend
/// on it (both lowering dispatchers read the same row), and the grid says so.
#[derive(Clone, Copy, Debug)]
enum Site {
    For,
    Comprehension,
    Builtin,
}

const SITES: [Site; 3] = [Site::For, Site::Comprehension, Site::Builtin];

fn iter_cell_at(_site: Site, shape: Shape, iterable: bool) -> Cap<IterStrategy> {
    iter_cap(shape, iterable)
}

#[test]
fn every_shape_and_site_has_exactly_one_iteration_decision() {
    for site in SITES {
        for s in Shape::ALL {
            for iterable in [false, true] {
                assert_eq!(
                    iter_cell_at(site, s, iterable),
                    expected_iter(s, iterable),
                    "iteration of {s:?} (iterable={iterable}) at {site:?}"
                );
            }
        }
    }
}

#[test]
fn iteration_flag_only_matters_for_nominal_iterables() {
    for s in Shape::ALL {
        let differs = iter_cap(s, false) != iter_cap(s, true);
        assert_eq!(
            differs,
            matches!(s, Shape::Struct | Shape::Iface),
            "the iterable flag of {s:?}"
        );
    }
    // An exception never iterates, whatever the flag says (#2664).
    assert_eq!(
        iter_cap(Shape::Exception, true),
        Cap::Reject(ITER_EXCEPTION)
    );
}

#[test]
fn iteration_defers_only_the_undecided_array_and_dynamic_values() {
    for s in Shape::ALL {
        for iterable in [false, true] {
            assert_eq!(
                iter_cap(s, iterable).is_decided(),
                !matches!(s, Shape::Array | Shape::Dynamic),
                "{s:?}"
            );
        }
    }
}

#[test]
fn every_iteration_strategy_names_its_element() {
    use IterStrategy::*;
    let want = [
        (ListIndexed, IterElem::Payload),
        (VarTupleIndexed, IterElem::Payload),
        (SetSnapshot, IterElem::Payload),
        (HeapSnapshot, IterElem::Payload),
        (DequeSnapshot, IterElem::Payload),
        (OSetSnapshot, IterElem::Payload),
        (DictKeys, IterElem::DictKey),
        (StrCodepoints, IterElem::Char),
        (BytesBytes, IterElem::Int64),
        (ByteArrayBytes, IterElem::Int64),
        (RangeIndexed, IterElem::Int64),
        (TupleFields, IterElem::Fields),
        (Protocol, IterElem::Next),
    ];
    for (s, e) in want {
        assert_eq!(s.elem(), e, "{s:?}");
    }
    // Every strategy the row can choose is in the list above.
    for s in Shape::ALL {
        for iterable in [false, true] {
            if let Cap::Lower(st) = iter_cap(s, iterable) {
                assert!(want.iter().any(|(w, _)| *w == st), "{st:?} unlisted");
            }
        }
    }
}

fn iter_rejects() -> Vec<(Shape, Reject)> {
    let mut out = Vec::new();
    for s in Shape::ALL {
        for iterable in [false, true] {
            if let Cap::Reject(r) = iter_cap(s, iterable) {
                out.push((s, r));
            }
        }
    }
    out
}

#[test]
fn every_iteration_reject_is_zap4070_and_names_the_source_type() {
    for (s, r) in iter_rejects() {
        assert_eq!(r.code, ErrorCode::ZAP4070, "{s:?}: {}", r.template);
        assert!(r.template.contains("{ty}"), "{s:?}: {}", r.template);
        assert!(r.template.contains("is not iterable"), "{s:?}");
        assert!(!r.template.contains('$'), "{s:?}: {}", r.template);
        let msg = r.render("Optional[list[int64]]");
        assert!(msg.contains("'Optional[list[int64]]'"), "{s:?}: {msg}");
    }
}

#[test]
fn iteration_reject_messages_are_pinned() {
    assert_eq!(
        ITER_NOT_ITERABLE.render("P"),
        "type 'P' is not iterable: it must define '__iter__' (the 'Iterable' \
         interface, D-0048)"
    );
    assert_eq!(
        ITER_OPTIONAL.render("Optional[list[int64]]"),
        "type 'Optional[list[int64]]' is not iterable: the value may be None, so \
         unwrap it first (`match`, `.unwrap()`, or narrow with `if x is not None:`)"
    );
    assert_eq!(
        ITER_VIEW.render("strview"),
        "type 'strview' is not iterable yet: convert it first (`v.to_str()` / \
         `v.to_bytes()`) (#2644)"
    );
    assert_eq!(
        ITER_EXCEPTION.render("ValueError"),
        "type 'ValueError' is not iterable: an exception value is not a container \
         (iterate its message, `str(e)`)"
    );
    assert!(ITER_ARRAY_UNDECIDED.contains("#2627"));
    assert!(ITER_ARRAY_UNDECIDED.contains("not supported yet"));
}

#[test]
fn optional_is_never_iterable() {
    for iterable in [false, true] {
        assert_eq!(
            iter_cap(Shape::Optional, iterable),
            Cap::Reject(ITER_OPTIONAL)
        );
    }
}

// --- element support: representation --------------------------------------

/// An exhaustive index of an element shape: adding an `ElemShape` variant
/// breaks this match, which forces `ElemShape::ALL` and the grid below to be
/// extended.
fn elem_ordinal(e: ElemShape) -> usize {
    match e {
        ElemShape::Bool => 0,
        ElemShape::Char => 1,
        ElemShape::Int => 2,
        ElemShape::Enum => 3,
        ElemShape::F64 => 4,
        ElemShape::F32 => 5,
        ElemShape::Unsigned => 6,
        ElemShape::Bigint => 7,
        ElemShape::Complex => 8,
        ElemShape::Str => 9,
        ElemShape::Bytes => 10,
        ElemShape::Collection => 11,
        ElemShape::VarTuple => 12,
        ElemShape::Struct => 13,
        ElemShape::Fn => 14,
        ElemShape::CPtr => 15,
        ElemShape::Void => 16,
        ElemShape::Opaque => 17,
    }
}

fn pos_ordinal(p: ElemPos) -> usize {
    match p {
        ElemPos::Value => 0,
        ElemPos::Channel => 1,
        ElemPos::Key => 2,
        ElemPos::Heap => 3,
        ElemPos::TupleField => 4,
    }
}

#[test]
fn elem_shape_and_pos_lists_are_complete_and_ordered() {
    for (i, e) in ElemShape::ALL.iter().enumerate() {
        assert_eq!(elem_ordinal(*e), i, "{e:?} is out of place");
    }
    let set: std::collections::HashSet<_> = ElemShape::ALL.iter().collect();
    assert_eq!(set.len(), ElemShape::ALL.len());
    for (i, p) in ElemPos::ALL.iter().enumerate() {
        assert_eq!(pos_ordinal(*p), i, "{p:?} is out of place");
    }
}

/// The expected element decision, cell by cell.
fn expected_elem(e: ElemShape, pos: ElemPos) -> Cap<ElemStrategy> {
    use ElemStrategy as S;
    let value = matches!(pos, ElemPos::Value | ElemPos::Channel);
    if pos == ElemPos::TupleField {
        return match e {
            ElemShape::Bigint | ElemShape::Complex => Cap::Reject(ELEM_BIGINT_COMPLEX),
            _ => Cap::Lower(S::Field),
        };
    }
    match e {
        ElemShape::Bool => Cap::Lower(S::Bool),
        ElemShape::Char => Cap::Lower(S::Char),
        ElemShape::Int => Cap::Lower(S::Word),
        ElemShape::Enum => Cap::Lower(S::Enum),
        ElemShape::F64 => Cap::Lower(S::F64),
        ElemShape::F32 => Cap::Reject(ELEM_F32),
        ElemShape::Unsigned => Cap::Reject(ELEM_UNSIGNED),
        ElemShape::Bigint => Cap::Reject(ELEM_BIGINT_COMPLEX),
        ElemShape::Complex if value => Cap::Lower(S::Complex),
        ElemShape::Complex => Cap::Reject(ELEM_BIGINT_COMPLEX),
        ElemShape::Str => Cap::Lower(S::Ptr),
        ElemShape::Bytes => Cap::Lower(S::Bytes),
        ElemShape::Collection => Cap::Lower(S::Nested),
        ElemShape::VarTuple => Cap::Lower(S::VarTuple),
        ElemShape::Struct => Cap::Lower(S::Struct),
        ElemShape::Fn => Cap::Lower(S::Func),
        ElemShape::CPtr => Cap::Reject(ELEM_CPTR),
        ElemShape::Void => Cap::Reject(ELEM_VOID),
        ElemShape::Opaque => Cap::Lower(S::Ptr),
    }
}

#[test]
fn every_element_shape_and_position_has_exactly_one_decision() {
    for e in ElemShape::ALL {
        for p in ElemPos::ALL {
            assert_eq!(elem_cap(e, p), expected_elem(e, p), "{e:?} at {p:?}");
        }
    }
}

#[test]
fn the_element_row_decides_every_cell() {
    for e in ElemShape::ALL {
        for p in ElemPos::ALL {
            assert!(elem_cap(e, p).is_decided(), "{e:?} at {p:?}");
        }
    }
}

#[test]
fn a_channel_element_is_a_value_element() {
    for e in ElemShape::ALL {
        assert_eq!(
            elem_cap(e, ElemPos::Channel),
            elem_cap(e, ElemPos::Value),
            "{e:?}"
        );
    }
}

#[test]
fn a_heap_element_is_stored_like_a_key() {
    for e in ElemShape::ALL {
        assert_eq!(
            elem_cap(e, ElemPos::Heap),
            elem_cap(e, ElemPos::Key),
            "{e:?}"
        );
    }
}

#[test]
fn complex_is_a_value_element_only() {
    for p in ElemPos::ALL {
        let lowers = matches!(elem_cap(ElemShape::Complex, p), Cap::Lower(_));
        assert_eq!(
            lowers,
            matches!(p, ElemPos::Value | ElemPos::Channel),
            "complex at {p:?}"
        );
    }
}

#[test]
fn a_tuple_field_only_rejects_bigint_and_complex() {
    for e in ElemShape::ALL {
        let rejected = matches!(elem_cap(e, ElemPos::TupleField), Cap::Reject(_));
        assert_eq!(
            rejected,
            matches!(e, ElemShape::Bigint | ElemShape::Complex),
            "{e:?} as a tuple field"
        );
    }
}

#[test]
fn every_element_rejection_is_one_of_the_representation_gaps() {
    for e in ElemShape::ALL {
        for p in ElemPos::ALL {
            let Cap::Reject(r) = elem_cap(e, p) else {
                continue;
            };
            let want = match e {
                ElemShape::F32 => ErrorCode::ZAP4027,
                _ => ErrorCode::ZAP4024,
            };
            assert_eq!(r.code, want, "{e:?} at {p:?}");
            assert!(!r.template.contains('$'), "{e:?}: {}", r.template);
            assert!(
                matches!(
                    e,
                    ElemShape::F32
                        | ElemShape::Unsigned
                        | ElemShape::Bigint
                        | ElemShape::Complex
                        | ElemShape::CPtr
                        | ElemShape::Void
                ),
                "{e:?} at {p:?} rejected"
            );
        }
    }
}

#[test]
fn element_reject_messages_are_pinned() {
    // The messages sema reported before the row was one table (#2518, #928,
    // #49): kept byte-for-byte so existing diagnostics do not move.
    assert_eq!(
        ELEM_UNSIGNED.render("uint8"),
        "uint8 is not supported as a collection element yet: an element word reads \
         back as a signed int64 (use int64, a struct / tuple field, or array[uint8] \
         for dense data)"
    );
    assert_eq!(
        ELEM_BIGINT_COMPLEX.render("bigint"),
        "bigint is not supported as a collection element, and complex only as a list \
         element / dict value / channel element (not a dict/set key, heap element, or \
         array dtype), yet"
    );
    assert_eq!(
        ELEM_F32.render("float32"),
        "'f32'/'float32' is not supported as a collection element yet (only 'f64' \
         is); use 'array[f32]' for dense f32 data"
    );
    assert!(ELEM_CPTR
        .render("cptr[cvoid]")
        .contains("raw C pointer (cptr[cvoid])"));
    assert_eq!(
        ELEM_VOID.render("cvoid"),
        "cvoid cannot be a collection element: it has no storage"
    );
}

// --- element support: the bound half --------------------------------------

#[test]
fn every_position_and_bound_has_exactly_one_decision() {
    for p in ElemPos::ALL {
        for hashable in [false, true] {
            for orderable in [false, true] {
                let want = match p {
                    ElemPos::Key if !hashable => Some(ELEM_UNHASHABLE),
                    ElemPos::Heap if !orderable => Some(ELEM_UNORDERED),
                    _ => None,
                };
                assert_eq!(
                    elem_bound_cap(p, hashable, orderable),
                    want,
                    "{p:?} hashable={hashable} orderable={orderable}"
                );
            }
        }
    }
}

#[test]
fn bound_reject_messages_are_pinned() {
    assert_eq!(
        ELEM_UNHASHABLE.render_why("list[int64]", "a list[int64] is mutable"),
        "list[int64] cannot be a dict key or a set / oset element: a list[int64] is \
         mutable"
    );
    assert_eq!(
        ELEM_UNORDERED.render("list[int64]"),
        "heap[list[int64]] is not supported: a heap element must be orderable — an \
         int, float, str, bytes, char, bool, tier-1 enum, a tuple of those, or a \
         struct with @derive(Ord) / __cmp__"
    );
    assert_eq!(ELEM_UNHASHABLE.code, ErrorCode::ZAP4024);
    assert_eq!(ELEM_UNORDERED.code, ErrorCode::ZAP4024);
}

#[test]
fn render_why_fills_both_placeholders() {
    let r = Reject {
        code: ErrorCode::ZAP4024,
        template: "{ty}/{why}/{ty}",
    };
    assert_eq!(r.render_why("a", "b"), "a/b/a");
    // `render` leaves an unrelated `{why}` alone.
    assert_eq!(r.render("a"), "a/{why}/a");
}

// --- the sema-side element mapping ----------------------------------------

#[test]
fn sema_elem_shape_maps_every_type() {
    let tier1 = |n: &str| n == "Color";
    let sig = FnSig {
        params: vec![],
        ret: Ty::Int64,
    };
    let cases: Vec<(Ty, ElemShape)> = vec![
        (Ty::Bool, ElemShape::Bool),
        (Ty::Char, ElemShape::Char),
        (Ty::Int64, ElemShape::Int),
        (Ty::Int32, ElemShape::Int),
        (Ty::Int16, ElemShape::Int),
        (Ty::Int8, ElemShape::Int),
        (Ty::Usize, ElemShape::Unsigned),
        (Ty::UntypedInt, ElemShape::Int),
        (Ty::Uint8, ElemShape::Unsigned),
        (Ty::Uint16, ElemShape::Unsigned),
        (Ty::Uint32, ElemShape::Unsigned),
        (Ty::Uint64, ElemShape::Unsigned),
        (Ty::Float64, ElemShape::F64),
        (Ty::UntypedFloat, ElemShape::F64),
        (Ty::Float32, ElemShape::F32),
        (Ty::Bigint, ElemShape::Bigint),
        (Ty::Complex, ElemShape::Complex),
        (Ty::Str, ElemShape::Str),
        (Ty::Bytes, ElemShape::Bytes),
        (Ty::List(b(Ty::Int64)), ElemShape::Collection),
        (Ty::Dict(b(Ty::Str), b(Ty::Int64)), ElemShape::Collection),
        (Ty::Set(b(Ty::Int64)), ElemShape::Collection),
        (Ty::OSet(b(Ty::Int64)), ElemShape::Collection),
        (Ty::Heap(b(Ty::Int64)), ElemShape::Collection),
        (Ty::Deque(b(Ty::Int64)), ElemShape::Collection),
        (Ty::Chan(b(Ty::Int64)), ElemShape::Collection),
        (Ty::ByteArray, ElemShape::Collection),
        (Ty::Range, ElemShape::Collection),
        (Ty::VarTuple(b(Ty::Int64)), ElemShape::VarTuple),
        (Ty::Named("Color".into(), vec![]), ElemShape::Enum),
        // `None` as an element is the one-value word lowering stores like a
        // tier-1 enum (`list[None]` works, `generic_lambda_unit_2071`).
        (Ty::Unit, ElemShape::Enum),
        (Ty::Named("P".into(), vec![]), ElemShape::Struct),
        (Ty::Tuple(vec![Ty::Int64, Ty::Str]), ElemShape::Struct),
        (Ty::Optional(b(Ty::Int64)), ElemShape::Struct),
        (Ty::Iface("Hashable".into(), vec![]), ElemShape::Struct),
        (Ty::StrView, ElemShape::Struct),
        (Ty::BytesView, ElemShape::Struct),
        (Ty::Func(Box::new(sig)), ElemShape::Fn),
        (Ty::CStr, ElemShape::CPtr),
        (Ty::CVoid, ElemShape::Void),
        (Ty::Array(Some(Dtype::F64), Some(1)), ElemShape::Opaque),
        (Ty::Py, ElemShape::Opaque),
        (Ty::Any, ElemShape::Opaque),
        (Ty::Unknown, ElemShape::Opaque),
    ];
    for (ty, want) in cases {
        assert_eq!(sema_elem_shape(&ty, tier1), want, "{ty:?}");
    }
    assert_eq!(
        sema_elem_shape(&Ty::CPtr(b(Ty::CVoid)), tier1),
        ElemShape::CPtr
    );
}
