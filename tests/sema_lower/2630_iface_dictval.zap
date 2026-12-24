interface Sh:
    def area(self) -> float64
struct Sq:
    float64 s
    def area(self) -> float64:
        return self.s
def main():
    dict[str, Sh] d = {"a": Sq(1.0)}
    print(d["a"].area())
    print(d == d)
