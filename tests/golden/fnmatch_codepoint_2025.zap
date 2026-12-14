# Golden: fs.fnmatch code-point rewrite (zaplang-io/zap#2025). Whole-string
# shell-glob matching over code points, `[!...]`-only negation (`^` literal),
# bounded matching time, plus fnmatchcase / filter / translate / escape. Pure
# (no filesystem), so the output is deterministic.

import fs


def main():
    # One code point per `?` and per bracket class (the byte-matching bug).
    assert fs.fnmatch("é", "?")
    assert not fs.fnmatch("é", "??")
    assert fs.fnmatch("é", "[é]")
    assert fs.fnmatch("é", "[à-ÿ]")
    assert not fs.fnmatch("A", "[à-ÿ]")

    # `^` is a literal set member; `[!...]` is the only negation (D-0216).
    assert fs.fnmatch("a", "[^a]")
    assert not fs.fnmatch("b", "[^a]")
    assert fs.fnmatch("b", "[!a]")
    assert not fs.fnmatch("a", "[!a]")

    # Stars, question marks, ranges, literals.
    assert fs.fnmatch("abc", "a*c")
    assert fs.fnmatch("abc", "a?c")
    assert fs.fnmatch("a.txt", "*.txt")
    assert not fs.fnmatch("a.txt", "*.py")
    assert fs.fnmatch("c", "[a-z]")
    assert not fs.fnmatch("C", "[a-z]")
    assert fs.fnmatch("", "")
    assert fs.fnmatch("", "*")
    assert not fs.fnmatch("", "?")

    # Bracket-class edge cases: a leading `]` is a member; a `-` at an edge is a
    # literal; an unterminated `[` is a literal `[`.
    assert fs.fnmatch("]", "[]]")
    assert fs.fnmatch("a-b", "a[-]b")
    assert fs.fnmatch("a-b", "a[x-]b")
    assert fs.fnmatch("a-b", "a[-x]b")
    assert not fs.fnmatch("a", "[")
    assert fs.fnmatch("[", "[")

    # Case-sensitive; fnmatchcase is identical on Zap's POSIX model.
    assert not fs.fnmatch("ABC", "abc")
    assert fs.fnmatchcase("abc", "abc")
    assert not fs.fnmatchcase("ABC", "abc")

    # Bounded O(len*len) matching: a many-star pattern that the old recursive
    # matcher took exponential time on must return promptly here (16 stars on a
    # 48-char name). A CI timeout would catch a regression to the old matcher.
    auto name = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
    assert not fs.fnmatch(name, "*a*a*a*a*a*a*a*a*a*a*a*a*a*a*a*a*b")
    assert fs.fnmatch(name, "*a*a*a*a*a*a*a*a*a*a*a*a*a*a*a*a*")

    # filter keeps the matching sublist, in input order.
    list[str] names = ["a.txt", "b.py", "c.txt"]
    assert fs.filter(names, "*.txt") == ["a.txt", "c.txt"]

    # translate -> an anchored PCRE-style regex; escape wraps the metacharacters.
    assert fs.translate("*.txt") == "(?s:.*\\.txt)\\Z"
    assert fs.escape("a*b?c[d") == "a[*]b[?]c[[]d"

    print("fnmatch ok")
