# Golden: fs.glob CPython glob.glob parity (zaplang-io/zap#2027). Literal `.` /
# `..` segments resolve, a trailing `/` matches directories only, an absolute
# pattern returns absolute paths, `**` spans directories (files included), and
# symlinked directories are followed but a cycle still terminates (the
# documented cycle-safe divergence from CPython's ELOOP-bounded walk). Results
# are root-relative and sorted. POSIX-only (symlinks), run on the full CI legs.

import fs
import os
import process


def main():
    auto parent = fs.mkdtemp()
    auto root = parent + "/t"
    fs.makedirs(root + "/sub/deep")
    fs.write_file(root + "/a.txt", "")
    fs.write_file(root + "/b.txt", "")
    fs.write_file(root + "/sub/d.txt", "")
    fs.write_file(root + "/sub/deep/f.txt", "")

    if not os.path_isabs("C:/"):
        process.check_run(["ln", "-s", "sub", root + "/link"])

        # Literal `.` / `..` segments resolve for traversal yet stay in results.
        assert fs.glob("./*.txt", root) == ["./a.txt", "./b.txt"]
        assert fs.glob("sub/../*.txt", root) == ["sub/../a.txt", "sub/../b.txt"]
        assert fs.glob("sub/..", root) == ["sub/.."]

        # A trailing '/' matches directories only (and keeps the slash).
        assert fs.glob("*/", root) == ["link/", "sub/"]
        assert fs.glob("a.txt/", root) == []

        # `**` spans directories and includes files; symlinked dirs are followed.
        assert fs.glob("**", root) == ["a.txt", "b.txt", "link", "link/d.txt", "link/deep", "link/deep/f.txt", "sub", "sub/d.txt", "sub/deep", "sub/deep/f.txt"]
        assert fs.glob("sub/**", root) == ["sub/", "sub/d.txt", "sub/deep", "sub/deep/f.txt"]
        assert fs.glob("**/*.txt", root) == ["a.txt", "b.txt", "link/d.txt", "link/deep/f.txt", "sub/d.txt", "sub/deep/f.txt"]
        assert fs.glob("*.txt", root) == ["a.txt", "b.txt"]

        # An absolute pattern searches from '/' and returns absolute paths.
        assert fs.glob(root + "/*.txt", ".") == [root + "/a.txt", root + "/b.txt"]

        # An empty root_dir (and the default) means the current directory.
        auto saved = os.getcwd()
        os.chdir(root)
        assert fs.glob("*.txt") == ["a.txt", "b.txt"]
        assert fs.glob("*.txt", "") == ["a.txt", "b.txt"]
        os.chdir(saved)

        # Hidden entries are skipped unless include_hidden or a dot pattern.
        fs.write_file(root + "/.hidden.txt", "")
        assert fs.glob("*.txt", root) == ["a.txt", "b.txt"]
        assert fs.glob("*.txt", root, include_hidden=True) == [".hidden.txt", "a.txt", "b.txt"]
        assert fs.glob(".*", root) == [".hidden.txt"]

        # A symlink cycle (sub/loop -> ..) must terminate with a finite result.
        process.check_run(["ln", "-s", "..", root + "/sub/loop"])
        auto cyc = fs.glob("sub/**", root)
        assert len(cyc) >= 2
        assert len(cyc) < 1000

    print("glob ok")
