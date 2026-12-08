# `Any` type-switch — the `case _:` residual and the no-`_` fall-through
# no-op (issue #2158; ADR decisions/lang/2158-any-type-switch.md). An `Any`
# type-switch is not statically exhaustive-checkable, so (unlike an enum match)
# a value matching no arm is a runtime no-op, not an error. `classify` has a
# `_` arm that catches the residual; `only_ints` has none, so a non-int value
# falls straight through leaving its result untouched (the `# noqa` silences
# the advisory ZAP5084 that flags the missing `_`).
@dynamic
def classify(Any x) -> str:
    match x:
        case int64 n:
            return "int"
        case str s:
            return "str"
        case _:
            return "default"
    return "unreached"

@dynamic
def only_ints(Any x) -> int64:
    int64 hits = -1
    match x:  # noqa: ZAP5084
        case int64 n:
            hits = n
    return hits

def main():
    print(classify(Any(5)))
    print(classify(Any("hi")))
    print(classify(Any(3.5)))
    print(only_ints(Any(42)))
    print(only_ints(Any("nope")))
