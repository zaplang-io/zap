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
    auto external = hex.decode(
        "1f8b08080700000004ff73616d706c6500010300fcff616263c241243503000000",
    )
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

def text_failures(str path):
    with gzip.open(path, "wb") as f:
        f.write(b"\xff\rX")
    with gzip.open(path, "rt", errors="replace") as f:
        assert f.read(1) == "�"
        assert f.read() == "\nX"
    with gzip.open(path, "rt", errors="ignore") as f:
        assert f.read(1) == "\n"
        assert f.read() == "X"
    auto rejected = 0
    try:
        with gzip.open(path, "rt") as f:
            auto bad = f.read(1)
    except ValueError:
        rejected += 1
    try:
        with gzip.open(path, "rt", encoding="ascii") as f:
            pass
    except ValueError:
        rejected += 1
    try:
        with gzip.open(path, "wat") as f:
            pass
    except ValueError:
        rejected += 1
    assert rejected == 3

def large_and_bad_paths(str path):
    auto block = b"x" * 9000
    with gzip.open(path, "w") as f:
        for i in range(30):
            assert f.write(block) == len(block)
    with gzip.open(path, "rb") as f:
        for i in range(30):
            assert f.read(9000) == block
        assert f.read(1) == b""
    auto complete = gzip.compress(b"a")
    auto next = gzip.compress(b"b")
    for partial in [next[:2], next[:9], next[:-1]]:
        auto packed = complete + partial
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

struct MemoryGzipStream:
    bytes data
    int64 position
    int64 flushes
    bool can_seek

    def read(self, int64 size) -> bytes:
        auto start = self.position
        self.position = min(start + min(size, 3), len(self.data))
        return self.data[start:self.position]

    def write(self, bytes data) -> int64:
        auto size = min(5, len(data))
        assert self.position == len(self.data)
        self.data = self.data + data[:size]
        self.position += size
        return size

    def flush(self):
        self.flushes += 1

    def seek(self, int64 offset, int64 whence) -> int64:
        assert self.can_seek
        if whence == 0:
            self.position = offset
        elif whence == 1:
            self.position += offset
        return self.position

    def seekable(self) -> bool:
        return self.can_seek

def borrowed_files():
    auto stream = MemoryGzipStream(data=b"skip", position=4, flushes=0, can_seek=True)
    auto writer = gzip.GzipFile(
        fileobj=stream,
        filename="path/café.gz",
        mode="wb",
        mtime=123456,
    )
    assert writer.name == "path/café.gz"
    assert writer.mode == "wb"
    assert writer.writable() and writer.seekable() and not writer.readable()
    assert writer.mtime.unwrap() == 123456
    assert not writer.closed
    with writer as w:
        w.writelines([b"ab\n", b"cd\n"])
        w.flush()
        assert stream.flushes == 1
        assert len(stream.data) > 4
        assert writer.tell() == 6
        assert writer.seek(2, 1) == 8
        assert writer.write(b"end") == 3
    assert stream.flushes == 2
    assert writer.closed
    writer.close_()
    assert stream.flushes == 2
    assert gzip.decompress(stream.data[4:]) == b"ab\ncd\n\x00\x00end"
    auto rejected = False
    try:
        writer.write(b"closed")
    except ValueError:
        rejected = True
    assert rejected

    stream.position = 4
    with gzip.GzipFile(fileobj=stream) as f:
        assert f.readable() and not f.writable() and f.seekable()
        assert f.mtime.is_none()
        assert f.peek(1)[0] == 97
        assert f.tell() == 0
        assert f.mtime.unwrap() == 123456
        assert f.member_name == "café"
        assert f.read1(1) == b"a"
        auto target = bytearray(b"????")
        assert f.readinto(target) == 4
        assert bytes(target) == b"b\ncd"
        assert f.seek(0) == 0
        assert f.readlines(4) == [b"ab\n", b"cd\n"]
        assert f.seek(-3, 2) == 8
        assert f.read() == b"end"

    stream.position = 4
    stream.can_seek = False
    with gzip.open(stream) as f:
        assert not f.seekable()
        assert f.read(1) == b"a"
        rejected = False
        try:
            f.seek(0)
        except OSError:
            rejected = True
        assert rejected
        assert f.read(2) == b"b\n"
    stream.position = 4
    with gzip.open(stream, "rt") as f:
        assert f.readline() == "ab\n"

def main():
    auto dir = fs.mkdtemp()
    auto path = dir + "/sample.gz"
    try:
        binary_paths(path)
        text_paths(path)
        text_failures(path)
        large_and_bad_paths(path)
        borrowed_files()
    finally:
        os.unlink(path)
        os.rmdir(dir)
    print("gzip streaming files: PASS")
