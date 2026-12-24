def gen():
    yield 1
def main():
    for a, b in zip(gen(), [1, 2]):
        print(a, b)
