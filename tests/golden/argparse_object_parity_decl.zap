# Golden fixture (#1713): CPython-parity DECLARATION behaviors of the argparse
# object parser — the extended action set (store_const, count, append,
# append_const, version), nargs value forms (N, *, ?+const), the extended type
# tags (bigint) with choices compared against the converted value (G10),
# `dest=` override, parser-wide argument_default, and set_defaults/get_default.
def store_const_count_append():
    auto p = argparse.ArgumentParser(prog="p")
    p.add_argument("--mode", action="store_const", const_value="fast")
    p.add_argument("--vv", action="count")
    p.add_argument("--item", action="append")
    p.add_argument("--flags", action="append_const", const_value="X")
    auto ns = p.parse_args(
        [
            "--mode",
            "--vv",
            "--vv",
            "--vv",
            "--item",
            "a",
            "--item",
            "b",
            "--flags",
            "--flags",
        ],
    )
    print(ns.get("mode"))
    print(ns.get_count("vv"))
    auto it = ns.get_list("item")
    print(len(it))
    for e in it:
        print(e)
    print(len(ns.get_list("flags")))


def nargs_values():
    auto p = argparse.ArgumentParser(prog="p")
    p.add_argument("--coords", type="int", nargs="2")
    p.add_argument("--extra", type="int", nargs="*")
    p.add_argument("--maybe", nargs="?", const_value="C", default="D")
    auto ns = p.parse_args(["--coords", "3", "4", "--extra", "5", "6", "7", "--maybe"])
    auto c = ns.get_int_list("coords")
    print(len(c))
    for v in c:
        print(v)
    print(len(ns.get_list("extra")))
    print(ns.get("maybe"))


def type_and_choices():
    auto p = argparse.ArgumentParser(prog="p")
    p.add_argument("--level", type="int", choices=["1", "2", "3"])
    p.add_argument("--big", type="bigint")
    auto ns = p.parse_args(["--level", "02", "--big", "123456789012345678901234567890"])
    print(ns.get_int("level"))
    print(ns.get("big"))


def dest_override_and_defaults():
    auto p = argparse.ArgumentParser(prog="p")
    p.set_argument_default("Z")
    p.add_argument("--output", dest="out")
    p.add_argument("--plain")
    p.set_default("extra", "seeded")
    auto ns = p.parse_args(["--output", "file"])
    print(ns.get("out"))
    print(ns.get("plain"))
    print(ns.get("extra"))
    print(p.get_default("plain"))


def version_action():
    auto p = argparse.ArgumentParser(prog="p")
    p.add_argument("--version", action="version", version="p 1.2.3")
    auto ns = p.parse_args(["--version"])
    print(ns.version_requested())
    print(ns.get("version"))
    print(p.parse_args([]).version_requested())


def list_and_shared_defaults():
    auto p = argparse.ArgumentParser(prog="p")
    p.add_argument("files", nargs="*", default="all")
    p.add_argument("--verbose", action="store_true", dest="loud")
    p.add_argument("--quiet", action="store_false", dest="loud")
    p.add_argument("--fast", action="store_const", const_value="fast", dest="mode", default="normal")
    p.add_argument("--slow", action="store_const", const_value="slow", dest="mode")
    p.add_argument("--items", nargs="+")
    p.add_argument("--tag", action="append")
    p.set_default("tag", "base")
    auto empty = p.parse_args([])
    assert empty.get_list("files") == ["all"]
    assert empty.get("files") == "all"
    assert not empty.has("files")
    assert not empty.get_flag("loud")
    assert empty.get("mode") == "normal"
    assert empty.get_list("tag") == ["base"]
    auto filled = p.parse_args(["--items", "1", "2", "--tag", "x", "--items", "3", "--tag", "y", "file"])
    assert filled.get_list("items") == ["3"]
    assert filled.get_list("tag") == ["base", "x", "y"]
    assert filled.get_list("files") == ["file"]
    assert filled.has("files")
    assert p.parse_args([]).get_list("tag") == ["base"]


def bool_values_and_defaults():
    auto p = argparse.ArgumentParser(prog="p")
    p.add_argument("--enable", type="bool", default="TRUE", choices=["true", "false"])
    p.add_argument("--items", type="bool", action="append")
    assert p.parse_args([]).get_bool(name="enable")
    auto ns = p.parse_args(["--enable", "FaLsE", "--items", "True", "--items", "false"])
    assert not ns.get_flag("enable")
    assert ns.get_bool_list("items") == [True, False]
    auto q = argparse.ArgumentParser(prog="q")
    q.add_argument("--number", type="int", default="bad")
    assert q.parse_args(["--number", "3"]).get_int("number") == 3
    try:
        q.parse_args([])
        print("unexpected default")
    except ValueError:
        pass
    try:
        p.parse_args(["--enable", "banana"])
        print("unexpected boolean")
    except ValueError:
        pass
    q.set_default("number", "2")
    assert q.parse_args([]).get_int("number") == 2
    auto r = argparse.ArgumentParser(prog="r")
    r.add_argument("--number", type="int", choices=["1", "2"], default="3")
    try:
        r.parse_args([])
        print("unexpected default choice")
    except Exception:
        pass


def main():
    store_const_count_append()
    print("---")
    nargs_values()
    print("---")
    type_and_choices()
    print("---")
    dest_override_and_defaults()
    print("---")
    version_action()
    list_and_shared_defaults()
    bool_values_and_defaults()
