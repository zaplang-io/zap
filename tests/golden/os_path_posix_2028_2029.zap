# Golden: os.path posixpath alignment (zaplang-io/zap#2028) and the missing-
# function additions (zaplang-io/zap#2029). The lexical half is deterministic;
# the filesystem / environment half uses a mkdtemp tree and os.setenv so it is
# deterministic too. Symlink predicates are POSIX-only (full CI legs).

import fs
import os
import process


def main():
    # --- #2028: basename / dirname now equal posixpath (and path_split) -----
    assert os.path_basename("a/b/") == ""
    assert os.path_basename("a/b") == "b"
    assert os.path_basename("/") == ""
    assert os.path_dirname("a/b/") == "a/b"
    assert os.path_dirname("/a/b//") == "/a/b"
    assert os.path_dirname("a") == ""
    assert os.path_dirname("") == ""
    assert os.path_dirname("//") == "//"
    assert os.path_dirname("/") == "/"

    # normpath keeps the POSIX double-slash root; three or more collapse.
    assert os.path_normpath("//a") == "//a"
    assert os.path_normpath("///a") == "/a"
    assert os.path_normpath("a//b") == "a/b"
    assert os.path_normpath("a/../b") == "b"
    assert os.path_normpath("/..") == "/"

    # Variadic path_join (posixpath.join): an absolute later operand resets.
    assert os.path_join("a", "b", "c") == "a/b/c"
    assert os.path_join("a", "/b", "c") == "/b/c"
    assert os.path_join("a", "") == "a/"
    assert os.path_join("a", "b") == "a/b"

    # relpath: lexical; an empty path raises ValueError.
    assert os.path_relpath("/a/b/c", "/a") == "b/c"
    try:
        auto _r = os.path_relpath("", "a")
        assert False
    except ValueError:
        assert True

    # --- #2029: new os.path functions --------------------------------------
    assert os.path_commonprefix(["abc", "abd"]) == "ab"
    assert os.path_commonpath(["a/b", "a/c"]) == "a"
    assert os.path_commonpath(["/a/b", "/a/c"]) == "/a"
    try:
        auto _c = os.path_commonpath(["/abs", "rel"])
        assert False
    except ValueError:
        assert True

    assert os.path_normcase("ABC") == "ABC"

    auto drv, dtail = os.path_splitdrive("a/b")
    assert drv == ""
    assert dtail == "a/b"
    auto r0, r1, r2 = os.path_splitroot("//a/b")
    assert r0 == ""
    assert r1 == "//"
    assert r2 == "a/b"
    auto s0, s1, s2 = os.path_splitroot("a/b")
    assert s1 == ""
    assert s2 == "a/b"

    # expandvars + expanduser via a controlled environment.
    os.setenv("ZAP_PP_VAR", "hi")
    assert os.path_expandvars("$ZAP_PP_VAR/x") == "hi/x"
    assert os.path_expandvars("${ZAP_PP_VAR}y") == "hiy"
    assert os.path_expandvars("$ZAP_PP_MISSING") == "$ZAP_PP_MISSING"
    os.setenv("HOME", "/fakehome")
    assert os.path_expanduser("~/x") == "/fakehome/x"
    assert os.path_expanduser("~") == "/fakehome"
    os.setenv("HOME", "/fh/")
    assert os.path_expanduser("~/x") == "/fh/x"

    # Predicates return False (not raise) for a missing path.
    auto parent = fs.mkdtemp()
    auto f = parent + "/f.txt"
    fs.write_file(f, "hello")
    fs.makedirs(parent + "/d")
    assert os.path_isfile(f)
    assert os.path_isdir(parent + "/d")
    assert not os.path_isfile(parent + "/nope")
    assert not os.path_isdir(parent + "/nope")
    assert os.path_getsize(f) == 5
    assert os.path_getmtime(f) > 0.0

    # realpath(strict=False) resolves as far as it can and never raises.
    assert os.path_realpath(parent + "/nope/x", False).endswith("nope/x")
    try:
        auto _rp = os.path_realpath(parent + "/nope/x", True)
        assert False
    except FileNotFoundError:
        assert True

    if not os.path_isabs("C:/"):
        process.check_run(["ln", "-s", "f.txt", parent + "/link"])
        process.check_run(["ln", "-s", "missing", parent + "/broken"])
        assert os.path_islink(parent + "/link")
        assert not os.path_islink(f)
        assert os.path_lexists(parent + "/broken")
        assert not os.path_exists(parent + "/broken")
        assert os.path_samefile(f, parent + "/link")
        assert not os.path_samefile(f, parent + "/d")

    print("os_path ok")
