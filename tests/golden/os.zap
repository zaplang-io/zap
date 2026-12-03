# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): 11 cases,
# one compile+link+run cycle. Banner `== case: <stem> ==` localizes a diff.
# Strategy: bin-packed (no symbol rename).

import os
import fs
import io
import process

# === case: os_env ===
# Golden fixture: os — environment get/set + hasenv (ticket #97). `os.getenv`
# returns "" for an unset name; `os.hasenv` distinguishes unset from empty.
# Predicates are exercised via `if` (their idiomatic use).
def c0_main():
    os.setenv("ZAP_TEST_97", "hello")
    print(os.getenv("ZAP_TEST_97"))
    if os.hasenv("ZAP_TEST_97"):
        print("has_set")
    if os.hasenv("ZAP_UNSET_97"):
        print("has_unset")
    else:
        print("no_unset")
    print("[" + os.getenv("ZAP_UNSET_97") + "]")

# === case: os_fs_error_buckets ===
# Golden fixture (#1320, decisions/lang/1320-os-fs-typed-errors.md): the typed
# error buckets the os/fs/io surface now raises are mutually distinct and each
# catchable by `except Exception`, pinned with user `raise`s so it holds
# independently of any syscall behaviour. `MemoryError` (allocation failures),
# `OSError` (OS / I/O failures) and `ValueError` (bad caller input). The
# FileNotFoundError ⊂ OSError ⊂ Exception edge is pinned by fs_notfound_hierarchy
# (#1311); here we pin the sibling buckets. `except E as e` binds the message.
def c1_main():
    # MemoryError (the bucket for allocation failures) is catchable by name ...
    try:
        raise MemoryError("alloc")
    except MemoryError as e:
        print(e)  # alloc

    # ... and as Exception.
    try:
        raise MemoryError("alloc-as-exception")
    except Exception as e:
        print(e)  # alloc-as-exception

    # OSError is NOT caught by a ValueError clause; the OSError clause wins.
    try:
        raise OSError("io")
    except ValueError:
        print("WRONG:valueerror-caught-oserror")
    except OSError as e:
        print(e)  # io

    # ValueError is NOT caught by an OSError clause.
    try:
        raise ValueError("bad-input")
    except OSError:
        print("WRONG:oserror-caught-valueerror")
    except ValueError as e:
        print(e)  # bad-input

    # OSError is catchable by Exception too.
    try:
        raise OSError("os-as-exception")
    except Exception as e:
        print(e)  # os-as-exception

# === case: os_fs_gaps ===
# Golden fixture: os/fs filesystem gaps (ticket #968, D-0211). Exercises the
# mutation + metadata + binary-I/O surface against a fresh mkdtemp sandbox
# (printing only deterministic results — sizes, contents, bools — never the
# non-deterministic temp path or mtime value), then the pure path helpers and
# environ. Cleans up after itself with rmtree.


def c2_main():
    auto d = fs.mkdtemp()

    # makedirs: recursive directory creation.
    auto sub = os.path_join(d, "a/b/c")
    fs.makedirs(sub)
    print(fs.is_dir(sub))  # True

    # binary read/write round-trip + whole-file read.
    auto f1 = os.path_join(d, "a/hello.txt")
    fs.write_file(f1, "hello")
    auto b = fs.read_bytes(f1)
    print(len(b))  # 5
    fs.write_bytes(os.path_join(d, "a/copy.bin"), b)
    print(fs.read_file(os.path_join(d, "a/copy.bin")))  # hello

    # append.
    fs.append(f1, " world")
    print(fs.read_file(f1))  # hello world

    # stat metadata (size is deterministic; mtime only checked for positivity).
    auto st = fs.stat(f1)
    print(st.size)  # 11
    print(st.is_file)  # True
    print(st.is_dir)  # False
    print(fs.mtime(f1) > 0)  # True

    # rename.
    auto f2 = os.path_join(d, "a/renamed.txt")
    fs.rename(f1, f2)
    print(fs.exists(f1))  # False
    print(fs.exists(f2))  # True

    # copy.
    auto f3 = os.path_join(d, "a/copied.txt")
    fs.copy(f2, f3)
    print(fs.read_file(f3))  # hello world

    # move.
    auto f4 = os.path_join(d, "a/moved.txt")
    fs.move(f3, f4)
    print(fs.exists(f3))  # False
    print(fs.exists(f4))  # True

    # rmtree: recursive remove.
    fs.rmtree(os.path_join(d, "a/b"))
    print(fs.exists(os.path_join(d, "a/b")))  # False
    fs.rmtree(d)
    print(fs.exists(d))  # False

    # path helpers (pure / lexical — fully deterministic).
    print(os.path_normpath("a/b/../c/./d"))  # a/c/d
    print(os.path_normpath("/x/../y"))  # /y
    print(os.path_normpath("a/../.."))  # ..
    print(os.path_normpath("./a"))  # a
    print(os.path_isabs("/x"))  # True
    print(os.path_isabs("x"))  # False
    print(os.sep())  # /
    print(os.path_relpath("/a/b/c", "/a/d"))  # ../b/c
    print(os.path_relpath("/a/b", "/a/b"))  # .
    print(os.path_relpath("/a/b/c/d", "/a/b"))  # c/d
    print(os.path_abspath("/a/b/../c"))  # /a/c
    print(os.path_isabs(os.path_realpath(".")))  # True
    print(os.path_expanduser("/no/tilde"))  # /no/tilde

    # environ: a variable set in-process is enumerated.
    os.setenv("ZAP_FS_TEST_968", "yes")
    auto env = os.environ()
    print(env["ZAP_FS_TEST_968"])  # yes

