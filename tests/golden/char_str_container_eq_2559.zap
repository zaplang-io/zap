# Golden fixture: containers of `char` and of `str` compare BY VALUE, as in
# Python (zaplang-io/zap#2559, decisions/lang/2541-char-str-value-comparison.md).
#
# #2541 made a `char` compare as the one-codepoint `str` it renders to, and
# list/deque element-wise comparison followed. Sets, dicts, osets and fixed
# tuples of `char` against the same container of `str` still failed to lower
# with an unlocated ZAP6001, and an `Optional` container or a nested container
# membership test silently answered `False`. They now follow Python: a set or a
# dict key re-keys each `char` through `str(ch)` (a `char` hashes as a word, a
# `str` by its bytes), and tuples compare field by field.
#
# Every printed value below is what CPython prints for the same program with
# `char` replaced by a one-character `str`.


def chars(str s) -> set[char]:
    set[char] out = set[char]()
    for ch in s:
        out.add(ch)
    return out


def strs(list[str] xs) -> set[str]:
    set[str] out = set[str]()
    for x in xs:
        out.add(x)
    return out


def char_list(str s) -> list[char]:
    list[char] out = []
    for ch in s:
        out.append(ch)
    return out


def sets() -> list[bool]:
    auto a = chars("ab")
    auto b = strs(["a", "b"])
    return [
        a == b,
        b == a,
        a != b,
        b != a,
        chars("") == strs([]),
        chars("") != strs([]),
        chars("") == strs([""]),
        chars("a") == strs(["a", "b"]),
        chars("ab") == strs(["a"]),
        chars("ab") == strs(["a", "c"]),
        chars("ab") == strs(["ab", "a"]),
        strs(["ab", "cd"]) == chars("ab"),
        chars("é😀") == strs(["😀", "é"]),
        chars("é") == strs(["e"]),
        chars("aab") == strs(["b", "a"]),
    ]


def set_order() -> list[bool]:
    auto a = chars("a")
    auto ab = strs(["a", "b"])
    return [
        a < ab,
        a <= ab,
        a > ab,
        a >= ab,
        ab > a,
        ab >= a,
        ab < a,
        chars("ab") <= strs(["a", "b"]),
        chars("ab") < strs(["a", "b"]),
        chars("ab") >= strs(["b", "a"]),
        chars("ac") <= strs(["a", "b"]),
        strs(["é"]) < chars("é😀"),
        strs(["xy"]) <= chars("xy"),
        chars("") <= strs([]),
        chars("") < strs(["a"]),
    ]


def dicts(str s) -> list[bool]:
    dict[char, int64] ck = {s[0]: 1, s[1]: 2}
    dict[str, int64] sk = {"a": 1, "b": 2}
    dict[int64, char] cv = {1: s[0]}
    dict[int64, str] sv = {1: "a"}
    dict[char, char] cc = {s[0]: s[1]}
    dict[str, str] ss = {"a": "b"}
    dict[str, int64] other_val = {"a": 1, "b": 3}
    dict[str, int64] other_key = {"a": 1, "c": 2}
    dict[str, int64] bigger = {"a": 1, "b": 2, "c": 3}
    dict[str, int64] multi = {"ab": 1, "b": 2}
    dict[char, int64] e1 = {}
    dict[str, int64] e2 = {}
    dict[char, str] uni = {s[2]: "x"}
    dict[str, char] uni2 = {"é": s[3]}
    return [
        ck == sk,
        sk == ck,
        ck != sk,
        cv == sv,
        cc == ss,
        ss == cc,
        ss != cc,
        ck == other_val,
        ck == other_key,
        ck == bigger,
        bigger == ck,
        multi == ck,
        e1 == e2,
        e1 != e2,
        uni == uni2,
    ]


def osets(str s) -> list[bool]:
    oset[char] oc = oset[char](char_list(s))
    oset[str] os = oset[str](["a", "b"])
    oset[str] rev = oset[str](["b", "a"])
    oset[str] short = oset[str](["a"])
    oset[char] e1 = oset[char]()
    oset[str] e2 = oset[str]()
    oset[char] uni = oset[char](char_list("é😀"))
    oset[str] uni2 = oset[str](["é", "😀"])
    return [
        oc == os,
        os == oc,
        oc != os,
        oc == rev,
        oc != rev,
        oc == short,
        e1 == e2,
        uni == uni2,
    ]


