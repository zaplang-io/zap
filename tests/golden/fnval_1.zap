# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): 3 cases,
# one compile+link+run cycle. Banner `== case: <stem> ==` localizes a diff.
# Strategy: bin-packed (no symbol rename).

# === case: fnval_apply ===
# First-class function values (I#163): a top-level function passed as an
# argument and invoked indirectly through a `fn(int64)->int64` parameter. Proves
# the function-value type parses, type-checks, and lowers, and that a bare
# function used as a value becomes a callable closure record.
def inc(int64 x) -> int64:
    return x + 1

def twice(int64 x) -> int64:
    return x * 2

def apply(fn(int64) -> int64 f, int64 x) -> int64:
    return f(x)

def c0_main():
    print(apply(inc, 10))
    print(apply(twice, 10))
    # The same parameter accepts a lambda value.
    print(apply(lambda n: n - 3, 10))

# === case: fnval_closure_capture ===
# A closure capturing a local (I#163): `make_adder` returns a `lambda` that
# captures its parameter `n`. The returned closure is invoked AFTER `make_adder`
# has returned, so the captured environment cannot live in the returning frame —
# it is a GC-managed heap record. Two independent closures prove each captures
# its own `n`.
def make_adder(int64 n) -> fn(int64) -> int64:
    return lambda x: x + n

def c1_main():
    auto add5 = make_adder(5)
    auto add100 = make_adder(100)
    print(add5(10))
    print(add100(10))
    print(add5(1))

# === case: fnval_struct_handler ===
# First-class function values with struct parameter/return types, invoked
# indirectly through a `fn(Req) -> Resp` parameter (I#465, D-0067). This is the
# shape that exposed the soundness hole: a named handler coerced to a `fn(...)`
# value and called through the expected signature. With incompatible coercions
# now rejected in lowering, the `<fn>$fnval` thunk and the call site always
# agree on arity / parameter types / return type, so the legitimate case must
# still compile and run correctly end-to-end.
struct Req:
    str path

struct Resp:
    int64 status

def ok(Req r) -> Resp:
    return Resp(200)

def not_found(Req r) -> Resp:
    return Resp(404)

# Dispatch through a function-typed parameter: the handler is passed as a value
# and invoked indirectly, exercising the closure thunk + CallClosure path.
def serve(fn(Req) -> Resp handler, Req r) -> Resp:
    return handler(r)

def c2_main():
    Req r = Req("/health")
    print(serve(ok, r).status)
    print(serve(not_found, r).status)
    # A lambda handler coerces to the same `fn(Req) -> Resp` type.
    print(serve(lambda req: Resp(201), r).status)

def main():
    print("== case: fnval_apply ==")
    c0_main()
    print("== case: fnval_closure_capture ==")
    c1_main()
    print("== case: fnval_struct_handler ==")
    c2_main()
