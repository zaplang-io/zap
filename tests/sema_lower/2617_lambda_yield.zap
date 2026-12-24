def gen():
    yield (lambda x: x)
def main():
    for f in gen():
        print(1)