# === case: os_fs_typed_errors ===
# Golden fixture (#1320, decisions/lang/1320-os-fs-typed-errors.md): the os/fs/io
# surface raises typed errors, generalizing #1311 beyond read_file/read_bytes.
#
#   - a missing path raises FileNotFoundError (catchable as FileNotFoundError, as
#     its parent OSError, and as Exception) — shown via fs.size and os.listdir;
#   - a directory where a file is expected raises OSError, NOT FileNotFoundError,
#     and no longer OOM-aborts (the #1320 fstat guard in zap_read_all_fd) — shown
#     via fs.read_file(dir); still caught by a bare except Exception;
#   - a bad io.open mode raises ValueError (caller input), caught by Exception too.
#
# Deterministic on every platform: ENOENT is universal; a directory read is a
# non-ENOENT failure on every platform (POSIX open succeeds then read -> EISDIR,
# Windows open -> EACCES), so the TYPE is OSError everywhere (we assert the type,
# never the errno or message text). Only fixed labels are printed, never the
# non-deterministic temp path.


def c3_main():
    auto d = fs.mkdtemp()
    auto missing = os.path_join(d, "nope")

    # (1) A missing path: fs.size raises FileNotFoundError, catchable at every
    # level of the hierarchy.
    try:
        auto _s1 = fs.size(missing)
    except FileNotFoundError:
        print("size-missing:filenotfound")
    try:
        auto _s2 = fs.size(missing)
    except OSError:
        print("size-missing:oserror")
    try:
        auto _s3 = fs.size(missing)
    except Exception:
        print("size-missing:exception")

    # (2) os.listdir on a missing directory also raises FileNotFoundError.
    try:
        auto _l = os.listdir(missing)
    except FileNotFoundError:
        print("listdir-missing:filenotfound")

    # (3) A directory where a file is expected: OSError, NOT FileNotFoundError
    # (the inner clause must not fire), and it no longer OOM-aborts.
    try:
        try:
            auto _c1 = fs.read_file(d)
        except FileNotFoundError:
            print("WRONG:dir-filenotfound")
    except OSError:
        print("readfile-dir:oserror")
    # ... still caught by a bare except Exception.
    try:
        auto _c2 = fs.read_file(d)
    except Exception:
        print("readfile-dir:exception")

    # (4) A bad io.open mode is a caller-input error -> ValueError, under Exception.
    try:
        auto _fd = io.open(os.path_join(d, "x"), "zzz")
    except ValueError:
        print("open-badmode:valueerror")

    fs.rmtree(d)

# === case: os_listdir ===
# Golden fixture: os.listdir over a temp dir (ticket #97). Entry order is
# unspecified, so the fixture asserts only the count.
def c4_main():
    auto d = fs.mkdtemp()
    fs.write_file(os.path_join(d, "a"), "1")
    fs.write_file(os.path_join(d, "b"), "2")
    print(len(os.listdir(d)))
    os.remove(os.path_join(d, "a"))
    os.remove(os.path_join(d, "b"))
    os.rmdir(d)

# === case: os_path ===
# Golden fixture: os — path join/basename/dirname (flat names; #97).
def c5_main():
    print(os.path_join("a", "b"))
    print(os.path_join("a/", "b"))
    print(os.path_join("a", "/abs"))
    print(os.path_basename("/foo/bar/baz.txt"))
    print(os.path_dirname("/foo/bar/baz.txt"))
    print(os.path_basename("plain"))
    print(os.path_dirname("plain"))

