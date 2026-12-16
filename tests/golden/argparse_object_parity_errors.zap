# Golden fixture (#1713): CPython-parity ERROR paths of the argparse object
# parser, each a catchable raise (never a process exit). Covers B2 (required on
# a positional is a declaration error), a required subparser, an ambiguous
# long-option abbreviation, a missing nargs-`+` value, an invalid choice, an
# invalid typed value, and a mutually-exclusive conflict. A walled garden: every
# one of these stays a catchable error, so a library parser never kills its host.
def required_positional_decl():
    try:
        auto p = argparse.ArgumentParser(prog="p")
        p.add_argument("pos", required=True)
        print("no-error")
    except Exception:
        print("b2-caught")


def required_subparser():
    auto p = argparse.ArgumentParser(prog="p")
    auto s = p.add_subparsers(dest="cmd", required=True)
    s.add_parser("go")
    try:
        p.parse_args([])
        print("no-error")
    except Exception:
        print("sub-required-caught")
    print(p.parse_args(["go"]).get("cmd"))


def ambiguous_abbrev():
    auto p = argparse.ArgumentParser(prog="p")
    p.add_argument("--foobar", action="store_true")
    p.add_argument("--foobaz", action="store_true")
    try:
        p.parse_args(["--foob"])
        print("no-error")
    except Exception:
        print("ambiguous-caught")


def nargs_plus_missing():
    auto p = argparse.ArgumentParser(prog="p")
    p.add_argument("--vals", nargs="+")
    try:
        p.parse_args(["--vals"])
        print("no-error")
    except Exception:
        print("plus-missing-caught")


def bad_choice_and_type():
    auto p = argparse.ArgumentParser(prog="p")
    p.add_argument("--mode", choices=["a", "b"])
    p.add_argument("--n", type="int")
    try:
        p.parse_args(["--mode", "c"])
        print("no-error")
    except Exception:
        print("bad-choice-caught")
    try:
        p.parse_args(["--n", "x"])
        print("no-error")
    except Exception:
        print("bad-type-caught")


def mx_conflict():
    auto p = argparse.ArgumentParser(prog="p")
    auto mx = p.add_mutually_exclusive_group()
    mx.add_argument("--json", action="store_true")
    mx.add_argument("--yaml", action="store_true")
    try:
        p.parse_args(["--json", "--yaml"])
        print("no-error")
    except Exception:
        print("mx-caught")


def invalid_declarations():
    auto p = argparse.ArgumentParser(prog="p")
    for tag in ["integer", "Int", "void"]:
        try:
            p.add_argument("--opt", type=tag)
            assert False, "accepted type " + tag
        except ValueError as err:
            assert "--opt" in str(err)
    for action in ["stor_true", "--another"]:
        try:
            p.add_argument("--opt", action=action)
            assert False, "accepted action " + action
        except ValueError as err:
            assert "--opt" in str(err)
    for arity in ["0", "-1", "lots", "9223372036854775808", "999999999999999999999999"]:
        try:
            p.add_argument("--opt", nargs=arity)
            assert False, "accepted arity " + arity
        except ValueError as err:
            assert "--opt" in str(err)
    try:
        p.add_argument("--opt", action="store_true", nargs="2")
        assert False, "accepted arity on a flag"
    except ValueError:
        pass
    try:
        p.add_argument("--opt", action="version")
        assert False, "accepted version action without text"
    except ValueError:
        pass
    p.add_argument("-o", "--opt")
    for conflict in ["-o", "--opt", "-h", "--help"]:
        try:
            p.add_argument(conflict)
            assert False, "accepted conflicting spelling " + conflict
        except ValueError as err:
            assert conflict in str(err)
    assert p.parse_args(["--opt", "value"]).get("opt") == "value"


def exclusive_members():
    auto p = argparse.ArgumentParser(prog="p")
    auto io = p.add_argument_group("input")
    auto g = io.add_mutually_exclusive_group(required=True)
    g.add_argument("file", nargs="?")
    g.add_argument("--stdin", action="store_true")
    assert p.parse_args(["in.txt"]).get("file") == "in.txt"
    assert p.parse_args(["--stdin", "--stdin"]).get_flag("stdin")
    for argv in [[], ["in.txt", "--stdin"], ["--stdin", "in.txt"]]:
        auto caught = False
        try:
            p.parse_args(argv)
        except Exception:
            caught = True
        assert caught
    try:
        g.add_argument("--required", required=True)
        assert False, "accepted required option in an exclusive group"
    except ValueError:
        pass
    try:
        g.add_argument("required", nargs="+")
        assert False, "accepted required positional in an exclusive group"
    except ValueError:
        pass
    auto q = argparse.ArgumentParser(prog="q")
    auto m = q.add_mutually_exclusive_group()
    m.add_argument("-v", "--verbose", action="count")
    m.add_argument("-q", action="store_true")
    assert q.parse_args(["-vv", "--verbose"]).get_count("verbose") == 3


