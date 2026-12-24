struct Sq:
    float64 s
def main():
    Sq a = Sq(1.0)
    match a:
        case Sq(x):
            print(x)
