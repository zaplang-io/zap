# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): 2 cases,
# one compile+link+run cycle. Banner `== case: <stem> ==` localizes a diff.
# Strategy: bin-packed (no symbol rename).

# === case: reflect_field_self_param ===
# Regression (#1324): a GENERIC free function with a parameter literally named
# `self` must have that parameter's type substituted per instantiation, exactly
# like any other parameter — it is an ordinary parameter, not a method receiver.
# Before the fix, monomorphization skipped type-substituting a `self`-named
# parameter (assuming it was a receiver bound via the owner type), so the
# specialized `g[Point]` kept `self: T`, and `reflect.field(self, …)` lowered to
# a field access on a non-struct value (ZAP6001). A non-generic `self` parameter
# was already fine; only the generic + reflect path broke.

struct Point:
    int64 x
    int64 y

def g[T](T self):
    comptime for f in reflect.type_info(T).fields:
        print(reflect.field(self, comptime f.index))

def c0_main():
    g(Point(10, 20))

# === case: reflect_shadow_1487 ===
# Regression for #1487: a user binding named `reflect` must not be hijacked by
# the `reflect.construct(T)` module special-case. That rewrite keyed only on the
# receiver being literally named `reflect`, without checking (as the sibling
# `datetime.zone_abbreviation` special-case does) that the name is unshadowed —
# so a local/parameter/field named `reflect` whose type declares its own
# `construct` failed monomorphization with
# `error[ZAP6001]: reflect.construct(T) expects a type name` instead of
# dispatching to the user method. Covers a local, a parameter, and a field named
# `reflect`, each calling its own `construct`.


struct Thing:
    int64 n

    def construct(self, int64 x) -> int64:
        return x + self.n


struct Holder:
    Thing reflect


# A parameter named `reflect`.
def via_param(Thing reflect) -> int64:
    return reflect.construct(5)


# A field named `reflect` reached through `self`.
def via_field(Holder h) -> int64:
    return h.reflect.construct(7)


def c1_main():
    # A local named `reflect`.
    auto reflect = Thing(10)
    print(reflect.construct(5))  # 15

    print(via_param(Thing(100)))  # 105

    auto holder = Holder(Thing(20))
    print(via_field(holder))  # 27

def main():
    print("== case: reflect_field_self_param ==")
    c0_main()
    print("== case: reflect_shadow_1487 ==")
    c1_main()
