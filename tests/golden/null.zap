# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): 7 cases,
# one compile+link+run cycle. Banner `== case: <stem> ==` localizes a diff.
# Strategy: bin-packed (no symbol rename).

# === case: null_deref_chained ===
# Golden fixture (#1489 Epic, #1497): the null-deref guard raises the same
# catchable `NullReferenceError` when the null reference is reached through a
# *composition*, not only as a bare `local.field`. Three compositional shapes
# are walled in: a chained access `o.inner.v` whose intermediate `o.inner` is
# the default null, a null deref evaluated as a call argument (the guard fires
# while the argument is built, before the call), and a null deref inside a loop
# body (the guard fires on the first iteration and unwinds out of the loop).
# Each is caught and execution continues; once the intermediate is non-null the
# whole chain reads normally.
struct Inner:
    int64 v

struct Outer:
    Inner inner = None

def take(int64 n) -> int64:
    return n

def c0_main() -> int64:
    # Chained access: `o.inner` is the default null, so reading `.v` through it
    # dereferences a null intermediate.
    Outer o = Outer()
    try:
        auto a = o.inner.v
        print(a)
    except NullReferenceError:
        print("caught chained")

    # Null deref as a call argument: caught as the Exception base.
    Outer p = Outer()
    try:
        auto r = take(p.inner.v)
        print(r)
    except Exception:
        print("caught in argument")

    # Null deref inside a loop body: unwinds out of the loop, caught outside.
    Outer q = Outer()
    try:
        for i in range(3):
            print(q.inner.v)
    except NullReferenceError:
        print("caught in loop")

    # A non-null intermediate reads the whole chain normally.
    Outer d = Outer(inner=Inner(v=42))
    print(d.inner.v)
    return 0

# === case: null_deref_field_store ===
# Golden fixture (#1489 Epic, #1493): a field STORE on a null (non-`Optional`)
# reference raises a catchable, located `NullReferenceError` (the write twin of
# the field-read guard), caught by its own type and by `except Exception`. A
# non-null receiver is written normally. The located message (with line) is
# pinned by `null_deref_field_store_uncaught`; here we assert catch behaviour.
struct Box:
    int64 v

def c1_main() -> int64:
    # Store on a null receiver is caught by its own type.
    Box b = None
    try:
        b.v = 5
        print("WRONG: store did not raise")
    except NullReferenceError:
        print("caught store")

    # ... and by its Exception base.
    Box c = None
    try:
        c.v = 7
    except Exception:
        print("caught store as Exception")

    # A non-null receiver is written and read back normally.
    Box d = Box(v=1)
    d.v = 9
    print(d.v)
    return 0

# === case: null_deref_method_caught ===
# Golden fixture (#1489 Epic, #1493 part B): a method call on a null built-in
# reference value (a non-`Optional` `list`/`str`/… field left null) raises a
# catchable, located `NullReferenceError` instead of a SIGSEGV — the receiver is
# dereferenced to dispatch. Caught by its own type and by `except Exception`;
# non-null receivers work normally. The located message (with line) is pinned by
# `null_deref_method_uncaught`. (A null USER-struct method receiver is covered
# transitively by the field read/store guards, so it is not tested here.)
struct Bag:
    list[int64] xs = None
    str name = None

def c2_main() -> int64:
    Bag b = Bag()

    # Method on a null built-in list value, caught by its own type.
    try:
        b.xs.append(5)
        print("WRONG: list method did not raise")
    except NullReferenceError:
        print("caught list method")

    # Method on a null str value, caught as its Exception base.
    try:
        auto u = b.name.upper()
        print(u)
    except Exception:
        print("caught str method")

    # Non-null receivers work normally.
    Bag d = Bag(xs=[7], name="hi")
    d.xs.append(8)
    print(len(d.xs))
    print(d.name.upper())
    return 0

# === case: null_deref_user_method_caught ===
# Golden fixture (#1489 Epic, #1541): a method call on a null USER reference-struct
# receiver raises a catchable, located `NullReferenceError` at the call site,
# caught by its own type and by `except Exception`. A non-null receiver works
# normally. The located message (with line) is pinned by
# `null_deref_user_method_uncaught`.
struct Node:
    int64 v

    def inc(self):
        self.v = self.v + 1

    def get(self) -> int64:
        return self.v

def c3_main() -> int64:
    Node n = None
    try:
        n.inc()
        print("WRONG: method did not raise")
    except NullReferenceError:
        print("caught inc")

    Node m = None
    try:
        auto v = m.get()
        print(v)
    except Exception:
        print("caught get")

    Node d = Node(v=5)
    d.inc()
    print(d.get())
    return 0

