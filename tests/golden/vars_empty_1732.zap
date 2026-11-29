# `vars` on an empty `@reflect` struct yields an empty dict (epic #1724, issue
# #1732): the field set is empty, so no entries are inserted.
@reflect
struct Empty:
    pass


def main():
    dict[str, Any] d = vars(Empty())
    print(len(d))
    print(hasattr(Empty(), "x"))
