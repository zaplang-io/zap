struct P:
    int64 x
def main():
    int64 i = 1
    match i:
        case P(x=1):
            print(1)
        case _:
            pass
