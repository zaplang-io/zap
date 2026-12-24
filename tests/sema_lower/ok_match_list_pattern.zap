def main():
    list[int64] l = [1, 2]
    match l:
        case [a, b]:
            print(a, b)
        case _:
            pass
