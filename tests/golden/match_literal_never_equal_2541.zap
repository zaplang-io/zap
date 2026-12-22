# NEGATIVE (zaplang-io/zap#2541): a `case` literal that can never equal the
# `match` scrutinee is a dead arm, rejected at compile time with ZAP4099. A
# `char` matches a one-character string literal by value, so a literal that is
# not exactly one codepoint (here `"/="`) can never match it. Before #2541 the
# arm compiled and silently never ran.
def classify(char c) -> str:
    match c:
        case "/=":
            return "slash-equals"
        case _:
            return "other"


def main():
    print(classify("a/b"[1]))
