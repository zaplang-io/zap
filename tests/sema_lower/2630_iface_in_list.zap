interface Sh:
    def area(self) -> float64
struct Sq:
    float64 s
    def area(self) -> float64:
        return self.s
def main():
    Sh a = Sq(1.0)
    list[Sh] l = [a]
    print(a in l)
    print(l.count(a))
