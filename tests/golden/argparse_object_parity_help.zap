# Golden fixture (#1713): CPython-parity HELP rendering of the argparse object
# parser — epilog, choices shown as `{a,b,c}` in both usage and help, the
# `%(default)s` / `%(prog)s` help-string placeholders, nargs usage display, an
# option alias shown with both spellings, an argument-group description (B3),
# and a titled subparsers section with a metavar, a description, and an alias.
def child_configuration():
    auto p = argparse.ArgumentParser(prog="tool")
    auto children = p.add_subparsers(dest="cmd", help="what to do")
    auto go = children.add_parser("go", aliases=["g", "start"], help="run it")
    children.add_parser("stop", help="halt it")
    assert p.format_usage() == "usage: tool [-h] {go,g,start,stop} ..."
    assert "{go,g,start,stop}  what to do" in p.format_help()
    assert "go (g, start)  run it" in p.format_help()
    assert "stop  halt it" in p.format_help()
    assert go.format_usage() == "usage: tool go [-h]"
    auto absent = p.parse_args([])
    assert absent.get("cmd") == ""
    assert not absent.has("cmd")
    assert p.parse_args(["g"]).get("cmd") == "g"

    auto base = argparse.ArgumentParser(prog="base")
    base.add_argument("--quiet", action="store_true")
    auto q = argparse.ArgumentParser(prog="q")
    auto subs = q.add_subparsers(prog="custom", metavar="CMD")
    auto one = subs.add_parser(
        "one",
        add_help=False,
        description="child",
        epilog="end",
        parents=[base],
    )
    assert one.format_usage() == "usage: custom one [--quiet]"
    assert "child" in one.format_help()
    assert "end" in one.format_help()
    assert q.parse_args(["one", "--quiet"]).get_flag("quiet")
    auto two = subs.add_parser("two", prog="explicit", usage="%(prog)s EXAMPLE")
    assert two.format_usage() == "usage: explicit EXAMPLE"
    try:
        subs.add_parser("three", aliases=["one"])
        assert False
    except ValueError:
        pass
    assert q.format_usage() == "usage: q [-h] CMD ..."


def help_content():
    auto p = argparse.ArgumentParser(prog="p", description="  A   tool  ")
    p.add_argument("-o", "--out", help="out %(dest)s %(type)s 100%% %%(prog)s")
    p.add_argument("--w", nargs="?", help="maybe")
    p.add_argument("--two", nargs="+", metavar="T")
    p.add_argument("-V", alias="--version", action="version", version="1.0")
    auto net = p.add_argument_group("net", "  network   tools ")
    net.add_argument("port", type="int", help="the %(type)s port")
    auto text = p.format_help()
    assert "\nA tool\n" in text
    assert "-o, --out OUT  out out None 100% %(prog)s" in text
    assert "--w [W]  maybe" in text
    assert "--two T [T ...]" in text
    assert "-V, --version  show program's version number and exit" in text
    assert "net:\n  network tools\n  port  the int port" in text
    assert "positional arguments:" not in text
    auto q = argparse.ArgumentParser(prog="q")
    q.set_add_help(False)
    q.add_argument("x")
    q.add_argument("--hidden", hidden=True)
    assert q.format_help() == "usage: q x\n\npositional arguments:\n  x"
    auto flag_defaults = argparse.ArgumentParser(prog="defaults")
    flag_defaults.add_argument("--on", action="store_true", help="on: %(default)s")
    flag_defaults.add_argument("--off", action="store_false", help="off: %(default)s")
    flag_defaults.add_argument("-v", action="count", help="level: %(default)s")
    flag_defaults.add_argument(
        "--count",
        action="count",
        default="2",
        help="count: %(default)s",
    )
    auto default_help = flag_defaults.format_help()
    assert "on: False" in default_help
    assert "off: True" in default_help
    assert "level: None" in default_help
    assert "count: 2" in default_help


def main():
    auto p = argparse.ArgumentParser(
        prog="prog",
        description="Do things with %(prog)s.",
    )
    p.set_epilog("See %(prog)s --help.")
    p.add_argument("--mode", choices=["debug", "release"], help="build mode")
    p.add_argument(
        "--jobs",
        type="int",
        default="4",
        help="jobs (default: %(default)s)",
    )
    p.add_argument("src", nargs="+", help="sources")
    print(p.format_help())
    print("---")
    auto g = argparse.ArgumentParser(prog="git")
    auto net = g.add_argument_group("network", description="connection options")
    net.add_argument("--retries", type="int", help="retry count")
    g.add_argument("--verbose", "-v", action="store_true", help="loud")
    auto subs = g.add_subparsers(
        dest="cmd",
        title="commands",
        description="pick one",
        metavar="CMD",
        required=True,
    )
    subs.add_parser("build", aliases=["b"])
    subs.add_parser("test")
    print(g.format_help())
    child_configuration()
    help_content()
