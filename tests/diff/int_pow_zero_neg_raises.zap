# diff: match
# #2177: zero raised to a negative power has no value (the true result is 1/0),
# so — exactly like CPython — `0 ** -1` raises a catchable `ZeroDivisionError`
# ("0.0 cannot be raised to a negative power") rather than returning infinity.
# The promoted `**` therefore lowers as an `invoke`, so a surrounding
# `try`/`except` catches it and the continuation still runs. CPython and Zap both
# print: caught, after (exit 0).
def main():
    try:
        print(0 ** (-1))
    except ZeroDivisionError:
        print("caught")
    print("after")
