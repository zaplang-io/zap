struct Sq:
    float64 s
def main():
    Optional[Sq] a = Sq(1.0)
    match a:
        case Sq(s=x):
            print(x)
        case _:
            pass
