# Compile-fail fixture (#2516): a list is unhashable, so it cannot key a dict.
# Before, `dict[list[int64], V]` compiled and hashed the list as a `str`.
def main():
    dict[list[int64], int64] d = {}
    d[[1, 2]] = 3
    print(len(d))
