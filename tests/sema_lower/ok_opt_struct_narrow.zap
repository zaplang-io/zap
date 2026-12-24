struct Sq:
    float64 s
    def area(self) -> float64:
        return self.s
def main():
    Optional[Sq] a = Sq(1.0)
    if a is not None:
        print(a.area())
