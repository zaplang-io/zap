# The nested list component prevents a lexicographic heap comparator.
def main():
    auto h = heap[(int64, (str, list[int64]))]()
    print(len(h))