# === case: os_embedded_nul ===
def c6_main():
    auto root = fs.mkdtemp()
    auto file = root + "/keep"
    auto bad_file = file + "\0.bak"
    auto bad_dir = root + "\0"
    auto key = "ZAP_TEST_1786"
    fs.write_file(file, "original")
    os.setenv(key, "original")
    try:
        os.remove(bad_file)
    except ValueError:
        print("remove:valueerror")
    try:
        os.rmdir(bad_dir)
    except ValueError:
        print("rmdir:valueerror")
    try:
        os.chdir(bad_dir)
    except ValueError:
        print("chdir:valueerror")
    try:
        os.mkdir(root + "/new\0")
    except ValueError:
        print("mkdir:valueerror")
    try:
        auto _names = os.listdir(bad_dir)
    except ValueError:
        print("listdir:valueerror")
    try:
        auto _realpath = os.path_realpath(bad_file)
    except ValueError:
        print("realpath:valueerror")
    try:
        auto _value = os.getenv(key + "\0tail")
    except ValueError:
        print("getenv:valueerror")
    try:
        os.setenv("\0" + key, "bad")
    except ValueError:
        print("setenv-name:valueerror")
    try:
        os.setenv(key, "changed\0")
    except ValueError:
        print("setenv-value:valueerror")
    try:
        os.setenv(key + "=extra", "bad")
    except ValueError:
        print("setenv-equals:valueerror")
    try:
        os.setenv("", "bad")
    except ValueError:
        print("setenv-empty:valueerror")
    try:
        auto _file = fs.read_file(bad_file)
    except ValueError:
        print("read-file:valueerror")
    try:
        fs.write_file(bad_file, "changed")
    except ValueError:
        print("write-file:valueerror")
    try:
        auto _bytes = fs.read_bytes(bad_file)
    except ValueError:
        print("read-bytes:valueerror")
    try:
        fs.write_bytes(bad_file, b"changed")
    except ValueError:
        print("write-bytes:valueerror")
    try:
        fs.append(bad_file, "changed")
    except ValueError:
        print("append:valueerror")
    try:
        auto _size = fs.size(bad_file)
    except ValueError:
        print("size:valueerror")
    try:
        auto _stat = fs.stat(bad_file)
    except ValueError:
        print("stat:valueerror")
    try:
        auto _mtime = fs.mtime(bad_file)
    except ValueError:
        print("mtime:valueerror")
    try:
        fs.rename(file, bad_dir)
    except ValueError:
        print("rename:valueerror")
    try:
        fs.move(bad_file, root + "/moved")
    except ValueError:
        print("move:valueerror")
    try:
        fs.copy(file, root + "/copy\0")
    except ValueError:
        print("copy:valueerror")
    try:
        fs.makedirs(root + "/new\0/leaf")
    except ValueError:
        print("mkdirs:valueerror")
    try:
        fs.rmtree(bad_dir)
    except ValueError:
        print("rmtree:valueerror")
    try:
        fs.copytree(root, root + "/sub\0")
    except ValueError:
        print("copytree:valueerror")
    try:
        auto _entries = fs.scandir(bad_dir)
    except ValueError:
        print("scandir:valueerror")
    try:
        auto _walk = fs.walk(bad_dir)
    except ValueError:
        print("walk:valueerror")
    try:
        auto _matches = fs.glob(bad_dir, "*")
    except ValueError:
        print("glob-root:valueerror")
    try:
        auto _matches = fs.glob(root, "*\0")
    except ValueError:
        print("glob-pattern:valueerror")
    try:
        auto _temp = fs.mkstemp(prefix="prefix\0", dir=root)
    except ValueError:
        print("mkstemp-prefix:valueerror")
    try:
        auto _temp = fs.mkstemp(suffix="\0suffix", dir=root)
    except ValueError:
        print("mkstemp-suffix:valueerror")
    try:
        auto _temp = fs.mkstemp(dir=bad_dir)
    except ValueError:
        print("mkstemp-dir:valueerror")
    try:
        auto _temp = fs.temp_file(dir=bad_dir)
    except ValueError:
        print("named-temp:valueerror")
    try:
        fs.write_atomic(bad_file, "changed")
    except ValueError:
        print("atomic-write:valueerror")
    try:
        auto _fd = io.open(bad_file, "w")
    except ValueError:
        print("open-path:valueerror")
    try:
        auto _fd = io.open(file, "w\0")
    except ValueError:
        print("open-mode:valueerror")
    try:
        auto _reader = fs.open_reader(bad_file)
    except ValueError:
        print("open-reader:valueerror")
    try:
        auto _lines = fs.lines(bad_file)
    except ValueError:
        print("lines:valueerror")
    try:
        auto _p = process.run(["\0zap"])
    except ValueError:
        print("process-argv:valueerror")
    try:
        auto _p = process.run(["zap-executable-unused"], cwd=bad_dir, input="data")
    except ValueError:
        print("process-cwd:valueerror")
    try:
        auto _p = process.run_shell("echo bad\0ignored")
    except ValueError:
        print("process-shell:valueerror")
    try:
        auto _p = process.run(["zap-executable-unused"], env={"BAD=NAME": "bad"})
    except ValueError:
        print("process-env-name:valueerror")
    try:
        auto _p = process.run(["zap-executable-unused"], env={key: "bad\0"})
    except ValueError:
        print("process-env-value:valueerror")

    # Predicates return False without consulting the truncated name.
    print(os.hasenv(key + "\0"))
    print(os.path_exists(bad_file))
    print(fs.exists(bad_file))
    print(fs.is_file(bad_file))
    print(fs.is_dir(bad_dir))
    print(fs.exists(root + "/new"))
    print(fs.exists(root + "/moved"))
    print(fs.exists(root + "/copy"))
    print(len(os.listdir(root)))
    print(fs.read_file(file))
    print(os.getenv(key))

    # File contents have a length and keep legitimate NUL bytes.
    fs.write_file(file, "\0hello\0")
    print(len(fs.read_file(file)))
    fs.rmtree(root)

