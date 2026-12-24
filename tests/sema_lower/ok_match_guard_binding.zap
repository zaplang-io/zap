def main():
    int64 x = 3
    match x:
        case n if n > 2:
            print(n)
        case _:
            pass
