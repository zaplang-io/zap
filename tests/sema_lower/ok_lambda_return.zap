def mk() -> fn(int64) -> int64:
    return lambda x: x + 1
def main():
    print(mk()(1))
