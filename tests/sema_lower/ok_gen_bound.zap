interface Sh:
    def area(self) -> float64
struct Sq:
    float64 s
    def area(self) -> float64:
        return self.s * self.s
def tot[T: Sh](list[T] l) -> float64:
    float64 t = 0.0
    for x in l:
        t += x.area()
    return t
def main():
    print(tot([Sq(1.0)]))
