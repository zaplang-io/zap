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
    p.add_argument(
        "--fast",
        action="store_const",
        const_value="fast",
        dest="mode",
        default="normal",
    )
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
    auto filled = p.parse_args(
        ["--items", "1", "2", "--tag", "x", "--items", "3", "--tag", "y", "file"],
    )
    assert filled.get_list("items") == ["3"]
    assert filled.get_list("tag") == ["base", "x", "y"]
    assert filled.get_list("files") == ["file"]
    assert filled.has("files")
    assert p.parse_args([]).get_list("tag") == ["base"]
    auto q = argparse.ArgumentParser(prog="q")
    q.add_argument("--files", nargs="*", default="")
    assert q.parse_args([]).get_list("files") == [""]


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
    r.add_argument("--mode", choices=["a", "b"], default="auto")
    assert r.parse_args([]).get_int("number") == 3
    assert r.parse_args([]).get("mode") == "auto"
    r.set_default("number", "5")
    assert r.parse_args([]).get_int("number") == 5
    auto blank = argparse.ArgumentParser(prog="blank")
    blank.add_argument("--number", type="int", default="")
    try:
        blank.parse_args([])
        assert False
    except argparse.ArgumentError:
        pass


def empty_accumulation():
    auto p = argparse.ArgumentParser(prog="p")
    p.add_argument("--add", action="append", nargs="*", default="seed")
    p.add_argument("--more", action="extend", nargs="*", default=argparse.SUPPRESS)
    auto ns = p.parse_args(["--add", "--more"])
    assert ns.has("add")
    assert ns.get_list("add") == ["seed"]
    assert ns.has("more")
    assert ns.get("more") == ""
    assert ns.get_list("more") == []
    assert not p.parse_args([]).has("more")
    assert p.parse_args(["--add", "x", "--add"]).get_list("add") == ["seed", "x"]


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
    assert "old" not in p.format_help()

    auto q = argparse.ArgumentParser(prog="q", description="hello   world")
    assert "hello world" in q.format_help()
    q.set_formatter("raw")
    assert "hello   world" in q.format_help()
    auto base = argparse.ArgumentParser(prog="base")
    auto commands = base.add_subparsers(dest="cmd")
    commands.add_parser("first")
    auto derived = argparse.ArgumentParser(prog="derived")
    derived.inherit(base)
    commands.add_parser("second", aliases=["s"], help="added later")
    assert derived.parse_args(["s"]).get("cmd") == "s"
    assert "second (s)  added later" in derived.format_help()
    assert derived.parse_args(["-h"]).help_requested()


def argument_files():
    with fs.temp_dir() as folder:
        auto one = folder + "/one.txt"
        auto two = folder + "/two.txt"
        auto loop = folder + "/loop.txt"
        fs.write_file(one, "one\r\n@" + two + "\r\n")
        fs.write_file(two, "two words\n\n--foo\nthree\n")
        fs.write_file(loop, "@" + loop + "\n")
        auto command_file = folder + "/command.txt"
        fs.write_file(command_file, "go\n@" + two + "\n")
        auto command = argparse.ArgumentParser(prog="commands")
        command.set_fromfile_prefix_chars("@")
        auto go = command.add_subparsers(dest="cmd").add_parser("go")
        go.add_argument("rest", nargs="*")
        go.add_argument("--foo")
        auto command_ns = command.parse_args(["@" + command_file])
        assert command_ns.get("cmd") == "go"
        assert command_ns.get("foo") == "three"
        assert command_ns.get_list("rest") == ["two words", ""]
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
                caught = os.path_basename(bad) in str(err)
            assert caught


def boolean_switches_and_suppression():
    auto p = argparse.ArgumentParser(prog="p", usage="%(prog)s [options]")
    p.add_argument(
        "--feature",
        "--other",
        action=argparse.BooleanOptionalAction,
        default="true",
    )
    p.add_argument(
        "--quiet",
        "-q",
        action="boolean_optional",
        default=argparse.SUPPRESS,
    )
    p.add_argument("--hidden", help=argparse.SUPPRESS)
    p.add_argument("--tag", nargs="*", default=argparse.SUPPRESS)
    auto empty = p.parse_args([])
    assert empty.get_bool("feature")
    assert not empty.has("feature")
    assert not empty.has("quiet")
    try:
        empty.get("quiet")
        assert False
    except KeyError:
        pass
    assert p.parse_args(["--no-fea", "--other"]).get_bool("feature")
    assert not p.parse_args(["--feature", "--no-other"]).get_bool("feature")
    assert not p.parse_args(["-q", "--no-quiet"]).get_flag("quiet")
    assert p.parse_args(["--tag"]).has("tag")
    assert "--hidden" not in p.format_help()
    assert "--no-quiet" in p.format_help()
    assert p.format_usage() == "usage: p [options]"
    p.set_usage(text="%(prog)s changed")
    assert p.format_usage() == "usage: p changed"
    auto shared = argparse.ArgumentParser(prog="shared")
    shared.add_argument("--first", dest="shared", default=argparse.SUPPRESS)
    shared.add_argument("--second", dest="shared", default="fallback")
    assert shared.parse_args([]).get("shared") == "fallback"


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
    empty_accumulation()
    inherited_arguments_and_configuration()
    argument_files()
    boolean_switches_and_suppression()
