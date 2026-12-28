# Compile-fail fixture (#2628, CAP-4 #2644): a variadic collector stores each
# argument as a collection element, so the element row of the capability
# table applies at the parameter, as for a written list[uint8].
def total(uint8... xs) -> int64:
    int64 t = 0
    for x in xs:
        t += int64(x)
    return t

def main():
    print(total(uint8(1), uint8(2)))
