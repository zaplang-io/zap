struct Reader:
    def __getitem__(self, int64 key) -> int64:
        return key

def main():
    auto view = Reader()
    view[0] += 1
