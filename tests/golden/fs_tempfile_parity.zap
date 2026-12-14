# tempfile parity (zaplang-io/zap#2035): mkdtemp with prefix/suffix/dir and an
# absolute path, the TemporaryDirectory context manager (removes its tree on
# exit, idempotent cleanup), and an absolute mkstemp path. gettempdir returns a
# usable directory. Same-class cases merged into one compile+link+run cycle
# (#2206), each behind a `== case: <stem> ==` banner, sorted by stem, with
# per-case c<idx>_ symbol prefixes. Only deterministic bools / derived facts are
# printed (never the random temp names); every case cleans up. Cross-platform.
import fs
import io
import os

# === case: gettempdir_usable ===
# gettempdir returns a non-empty, existing directory (candidate order + check).
def c0_main():
    str t = fs.gettempdir()
    print(fs.is_dir(t))  # True
    print(len(t) > 0)  # True

# === case: mkdtemp_absolute ===
# mkdtemp returns an absolute path and honours prefix/suffix on the basename.
def c1_main():
    str d = fs.mkdtemp(prefix="build-", suffix=".d")
    print(os.path_isabs(d))  # True
    print(fs.is_dir(d))  # True
    str base = os.path_basename(d)
    print(base.startswith("build-"))  # True
    print(base.endswith(".d"))  # True
    fs.rmtree(d)

# === case: mkstemp_absolute ===
# mkstemp returns an absolute path and a usable fd; the file exists until removed.
def c2_main():
    auto fd, p = fs.mkstemp(prefix="x-")
    print(os.path_isabs(p))  # True
    print(fs.is_file(p))  # True
    io.close_fd(fd)
    os.remove(p)

# === case: temp_dir_cleanup ===
# `with fs.temp_dir() as d:` binds the path string and removes the tree on exit.
def c3_main():
    auto td = fs.temp_dir(prefix="t-")
    str name = td.name
    print(os.path_isabs(name))  # True
    with td as d:
        print(fs.is_dir(d))  # True
        print(d == name)  # True
    print(fs.exists(name))  # False

# === case: temp_dir_idempotent ===
# cleanup() tolerates an already-gone tree, so a second cleanup is a no-op.
def c4_main():
    auto td = fs.temp_dir()
    str name = td.name
    td.cleanup()
    print(fs.exists(name))  # False
    td.cleanup()
    print("ok")

def main():
    print("== case: gettempdir_usable ==")
    c0_main()
    print("== case: mkdtemp_absolute ==")
    c1_main()
    print("== case: mkstemp_absolute ==")
    c2_main()
    print("== case: temp_dir_cleanup ==")
    c3_main()
    print("== case: temp_dir_idempotent ==")
    c4_main()
