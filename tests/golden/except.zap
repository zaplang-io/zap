# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): 3 cases,
# one compile+link+run cycle. Banner `== case: <stem> ==` localizes a diff.
# Strategy: bin-packed (no symbol rename).

# === case: except_star_nested ===
# Golden fixture: nested `try`/`except*` (#605, D-0129). The inner `try` has
# only an `except* TimeoutError` clause, which does not match the raised
# ValueError, so the lone remainder re-raises BARE and the outer `except*
# ValueError` catches it as a one-element group.
def c0_main() -> int64:
    print("start")
    try:
        try:
            raise ValueError("inner-val")
        except* TimeoutError as t:
            print("inner timeout")
    except* ValueError as v:
        print("outer value:")
        for m in v.exceptions:
            print(m)
    print("done")
    return 0

# === case: except_star_partial_remainder ===
# Golden fixture: a partial `except*` match re-raises the single unmatched
# remainder BARE (Zap's bare-for-single rule, #605/D-0129), so a plain enclosing
# `except E` catches it. Here `except* ValueError` peels the ValueError and the
# lone TimeoutError remainder propagates to the outer `except TimeoutError`.
def fail_timeout():
    raise TimeoutError("t-out")

def fail_value():
    raise ValueError("bad-value")

def c1_main() -> int64:
    print("start")
    try:
        try:
            scope:
                spawn fail_timeout()
                spawn fail_value()
        except* ValueError as values:
            print("handled values:")
            for m in values.exceptions:
                print(m)
    except TimeoutError as e:
        print("outer caught timeout:")
        print(e)
    print("done")
    return 0

# === case: except_star_single_bare ===
# Golden fixture: a single (bare) failure matches `except* E`, treated as a
# one-element group (#605, D-0129). The `as` binding is ALWAYS a group, so
# `.exceptions` has exactly one entry even though only one exception was raised.
def c2_main() -> int64:
    print("start")
    try:
        raise ValueError("solo")
    except* ValueError as eg:
        print("caught:")
        for m in eg.exceptions:
            print(m)
    print("done")
    return 0

def main():
    print("== case: except_star_nested ==")
    c0_main()
    print("== case: except_star_partial_remainder ==")
    c1_main()
    print("== case: except_star_single_bare ==")
    c2_main()
