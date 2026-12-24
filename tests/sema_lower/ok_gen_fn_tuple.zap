def fst[A, B]((A, B) t) -> A:
    return t[0]
def main():
    print(fst((1, "a")))
