# #2104: zlib.compressobj / decompressobj streaming objects. Covers one-byte
# feeding, flush modes, max_length draining + unconsumed_tail, concatenated
# streams + unused_data + eof, copy() divergence on both object kinds, preset
# dictionaries (matching / wrong / missing), and the error on reuse after a
# Z_FINISH flush. Round-trips agree independently with CPython's zlib.

def roundtrip_stream(bytes payload) -> bytes:
    auto c = zlib.compressobj()
    bytes out = b""
    for i in range(len(payload)):
        out = out + c.compress(payload[i:i + 1])
    out = out + c.flush()
    auto d = zlib.decompressobj()
    return d.decompress(out)

def assert_compressobj_option_bounds():
    auto rejected = 0
    try:
        zlib.compressobj(method=4294967304)
    except OverflowError as e:
        assert "method" in e
        rejected += 1
    try:
        zlib.compressobj(memLevel=-4294967288)
    except OverflowError as e:
        assert "memLevel" in e
        rejected += 1
    try:
        zlib.compressobj(strategy=4294967296)
    except OverflowError as e:
        assert "strategy" in e
        rejected += 1
    try:
        zlib.compressobj(memLevel=uint64(9223372036854775816))
    except OverflowError:
        rejected += 1
    try:
        zlib.compressobj(strategy=bigint("18446744073709551616"))
    except OverflowError:
        rejected += 1
    for option in [0, 10]:
        try:
            zlib.compressobj(memLevel=option)
        except zlib.error:
            rejected += 1
    assert rejected == 7

    auto stream = zlib.compressobj(
        method=int8(8),
        memLevel=uint64(1),
        strategy=bigint(4),
    )
    assert zlib.decompress(stream.compress(b"xy") + stream.flush()) == b"xy"

def main():
    # One-byte-at-a-time feed round-trips, including empty and non-UTF-8 bytes.
    assert roundtrip_stream(b"hello world") == b"hello world"
    assert roundtrip_stream(b"") == b""
    assert roundtrip_stream(bytes([0, 255, 0, 255, 127, 128])) == bytes([0, 255, 0, 255, 127, 128])

    # Chunked compress then a one-shot decompress agree.
    auto c = zlib.compressobj()
    auto blob = c.compress(b"hello ") + c.compress(b"world") + c.flush()
    assert zlib.decompress(blob) == b"hello world"

    # Concatenated stream: decompress stops at the end, eof is true, and the
    # trailing bytes surface in unused_data; unconsumed_tail is empty.
    auto d = zlib.decompressobj()
    assert d.decompress(blob + b"TAIL") == b"hello world"
    assert d.eof
    assert d.unused_data == b"TAIL"
    assert d.unconsumed_tail == b""
    # Feeding more after eof yields nothing and accrues to unused_data.
    assert d.decompress(b"MORE") == b""
    assert d.unused_data == b"TAILMORE"

    # max_length draining: bounded output, remainder in unconsumed_tail, eof only
    # once the whole stream is consumed.
    auto d2 = zlib.decompressobj()
    auto p1 = d2.decompress(blob, 4)
    assert p1 == b"hell"
    assert not d2.eof
    assert len(d2.unconsumed_tail) > 0
    bytes acc = p1
    while not d2.eof:
        acc = acc + d2.decompress(d2.unconsumed_tail, 4)
    assert acc == b"hello world"
    assert d2.eof
    assert d2.unconsumed_tail == b""

    # A sync flush keeps the stream open and yields a decodable prefix.
    auto cs = zlib.compressobj()
    auto part = cs.compress(b"hello ") + cs.flush(zlib.Z_SYNC_FLUSH)
    auto rest = cs.compress(b"world") + cs.flush()
    auto dp = zlib.decompressobj()
    assert dp.decompress(part) == b"hello "
    assert not dp.eof
    assert dp.decompress(rest) == b"world"
    assert dp.eof

    # compressobj.copy() diverges: both share the prefix, then differ.
    auto co = zlib.compressobj()
    auto head = co.compress(b"abc")
    auto cp = co.copy()
    auto t1 = head + co.compress(b"XYZ") + co.flush()
    auto t2 = head + cp.compress(b"123") + cp.flush()
    assert zlib.decompress(t1) == b"abcXYZ"
    assert zlib.decompress(t2) == b"abc123"

    # Reuse after a Z_FINISH flush raises zlib.error.
    auto cf = zlib.compressobj()
    auto done = cf.compress(b"x") + cf.flush()
    auto raised = False
    try:
        auto more = cf.compress(b"y")
    except zlib.error:
        raised = True
    assert raised

    # Preset dictionary: a matching dict round-trips.
    auto dict_bytes = b"commonwords common phrases"
    auto cd = zlib.compressobj(zdict=dict_bytes)
    auto comp = cd.compress(b"common phrases") + cd.flush()
    auto dz = zlib.decompressobj(zdict=dict_bytes)
    assert dz.decompress(comp) == b"common phrases"
    # A wrong dictionary raises zlib.error.
    auto wrong = False
    try:
        auto dz2 = zlib.decompressobj(zdict=b"totally different xx")
        auto bad = dz2.decompress(comp)
    except zlib.error:
        wrong = True
    assert wrong
    # A missing dictionary (Z_NEED_DICT with none supplied) raises zlib.error.
    auto missing = False
    try:
        auto dz3 = zlib.decompressobj()
        auto bad = dz3.decompress(comp)
    except zlib.error:
        missing = True
    assert missing

    # A large payload fed in fixed-size pieces round-trips (bounded memory).
    bytes big = b""
    for i in range(1000):
        big = big + b"abcdefghij"
    auto cbig = zlib.compressobj()
    bytes packed = b""
    for i in range(len(big) // 500):
        packed = packed + cbig.compress(big[i * 500:(i + 1) * 500])
    packed = packed + cbig.flush()
    assert zlib.decompress(packed) == big

    # decompressobj.copy() mid-stream diverges independently of its source.
    auto split = zlib.compressobj()
    auto whole = split.compress(b"streaming copy test") + split.flush()
    auto da = zlib.decompressobj()
    auto first = da.decompress(whole, 4)
    assert first == b"stre"
    auto db = da.copy()
    assert da.decompress(da.unconsumed_tail) == db.decompress(db.unconsumed_tail)

    assert_compressobj_option_bounds()
    print("zlib streaming objects: PASS")
