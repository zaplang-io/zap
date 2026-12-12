# Exercise all gzip file modes, exceptions, and the static text/binary surfaces.
import gzip

def binary_paths(str path):
    with gzip.open(path, "xb") as f:
        assert f.write(b"one\ntwo\n") == 8
    auto exists = False
    try:
        with gzip.open(path, "x") as f:
            assert False
    except FileExistsError:
        exists = True
    assert exists

    try:
        with gzip.open(path, "ab") as f:
            assert f.write(b"three\n") == 6
            raise ValueError("body")
    except ValueError:
        pass
    with gzip.open(path) as f:
        assert f.read(0) == b""
        assert f.read(2) == b"on"
        assert f.readline(2) == b"e\n"
        auto lines = [b"two\n", b"three\n"]
        auto index = 0
        for line in f:
            assert line == lines[index]
            index += 1
        assert index == 2
        assert f.read() == b""
    auto fd = os.open(path, os.O_RDONLY)
    auto packed = os.read(fd, 4096)
    os.close(fd)
    assert gzip.decompress(packed) == b"one\ntwo\nthree\n"
    # GNU gzip and CPython can both emit this named, stored member.
    auto external = hex.decode("1f8b08080700000004ff73616d706c6500010300fcff616263c241243503000000")
    auto out = os.open(path, os.O_WRONLY | os.O_TRUNC)
    assert os.write(out, external) == len(external)
    os.close(out)
    with gzip.open(path, "r") as f:
        assert f.read() == b"abc"

def text_paths(str path):
    with gzip.open(path, "wt", errors="strict") as f:
        assert f.write("é€\r\nα\r") == 6
    with gzip.open(path, "at") as f:
        f.write("last\n")
    with gzip.open(path, "rt", encoding="utf8") as f:
        assert f.read(1) == "é"
        assert f.readline() == "€\n"
        auto lines = ["α\n", "last\n"]
        auto index = 0
        for line in f:
            assert line == lines[index]
            index += 1
        assert index == 2
    with gzip.open(path, "rt", newline="\n") as f:
        assert f.read() == "é€\r\nα\rlast\n"

def large_and_bad_paths(str path):
    auto block = b"x" * 9000
    with gzip.open(path, "w") as f:
        for i in range(30):
            assert f.write(block) == len(block)
    with gzip.open(path, "rb") as f:
        for i in range(30):
            assert f.read(9000) == block
        assert f.read(1) == b""
    auto packed = gzip.compress(b"a") + gzip.compress(b"b")[:-1]
    auto fd = os.open(path, os.O_WRONLY | os.O_TRUNC)
    assert os.write(fd, packed) == len(packed)
    os.close(fd)
    auto truncated = False
    try:
        with gzip.open(path, "rb") as f:
            auto ignored = f.read()
    except EOFError:
        truncated = True
    assert truncated

def main():
    auto dir = fs.mkdtemp()
    auto path = dir + "/sample.gz"
    try:
        binary_paths(path)
        text_paths(path)
        large_and_bad_paths(path)
    finally:
        os.unlink(path)
        os.rmdir(dir)
    print("gzip streaming files: PASS")
