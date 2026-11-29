# An *uncaught* `TypeError` from a bad `x as T` downcast (epic #1724, issue
# #1727) terminates the process non-zero with the type-mismatch diagnostic — it
# unwinds through the top-level handler (`zap_uncaught`), which reports the
# message, exactly like an uncaught built-in fault. Buffered stdout ("reached")
# is flushed on exit.
def main() -> int64:
    Any a = Any(42)
    print("reached")
    str s = a as str
    print(s)
    return 0
