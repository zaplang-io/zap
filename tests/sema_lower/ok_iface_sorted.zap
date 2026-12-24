interface Sh:
    def area(self) -> float64
struct Sq:
    float64 s
    def area(self) -> float64:
        return self.s
def main():
    list[Sh] l = [Sq(1.0)]
    print(sorted(l, key=lambda s: s.area()))
