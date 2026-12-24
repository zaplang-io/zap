interface Sh:
    def area(self) -> float64
struct Sq:
    float64 s
    def area(self) -> float64:
        return self.s
def main():
    Optional[Sh] a = Sq(1.0)
    if a is not None:
        print(a.area())
