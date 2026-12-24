interface Sh:
    def area(self) -> float64
struct Sq:
    float64 s
    def area(self) -> float64:
        return self.s
def h(Optional[Sh] s) -> float64:
    if s is not None:
        return s.area()
    return 0.0
def main():
    print(h(Sq(1.0)))
