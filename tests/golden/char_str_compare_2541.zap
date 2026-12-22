# Golden fixture: a `char` compares with a `str` BY VALUE, as in Python
# (zaplang-io/zap#2541, decisions/lang/2541-char-str-value-comparison.md).
#
# Indexing or iterating a `str` yields a `char`; Python has no char type, so
# `s[i]` there is a one-codepoint `str`. Before #2541 `ch == "/"` compiled to a
# constant `False` (the #2179 cross-type rule classed `char` as a number), so
# ported Python silently took the wrong branch — the ElementPath parser of #2528
# rejected every path holding `/`, `[` or `=`. A `char` now compares as the
# one-codepoint string it renders to, in every operator and position:
# `==`/`!=`, ordering, chained comparisons, `in`/`not in` against a `str` and
# against every container, `Optional` operands, and `match` literal arms.
#
# Every printed value below is what CPython prints for the same program with
# `char` replaced by a one-character `str`. A `char` against an `int` keeps its
# C-style codepoint comparison (a decision recorded in the same ADR).


def literal_sides(str s) -> list[bool]:
    auto c = s[1]
    return [c == "/", "/" == c, c != "/", "/" != c, c == "g", c != "g"]


def non_literal_sides(str s, str t) -> list[bool]:
    auto c = s[1]
    return [c == t, t == c, c != t, t != c]


def count_slashes(str path) -> int64:
    int64 n = 0
    for ch in path:
        if ch == "/":
            n += 1
    return n


def classify(char c) -> str:
    match c:
        case "/":
            return "slash"
        case "[" | "]":
            return "bracket"
        case "=":
            return "equals"
        case "é":
            return "e-acute"
        case "😀":
            return "emoji"
        case _:
            return "other"


def is_ident_char(char c) -> bool:
    return "a" <= c <= "z" or "A" <= c <= "Z" or "0" <= c <= "9" or c == "_"


def side_effect_str(list[int64] calls, str v) -> str:
    calls.append(1)
    return v


def main():
    str path = "g/b"
    print("-- literal --")
    print(literal_sides(path))
    print(path[1] == "/")
    print(path[0] == "/")
    print(path[-1] == "b")
    print("-- non_literal --")
    print(non_literal_sides(path, "/"))
    print(non_literal_sides(path, "g"))
    print(non_literal_sides(path, ""))
    print(non_literal_sides(path, "//"))
    print(non_literal_sides(path, "/x"))
    print("-- multi_codepoint_literal --")
    auto c = path[1]
    print(c == "ab")
    print(c == "")
    print(c != "ab")
    print(c != "")
    print(c == "//")
    print("-- iteration --")
    print(count_slashes("a/b/c//d"))
    print(count_slashes(""))
    print(count_slashes("no-slash"))
    print([x for x in "a/b/c" if x != "/"])
    print([x == "/" for x in "g/b"])
    print("-- non_ascii --")
    str word = "héllo😀wörld"
    print(word[1] == "é")
    print(word[1] == "e")
    print("é" == word[1])
    print(word[5] == "😀")
    print(word[5] != "😀")
    print(word[7] == "ö")
    str acute = "é"
    print(word[1] == acute)
    print(word[1] == "é" + "")
    print(word[5] == "😀😀")
    print("-- ordering --")
    auto b = "abc"[1]
    print(b < "c", b <= "b", b > "a", b >= "b")
    print(b < "b", b > "b", b <= "a", b >= "c")
    print("a" < b, "c" > b, "b" <= b, "b" >= b)
    print(b < "ba", b < "b!", b > "", b >= "")
    print(b > "az", b < "bz", b > "B")
    str t = "bb"
    print(b < t, t > b, b <= t, t >= b, b > t, t < b)
    print(word[1] > "z", word[1] < "😀", word[5] > word[1])
    print("-- chained --")
    print("a" <= b <= "z")
    print("c" <= b <= "z")
    print("a" < b < "c" < "d")
    print(b == "b" == "b")
    print(b == "b" != "c")
    print(is_ident_char("x"[0]), is_ident_char("Q"[0]), is_ident_char("7"[0]))
    print(is_ident_char("_"[0]), is_ident_char("-"[0]), is_ident_char("é"[0]))
    print("-- in_str --")
    print(c in "a/b")
    print(c in "abc")
    print(c not in "abc")
    print(c not in "a/b")
    print(word[1] in "café")
    print(word[5] in "x😀y")
    print(word[5] in "")
    str hay = "x/y"
    print(c in hay, c not in hay)
    print("-- str_in_char --")
    print("/" in c)
    print("" in c)
    print("//" in c)
    print("x" in c)
    print("/" not in c)
    print(c in c)
    print("-- in_list --")
    list[str] seps = ["/", "[", "="]
    print(c in seps, c not in seps, path[0] in seps)
    print(word[1] in ["é", "x"], word[1] in ["e", "x"])
    list[char] chars = [path[0], path[1], word[5]]
    print("/" in chars, "g" in chars, "x" in chars, "😀" in chars)
    print("//" in chars, "" in chars, "/" not in chars)
    str needle = "g"
    print(needle in chars, needle not in chars)
    list[str] empty_strs = []
    print(c in empty_strs)
    print("-- in_tuple --")
    print(c in ("/", "x"), c in ("x", "y"), c not in ("x", "y"))
    print("-- in_set --")
    set[str] sset = {"/", "é", "😀"}
    print(c in sset, path[0] in sset, word[1] in sset, word[5] in sset)
    print(c not in sset, path[0] not in sset)
    set[char] cset = {path[1], word[1]}
    print("/" in cset, "é" in cset, "g" in cset, "/é" in cset, "" in cset)
    print("g" not in cset, "/" not in cset)
    print("-- in_dict --")
    dict[str, int64] dstr = {"/": 1, "é": 2}
    print(c in dstr, word[1] in dstr, path[0] in dstr, path[0] not in dstr)
    dict[char, int64] dchar = {path[1]: 1}
    print("/" in dchar, "g" in dchar, "//" in dchar, "/" not in dchar)
    print("-- container_equality --")
    list[char] gc = [path[0], path[1]]
    list[str] gs = ["g", "/"]
    print(gc == gs, gs == gc, gc != gs, gc == ["g", "x"], gc == ["g"])
    print(gc < ["g", "0"], gc > ["g", "."], ["g", "/", "a"] > gc)
    deque[char] dqc = deque([path[0], path[1]])
    deque[str] dqs = deque(["g", "/"])
    print(dqc == dqs, dqc != dqs)
    print("-- optional --")
    Optional[char] oc = path[1]
    Optional[char] onone = None
    print(oc == "/", oc != "/", oc == "g", "/" == oc)
    print(onone == "/", onone != "/")
    str slash = "/"
    print(oc == slash, onone == slash)
    Optional[str] os = "/"
    Optional[str] osnone = None
    print(os == c, c == os, os != c, osnone == c, osnone != c)
    print(oc == os, oc != os, onone == osnone, oc == osnone, onone == os)
    print("-- match --")
    for ch in "a/[]=é😀":
        print(classify(ch))
    print("-- evaluation_order --")
    list[int64] calls = []
    print(c == side_effect_str(calls, "/"), len(calls))
    print(side_effect_str(calls, "x") < c, len(calls))
    print("-- char_vs_int_c_style --")
    print(c == 47, c != 47, c == 48, c < 48, c > 46, 47 == c)
    print(ord(c) == 47, c == chr(47))
