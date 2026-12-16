# Golden fixture (#1713): CPython-parity PARSING behaviors of the argparse
# object parser — parse_known_args, short-option grouping and attached values,
# unambiguous long-option abbreviation, the `--` end-of-options separator with a
# nargs-`*` positional, `add_help=False`, intermixed parsing, and the negative
# non-integer value fix (B1). Values are printed (never raw lists) so the golden
# text is exact.
def known_args():
    auto p = argparse.ArgumentParser(prog="p")
    p.add_argument("--jobs", type="int")
    auto r = p.parse_known_args(["--jobs", "2", "x", "--bad", "y"])
    print(r[0].get_int("jobs"))
    print(len(r[1]))
    for e in r[1]:
        print(e)


def short_grouping():
    auto p = argparse.ArgumentParser(prog="p")
    p.add_argument("-x", action="store_true")
    p.add_argument("-v", action="store_true")
    p.add_argument("-f", action="store_true")
    p.add_argument("-o")
    auto ns = p.parse_args(["-xvf", "-oout.txt"])
    print(ns.get_flag("x"))
    print(ns.get_flag("v"))
    print(ns.get_flag("f"))
    print(ns.get("o"))


def short_equals_and_spaced():
    auto p = argparse.ArgumentParser(prog="p")
    p.add_argument("-o")
    print(p.parse_args(["-o=val"]).get("o"))
    print(p.parse_args(["-o", "spaced"]).get("o"))


def abbrev():
    auto p = argparse.ArgumentParser(prog="p")
    p.add_argument("--verbose", action="store_true")
    p.add_argument("--version", action="store_true")
    p.add_argument("--count", type="int")
    auto ns = p.parse_args(["--verb", "--co", "3"])
    print(ns.get_flag("verbose"))
    print(ns.get_int("count"))


def negnum():
    auto p = argparse.ArgumentParser(prog="p")
    p.add_argument("--temp", type="float")
    p.add_argument("--n", type="int")
    auto ns = p.parse_args(["--temp", "-1.5", "--n", "-3"])
    print(ns.get("temp"))
    print(ns.get_int("n"))


def end_of_opts():
    auto p = argparse.ArgumentParser(prog="p")
    p.add_argument("--flag", action="store_true")
    p.add_argument("rest", nargs="*")
    auto ns = p.parse_args(["--flag", "--", "--notflag", "-x"])
    print(ns.get_flag("flag"))
    auto r = ns.get_list("rest")
    print(len(r))
    for e in r:
        print(e)


def no_add_help():
    auto p = argparse.ArgumentParser(prog="p")
    p.set_add_help(False)
    p.add_argument("-h", action="store_true", help="height")
    print(p.parse_args(["-h"]).get_flag("h"))
    print(p.format_usage())


def intermixed():
    auto p = argparse.ArgumentParser(prog="p")
    p.add_argument("--flag", action="store_true")
    p.add_argument("a")
    p.add_argument("b")
    auto ns = p.parse_intermixed_args(["x", "--flag", "y"])
    print(ns.get("a"))
    print(ns.get("b"))
    print(ns.get_flag("flag"))


def option_spellings_and_token_boundaries():
    auto p = argparse.ArgumentParser(prog="p")
    p.set_prefix_chars("-+")
    p.add_argument("-foo")
    p.add_argument("-a", action="store_true")
    p.add_argument("++bar")
    p.add_argument("--pair", "-p", nargs="2")
    p.add_argument("msg", nargs="?")
    auto known = p.parse_known_args(["-foo=1", "++ba", "v", "-za", "-azb", "-z b"])
    assert known[0].get("foo") == "1"
    assert known[0].get("bar") == "v"
    assert known[0].get("msg") == "-z b"
    assert known[0].get_flag("a")
    assert known[1] == ["-za", "-zb"]
    assert p.parse_args(["-foo", "1", "-p", "x", "y"]).get_list("pair") == ["x", "y"]
    assert p.completion_context(["-foo"], "").active_option == "-foo"
    assert p.completion_context([], "++ba=v").kind == "value"
    assert p.completion_context(["--pair", "one"], "").active_option == "--pair"
    for argv in [["--pair=1"], ["-p1", "2"], ["-a=x"], ["-aa="]]:
        auto caught = False
        try:
            p.parse_known_args(argv)
        except Exception:
            caught = True
        assert caught
    auto q = argparse.ArgumentParser(prog="q")
    q.add_argument("-1", action="store_true")
    q.add_argument("value", nargs="?")
    assert q.parse_args(["-1", "--", "-2"]).get("value") == "-2"
    assert q.parse_known_args(["-2"])[1] == ["-2"]
    assert q.completion_context(["-2"], "").invalid
    auto numbers = argparse.ArgumentParser(prog="numbers")
    numbers.add_argument("amount", type="int")
    assert numbers.completion_context([], "-2").active_dest == "amount"