def check_argument_error(ArgumentParser parser, list[str] argv, str message):
    auto caught = False
    try:
        parser.parse_args(argv)
    except argparse.ArgumentError as err:
        assert str(err) == message
        caught = True
    assert caught


def detailed_parse_errors():
    auto p = argparse.ArgumentParser(prog="p")
    p.add_argument("--n", type="int")
    p.add_argument("--mode", choices=["a", "b"])
    p.add_argument("--src", required=True)
    p.add_argument("dst")
    auto g = p.add_mutually_exclusive_group()
    g.add_argument("--x", action="store_true")
    g.add_argument("--y", action="store_true")
    check_argument_error(p, ["--n", "q"], "argument --n: invalid int value: 'q'")
    check_argument_error(
        p,
        ["--mode", "c"],
        "argument --mode: invalid choice: 'c' (choose from a, b)",
    )
    check_argument_error(p, [], "the following arguments are required: --src, dst")
    check_argument_error(
        p,
        ["--x", "--y"],
        "argument --y: not allowed with argument --x",
    )
    auto q = argparse.ArgumentParser(prog="q")
    q.add_argument("--foobar", action="store_true")
    q.add_argument("--foobaz", action="store_true")
    check_argument_error(
        q,
        ["--foob"],
        "ambiguous option: --foob could match --foobar, --foobaz",
    )
    check_argument_error(
        q,
        ["--bogus", "extra"],
        "unrecognized arguments: --bogus extra",
    )
    auto r = argparse.ArgumentParser(prog="r")
    auto group = r.add_mutually_exclusive_group(required=True)
    group.add_argument("-x", "--xray", action="store_true")
    group.add_argument("--yellow", action="store_true")
    check_argument_error(r, [], "one of the arguments -x/--xray --yellow is required")
    auto ordered = argparse.ArgumentParser(prog="ordered")
    ordered.add_argument("--first", required=True, dest="shared")
    ordered.add_argument("--other", dest="shared")
    ordered.add_subparsers(dest="cmd", required=True).add_parser("run")
    ordered.add_argument("last")
    check_argument_error(
        ordered,
        ["--other", "value"],
        "the following arguments are required: --first, cmd, last",
    )
    auto caught = False
    try:
        r.error(message="invalid combination")
    except ValueError as err:
        caught = isinstance(err, argparse.ArgumentError) and str(err) == "invalid combination"
    assert caught


def positional_default_choices():
    for nargs in ["?", "*"]:
        auto p = argparse.ArgumentParser(prog="p")
        p.add_argument("mode", nargs=nargs, choices=["a", "b"], default="c")
        check_argument_error(
            p,
            [],
            "argument mode: invalid choice: 'c' (choose from a, b)",
        )
        assert p.parse_args(["a"]).get("mode") == "a"
        auto q = argparse.ArgumentParser(prog="q")
        q.add_argument(
            "level",
            nargs=nargs,
            type="int",
            choices=["1", "2"],
            default="03",
        )
        check_argument_error(
            q,
            [],
            "argument level: invalid choice: '3' (choose from 1, 2)",
        )
        q.set_default("level", "02")
        assert q.parse_args([]).get_int("level") == 2


def declaration_keyword_constraints():
    auto p = argparse.ArgumentParser(prog="p")
    try:
        p.add_argument("--a", action="store_true", type="str")
        assert False
    except TypeError as err:
        assert "--a" in str(err) and "type" in str(err)
    try:
        p.add_argument("--a", action="count", choices=[])
        assert False
    except TypeError as err:
        assert "--a" in str(err) and "choices" in str(err)
    try:
        p.add_argument("--a", action="store_true", metavar="")
        assert False
    except TypeError as err:
        assert "--a" in str(err) and "metavar" in str(err)
    try:
        p.add_argument("--a", action="store", const_value="")
        assert False
    except ValueError as err:
        assert "--a" in str(err) and "const_value" in str(err)
    try:
        p.add_argument("--a", action="append", nargs="*", const_value="x")
        assert False
    except ValueError:
        pass
    try:
        p.add_argument("--a", version="text")
        assert False
    except TypeError as err:
        assert "--a" in str(err) and "version" in str(err)
    p.add_argument("--a", nargs="?", const_value="")
    p.add_argument("--b", action="store_const", const_value="b", metavar="B")
    p.add_argument("--c", action="version", version="")
    assert p.parse_args(["--a", "--b"]).get("b") == "b"
    assert p.parse_args(["--c"]).version_requested()


def main():
    required_positional_decl()
    required_subparser()
    ambiguous_abbrev()
    nargs_plus_missing()
    bad_choice_and_type()
    mx_conflict()
    invalid_declarations()
    exclusive_members()
    detailed_parse_errors()
    positional_default_choices()
    declaration_keyword_constraints()
