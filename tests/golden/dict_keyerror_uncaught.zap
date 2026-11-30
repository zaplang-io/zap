# Golden fixture (#2174): an *uncaught* `d[missing]` raises `KeyError` and exits 1
# — it is not silently swallowed with a zero word now that the subscript raises.
# The exact repro from the issue (CPython: `KeyError: 9`, exit 1; Zap previously
# printed `0` and exited 0). With no handler the raise unwinds to the top-level
# handler (`zap_uncaught`), which reports the key's repr and exits 1; buffered
# stdout is flushed first. The caught counterpart is dict_keyerror_caught.zap.
def main() -> int64:
    dict[int64, int64] d = {1: 1}
    print("reached")
    print(d[9])
    print("unreached")
    return 0
