# Golden fixture: the bz2 (libbz2) and lzma (liblzma) one-shot codecs (zaplang-io/
# zap#2441). Compress -> decompress round-trips (str and bytes input, a non-default
# level/preset), that a repetitive input actually shrinks, and that a corrupt
# stream raises a catchable ValueError. Only fixed labels / lengths are printed.
# NOTE: needs libbz2 / liblzma in the CI toolchain image (#2441) to link.

import bz2
import lzma


def main():
    bytes data = bytes("hello world " * 200)

    if bz2.decompress(bz2.compress(data)) == data:
        print("bz2:roundtrip")
    if bz2.decompress(bz2.compress(data, compresslevel=1)) == data:
        print("bz2:level1")
    if lzma.decompress(lzma.compress(data)) == data:
        print("lzma:roundtrip")
    if lzma.decompress(lzma.compress(data, preset=0)) == data:
        print("lzma:preset0")

    # str input is compressed as its UTF-8 bytes; "café" is 5 bytes.
    bytes cs = bz2.compress("café")
    print(len(bz2.decompress(cs)))
    bytes xs = lzma.compress("café")
    print(len(lzma.decompress(xs)))

    # A repetitive input compresses well below its original size.
    if len(bz2.compress(data)) < len(data):
        print("bz2:smaller")
    if len(lzma.compress(data)) < len(data):
        print("lzma:smaller")

    # A corrupt / truncated stream raises a catchable ValueError.
    auto a = "no"
    try:
        auto _x = bz2.decompress(bytes([1, 2, 3, 4, 5, 6, 7, 8]))
    except ValueError:
        a = "yes"
    print("bz2:corrupt:" + a)
    auto b = "no"
    try:
        auto _y = lzma.decompress(bytes([1, 2, 3, 4, 5, 6, 7, 8]))
    except ValueError:
        b = "yes"
    print("lzma:corrupt:" + b)