def terminal_actions():
    auto p = argparse.ArgumentParser(prog="p")
    p.add_argument("-v", action="store_true")
    p.add_argument("--n", type="int", required=True)
    p.add_argument("-V", "--version", action="version", version="%(prog)s 1.0")
    p.add_argument("--usage", action="help")
    for argv in [["-h", "--bogus"], ["-h", "--n", "bad"], ["-vh"], ["--he"], ["--usage"], ["--bogus", "--help"]]:
        assert p.parse_args(argv).help_requested()
    assert p.parse_args(["-vhv"]).get_flag("v")
    auto versioned = p.parse_args(["--version", "--bogus"])
    assert versioned.version_requested()
    assert versioned.get("version") == "p 1.0"
    assert not p.parse_args(["-Vh"]).help_requested()
    auto known = p.parse_known_args(["--he", "--bogus"])
    assert known[0].help_requested()
    assert len(known[1]) == 0
    for argv in [["--help=x"], ["--n", "bad", "--help"]]:
        auto caught = False
        try:
            p.parse_args(argv)
        except Exception:
            caught = True
        assert caught
    auto child = p.add_subparsers().add_parser("go")
    child.add_argument("item")
    assert p.parse_args(["go", "-h", "--bad"]).help_requested()
    auto prefixed = argparse.ArgumentParser(prog="q")
    prefixed.set_prefix_chars("+")
    assert prefixed.parse_args(["++he"]).help_requested()
    assert not prefixed.completion_context(["+h"], "").invalid


def positional_allocation():
    auto p = argparse.ArgumentParser(prog="cp")
    p.add_argument("--flag", action="store_true")
    p.add_argument("src", nargs="+")
    p.add_argument("dst")
    auto ns = p.parse_args(["a", "b", "c"])
    assert ns.get_list("src") == ["a", "b"]
    assert ns.get("dst") == "c"
    assert p.parse_args(["a", "--flag", "b"]).get("dst") == "b"
    assert p.parse_args(["a", "--", "--file"]).get("dst") == "--file"
    assert p.completion_context(["a"], "").active_dest == "dst"
    auto q = argparse.ArgumentParser(prog="q")
    q.add_argument("maybe", nargs="?", default="d")
    q.add_argument("many", nargs="*")
    q.add_argument("pair", nargs="2")
    auto pair = q.parse_args(["first", "second"])
    assert pair.get("maybe") == "d"
    assert len(pair.get_list("many")) == 0
    assert pair.get_list("pair") == ["first", "second"]
    auto mixed = q.parse_args(["optional", "extra", "first", "second"])
    assert mixed.get("maybe") == "optional"
    assert mixed.get_list("many") == ["extra"]
    auto r = argparse.ArgumentParser(prog="r")
    r.add_argument("pre", nargs="?")
    auto s = r.add_subparsers(dest="cmd")
    s.add_parser("go").add_argument("--child")
    r.add_argument("tail")
    auto run = r.parse_args(["go", "--child", "c", "t"])
    assert run.get("cmd") == "go"
    assert not run.has("pre")
    assert run.get("child") == "c"
    assert run.get("tail") == "t"
    auto t = argparse.ArgumentParser(prog="t")
    t.add_argument("pre", nargs="?")
    t.add_subparsers(dest="cmd").add_parser("go")
    assert t.parse_args(["go"]).get("cmd") == "go"
    assert t.completion_context([], "g").kind == "subcommand"
    assert t.completion_context(["go"], "").command_path == ["go"]


