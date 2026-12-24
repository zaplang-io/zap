def main():
    auto t = (1, 2, 3)
    match t:
        case (a, *r):
            print(a)
