def main():
    try:
        raise ValueError("x")
    except ValueError as e:
        raise KeyError("y") from e
