# Golden fixture: a qualified module type in a written annotation
# (zaplang-io/zap#2343). `list[uuid.Uuid]`, a bare `uuid.Uuid`, and
# `list[datetime.Date]` used as local and parameter annotations now resolve to
# the same struct `auto` inference produces, so the annotated and inferred forms
# are interchangeable. Before #2343, IR lowering's `resolve_ty` looked the whole
# dotted name up and raised `type 'uuid.Uuid' is not supported by codegen yet`,
# even though sema accepted it and `auto` compiled fine — so a user following the
# documented `sort` example (which wrote `list[uuid.Uuid]`) hit a hard codegen
# error (it forced the #2329 `list_sort_ord` golden onto `auto`).
#
# This proves the annotated forms compile AND run; the host resolve_ty checks are
# in `crates/ir/tests/qualified_module_type_resolve_2343.rs`.

import uuid
import datetime


def count_u(list[uuid.Uuid] us) -> int64:
    return len(us)


def head_u(list[uuid.Uuid] us) -> uuid.Uuid:
    return us[0]


def count_d(list[datetime.Date] ds) -> int64:
    return len(ds)


def main():
    # `list[uuid.Uuid]` as a LOCAL annotation, and as a PARAMETER annotation
    # (including a bare `uuid.Uuid` return type).
    list[uuid.Uuid] us = [uuid.NIL, uuid.MAX]
    print(str(count_u(us)))  # 2
    print(str(head_u(us)))  # 00000000-0000-0000-0000-000000000000

    # A bare (unwrapped) qualified local annotation resolves too.
    uuid.Uuid u = uuid.MAX
    print(str(u))  # ffffffff-ffff-ffff-ffff-ffffffffffff

    # A different builtin module / prelude struct: `list[datetime.Date]`.
    list[datetime.Date] ds = [datetime.date(2020, 1, 1), datetime.date(2021, 6, 15)]
    print(str(count_d(ds)))  # 2
    print(datetime.isoformat(ds[0]))  # 2020-01-01
