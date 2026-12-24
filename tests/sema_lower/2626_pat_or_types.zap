def main():
    (int64, str) t = (1, "a")
    match t:
        case (x, "b") | ("c", x):
            print(x)
        case _:
            pass