# === case: os_error_metadata ===
def c7_main():
    auto root = fs.mkdtemp()
    auto missing = root + "/missing"
    auto dest = root + "/target"
    try:
        fs.rename(missing, dest)
    except FileNotFoundError as e:
        print(e.errno.is_some())
        print(e.filename.unwrap() == missing)
        print(e.filename2.unwrap() == dest)
        print(e.strerror.unwrap() == os.strerror(code=e.errno.unwrap()))
        print(missing in e and dest in e)

    try:
        os.mkdir(root)
    except FileExistsError as e:
        print(e.errno.is_some())
        print(e.filename.unwrap() == root)
        print(e.filename2.is_none())

    try:
        os.chdir(missing)
    except OSError as e:
        print(e.filename.unwrap() == missing)
        print(e.filename2.is_none())

    try:
        raise PermissionError("synthetic")
    except OSError as e:
        print(e)
        print(e.errno.is_none() and e.strerror.is_none() and e.filename.is_none())

    try:
        raise NotADirectoryError("not a directory")
    except Exception:
        print("directory-parent:exception")

    try:
        raise IsADirectoryError("is a directory")
    except OSError:
        print("is-directory-parent:oserror")

    fs.rmtree(root)

# === case: os_makedirs ===
def c8_main():
    auto root = fs.mkdtemp()
    auto nested = root + "/a//b/"
    fs.makedirs(nested, exist_ok=False, mode=448)
    fs.makedirs(nested)
    print(fs.is_dir(nested))
    if not os.path_isabs("C:/"):
        assert fs.stat(nested).mode & 63 == 0

    try:
        fs.makedirs(nested, exist_ok=False)
    except FileExistsError:
        print("existing-directory")

    auto plain = root + "/plain"
    fs.write_file(plain, "keep")
    try:
        fs.makedirs(plain)
    except FileExistsError:
        print("existing-file")
    try:
        fs.makedirs(plain + "/child")
    except NotADirectoryError:
        print("intermediate-file")
    try:
        fs.makedirs(root + "/invalid", mode=-1)
    except ValueError:
        print("invalid-mode")
    try:
        fs.makedirs("")
    except ValueError:
        print("empty-path")
    print(fs.read_file(plain))

    if not os.path_isabs("C:/"):
        auto dir_link = root + "/dir-link"
        auto file_link = root + "/file-link"
        process.check_run(["ln", "-s", "a/b", dir_link])
        process.check_run(["ln", "-s", "plain", file_link])
        fs.makedirs(dir_link)
        try:
            fs.makedirs(dir_link, exist_ok=False)
            assert False
        except FileExistsError:
            assert fs.is_dir(dir_link)
        try:
            fs.makedirs(file_link)
            assert False
        except FileExistsError:
            assert fs.is_file(file_link)
        os.remove(dir_link)
        os.remove(file_link)

    fs.rmtree(root)

