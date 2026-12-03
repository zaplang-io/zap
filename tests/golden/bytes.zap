# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): 6 cases,
# one compile+link+run cycle. Banner `== case: <stem> ==` localizes a diff.
# Strategy: bin-packed (no symbol rename).

# === case: bytes_basics ===
# Golden fixture: the `bytes` value type (ticket #337).
#
# Construction (b"..." literal, bytes(str), bytes(list[int]), bytes()), len,
# byte indexing (-> int64 in 0..=255), slicing, concatenation, equality, and the
# str<->bytes round-trip (UTF-8 encode/decode).
def c0_main():
    auto b = b"hello"
    print(len(b))  # 5
    print(b[0])  # 104
    print(b[4])  # 111
    print(b[-1])  # 111
    print(str(b[1:4], "utf-8"))  # ell
    print(len(b[1:4]))  # 3
    print(str(b[::2], "utf-8"))  # hlo
    auto from_str = bytes("hi")
    print(len(from_str))  # 2
    print(from_str[0])  # 104
    auto from_list = bytes([104, 105])
    print(str(from_list, "utf-8"))  # hi
    print(str(from_str == from_list))  # True
    print(str(b == from_str))  # False
    print(str(b"ab" + b"cd", "utf-8"))  # abcd
    print(len(bytes()))  # 0
    print(str(bytes("café"), "utf-8"))  # café  (UTF-8 round-trip)
    print(str(b"café" == bytes("café")))  # True

# === case: bytes_sha256 ===
# Golden fixture: SHA-256 over bytes -> hex (ticket #337 / #105). Confirms the
# hashing API consumes the `bytes` type, and that hex.encode of the raw
# streaming digest matches the one-shot hex digest.
def c1_main():
    print(crypto.sha256(b"abc"))  # ba7816bf...20015ad
    auto h = crypto.sha256_new()
    crypto.update(h, b"abc")
    print(hex.encode(crypto.digest(h)))  # identical to the line above
    print(crypto.sha256(bytes("héllo")))  # 3c48591d...6068179

# === case: bytes_translate ===
# Golden fixture: bulk `bytes.translate(table[, delete])` + `bytes.maketrans`
# (ticket #1099). Byte-table translation in one native pass, Python parity:
# identity tables, a DNA-complement table, the optional delete set
# (deletion-wins over remapping), empty input, non-ASCII (0x80..0xFF) bytes, and
# the maketrans/translate round-trip. The table-length and maketrans
# equal-length faults are catchable and covered by bytes_translate_reject.zap;
# str.translate(dict) regression lives in str_translate.zap.
def c2_main():
    # --- identity table: output == input --------------------------------
    auto ident = bytes.maketrans(b"", b"")
    print(str(b"hello".translate(ident), "utf-8"))  # hello
    print(len(ident))  # 256

    # --- single-byte remap ----------------------------------------------
    auto t = bytes.maketrans(b"ab", b"AB")
    print(str(b"abcab".translate(t), "utf-8"))  # ABcAB
    print(str(b"zzz".translate(t), "utf-8"))  # zzz  (no source byte matches)

    # --- DNA complement (the issue's reverse-complement leg) ------------
    auto comp = bytes.maketrans(b"ACGTacgt", b"TGCATGCA")
    print(str(b"ACGTacgt".translate(comp), "utf-8"))  # TGCATGCA
    print(str(b"GATTACA".translate(comp), "utf-8"))  # CTAATGT

    # --- empty input -> empty output ------------------------------------
    print(len(b"".translate(comp)))  # 0

    # --- delete set: non-overlapping with the table ---------------------
    print(str(b"a\nb\nc".translate(ident, b"\n"), "utf-8"))  # abc

    # --- delete set overlapping the remapped bytes: deletion WINS -------
    # `a` is remapped to `A` by `t`, but also in the delete set, so it is
    # dropped rather than translated (CPython parity).
    print(str(b"abcab".translate(t, b"a"), "utf-8"))  # Bc B  -> "BcB"
    print(str(b"abcab".translate(t, b"a") == b"BcB"))  # True

    # --- empty delete set behaves like no delete set --------------------
    print(str(b"abcab".translate(t, b"") == b"abcab".translate(t)))  # True

    # --- non-ASCII (0x80..0xFF) bytes, unsigned, no sign extension ------
    auto hi = bytes.maketrans(bytes([0x80, 0xFF]), bytes([0x01, 0x02]))
    auto out = bytes([0x80, 0x00, 0xFF]).translate(hi)
    print(out[0])  # 1
    print(out[1])  # 0
    print(out[2])  # 2

    # --- maketrans + translate round-trip: table then its inverse = id --
    auto fwd = bytes.maketrans(b"ACGT", b"TGCA")
    auto inv = bytes.maketrans(b"TGCA", b"ACGT")
    auto seq = b"ACGTACGTAC"
    print(str(seq.translate(fwd).translate(inv) == seq))  # True

