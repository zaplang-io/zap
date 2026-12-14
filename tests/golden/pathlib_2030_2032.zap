# Golden: pathlib.PurePath + concrete Path (zaplang-io/zap#2030 / #2032). The
# pure members decompose and recombine a normalized POSIX path (PurePosixPath
# parity); the filesystem members operate on a mkdtemp tree. Deterministic.

import pathlib
import fs


def main():
    # --- #2030: PurePath (pure, lexical) -----------------------------------
    auto p = pathlib.Path("logs") / "app.tar.gz"
    assert str(p) == "logs/app.tar.gz"
    assert p.name == "app.tar.gz"
    assert p.suffix == ".gz"
    assert p.stem == "app.tar"
    assert p.suffixes() == [".tar", ".gz"]
    assert str(p.with_suffix(".bz2")) == "logs/app.tar.bz2"
    assert str(p.parent()) == "logs"
    assert not p.is_absolute()
    assert p.parts() == ["logs", "app.tar.gz"]
    assert p.as_posix() == "logs/app.tar.gz"
    assert p.drive == ""

    # Normalization (collapse separators, drop '.', keep '..', POSIX root).
    assert str(pathlib.Path("a//b")) == "a/b"
    assert str(pathlib.Path("a/./b")) == "a/b"
    assert str(pathlib.Path("a/../b")) == "a/../b"
    assert str(pathlib.Path("")) == "."
    assert str(pathlib.Path("foo/bar/")) == "foo/bar"
    assert pathlib.Path("/a//b").parts() == ["/", "a", "b"]
    assert pathlib.Path("//a").root == "//"
    assert pathlib.Path("/a").root == "/"
    assert pathlib.Path("/a").anchor == "/"

    # Recombination and operators.
    assert str(pathlib.Path("a/b.txt").with_name("c.py")) == "a/c.py"
    assert str(pathlib.Path("a/b.txt").with_stem("c")) == "a/c.txt"
    assert str(pathlib.Path("a").joinpath("b")) == "a/b"
    assert str(pathlib.Path("a") / "b") == "a/b"
    assert str("x" / pathlib.Path("y")) == "x/y"

    # parents, relative_to, match.
    auto anc = pathlib.Path("a/b/c").parents()
    assert len(anc) == 3
    assert str(anc[0]) == "a/b"
    assert str(pathlib.Path("/a/b/c").relative_to("/a")) == "b/c"
    assert pathlib.Path("/a/b").is_relative_to("/a")
    assert not pathlib.Path("/a/b").is_relative_to("/x")
    assert pathlib.Path("a/b.py").match("*.py")
    assert pathlib.Path("/a/b.py").match("b.py")
    assert pathlib.Path("a/b/c").full_match("a/*/c")

    # as a dict key / sortable (structural value semantics).
    assert pathlib.Path("a//b") == pathlib.Path("a/b")
    dict[pathlib.PurePath, int64] seen = {}
    seen[pathlib.Path("a/b")] = 7
    assert seen[pathlib.Path("a//b")] == 7

    # --- #2032: concrete Path (filesystem) ---------------------------------
    auto parent = fs.mkdtemp()
    auto d = pathlib.Path(parent) / "out"
    d.mkdir(parents=True, exist_ok=True)
    assert d.is_dir()
    assert d.exists()

    auto f = d / "marker"
    f.touch()
    assert f.exists()
    assert f.is_file()

    f.write_text("hi")
    assert f.read_text() == "hi"
    f.write_bytes(b"xy")
    assert f.read_bytes() == b"xy"

    auto a = d / "a.txt"
    a.touch()
    assert len(d.glob("*.txt")) == 1

    list[str] names = []
    for e in d.iterdir():
        names.append(e.name)
    # d holds exactly `marker` and `a.txt` at this point.
    assert len(names) == 2

    auto moved = f.rename(parent + "/out/moved")
    assert moved.exists()
    assert not f.exists()

    moved.unlink(missing_ok=True)
    assert not moved.exists()
    moved.unlink(missing_ok=True)

    print("pathlib ok")
