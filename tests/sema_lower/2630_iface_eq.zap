interface Sh:
    def area(self) -> float64
struct Sq:
    float64 s
    def area(self) -> float64:
        return self.s
def main():
    Sh a = Sq(1.0)
    Sh b = Sq(1.0)
    print(a == b)