# === case: bytes_translate_reject ===
# Golden fixture: the catchable `ValueError` faults of `bytes.translate` /
# `bytes.maketrans` (ticket #1099). A `translate` table that is not exactly 256
# bytes (both shorter and longer) and a `maketrans` whose `frm`/`to` differ in
# length each raise a catchable `ValueError` (CPython parity), reaching a
# `try/except` rather than terminating the process.
def c3_main():
    # table shorter than 256 bytes -> ValueError
    try:
        print(str(b"abc".translate(b"short")))
    except ValueError:
        print("short-table-caught")

    # table longer than 256 bytes -> ValueError. Build a 300-byte table.
    auto ident = bytes.maketrans(b"", b"")
    auto toolong = ident + bytes([0, 0, 0, 0])  # 260 bytes
    try:
        print(str(b"abc".translate(toolong)))
    except ValueError:
        print("long-table-caught")

    # maketrans with unequal frm/to lengths -> ValueError
    try:
        auto t = bytes.maketrans(b"abc", b"xy")
        print(str(t))
    except ValueError:
        print("maketrans-len-caught")

    # a valid table still works after the caught faults (state is intact).
    auto ok = bytes.maketrans(b"a", b"Z")
    print(str(b"banana".translate(ok), "utf-8"))  # bZnZnZ

def hex_arg_data() -> bytes:
    print("data")
    return b"abc"


def hex_arg_sep() -> str:
    print("sep")
    return ":"


def hex_arg_count() -> int64:
    print("count")
    return -2


def hex_grouping():
    auto data = bytes([240, 241, 242, 243, 244, 245])
    int64 smallest = -9223372036854775807 - 1
    int64 largest = 9223372036854775807
    assert hex.encode(data, "-") == "f0-f1-f2-f3-f4-f5"
    assert hex.encode(data, "_", 2) == "f0f1_f2f3_f4f5"
    assert hex.encode(data, ":", 4) == "f0f1:f2f3f4f5"
    assert hex.encode(data, ":", -4) == "f0f1f2f3:f4f5"
    assert hex.encode(data, ":", 0) == "f0f1f2f3f4f5"
    assert hex.encode(data, sep="_", bytes_per_sep=2) == "f0f1_f2f3_f4f5"
    assert hex.encode(data, ":", smallest) == "f0f1f2f3f4f5"
    assert hex.encode(data, ":", largest) == "f0f1f2f3f4f5"
    assert hex.encode(data, ":", len(data)) == "f0f1f2f3f4f5"
    assert hex.encode(b"", ":") == ""
    assert hex.encode(b"a", ":") == "61"
    assert hex.encode(data, b".") == "f0.f1.f2.f3.f4.f5"
    assert hex.encode(b"ab", b"\x00") == "61\x0062"
    assert hex.encode("é", ":") == "c3:a9"
    assert hex.encode(bytearray(data), "_", 2) == "f0f1_f2f3_f4f5"
    assert hex.encode(bytearray(), ":") == ""
    auto view = data.view(1, 5).view(1, 3)
    assert hex.encode(view, b":") == "f2:f3"
    assert hex.encode(data.view(2, 2), b":") == ""
    assert hex.decode(bytearray(b"f0F1")) == data[:2]
    assert hex.decode(bytearray()) == b""
    assert hex.decode(b"xF0f1y".view(1, 5)) == data[:2]
    assert hex.decode(b"x".view(1, 1)) == b""
    assert crypto.hex(bytearray(data), bytes_per_sep=-4, sep=":") == "f0f1f2f3:f4f5"
    assert crypto.hex(data=view, sep=":", bytes_per_sep=1) == "f2:f3"
    assert crypto.unhex(bytearray(b"F0f1")) == data[:2]
    assert crypto.unhex(b"xF0f1y".view(1, 5)) == data[:2]
    assert hex.encode(bytes_per_sep=hex_arg_count(), sep=hex_arg_sep(), data=hex_arg_data()) == "6162:63"

    for sep in ["", "--", "é"]:
        try:
            hex.encode(b"", sep)
            assert False
        except ValueError:
            pass
    try:
        crypto.hex(data, b"\xff", 0)
        assert False
    except ValueError:
        pass
    for invalid in [b"a", b"zz", b" 6162 ", b"61  62"]:
        try:
            hex.decode(bytearray(invalid))
            assert False
        except Exception:
            pass
        try:
            crypto.unhex(invalid.view())
            assert False
        except Exception:
            pass
    print("hex grouping ok")


