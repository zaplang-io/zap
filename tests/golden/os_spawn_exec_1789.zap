# os system / posix_spawn / exec (zaplang-io/zap#1789). POSIX (Linux x86_64 /
# aarch64). Uses only /bin/sh (guaranteed by POSIX) and a path that cannot
# exist, so the result is environment-independent. The output of the launched
# commands is suppressed by the commands themselves (exit-only), keeping the
# golden stream deterministic.
import os

def main():
    # os.system runs a shell command and returns its raw wait status: 0 for a
    # successful command, non-zero otherwise (the exact encoding is the
    # platform's, so only the zero / non-zero split is asserted).
    if os.system(":") == 0:
        print("system_ok")
    if os.system("exit 3") != 0:
        print("system_nonzero_ok")

    # os.posix_spawn launches a program without forking and returns the child
    # pid; os.waitpid then reaps it. An empty env dict inherits the parent
    # environment (the Zap process convention).
    dict[str, str] env = {}
    int64 pid = os.posix_spawn("/bin/sh", ["sh", "-c", "exit 0"], env)
    if pid > 0:
        print("spawn_ok")
    auto rpid, rstatus = os.waitpid(pid, 0)
    if rpid == pid and rstatus == 0:
        print("waitpid_ok")

    # exec* replaces the process image on success; a nonexistent path can only
    # fail, and the failure raises OSError instead of replacing anything, so
    # execution continues here.
    try:
        os.execv("/nonexistent/zzz", ["zzz"])
        print("exec_no_raise")
    except OSError:
        print("execv_enoent")
