def gen():
    yield 1
def main():
    auto g = gen()
    print(str(g))
