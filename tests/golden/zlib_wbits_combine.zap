# #2103: wbits window selection (raw / zlib / gzip / auto-detect), the bufsize
# hint, checksum start `value`, crc32_combine / adler32_combine, and the module
# constants. Every check vector agrees independently with CPython's zlib for the
# same library build; compressed lengths are never asserted.

def assert_wbits_does_not_wrap():
    auto packed = zlib.compress(b"x")
    auto rejected = 0
    for window in [4294967311, -4294967281]:
        try:
            zlib.compress(b"x", wbits=window)
        except zlib.error:
            rejected += 1
        try:
            zlib.decompress(packed, wbits=window)
        except zlib.error:
            rejected += 1
        try:
            zlib.compressobj(wbits=window)
        except zlib.error:
            rejected += 1
        try:
            zlib.decompressobj(wbits=window)
        except zlib.error:
            rejected += 1
    try:
        zlib.compress(b"x", wbits=uint64(18446744073709551601))
    except OverflowError:
        rejected += 1
    try:
        zlib.decompress(packed, wbits=bigint("18446744073709551631"))
    except OverflowError:
        rejected += 1
    assert rejected == 10

def main():
    # Raw DEFLATE (no wrapper): negative wbits on both sides, no header bytes.
    auto raw = zlib.compress(b"hello", wbits=-15)
    assert zlib.decompress(raw, wbits=-15) == b"hello"
    # gzip wrapper via wbits=31, read back by auto-detect (wbits=47).
    auto gz = zlib.compress(b"hello", wbits=31)
    assert zlib.decompress(gz, wbits=47) == b"hello"
    # Default zlib wrapper round-trips; auto-detect (47) reads a zlib stream too.
    auto zz = zlib.compress(b"hello")
    assert zlib.decompress(zz, wbits=47) == b"hello"
    # bufsize is only a hint: a tiny or a huge value yields the same bytes.
    assert zlib.decompress(zz, wbits=15, bufsize=1) == b"hello"
    assert zlib.decompress(zz, bufsize=1 << 20) == b"hello"
    # wbits round-trips across the whole range: zlib (9..15), raw (-9..-15),
    # gzip (25..31).
    for w in [9, 10, 11, 12, 13, 14, 15]:
        assert zlib.decompress(zlib.compress(b"payload", 6, w), w) == b"payload"
    for w in [-9, -10, -11, -12, -13, -14, -15]:
        assert zlib.decompress(zlib.compress(b"payload", 6, w), w) == b"payload"
    for w in [25, 26, 27, 28, 29, 30, 31]:
        assert zlib.decompress(zlib.compress(b"payload", 6, w), w) == b"payload"
    # Invalid wbits raises zlib.error.
    auto bad = False
    try:
        auto c = zlib.compress(b"x", wbits=100)
    except zlib.error:
        bad = True
    assert bad
    # Checksums with a start value: running a checksum over pieces with the prior
    # result as the start equals the checksum of the whole.
    assert zlib.crc32(b"world", zlib.crc32(b"hello ")) == zlib.crc32(b"hello world")
    assert zlib.adler32(b"world", zlib.adler32(b"hello ")) == zlib.adler32(b"hello world")
    # Empty input returns the start value (adler32's default start is 1).
    assert zlib.crc32(b"", 7) == 7
    assert zlib.adler32(b"") == 1
    assert zlib.crc32(b"") == 0
    # The start value is taken modulo 2^32 (a negative start wraps like CPython).
    assert zlib.crc32(b"x", -1) == zlib.crc32(b"x", 0xFFFFFFFF)
    # Results are unsigned 32-bit; known check vectors.
    assert zlib.crc32(b"123456789") == 3421780262
    assert zlib.crc32(b"The quick brown fox jumps over the lazy dog") == 1095738169
    assert zlib.adler32(b"Wikipedia") == 300286872
    assert zlib.adler32(b"") == 1
    assert zlib.crc32(b"") == 0
    # combine helpers equal the running checksum of the concatenation.
    auto c1 = zlib.crc32(b"hello ")
    auto c2 = zlib.crc32(b"world")
    assert zlib.crc32_combine(c1, c2, 5) == zlib.crc32(b"hello world")
    auto a1 = zlib.adler32(b"hello ")
    auto a2 = zlib.adler32(b"world")
    assert zlib.adler32_combine(a1, a2, 5) == zlib.adler32(b"hello world")
    # Module constants (resolve with or without `import zlib`).
    assert zlib.MAX_WBITS == 15
    assert zlib.DEFLATED == 8
    assert zlib.DEF_MEM_LEVEL == 8
    assert zlib.DEF_BUF_SIZE == 16384
    assert zlib.Z_NO_COMPRESSION == 0
    assert zlib.Z_BEST_SPEED == 1
    assert zlib.Z_BEST_COMPRESSION == 9
    assert zlib.Z_DEFAULT_COMPRESSION == -1
    assert zlib.Z_DEFAULT_STRATEGY == 0
    assert zlib.Z_FILTERED == 1
    assert zlib.Z_HUFFMAN_ONLY == 2
    assert zlib.Z_RLE == 3
    assert zlib.Z_FIXED == 4
    assert zlib.Z_NO_FLUSH == 0
    assert zlib.Z_PARTIAL_FLUSH == 1
    assert zlib.Z_SYNC_FLUSH == 2
    assert zlib.Z_FULL_FLUSH == 3
    assert zlib.Z_FINISH == 4
    assert zlib.Z_BLOCK == 5
    assert zlib.Z_TREES == 6
    assert len(zlib.ZLIB_VERSION) > 0
    assert len(zlib.ZLIB_RUNTIME_VERSION) > 0
    assert_wbits_does_not_wrap()
    print("zlib wbits / combine / constants: PASS")
