# pathlib — object paths for composing, decomposing and touching the filesystem
# (zaplang-io/zap#2030 / #2032, epic #2011).
#
# A `PurePath` is an immutable `value struct` wrapping one normalized, POSIX path
# string (D-0211's single '/' separator, so there is one flavour — no Windows
# `PureWindowsPath`). It auto-derives structural equality, hashing and ordering
# over that string, so a `PurePath` is usable as a `dict` key and is sortable.
# Pure (lexical) members decompose and recombine the path; the filesystem members
# (#2032) delegate to the corrected `fs` / `os` primitives.
#
# `pathlib.Path(s)` is the constructor — it normalizes `s` the way
# `pathlib.PurePosixPath` does (collapse redundant separators, drop '.', KEEP
# '..', preserve the POSIX root). The value type is `pathlib.PurePath`; idiomatic
# code uses `auto`. `pathlib.cwd()` / `pathlib.home()` are the two entry points
# that read the environment.
#
# This module ships bundled with the compiler (D-0081 extension, as `serde` /
# `buildkit`): `import pathlib` resolves it as a built-in pure-Zap stdlib module,
# no `zap add`.

import fs
import os

# A normalized POSIX path. `_s` is the normalized string the whole type is keyed
# on; `name` / `stem` / `suffix` / `root` / `drive` / `anchor` are the cheap
# scalar decompositions, materialized once at construction so they read as plain
# attributes (`p.name`, like Python). Derived collections (`parts`, `suffixes`,
# `parents`) and every recombination are methods.
value struct PurePath:
    str _s
    # The final path component ("" for a root or empty path).
    str name
    # `name` without its final suffix.
    str stem
    # The final `.`-suffix of `name`, including the dot ("" when there is none).
    str suffix
    # The POSIX root: "" (relative), "/" or "//" (the double-slash root).
    str root
    # Always "" on Zap's single-separator POSIX model.
    str drive
    # drive + root.
    str anchor

    # The string form (CPython `str(path)`).
    def __str__(self) -> str:
        return self._s

    # The path with forward slashes (already the only form here).
    def as_posix(self) -> str:
        return self._s

    # Is this an absolute path?
    def is_absolute(self) -> bool:
        return os.path_isabs(self._s)

    # The logical parent. The parent of a root or a single component is "." /
    # the root itself (a fixed point), matching `pathlib`.
    def parent(self) -> PurePath:
        auto d = os.path_dirname(self._s)
        if d == "":
            return _mk(".")
        return _mk(d)

    # Every ancestor, nearest first, up to (and including) the root or ".".
    def parents(self) -> list[PurePath]:
        list[PurePath] out = []
        PurePath cur = self
        while True:
            auto p = cur.parent()
            if p._s == cur._s:
                break
            out.append(p)
            cur = p
        return out

    # The path's components, the root (when any) first (CPython `.parts`).
    def parts(self) -> list[str]:
        return fs._path_parts(self._s)

    # The list of `.`-suffixes of `name` (CPython `.suffixes`).
    def suffixes(self) -> list[str]:
        list[str] out = []
        auto nm = self.name
        if nm == "" or nm.endswith("."):
            return out
        str cur = nm
        while True:
            auto root, ext = os.path_splitext(cur)
            if ext == "":
                break
            out.insert(0, ext)
            cur = root
        return out

    # The path with `name` replaced.
    def with_name(self, str new_name) -> PurePath:
        auto d = os.path_dirname(self._s)
        return _mk(os.path_join(d, new_name))

    # The path with `stem` replaced (the suffix is kept).
    def with_stem(self, str new_stem) -> PurePath:
        return self.with_name(new_stem + self.suffix)

    # The path with `suffix` replaced (a new suffix should start with '.').
    def with_suffix(self, str new_suffix) -> PurePath:
        auto root, ext = os.path_splitext(self._s)
        return _mk(root + new_suffix)

    # Join one more segment onto this path.
    def joinpath(self, str other) -> PurePath:
        return _mk(os.path_join(self._s, other))

    # `p / "seg"`.
    def __truediv__(self, str other) -> PurePath:
        return _mk(os.path_join(self._s, other))

    # `"seg" / p`.
    def __rtruediv__(self, str other) -> PurePath:
        return _mk(os.path_join(other, self._s))

    # This path relative to `other` (lexical). Raises ValueError when `other` is
    # not an ancestor (CPython `relative_to`, walk_up not supported in v1).
    def relative_to(self, str other) -> PurePath:
        auto me = fs._path_parts(self._s)
        auto base = fs._path_parts(fs._purepath_norm(other))
        if len(base) > len(me):
            raise ValueError("path is not relative to the other path")
        int64 i = 0
        while i < len(base):
            if me[i] != base[i]:
                raise ValueError("path is not relative to the other path")
            i = i + 1
        list[str] rest = []
        int64 j = len(base)
        while j < len(me):
            rest.append(me[j])
            j = j + 1
        if len(rest) == 0:
            return _mk(".")
        return _mk("/".join(rest))

    # Is this path relative to `other` (an ancestor)?
    def is_relative_to(self, str other) -> bool:
        auto me = fs._path_parts(self._s)
        auto base = fs._path_parts(fs._purepath_norm(other))
        if len(base) > len(me):
            return False
        int64 i = 0
        while i < len(base):
            if me[i] != base[i]:
                return False
            i = i + 1
        return True

    # Non-anchored, right-aligned per-segment match (CPython `match`); an
    # absolute pattern anchors from the root. `**` is not interpreted here —
    # use `full_match` for `**`.
    def match(self, str pattern) -> bool:
        auto pp = fs._path_parts(fs._purepath_norm(pattern))
        auto me = fs._path_parts(self._s)
        if len(pp) == 0:
            return False
        if len(pp) > len(me):
            return False
        int64 off = len(me) - len(pp)
        if os.path_isabs(pattern) and off != 0:
            return False
        int64 i = 0
        while i < len(pp):
            if not fs.fnmatch(me[off + i], pp[i]):
                return False
            i = i + 1
        return True

    # Whole-path match (CPython `full_match`). `*` spans separators here, so a
    # `**` behaves like `*` (documented in PYTHON_DIFFERENCES).
    def full_match(self, str pattern) -> bool:
        return fs.fnmatch(self._s, pattern)

    # A `file://` URI (requires an absolute path). No percent-encoding in v1.
    def as_uri(self) -> str:
        if not os.path_isabs(self._s):
            raise ValueError("relative path can't be expressed as a file URI")
        return "file://" + self._s

    # --- filesystem members (#2032) ----------------------------------------

    def exists(self) -> bool:
        return fs.exists(self._s)

    def is_file(self) -> bool:
        return fs.is_file(self._s)

    def is_dir(self) -> bool:
        return fs.is_dir(self._s)

    def is_symlink(self) -> bool:
        return os.path_islink(self._s)

    def stat(self) -> Stat:
        return fs.stat(self._s)

    def lstat(self) -> Stat:
        return fs.lstat(self._s)

    def samefile(self, PurePath other) -> bool:
        return os.path_samefile(self._s, other._s)

    # Entries of this directory as paths (CPython `iterdir`).
    def iterdir(self) -> list[PurePath]:
        list[PurePath] out = []
        for nm in fs.listdir(self._s):
            out.append(_mk(os.path_join(self._s, nm)))
        return out

    # Paths matching `pattern` under this directory (CPython `glob`).
    def glob(self, str pattern) -> list[PurePath]:
        list[PurePath] out = []
        for p in fs.glob(pattern, self._s):
            out.append(_mk(os.path_join(self._s, p)))
        return out

    # Recursive glob (CPython `rglob`): `pattern` matched at any depth.
    def rglob(self, str pattern) -> list[PurePath]:
        list[PurePath] out = []
        for p in fs.glob("**/" + pattern, self._s):
            out.append(_mk(os.path_join(self._s, p)))
        return out

    # Create this directory. `mode` default 511 (0o777). `parents` creates
    # missing parents; `exist_ok` tolerates an existing directory.
    def mkdir(self, int64 mode = 511, bool parents = False, bool exist_ok = False):
        if parents:
            fs.makedirs(self._s, mode, exist_ok)
            return
        if exist_ok:
            try:
                os.mkdir(self._s, mode)
            except FileExistsError:
                if not fs.is_dir(self._s):
                    raise
            return
        os.mkdir(self._s, mode)

    def rmdir(self):
        os.rmdir(self._s)

    # Remove this file. `missing_ok` swallows a not-found error (CPython).
    def unlink(self, bool missing_ok = False):
        try:
            os.remove(self._s)
        except FileNotFoundError:
            if not missing_ok:
                raise

    # Create this file (or bump its times). `mode` default 438 (0o666);
    # `exist_ok` False requires the file not to exist (CPython `touch`).
    def touch(self, int64 mode = 438, bool exist_ok = True):
        if exist_ok:
            try:
                os.utime(self._s)
                return
            except OSError:
                pass
        int64 flags = os.O_CREAT | os.O_WRONLY
        if not exist_ok:
            flags = flags | os.O_EXCL
        auto fd = os.open(self._s, flags, mode)
        os.close(fd)

    # Rename to `target`, returning the new path.
    def rename(self, str target) -> PurePath:
        fs.rename(self._s, target)
        return _mk(target)

    # Rename to `target`, replacing it if it exists; returns the new path.
    def replace(self, str target) -> PurePath:
        os.replace(self._s, target)
        return _mk(target)

    def chmod(self, int64 mode):
        os.chmod(self._s, mode)

    # Make this path a symlink to `target` (CPython `symlink_to`).
    def symlink_to(self, str target):
        os.symlink(target, self._s)

    # Make this path a hard link to `target` (CPython `hardlink_to`).
    def hardlink_to(self, str target):
        os.link(target, self._s)

    # The target of this symlink.
    def readlink(self) -> PurePath:
        return _mk(os.readlink(self._s))

    # #2433: text read through the shared io decode path — universal newlines by
    # default plus keyword-only encoding / errors / newline, forwarded to
    # fs.read_file. The newline sentinel stands for Python's newline=None.
    def read_text(self, *, str encoding = "utf-8", str errors = "strict", str newline = "__zap_newline_default__") -> str:
        return fs.read_file(self._s, encoding=encoding, errors=errors, newline=newline)

    def write_text(self, str data):
        fs.write_file(self._s, data)

    def read_bytes(self) -> bytes:
        return fs.read_bytes(self._s)

    def write_bytes(self, bytes data):
        fs.write_bytes(self._s, data)

    # The absolute form (joined against the cwd, lexical).
    def absolute(self) -> PurePath:
        return _mk(os.path_abspath(self._s))

    # The canonical absolute form with symlinks resolved (non-strict).
    def resolve(self) -> PurePath:
        return _mk(os.path_realpath(self._s, False))

    # Expand a leading `~` / `~user`.
    def expanduser(self) -> PurePath:
        return _mk(os.path_expanduser(self._s))

# Build a PurePath from a raw string: normalize once, then materialize the cheap
# scalar fields from the normalized form.
def _mk(str raw) -> PurePath:
    auto s = fs._purepath_norm(raw)
    auto nm = os.path_basename(s)
    auto st, sx = os.path_splitext(nm)
    auto dr, rt, tl = os.path_splitroot(s)
    return PurePath(
        _s=s,
        name=nm,
        stem=st,
        suffix=sx,
        root=rt,
        drive=dr,
        anchor=dr + rt,
    )

# The public constructor: `pathlib.Path("logs") / "app.tar.gz"`.
def Path(str s) -> PurePath:
    return _mk(s)

# The current working directory as a path.
def cwd() -> PurePath:
    return _mk(os.getcwd())

# The user's home directory as a path.
def home() -> PurePath:
    return _mk(os.path_expanduser("~"))
