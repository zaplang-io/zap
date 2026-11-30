# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): 13 cases,
# one compile+link+run cycle. Banner `== case: <stem> ==` localizes a diff.
# Strategy: bin-packed (no symbol rename).

import os
import fs
import io

# === case: bytesview_basic ===
# Borrowed-bytes bytesview (#1082 follow-up): the `bytes` counterpart of strview.
# A non-owning view over an existing `bytes` value's storage — zero alloc, zero
# copy — created with b.view()/b.view(lo, hi). Bounds are BYTE indices (I#337).
# The read-only probes / == / hash / dict lookup reuse strview's raw-byte runtime;
# only creation and `len` (byte count) are byte-specific. Only lookups and counts
# are printed, so the golden is independent of hash iteration order.
def c0_main():
    bytes b = bytes([104, 101, 108, 108, 111])
    bytesview v = b.view(0, 2)
    print(len(v))  # 2
    print(v.startswith(bytes([104])))  # True
    print(v.endswith(bytes([101])))  # True
    print(v.contains(bytes([101])))  # True
    print(v == bytes([104, 101]))  # True
    print(v == bytes([104]))  # False
    bytesview w = b.view(2)  # to end
    print(len(w))  # 3
    bytesview sub = w.view(0, 2)  # sub-view of a view
    print(len(sub))  # 2
    bytes o = v.to_bytes()  # materialize owned bytes
    print(len(o))  # 2

    # bytes-keyed dict probe with a borrow (reuses the str-key entry points).
    dict[bytes, int64] d = {}
    d[bytes([104, 101])] = 7
    print(v in d)  # True
    print(d.get(v, -1))  # 7

# === case: bytesview_gc_survive ===
# Borrowed-bytes GC soundness (#1082 follow-up): a bytesview held across a GC
# safepoint must survive a moving-Immix evacuation of its backing, exactly like
# strview — the view carries its `bytes` backing as a traced interior pointer
# (the 2b base+offset representation, #586), rewritten on a move. Contents only.
def churn(int64 n):
    for i in range(0, n):
        auto g = [i, i + 1, i + 2]

def c1_main():
    bytes b = bytes([98, 111, 114, 114, 111, 119])
    bytesview v = b.view(0, 3)
    churn(200000)
    gc.collect()
    gc.collect()
    print(len(v))  # 3
    print(v == bytes([98, 111, 114]))  # True
    print(v.startswith(bytes([98])))  # True

# === case: char_collections ===
# Golden fixture: `char` collection elements, keys, and values render
# Python-style `'c'` (#709). Before `char` became a distinct IR type it shared
# `Ty::I32` with `int32`, so a char in a collection rendered as its decimal
# codepoint (`[97, 98]`); now the element kind is `Elem::Char` (a char-tagged
# i64 word — byte-identical storage/hashing to an integer element, distinguished
# only for rendering), so every container position renders the quoted char.
# Dicts and sets iterate in HASH order, so each dict/set here is single-entry to
# keep the golden order-independent; the ordered list covers multiple elements.
def c2_main():
    auto s = "ab"
    # List element kind is inferred from the element VALUES (`s[i]` is a char),
    # so a plain list literal of chars is a `list[char]`.
    list[char] cs = [s[0], s[1]]
    print(cs)  # ['a', 'b']
    # A comprehension over a string yields chars, too.
    list[char] comp = [c for c in s]
    print(comp)  # ['a', 'b']
    set[char] one = {chr(97)}
    print(one)  # {'a'}
    # char as a dict KEY renders quoted; the int64 value renders decimal.
    dict[char, int64] dk = {char(120): 1}
    print(dk)  # {'x': 1}
    # char as a dict VALUE renders quoted; the str key renders quoted.
    dict[str, char] dv = {"k": char(121)}
    print(dv)  # {'k': 'y'}
    # str() matches print for a container.
    print(str(cs))  # ['a', 'b']
    # An int32 list is unaffected: it renders decimals (the conflation is gone).
    list[int32] ns = [97, 98]
    print(ns)  # [97, 98]

