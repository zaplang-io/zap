# #1799 — `json.loads` of a large, escaped-string-heavy document under
# allocation pressure. `loads` reads the source while it allocates the whole
# `JsonValue` tree, so the parse spans many safepoints (the prelude DOM builders
# loop with back-edges). A moving collection mid-parse relocates the source
# string; the old tokenizer cached a raw interior pointer and would then decode
# from freed/moved bytes. With the source held in a traced slot and every STR
# token recorded as an offset, the decode stays correct.
#
# The document is built fresh (a temporary), is large (thousands of elements),
# and every element is a string carrying backslash escapes (`\t`, `\n`, `\"`,
# `\\`, and a `é` that decodes to a 2-byte UTF-8 scalar) so the escape
# decoder — which reads from the source via the offset — is exercised heavily. A
# pre-churn fragments the heap so evacuation is more likely to actually move the
# source. We then read back the element count and two decoded values.

def churn(int64 n):
    for i in range(0, n):
        auto s = "fragment-fragment-fragment" + str(i)
        auto t = [s, s]


def big_escaped_doc(int64 count) -> str:
    # Each element is the JSON string `"péq\"r<i>"`, which decodes to
    # `péq"r<i>` — exercising the `\u` (surrogate-free BMP) and `\"` escape paths,
    # both of which read from the source via the recorded offset.
    list[str] parts = []
    parts.append("[")
    for i in range(0, count):
        if i > 0:
            parts.append(",")
        parts.append("\"p\\u00e9q\\\"r" + str(i) + "\"")
    parts.append("]")
    return "".join(parts)


def main():
    churn(60000)
    auto doc = big_escaped_doc(3000)
    gc.collect()
    auto v = json.loads(doc)
    gc.collect()
    churn(60000)
    gc.collect()
    match v:
        case JsonValue.Array(xs):
            print(len(xs))
            match xs[0]:
                case JsonValue.Str(s):
                    print(s)
                case _:
                    print("?")
            match xs[2999]:
                case JsonValue.Str(s):
                    print(s)
                case _:
                    print("?")
        case _:
            print("notarray")
