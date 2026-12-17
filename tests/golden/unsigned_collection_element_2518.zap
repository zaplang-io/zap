# Compile-fail fixture (#2518): an unsigned integer is not yet a collection
# element; sema reports it at the type rather than lowering, unlocated.
def main():
    list[uint8] xs = []
    print(len(xs))
