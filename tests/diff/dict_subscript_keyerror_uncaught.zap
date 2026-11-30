# diff: match
# An UNCAUGHT `d[missing]` raises `KeyError` and terminates non-zero, exactly
# like CPython — it is not silently swallowed with a zero word (#2174). Stdout
# printed before the raise is flushed; the diff harness compares stdout + exit
# status (both: "reached", exit 1), not the stderr traceback text. The caught
# counterpart is dict_subscript_keyerror.zap.
def main():
    dict[int64, int64] d = {1: 1}
    print("reached")
    print(d[9])
    print("unreached")