# === case: char_dict_key_roundtrip ===
# Golden fixture + HARD INVARIANT (#709, #702/#705/D-0122): making `char` a
# distinct IR type must NOT change how a char is hashed or compared as a dict
# key / set element. A char key is still stored and probed through the `_i64`
# runtime entry points (`zap_dict_set_i64_i64` / `zap_dict_contains_i64` /
# `zap_set_add_i64`), byte-identical to the pre-#709 path where `char` was
# `Ty::I32`. This round-trips char keys built one way (string iteration) and
# probed another (`char()`, `chr()`, `s[i]`): if the hash/equality path had
# shifted, these lookups would miss. Only lookups and `len` are printed, never a
# whole multi-entry dict/set, so the golden is independent of hash iteration
# order.
def c3_main():
    auto s = "aba"
    dict[char, int64] counts = {}
    for c in s:
        counts[c] = counts.get(c, 0) + 1
    # Keys inserted as the loop variable `c`; probed as `char(n)` — same key.
    print(counts[char(97)])  # 2
    print(counts[char(98)])  # 1
    print(char(97) in counts)  # True
    print(char(122) in counts)  # False
    print(len(counts))  # 2

    set[char] seen = set[char]()
    for c in s:
        seen.add(c)
    print(char(98) in seen)  # True
    print(chr(97) in seen)  # True
    print(char(122) in seen)  # False
    print(len(seen))  # 2

    # Cross-source key equality: a key inserted as `s[0]` is found by `chr(97)`.
    dict[char, str] m = {}
    m[s[0]] = "first"
    print(m[chr(97)])  # first

# === case: char_scalar ===
# Golden fixture: a `char` scalar renders Python-style everywhere (#709).
# `char` is a distinct IR type (`Ty::Char`) — physically an i32 codepoint, but
# told apart from `int32` at the value layer — so a char from `s[i]`, `chr()`,
# `char()`, or an f-string interpolation renders as its one-codepoint string,
# both through `print` (which now routes `char` through the value renderer) and
# through `str()` / f-strings. `str`/f-string use `str` mode (unquoted); only a
# nested position (a struct field or collection element) quotes it `'c'`.
def c4_main():
    auto s = "Hello"
    print(s[0])  # H   print(char) renders the character, not its codepoint
    print(str(s[1]))  # e
    print(f"{s[2]}")  # l
    print(chr(65))  # A
    print(char(66))  # B
    print(str(chr(97)))  # a
    # A char read by negative index is still a char.
    print(s[-1])  # o

# === case: display_unpacking ===
# Golden fixture: `*`/`**` unpacking in list/set/tuple/dict displays (#598). A
# `*expr` splices an iterable's elements into a list/set/tuple in place, and a
# `**expr` merges another dict's entries with last-wins semantics. Covers
# multiple splats, mixing with ordinary elements, a tuple splat (static arity),
# and a dict merge whose later entry overrides an earlier key. Sums and lengths
# are order-independent, so the output is deterministic for sets.
def c5_main():
    list[int64] xs = [2, 3]
    list[int64] ys = [1, *xs, 4, *xs]
    auto sy = 0
    for y in ys:
        sy = sy + y
    print(sy)
    print(len(ys))

    set[int64] s = {*xs, 5, *[5, 6]}
    auto ss = 0
    for e in s:
        ss = ss + e
    print(ss)
    print(len(s))

    auto tup = (10, 20)
    auto t = (1, *tup, 2)
    print(t[0] + t[1] + t[2] + t[3])

    dict[str, int64] base = {"a": 1, "b": 2}
    dict[str, int64] m = {"a": 100, **base, "c": 3}
    print(m["a"])
    print(m["b"])
    print(m["c"])
    print(len(m))

    dict[str, int64] m2 = {**base, "a": 9}
    print(m2["a"])

# === case: fstring_nested_quote ===
# ticket #498 (pairs with #285/D-0026): an f-string replacement field may
# contain string literals that reuse the f-string's delimiter quote (PEP 701),
# e.g. an inline dict-key subscript or a call argument. An `Optional[T]` field
# renders its payload when present and `None` when absent, matching Python's
# `f"{d.get(k)}"`.
def c6_main():
    dict[str, str] d = {"k": "v", "x": "y"}
    print(f'{d["k"]}')  # double-quote outer, inline subscript
    print(f"{d['x']}")  # single-quote outer
    print(f'{d.get("k")}')  # Optional[str] present -> payload
    print(f'{d.get("absent")}')  # Optional[str] absent -> None
    print(f'len={len("ab")}')  # call argument reusing the outer quote

# === case: fstring_percent_encode ===
# ticket #285: byte -> %XX percent-encoding, the SigV4 canonicalization use
# case that motivated f-string codegen + `{b:02X}` hex specs.
def c7_main():
    auto bytes = [10, 47, 255, 32, 126]
    auto out = ""
    for b in bytes:
        out = out + f"%{b:02X}"
    print(out)

