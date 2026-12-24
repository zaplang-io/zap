struct Box[T]:
    T v
def main():
    Box[int64] b = Box[int64](1)
    match b:
        case Box(v=x):
            print(x)