def tuples(str s) -> list[bool]:
    (char, int64) tc = (s[0], 1)
    (str, int64) ts = ("a", 1)
    (str, int64) tb = ("b", 1)
    (str, int64) t2 = ("a", 2)
    (str, int64) tm = ("ab", 1)
    (char, str, char) mix = (s[0], "b", s[1])
    (str, char, str) mix2 = ("a", s[1], "b")
    ((char, int64), str) nest = ((s[0], 1), "x")
    ((str, int64), char) nest2 = (("a", 1), s[4])
    return [
        tc == ts,
        ts == tc,
        tc != ts,
        tc == tb,
        tc == t2,
        tc == tm,
        tc < ts,
        tc <= ts,
        tc > ts,
        tc >= ts,
        tc < tb,
        tb > tc,
        tc < t2,
        tc < tm,
        tm > tc,
        mix == mix2,
        mix2 == mix,
        nest == nest2,
        nest < nest2,
    ]


def tuples_mixed_layouts() -> list[bool]:
    (int64, int64) ii = (1, 2)
    (float64, int64) fi = (1.0, 2)
    (int64, int64, int64) iii = (1, 2, 3)
    (str, int64) si = ("a", 2)
    return [
        ii == fi,
        fi == ii,
        ii != fi,
        ii == iii,
        ii != iii,
        ii == si,
        ii != si,
        ii < iii,
        iii > ii,
        ii < fi,
        ii <= fi,
    ]


def nested(str s) -> list[bool]:
    list[set[char]] lsc = [chars("ab"), chars("c")]
    list[set[str]] lss = [strs(["b", "a"]), strs(["c"])]
    list[(char, str)] ltc = [(s[0], "x")]
    list[(str, char)] lts = [("a", s[5])]
    set[(char, int64)] stc = {(s[0], 1), (s[1], 2)}
    set[(str, int64)] sts = {("a", 1), ("b", 2)}
    set[(str, int64)] sts_other = {("a", 1), ("b", 3)}
    dict[(char, int64), char] dtc = {(s[0], 1): s[1]}
    dict[(str, int64), str] dts = {("a", 1): "b"}
    dict[str, set[char]] dsc = {"k": chars("ab")}
    dict[str, set[str]] dss = {"k": strs(["a", "b"])}
    return [
        lsc == lss,
        lss != lsc,
        ltc == lts,
        stc == sts,
        sts == stc,
        stc == sts_other,
        stc <= sts,
        dtc == dts,
        dsc == dss,
    ]


def optionals(str s) -> list[bool]:
    Optional[set[char]] oc = chars(s[0:2])
    Optional[set[str]] os = strs(["a", "b"])
    Optional[set[char]] none_c = None
    Optional[set[str]] none_s = None
    Optional[(char, int64)] otc = (s[0], 1)
    (str, int64) ts = ("a", 1)
    (str, int64) tb = ("b", 1)
    Optional[list[char]] olc = char_list("ab")
    Optional[list[str]] ols = ["a", "b"]
    return [
        oc == os,
        os == oc,
        oc != os,
        oc == none_s,
        none_c == os,
        none_c == none_s,
        none_c != none_s,
        otc == ts,
        ts == otc,
        otc == tb,
        otc != tb,
        olc == ols,
    ]


def membership(str s) -> list[bool]:
    list[set[char]] lsc = [chars("ab"), chars("c")]
    list[(char, int64)] ltc = [(s[0], 1), (s[1], 2)]
    set[(char, int64)] stc = {(s[0], 1)}
    dict[(char, int64), int64] dtc = {(s[0], 1): 9}
    list[list[int64]] nested_ints = [[1], [2, 3]]
    (str, int64) probe = ("a", 1)
    (str, int64) miss = ("ab", 1)
    return [
        strs(["a", "b"]) in lsc,
        strs(["c"]) in lsc,
        strs(["a"]) in lsc,
        strs(["a"]) not in lsc,
        probe in ltc,
        ("b", 2) in ltc,
        ("b", 1) in ltc,
        miss in ltc,
        probe in stc,
        miss in stc,
        probe not in stc,
        probe in dtc,
        miss in dtc,
        [1] in nested_ints,
        [2, 3] in nested_ints,
        [3] in nested_ints,
    ]


def list_methods() -> list[int64]:
    list[list[int64]] rows = [[1], [2, 3], [1]]
    list[int64] two_three = [2, 3]
    rows.remove(two_three)
    return [rows.index([1]), rows.count([1]), len(rows)]


def main():
    print(sets())
    print(set_order())
    print(dicts("abé😀xy"))
    print(osets("ab"))
    print(tuples("abcdyx"))
    print(tuples_mixed_layouts())
    print(nested("abcdyx"))
    print(optionals("ab"))
    print(membership("ab"))
    print(list_methods())