# === case: null_deref_value_caught ===
# Golden fixture (#1489 Epic, #1493 part A): dereferencing a null built-in
# reference VALUE — a non-`Optional` `str`/`list`/`dict`/… field left null, then
# `len()`'d, subscripted, or iterated — raises a catchable, located
# `NullReferenceError` instead of a SIGSEGV. The owner here (`n`/`x`) is non-null;
# only the inner reference value is null, so the guard fires at the value-deref
# site, not the field read. Catch behaviour is deterministic; the located message
# (with the source line) is pinned by `null_deref_len_uncaught`.
struct Name:
    str value = None

struct Ints:
    list[int64] items = None

def c4_main() -> int64:
    # len() of a null str (the Epic's headline `len(n.name)`) is caught.
    Name n = Name()
    try:
        auto k = len(n.value)
        print(k)
    except NullReferenceError:
        print("caught len")

    # Subscripting a null list is caught.
    Ints x = Ints()
    try:
        auto v = x.items[0]
        print(v)
    except NullReferenceError:
        print("caught index")

    # Iterating a null list is caught (as the Exception base).
    try:
        for y in x.items:
            print(y)
    except Exception:
        print("caught iter")

    # Non-null references work normally.
    Name m = Name(value="hi")
    print(len(m.value))
    Ints z = Ints(items=[10, 20])
    print(z.items[0])
    return 0

# === case: null_reference_error_hierarchy ===
# Golden fixture (#1492, Epic #1489,
# decisions/lang/1489-null-reference-error.md): the user-visible hierarchy and
# catch behaviour of the `NullReferenceError` built-in, pinned with user
# `raise`s so it holds independently of the deref-site codegen that will raise it
# automatically (#1493). NullReferenceError sits flat under Exception, so it is
# caught by its own name and by `except Exception`, but NOT by an unrelated
# clause; `except E as e` binds the located message string, which round-trips the
# location (and field/type when known) exactly.
def c5_main():
    # Caught by its own name; the located message round-trips verbatim.
    try:
        raise NullReferenceError(
            "null dereference reading field 'name' of 'Node' at foo.zap:7",
        )
    except NullReferenceError as e:
        print(e)  # null dereference reading field 'name' of 'Node' at foo.zap:7

    # Caught by its Exception parent (flat placement).
    try:
        raise NullReferenceError("null dereference at bar.zap:12")
    except Exception as e:
        print(e)  # null dereference at bar.zap:12

    # NOT caught by an unrelated clause: the ValueError handler is skipped and
    # the following NullReferenceError handler wins.
    try:
        raise NullReferenceError("not-a-valueerror at baz.zap:3")
    except ValueError:
        print("WRONG:valueerror-caught-nullreference")
    except NullReferenceError as e:
        print(e)  # not-a-valueerror at baz.zap:3

    # In the other direction, `except NullReferenceError` does NOT catch an
    # unrelated ValueError; it propagates to the enclosing `except ValueError`.
    try:
        try:
            raise ValueError("plain-valueerror")
        except NullReferenceError:
            print("WRONG:nullreference-caught-valueerror")
    except ValueError as e:
        print(e)  # plain-valueerror

    # A located message with neither field nor owning type still round-trips (the
    # location is the required part of the shape).
    try:
        raise NullReferenceError("null dereference indexing at grid.zap:42")
    except NullReferenceError as e:
        print(e)  # null dereference indexing at grid.zap:42

# === case: null_reference_error_reraise ===
# Golden fixture (#1492, Epic #1489): a bare `raise` (re-raise, #657, D-0116)
# inside a handler re-raises the *same* in-flight exception, preserving its TYPE
# and message. The inner handler catches with the base `Exception` and
# bare-re-raises; the outer handler catches specifically `NullReferenceError`. It
# only matches if the re-raised exception is still a `NullReferenceError` (a base
# `Exception` would not be caught by `except NullReferenceError` and would escape
# uncaught) — so this proves the type (and its located message) survive the
# re-raise.
def c6_main() -> int64:
    try:
        try:
            raise NullReferenceError(
                "null dereference reading field 'head' of 'List' at list.zap:19",
            )
        except Exception:
            print("inner caught, re-raising")
            raise
    except NullReferenceError as e:
        print("outer caught NullReferenceError:")
        print(e)
    return 0

def main():
    print("== case: null_deref_chained ==")
    c0_main()
    print("== case: null_deref_field_store ==")
    c1_main()
    print("== case: null_deref_method_caught ==")
    c2_main()
    print("== case: null_deref_user_method_caught ==")
    c3_main()
    print("== case: null_deref_value_caught ==")
    c4_main()
    print("== case: null_reference_error_hierarchy ==")
    c5_main()
    print("== case: null_reference_error_reraise ==")
    c6_main()