# === case: os_walk_links ===
def c9_main():
    auto parent = fs.mkdtemp()
    auto root = parent + "/tree"
    auto subdir = root + "/sub"
    fs.makedirs(subdir)
    fs.write_file(subdir + "/item.txt", "data")

    auto paths = fs.walk(root + "/")
    print(len(paths))
    for path, dirs, files in paths:
        if path == root + "/":
            print("root")
        else:
            print(path == subdir and files == ["item.txt"])
    for path, dirs, files in fs.walk(topdown=False, root=root):
        if path == root:
            print("parent-last")
        else:
            print("child-first")

    try:
        auto _walk = fs.walk(root + "/missing")
    except FileNotFoundError:
        print("missing-root")

    if not os.path_isabs("C:/"):
        process.check_run(["ln", "-s", "sub", root + "/alias"])
        process.check_run(["ln", "-s", "..", subdir + "/loop"])
        process.check_run(["ln", "-s", "missing", root + "/broken"])

        auto normal = fs.walk(root + "/")
        assert len(normal) == 2
        for path, dirs, files in normal:
            if path == root + "/":
                assert dirs == ["alias", "sub"]
                assert files == ["broken"]
            else:
                assert path == subdir
                assert dirs == ["loop"]
        auto following = fs.walk(followlinks=True, root=root)
        assert len(following) == 3
        for path, dirs, files in following:
            assert path == root or path == root + "/alias" or path == subdir
        assert fs.glob(root, "**/item.txt") == ["sub/item.txt"]

        try:
            fs.copytree(root, parent + "/copy")
            assert False
        except OSError:
            pass
        os.remove(root + "/broken")
        try:
            fs.copytree(root, parent + "/cycle")
            assert False
        except OSError as e:
            assert e.errno.is_some()

    fs.rmtree(parent)

# === case: os_directory_api ===
def c10_main():
    auto root = fs.mkdtemp()
    auto previous = os.getcwd()
    os.chdir(root)
    os.mkdir(path="first", mode=448)
    os.makedirs(exist_ok=False, name="a/b")
    os.makedirs("a/b", exist_ok=True)
    try:
        os.makedirs("a/b")
    except FileExistsError:
        print("os.makedirs:no-clobber")

    assert os.stat(path="first").is_dir
    assert len(os.listdir()) == 2
    assert len(os.scandir()) == 2
    assert len(os.walk(top=".")) == 4
    assert len(os.walk(top="missing")) == 0
    try:
        os.mkdir("invalid", mode=4096)
    except ValueError:
        print("os.mkdir:invalid-mode")

    fs.write_file("original.txt", "new")
    fs.write_file("destination.txt", "old")
    os.replace(dst="destination.txt", src="original.txt")
    print(fs.read_file("destination.txt"))
    assert not fs.exists("original.txt")
    os.rename(dst="renamed.txt", src="destination.txt")
    assert not fs.exists("destination.txt")
    assert len(os.walk("renamed.txt")) == 0
    os.unlink(path="renamed.txt")
    assert not fs.exists("renamed.txt")
    try:
        os.replace(src="missing", dst="renamed.txt")
    except FileNotFoundError as e:
        print(e.filename.unwrap() + " -> " + e.filename2.unwrap())

    fs.write_file("a/b/file", "moved")
    os.renames(new="c/d/file", old="a/b/file")
    assert not fs.exists("a")
    print(fs.read_file("c/d/file"))
    try:
        os.removedirs(name="c/d")
    except OSError:
        print("os.removedirs:nonempty")
    os.unlink("c/d/file")
    os.removedirs("c/d")
    assert not fs.exists("c")
    assert os.listdir() == ["first"]

    os.chdir(previous)
    fs.rmtree(root)

def main():
    print("== case: os_env ==")
    c0_main()
    print("== case: os_fs_error_buckets ==")
    c1_main()
    print("== case: os_fs_gaps ==")
    c2_main()
    print("== case: os_fs_typed_errors ==")
    c3_main()
    print("== case: os_listdir ==")
    c4_main()
    print("== case: os_path ==")
    c5_main()
    print("== case: os_embedded_nul ==")
    c6_main()
    print("== case: os_error_metadata ==")
    c7_main()
    print("== case: os_makedirs ==")
    c8_main()
    print("== case: os_walk_links ==")
    c9_main()
    print("== case: os_directory_api ==")
    c10_main()
