# fs.rmtree data-safety (zaplang-io/zap#2023). POSIX (Linux x86_64/aarch64):
# uses os.symlink, like os_perms_links_1780. Same-class cases merged into one
# compile+link+run cycle (#2206), each behind a `== case: <stem> ==` banner,
# sorted by stem, with per-case c<idx>_ symbol prefixes. Only deterministic
# labels / bools are printed; every case cleans up with rmtree. The traversal
# never follows a symlink or junction out of the tree, and a non-directory or
# symlink argument raises and removes nothing.
import os
import fs

# === case: ignore_errors_missing ===
# ignore_errors=True swallows the error of a missing path (no raise).
def c0_main():
    fs.rmtree("/no/such/zap/dir/zzz2023", ignore_errors=True)
    print("ignored")

# === case: rejects_file ===
# A regular-file argument raises NotADirectoryError and removes nothing.
def c1_main():
    str d = fs.mkdtemp()
    str f = d + "/notes.txt"
    fs.write_file(f, "x")
    try:
        fs.rmtree(f)
        print("no-raise")
    except NotADirectoryError:
        print("notadir")
    print(fs.exists(f))  # True
    fs.rmtree(d)

# === case: rejects_symlink ===
# A symlink-to-directory argument raises OSError; the link and its target are
# left untouched (the link is not followed).
def c2_main():
    str d = fs.mkdtemp()
    str real = d + "/real"
    fs.makedirs(real)
    fs.write_file(real + "/keep.txt", "K")
    str link = d + "/link"
    os.symlink(real, link)
    try:
        fs.rmtree(link)
        print("no-raise")
    except OSError:
        print("oserror")
    print(fs.exists(link))  # True
    print(fs.exists(real + "/keep.txt"))  # True
    fs.rmtree(d)

# === case: removes_tree ===
# A real directory tree (with a nested subdirectory) is removed entirely.
def c3_main():
    str d = fs.mkdtemp()
    str root = d + "/root"
    fs.makedirs(root + "/sub")
    fs.write_file(root + "/a.txt", "A")
    fs.write_file(root + "/sub/b.txt", "B")
    fs.rmtree(root)
    print(fs.exists(root))  # False
    fs.rmtree(d)

# === case: symlink_inside_not_followed ===
# A symlink INSIDE the tree that points outside is removed as a link; the
# directory it points at (and its contents) are left untouched.
def c4_main():
    str d = fs.mkdtemp()
    str outside = d + "/outside"
    fs.makedirs(outside)
    fs.write_file(outside + "/precious.txt", "P")
    str tree = d + "/tree"
    fs.makedirs(tree)
    fs.write_file(tree + "/f.txt", "F")
    os.symlink(outside, tree + "/link")
    fs.rmtree(tree)
    print(fs.exists(tree))  # False
    print(fs.exists(outside + "/precious.txt"))  # True
    fs.rmtree(d)

def main():
    print("== case: ignore_errors_missing ==")
    c0_main()
    print("== case: rejects_file ==")
    c1_main()
    print("== case: rejects_symlink ==")
    c2_main()
    print("== case: removes_tree ==")
    c3_main()
    print("== case: symlink_inside_not_followed ==")
    c4_main()
