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


def inherited_arguments_and_configuration():
    auto parent = argparse.ArgumentParser(prog="base")
    parent.set_add_help(False)
    auto group = parent.add_argument_group("output", description="format")
    auto exclusive = group.add_mutually_exclusive_group(required=True)
    exclusive.add_argument("--json", action="store_true")
    exclusive.add_argument("--yaml", action="store_true")
    parent.set_default("func", "dump")
    parent.add_subparsers(dest="cmd").add_parser("go")
    auto child = argparse.ArgumentParser(prog="child")
    auto local = child.add_mutually_exclusive_group()
    local.add_argument("--quiet", action="store_true")
    local.add_argument("--loud", action="store_true")
    child.inherit(parent)
    assert child.get_default("func") == "dump"
    assert child.parse_args(["--quiet", "--json", "go"]).get("cmd") == "go"
    assert child.parse_args(["--json"]).get_flag("json")
    assert "output:" in child.format_help()
    assert "format" in child.format_help()
    auto caught = False
    try:
        child.parse_args(["--json", "--yaml"])
    except Exception:
        caught = True
    assert caught

    auto p = argparse.ArgumentParser(prog="p")
    p.set_conflict_handler("resolve")
    p.add_argument("-a", "--alpha", help="old")
    p.add_argument("--alpha", action="store_true", dest="fast", help="replacement")
    auto ns = p.parse_args(["--alpha", "-a", "legacy"])
    assert ns.get_flag("fast")
    assert ns.get("alpha") == "legacy"
    p.add_argument("-a", action="store_true")
    assert p.parse_args(["-a"]).get_flag("a")
    p.add_argument("-h", action="store_true")
    assert p.parse_args(["-h"]).get_flag("h")
    assert p.parse_args(["--help"]).help_requested()
    assert "-a OLD" not in p.format_help()

    auto q = argparse.ArgumentParser(prog="q", description="hello   world")
    assert "hello world" in q.format_help()
    q.set_formatter("raw")
    assert "hello   world" in q.format_help()


def argument_files():
    with fs.temp_dir() as folder:
        auto one = folder + "/one.txt"
        auto two = folder + "/two.txt"
        auto loop = folder + "/loop.txt"
        fs.write_file(one, "one\r\n@" + two + "\r\n")
        fs.write_file(two, "two words\n\n--foo\nthree\n")
        fs.write_file(loop, "@" + loop + "\n")
        auto p = argparse.ArgumentParser(prog="p")
        p.set_fromfile_prefix_chars("@")
        p.add_argument("rest", nargs="*")
        p.add_argument("--foo")
        auto ns = p.parse_args(["@" + one])
        assert ns.get_list("rest") == ["one", "two words", ""]
        assert ns.get("foo") == "three"
        for bad in [folder + "/missing", loop]:
            auto caught = False
            try:
                p.parse_known_args(["@" + bad])
            except Exception as err:
                caught = bad in str(err)
            assert caught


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
    inherited_arguments_and_configuration()
    argument_files()
