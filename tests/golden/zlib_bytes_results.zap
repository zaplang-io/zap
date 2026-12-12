# #2101: zlib / gzip compress & decompress results are `bytes`, not a str-like
# value. Exhaustive byte-operation readback on inferred (`auto`) locals and on
# direct use, covering every row of the issue table (len, int indexing, bytes
# slicing, iteration, comparison, concatenation, decode, hex, list[bytes]) with
# non-UTF-8 and multibyte data. Round-trips are deterministic and independently
# agree with CPython's zlib; the compressed length is never asserted (it varies
# by zlib build).

def check_roundtrip(bytes original):
    auto comp = zlib.compress(original)
    auto back = zlib.decompress(comp)
    # The result is bytes: byte length, bytes slicing, concatenation, equality.
    assert back == original
    assert len(back) == len(original)
    assert back + b"" == original
    assert back[:] == original
    auto mid = len(original) // 2
    assert back[:mid] + back[mid:] == original
    assert back + bytes([0, 255]) == original + bytes([0, 255])
    # int indexing and iteration over the byte values.
    if len(original) > 0:
        assert back[0] == original[0]
        assert back[-1] == original[-1]
        assert back[0] >= 0 and back[0] <= 255
    # gzip framing round-trips to the same bytes (the shared #2101 fix).
    assert gzip.decompress(gzip.compress(original)) == original

def assert_buffer_inputs():
    auto payload = b"\x00\xffabc"
    auto view = (b"x" + payload + b"y").view(1, 6)
    auto array = bytearray(payload)
    auto gz = gzip.compress(array)
    auto zz = zlib.compress(array)
    array[1] = 1
    assert gzip.decompress(bytearray(gz)) == payload
    assert zlib.decompress(bytearray(zz)) == payload
    auto gz_view = (b"x" + gzip.compress(view) + b"y").view(1, len(gz) + 1)
    auto zz_view = (b"x" + zlib.compress(view) + b"y").view(1, len(zz) + 1)
    assert gzip.decompress(gz_view) == payload
    assert zlib.decompress(zz_view) == payload
    assert zlib.crc32(view) == zlib.crc32(payload)
    assert zlib.adler32(view) == zlib.adler32(payload)
    assert zlib.crc32(array) == zlib.crc32(b"\x00\x01abc")
    assert zlib.adler32(array) == zlib.adler32(b"\x00\x01abc")
    assert zlib.crc32(b"xy".view(1, 1), 8) == 8
    assert zlib.adler32(bytearray(), 8) == 8
    assert gzip.decompress(b"x".view(0, 0)) == b""
    assert zlib.decompress(zlib.compress(bytearray())) == b""

def main():
    # Multibyte UTF-8 text: 5 bytes, 2 code points — the result counts BYTES.
    auto data = zlib.decompress(zlib.compress("é€"))
    assert len(data) == 5
    assert data == bytes([0xc3, 0xa9, 0xe2, 0x82, 0xac])
    assert str(data, "utf-8") == "é€"
    assert data.hex() == "c3a9e282ac"
    # Compressed output is arbitrary binary: len counts bytes, indexing is int.
    auto comp = zlib.compress(b"abc")
    assert len(comp) == len(comp[:])
    for x in comp:
        assert x >= 0 and x <= 255
    # Comparison operators work on bytes results (ZAP6001 before #2101).
    auto a = zlib.decompress(zlib.compress(b"abc"))
    assert a == b"abc"
    assert a != b"abd"
    assert a < b"abd"
    assert b"aba" < a
    # A bytes result flows into a list[bytes] (ZAP6001 before #2101).
    list[bytes] xs = [zlib.compress(b"abc"), zlib.decompress(zlib.compress(b"z"))]
    assert len(xs) == 2
    assert xs[1] == b"z"
    # Exhaustive round-trips: empty, ascii, every byte value, binary, multibyte.
    check_roundtrip(b"")
    check_roundtrip(b"hello world")
    list[int64] allbytes = []
    for i in range(256):
        allbytes.append(i)
    check_roundtrip(bytes(allbytes))
    check_roundtrip(bytes([0, 0, 0, 255, 254, 128]))
    check_roundtrip(bytes("é€ mixed text with 日本語".encode()))
    # Slicing with a step on a decompress result.
    auto r = zlib.decompress(zlib.compress(bytes([10, 20, 30, 40, 50])))
    assert r[1:4] == bytes([20, 30, 40])
    assert r[::2] == bytes([10, 30, 50])
    assert_buffer_inputs()
    print("zlib/gzip bytes result operations: PASS")
