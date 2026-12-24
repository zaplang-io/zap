def main():
    try:
        raise ValueError("x")
    except ValueError as e:
        print(e.foo)