def parent_positionals_after_subcommand():
    auto p = argparse.ArgumentParser(prog="p")
    p.add_argument("--x", action="store_true")
    auto go = p.add_subparsers(dest="cmd").add_parser("go")
    go.add_argument("--child")
    p.add_argument("tail")
    auto direct = p.parse_args(["go", "t", "--x"])
    assert direct.get_flag("x")
    assert direct.get("cmd") == "go"
    assert direct.get("tail") == "t"
    auto with_child = p.parse_args(["go", "--child", "c", "t", "--x"])
    assert with_child.get("child") == "c"
    assert with_child.get("tail") == "t"
    auto forwarded = p.parse_known_args(["go", "--x", "t"])
    assert not forwarded[0].get_flag("x")
    assert forwarded[0].get("tail") == "t"
    assert forwarded[1] == ["--x"]
    assert p.completion_context(["go"], "").active_dest == "tail"
    assert p.completion_context(["go", "--child"], "").active_option == "--child"
    auto after = p.completion_context(["go", "t"], "--x")
    assert after.command_path == ["go"]
    assert after.candidates == ["--x"]
    assert not p.completion_context(["go", "--child", "c", "t", "--x"], "").invalid


def remainder_and_intermixed():
    auto p = argparse.ArgumentParser(prog="run")
    p.add_argument("--rm", action="store_true")
    p.add_argument("image")
    p.add_argument("rest", nargs="...")
    auto run = p.parse_args(["img", "--rm", "x", "--unknown"])
    assert run.get_list("rest") == ["--rm", "x", "--unknown"]
    assert not run.get_flag("rm")
    assert p.parse_args(["--rm", "img"]).get_flag("rm")
    assert p.parse_args(["img", "--", "-x"]).get_list("rest") == ["-x"]
    assert p.completion_context(["img", "--rm"], "").active_dest == "rest"
    auto option = argparse.ArgumentParser(prog="option")
    option.add_argument("--rest", nargs="...")
    option.add_argument("pos")
    auto option_ns = option.parse_args(["--rest", "a", "--unknown", "--", "b"])
    assert option_ns.get_list("rest") == ["a", "--unknown"]
    assert option_ns.get("pos") == "b"
    auto q = argparse.ArgumentParser(prog="q")
    q.add_argument("--foo")
    q.add_argument("cmd")
    q.add_argument("inputs", nargs="+")
    q.add_argument("outputs", nargs="*")
    auto mixed = q.parse_intermixed_args(["a", "b", "--foo", "x", "c", "d"])
    assert mixed.get("cmd") == "a"
    assert mixed.get("foo") == "x"
    assert mixed.get_list("inputs") == ["b", "c", "d"]
    auto r = argparse.ArgumentParser(prog="r")
    r.add_argument("--name")
    r.add_argument("first")
    r.add_argument("rest", nargs="*")
    auto result = r.parse_known_intermixed_args(
        ["one", "two", "--bad", "--name", "n", "three", "--", "--four"],
    )
    assert result[0].get("first") == "one"
    assert result[0].get_list("rest") == ["two", "three", "--four"]
    assert result[1] == ["--bad"]
    for argv in [[], ["--foo"]]:
        auto caught = False
        try:
            q.parse_intermixed_args(argv)
        except Exception:
            caught = True
        assert caught
    auto z = argparse.ArgumentParser(prog="z")
    z.add_subparsers().add_parser("go")
    auto caught = False
    try:
        z.parse_known_intermixed_args(["go"])
    except Exception:
        caught = True
    assert caught


def main():
    known_args()
    print("---")
    short_grouping()
    print("---")
    short_equals_and_spaced()
    print("---")
    abbrev()
    print("---")
    negnum()
    print("---")
    end_of_opts()
    print("---")
    no_add_help()
    print("---")
    intermixed()
    option_spellings_and_token_boundaries()
    terminal_actions()
    positional_allocation()
    parent_positionals_after_subcommand()
    remainder_and_intermixed()
