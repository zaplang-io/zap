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
    print("zlib.error catchability: PASS")