# === case: line_input ===
# Golden fixture: line-oriented input (ticket #969, D-0212). Exercises the
# buffered reader (io.reader / readline / readall / readn) and the fs.lines
# convenience against a fresh mkdtemp sandbox, printing only deterministic
# results. The `input()` builtin reads stdin and is covered by a driver test
# (crates/driver/tests), not here. Cleans up after itself with rmtree.


def c8_main():
    auto d = fs.mkdtemp()
    auto path = os.path_join(d, "data.txt")
    # Three lines; the last has NO trailing newline, to prove readline handles a
    # final unterminated line and that "" (not a blank line) marks EOF.
    fs.write_file(path, "alpha\nbeta\ngamma")

    # Streaming read-ahead loop. readline keeps the trailing '\n', so a blank
    # line would read as "\n" and only true EOF reads as "".
    auto fd = io.open(path, "r")
    auto r = io.reader(fd)
    auto n = 0
    auto line = io.readline(r)
    while line != "":
        n = n + 1
        print(line.removesuffix("\n"))
        line = io.readline(r)
    io.close_fd(fd)
    print(n)  # 3

    # readn then readall over a fresh reader: 5 bytes, then the remainder.
    auto fd2 = io.open(path, "r")
    auto r2 = io.reader(fd2)
    print(io.readn(r2, 5))  # alpha
    print(len(io.readall(r2)))  # 11  = len("\nbeta\ngamma")
    # A drained reader yields "" / 0-length reads.
    print(len(io.readline(r2)))  # 0
    print(len(io.readn(r2, 4)))  # 0
    io.close_fd(fd2)

    # fs.lines: whole-file read split into lines, terminators stripped.
    auto ls = fs.lines(path)
    print(len(ls))  # 3
    for i in range(0, len(ls)):
        print(ls[i])

    fs.rmtree(d)

# === case: print_scalar_values ===
# Golden fixture: bare `print(x)` renders each scalar exactly as `str(x)` does
# (I#493). Before the fix, `print` lowered scalars straight to C `printf` format
# strings: `%f` rendered a float with a fixed six decimals (`27.5` -> `27.500000`)
# and a bool was widened to an int and printed as its all-ones bitpattern
# (`True` -> `-1`). Bare `print` now routes floats and bools through the same
# `str()` lowering, so a float prints `%g`-style (an integral float keeps its
# `.0`, I#384) and a bool prints `True`/`False`. `int` and `str` already matched
# `str()` and are pinned here as a no-regression guard, as is the space-joined
# multi-argument line.
def c9_main():
    print(27.5)  # 27.5   (not 27.500000)
    print(6.0)  # 6.0    (integral float keeps its .0, I#384)
    print(-4.5)  # -4.5
    print(True)  # True   (not -1)
    print(False)  # False
    print(42)  # 42
    print(-7)  # -7
    print("hello")  # hello
    print(1.5, True, 42)  # 1.5 True 42   (space-separated, each via str())

# === case: strbuf_growth_1599 ===
# Golden fixture: the shared string scratch-buffer helper grows correctly across
# its three public callers (#1599). `zap_strbuf_ensure` (backing str.expandtabs /
# str.translate / str.format_map) previously assigned realloc's result straight
# back into its buffer before the NULL check, leaking the old allocation on a
# growth failure. The leak itself cannot be driven on a healthy host (it needs an
# injected allocation fault — pinned by the host source-contract test
# `strbuf_ensure_frees_old_buffer_before_raising_1599`). What this fixture locks
# is that the growth path — the exact code the fix touches — still produces the
# right bytes: each caller is fed an input whose result is far larger than the
# helper's 16-byte initial capacity, so the realloc loop runs several times.
# Intent documentation / regression wall (acceptance criterion: the three public
# callers still return the same strings on successful allocation).

