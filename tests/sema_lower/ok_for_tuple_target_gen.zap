def gen():
    yield (1, 2)
def main():
    for a, b in gen():
        print(a, b)
