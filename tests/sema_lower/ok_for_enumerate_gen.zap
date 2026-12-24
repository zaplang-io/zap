def gen():
    yield 1
def main():
    for i, c in enumerate(gen()):
        print(i, c)