struct HexReader:
    int64 offset

    def fromhex(self, int64 value) -> int64:
        return self.offset + value


def hex_shadow():
    auto bytes = HexReader(offset=5)
    assert bytes.fromhex(7) == 12


def hex_methods():
    assert b"".hex() == ""
    assert bytearray().hex() == ""
    assert b"abc".view(1, 1).hex() == ""
    assert b"Ab\x00\xff".hex() == "416200ff"
    assert b"123".hex("_", 2) == "31_3233"
    assert bytearray(b"123").hex(sep=b".", bytes_per_sep=-2) == "3132.33"
    assert b"x123y".view(1, 4).hex(bytes_per_sep=2, sep=":") == "31:3233"
    assert b"123".hex(sep="_", bytes_per_sep=2) == "31_3233"
    assert bytearray(b"123").hex(sep="_", bytes_per_sep=2) == "31_3233"
    assert b"x123y".view(1, 4).hex(sep="-", bytes_per_sep=-2) == "3132-33"
    assert hex_arg_data().hex(bytes_per_sep=hex_arg_count(), sep=hex_arg_sep()) == "6162:63"

    auto all_bytes = bytes([i for i in range(256)])
    assert all_bytes.hex() == hex.encode(all_bytes)
    assert bytearray(all_bytes).hex() == all_bytes.hex()
    assert (b"!" + all_bytes + b"!").view(1, 257).hex() == all_bytes.hex()
    assert bytes.fromhex(all_bytes.hex()) == all_bytes
    assert bytes(bytearray.fromhex(all_bytes.hex())) == all_bytes

    assert bytes.fromhex("2Ef0 F1f2  ") == b".\xf0\xf1\xf2"
    assert bytes.fromhex(" 61\t62\n63\r\x0b\x0c") == b"abc"
    assert bytes.fromhex("") == b""
    assert bytes.fromhex(" \t\n\r\x0b\x0c") == b""
    assert bytearray.fromhex("") == bytearray()
    assert bytearray.fromhex(" \t\n\r\x0b\x0c") == bytearray()
    bytearray mutable = bytearray.fromhex("  61 62\t63\n")
    mutable.append(100)
    mutable[0] = 65
    assert bytes(mutable) == b"Abcd"

    for invalid in ["a b", "abc", "zz", "6\t1", "61 6 ", "61\u00a062", "61\x0062", "61 0x", "é1"]:
        try:
            bytes.fromhex(invalid)
            assert False
        except ValueError:
            pass
        try:
            bytearray.fromhex(invalid)
            assert False
        except ValueError:
            pass
    try:
        b"ab".hex("--")
        assert False
    except ValueError:
        pass
    try:
        bytearray().hex(b"\xff")
        assert False
    except ValueError:
        pass
    try:
        b"ab".view().hex("é")
        assert False
    except ValueError:
        pass

    hex_shadow()
    print("hex methods ok")


def main():
    print("== case: bytes_basics ==")
    c0_main()
    print("== case: bytes_sha256 ==")
    c1_main()
    print("== case: bytes_translate ==")
    c2_main()
    print("== case: bytes_translate_reject ==")
    c3_main()
    print("== case: hex_grouping ==")
    hex_grouping()
    print("== case: hex_methods ==")
    hex_methods()
