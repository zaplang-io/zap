# fs.which + fs.disk_usage (zaplang-io/zap#2034). POSIX (Linux x86_64/aarch64):
# which's executable-bit test uses os.chmod, so this runs on the full LLVM legs,
# not Windows (which has no exec bit). Same-class cases merged into one
# compile+link+run cycle (#2206), each behind a `== case: <stem> ==` banner,
# sorted by stem, with per-case c<idx>_ symbol prefixes. Only deterministic
# bools / derived facts are printed (never the random temp names or absolute disk
# figures); every case cleans up with rmtree.
import fs
import os

# === case: disk_usage_fields ===
# total / used / free are non-negative and consistent (total >= used).
def c0_main():
    auto u = fs.disk_usage(".")
    print(u.total > 0)  # True
    print(u.free > 0)  # True
    print(u.total >= u.used)  # True
    print(u.used >= 0)  # True

# === case: which_direct_path ===
# A command containing a separator is tested directly, with no PATH search.
def c1_main():
    str d = fs.mkdtemp()
    str tool = d + "/tool"
    fs.write_file(tool, "#!/bin/sh\n")
    os.chmod(tool, 493)  # 0o755
    auto w = fs.which(tool)
    print(w is not None)  # True
    print(w.unwrap() == tool)  # True
    fs.rmtree(d)

# === case: which_found_on_path ===
# An executable on the given PATH is located; the result joins dir and cmd.
def c2_main():
    str d = fs.mkdtemp()
    str prog = d + "/mytool"
    fs.write_file(prog, "#!/bin/sh\n")
    os.chmod(prog, 493)  # 0o755
    auto w = fs.which("mytool", path=d)
    print(w is not None)  # True
    print(os.path_basename(w.unwrap()))  # mytool
    fs.rmtree(d)

# === case: which_not_executable ===
# A non-executable file on PATH is skipped (returns None).
def c3_main():
    str d = fs.mkdtemp()
    fs.write_file(d + "/plain", "x")  # 0o666 & ~umask: no exec bit
    auto w = fs.which("plain", path=d)
    print(w is not None)  # False
    fs.rmtree(d)

# === case: which_not_found ===
# A command absent from the given PATH returns None.
def c4_main():
    str d = fs.mkdtemp()
    auto w = fs.which("no-such-zap-cmd-zzz2034", path=d)
    print(w is not None)  # False
    fs.rmtree(d)

def main():
    print("== case: disk_usage_fields ==")
    c0_main()
    print("== case: which_direct_path ==")
    c1_main()
    print("== case: which_found_on_path ==")
    c2_main()
    print("== case: which_not_executable ==")
    c3_main()
    print("== case: which_not_found ==")
    c4_main()
