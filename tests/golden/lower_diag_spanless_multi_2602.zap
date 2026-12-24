# #2602: lowering diagnostics on the build path (`zap build` / `zap run`) render
# like `zap ir` and sema: each with its own `error[ZAPnnnn]` code, one per line,
# never as a `codegen error:`. Two generic `__getitem__` index mismatches at two
# sites fail in lowering (ZAP4021, no span), not in sema.
struct Box[K]:
    dict[str, int64] d

    def __getitem__(self, K key) -> int64:
        return 0

def first(Box[str] b) -> int64:
    return b[3]

def main():
    Box[str] b = Box({"a": 1})
    print(first(b))
    print(b[4])