def c10_main():
    # --- str.expandtabs: 40 copies of "ab\t" -> 160 chars (grows 16->256) ----
    auto s = ""
    for i in range(0, 40):
        s = s + "ab\t"
    auto e = s.expandtabs(4)
    # Each "ab\t" expands to "ab" + 2 spaces (tab stop every 4 cols): 4 chars.
    # Slices end on a letter so no `.expected` line carries trailing whitespace.
    print(len(e))  # 160
    print(e[:6])  # "ab  ab"

    # --- str.translate: 50 copies of "abc" -> each char to 3 chars -> 450 -----
    auto s2 = ""
    for i in range(0, 50):
        s2 = s2 + "abc"
    auto t = {"a": "AAA", "b": "BBB", "c": "CCC"}
    auto tr = s2.translate(t)
    print(len(tr))  # 450
    print(tr[:9])  # "AAABBBCCC"

    # --- str.format_map: "{x}" repeated 30 times, value is 10 chars -> 300 ----
    auto tmpl = ""
    for i in range(0, 30):
        tmpl = tmpl + "{x}"
    auto m = {"x": "0123456789"}
    auto fm = tmpl.format_map(m)
    print(len(fm))  # 300
    print(fm[:10])  # "0123456789"

    # The growth path preserves exact content, not just length: the tail bytes
    # are correct too (catches an off-by-one or a lost tail on a realloc move).
    print(e[156:158])  # "ab"
    print(tr[441:])  # "AAABBBCCC"

    print("strbuf_growth_1599: PASS")

# === case: strview_basic ===
# Borrowed-bytes strview (#1082, discussion #1097): a non-owning view over an
# existing string's bytes — zero alloc, zero copy — for read-only consumers. The
# view is created explicitly with .view()/.view(lo,hi), sub-viewed, probed,
# compared, and materialized with .to_str(). Bounds are codepoint indices
# (D-0025), so a view over multibyte text counts codepoints, not bytes.
def c11_main():
    str s = "hello, world"
    strview v = s.view(0, 5)  # "hello"
    print(len(v))  # 5
    print(v.startswith("he"))  # True
    print(v.endswith("lo"))  # True
    print(v.contains("ell"))  # True
    print(v == "hello")  # True
    print(v == "world")  # False
    strview w = s.view(7)  # "world" (to end)
    print(w == "world")  # True
    strview sub = v.view(1, 3)  # "el" (sub-view of a view)
    print(sub == "el")  # True
    print(w.to_str())  # world (materialized owned copy)
    print(v.startswith(s.view(0, 2)))  # True (a strview argument too)

    # Multibyte: bounds are codepoints, so a 2-codepoint view of "héllo" spans
    # the 2-byte 'é' correctly.
    str u = "héllo"
    strview uv = u.view(0, 2)  # "hé"
    print(len(uv))  # 2
    print(uv == "hé")  # True

    # print(view) writes the borrowed TEXT (unquoted), not the internal tuple.
    print(v)  # hello
    print(uv)  # hé

# === case: strview_dict ===
# Borrowed-bytes dict probes (#1082): `d.get(v, default)` and `v in d` look up a
# str-keyed dict with a non-owning view instead of an owned key — byte-identical
# result to the owned-key path, with no transient key allocation per probe. Only
# lookups and counts are printed, so the golden is independent of hash iteration
# order (#1066).
def c12_main():
    dict[str, int64] d = {}
    d["alpha"] = 1
    d["beta"] = 2
    d["gamma"] = 3
    str probe = "alpha!!"
    strview v = probe.view(0, 5)  # "alpha"
    print(v in d)  # True
    print(d.get(v, -1))  # 1
    strview miss = probe.view(0, 4)  # "alph" — absent
    print(miss in d)  # False
    print(d.get(miss, -1))  # -1

    # The headline: a lookup loop driven by a borrow, materializing no transient
    # key per iteration (the dict_string motivation, slice variant).
    int64 total = 0
    for i in range(0, 1000):
        strview key = probe.view(0, 5)
        if key in d:
            total = total + d.get(key, 0)
    print(total)  # 1000

def main():
    print("== case: bytesview_basic ==")
    c0_main()
    print("== case: bytesview_gc_survive ==")
    c1_main()
    print("== case: char_collections ==")
    c2_main()
    print("== case: char_dict_key_roundtrip ==")
    c3_main()
    print("== case: char_scalar ==")
    c4_main()
    print("== case: display_unpacking ==")
    c5_main()
    print("== case: fstring_nested_quote ==")
    c6_main()
    print("== case: fstring_percent_encode ==")
    c7_main()
    print("== case: line_input ==")
    c8_main()
    print("== case: print_scalar_values ==")
    c9_main()
    print("== case: strbuf_growth_1599 ==")
    c10_main()
    print("== case: strview_basic ==")
    c11_main()
    print("== case: strview_dict ==")
    c12_main()
