# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): 4 cases,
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

def main():
    print("== case: bytes_basics ==")
    c0_main()
    print("== case: bytes_sha256 ==")
    c1_main()
    print("== case: bytes_translate ==")
    c2_main()
    print("== case: bytes_translate_reject ==")
    c3_main()
