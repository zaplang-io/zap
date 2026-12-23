# Golden fixture (#2562): an *uncaught* method call on a `None` interface value
# reports the located `NullReferenceError` and exits 1, instead of terminating
# with a signal. Passing the `None` interface as an argument is not a
# dereference, so `ignore` runs normally first. The `.stderr` sidecar pins the
# located MethodReceiver message, naming the method and the interface.
interface Reading:
    def read(self) -> int64

def ignore(Reading item) -> int64:
    return 42

def main() -> int64:
    Reading r = None
    print(ignore(r))
    print(ignore(None))
    print("reached")
    print(r.read())
    return 0
