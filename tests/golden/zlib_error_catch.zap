# #2102: zlib faults raise a catchable `zlib.error` (CPython's spelling), a flat
# subclass of Exception. Every failure mode is caught by `except zlib.error`, and
# — since it subclasses Exception — also by `except Exception`; an unrelated
# exception is NOT caught by `except zlib.error`.

def caught_as_zlib_error(bytes data) -> bool:
    try:
        auto out = zlib.decompress(data)
        return False
    except zlib.error:
        return True

def caught_as_exception(bytes data) -> bool:
    try:
        auto out = zlib.decompress(data)
        return False
    except Exception:
        return True

struct CompressionScope:
    list[int64] exits

    def __enter__(self) -> CompressionScope:
        return self

    def __exit__(self):
        self.exits.append(1)

def assert_gzip_cleanup():
    auto steps = [0]
    try:
        with CompressionScope(exits=steps) as scope:
            try:
                auto bad = gzip.decompress(b"not gzip")
                steps.append(4)
            finally:
                steps.append(2)
    except Exception:
        steps.append(3)
    assert steps == [0, 2, 1, 3]

def assert_gzip_faults():
    auto caught = 0
    try:
        auto bad = gzip.compress(b"x", 10)
        assert False
    except zlib.error:
        caught += 1
    auto good = gzip.compress(b"x")
    try:
        auto bad = gzip.decompress(good[:-1])
    except Exception:
        caught += 1
    assert caught == 2

def assert_compression_levels():
    assert gzip.decompress(gzip.compress(b"x", bigint(5))) == b"x"
    assert zlib.decompress(zlib.compress(b"x", uint8(9))) == b"x"
    assert gzip.decompress(gzip.compress(b"x", int8(-1))) == b"x"
    auto rejected = 0
    for level in [4294967296, 4294967297, 4294967305, -4294967297]:
        try:
            auto bad = gzip.compress(b"x", level)
            assert False
        except zlib.error:
            rejected += 1
        try:
            auto bad = zlib.compress(b"x", level)
            assert False
        except zlib.error:
            rejected += 1
    try:
        auto bad = gzip.compress(b"x", uint64(18446744073709551615))
        assert False
    except OverflowError:
        rejected += 1
    try:
        auto bad = zlib.compress(b"x", bigint("18446744073709551616"))
        assert False
    except OverflowError:
        rejected += 1
    assert rejected == 10

def assert_gzip_members():
    auto empty = gzip.compress(b"")
    auto first = gzip.compress(b"ab")
    auto later = gzip.compress(b"cd")
    assert gzip.decompress(b"") == b""
    assert gzip.decompress(empty + b"\x00" + first + empty + later + empty + b"\x00\x00") == b"abcd"
    auto many = empty
    for i in range(30):
        many = many + b"\x00" + first
    assert gzip.decompress(many) == b"ab" * 30
    auto z = zlib.compress(b"ab")
    assert zlib.decompress(z + b"junk" + later) == b"ab"
    auto rejected = 0
    for tail in [b"x", b"junk", later[:1], later[:6], later[:11], later[:-1]]:
        try:
            auto bad = gzip.decompress(first + b"\x00" + tail)
        except Exception:
            rejected += 1
    assert rejected == 6

def assert_bad_gzip_files():
    auto good = gzip.compress(b"abc", 0)
    auto first = gzip.compress(b"first")
    auto bad_crc = good[:-8] + bytes([good[-8] ^ 1]) + good[-7:]
    auto bad_size = good[:-4] + bytes([good[-4] ^ 1]) + good[-3:]
    auto bad_method = good[:2] + b"\x07" + good[3:]
    auto bad_deflate = good[:10] + b"\x07" + good[11:]
    auto rejected = 0
    for bad in [b"x", zlib.compress(b"x"), first + bad_crc, first + bad_size, bad_method]:
        try:
            auto out = gzip.decompress(bad)
            assert False
        except gzip.BadGzipFile:
            rejected += 1
    for bad in [good[:3], good[:12], good[:-1]]:
        try:
            auto out = gzip.decompress(first + bad)
            assert False
        except EOFError:
            rejected += 1
    try:
        auto out = gzip.decompress(bad_deflate)
        assert False
    except zlib.error:
        rejected += 1
    try:
        auto out = gzip.decompress(bad_crc)
        assert False
    except OSError:
        rejected += 1
    assert rejected == 10

def assert_gzip_header():
    auto prefix = b"\x1f\x8b\x08\x00\x00\x00\x00\x00"
    assert gzip.compress(b"x")[:10] == prefix + b"\x00\xff"
    assert gzip.compress(b"x", -1)[:10] == prefix + b"\x00\xff"
    assert gzip.compress(b"x", 0)[:10] == prefix + b"\x04\xff"
    assert gzip.compress(b"x", 1)[:10] == prefix + b"\x04\xff"
    assert gzip.compress(b"x", 6)[:10] == prefix + b"\x00\xff"
    assert gzip.compress(b"x", 9)[:10] == prefix + b"\x02\xff"
    assert gzip.compress(b"x", mtime=0x78563412)[4:8] == b"\x12\x34\x56\x78"
    assert gzip.compress(b"x", mtime=4294967295)[4:8] == b"\xff\xff\xff\xff"
    assert gzip.compress(b"x", mtime=None)[4:8] != b"\x00\x00\x00\x00"
    auto rejected = 0
    for stamp in [-1, 4294967296]:
        try:
            auto bad = gzip.compress(b"x", mtime=stamp)
            assert False
        except OverflowError:
            rejected += 1
    assert rejected == 2

def main():
    # A corrupt header / garbage input raises zlib.error.
    assert caught_as_zlib_error(b"not zlib data")
    assert caught_as_exception(b"not zlib data")
    # An empty / truncated stream raises zlib.error.
    assert caught_as_zlib_error(b"")
    auto good = zlib.compress(b"hello world")
    assert caught_as_zlib_error(good[:3])
    # A bad compression level raises zlib.error.
    auto bad_level = False
    try:
        auto c = zlib.compress(b"hi", 42)
    except zlib.error:
        bad_level = True
    assert bad_level
    # A successful decompress does NOT raise.
    assert not caught_as_zlib_error(good)
    assert zlib.decompress(good) == b"hello world"
    # `except zlib.error` is specific: a ZeroDivisionError is not caught by it and
    # propagates to the surrounding ZeroDivisionError handler.
    auto only_zlib = False
    auto saw_zero = False
    try:
        try:
            auto z = 1 // 0
        except zlib.error:
            only_zlib = True
    except ZeroDivisionError:
        saw_zero = True
    assert saw_zero
    assert not only_zlib
    assert_compression_levels()
    assert_gzip_cleanup()
    assert_gzip_faults()
    assert_gzip_members()
    assert_bad_gzip_files()
    assert_gzip_header()
    print("zlib.error catchability: PASS")
