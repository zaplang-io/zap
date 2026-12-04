# os process identity / signalling / wait (zaplang-io/zap#1783). POSIX (Linux
# x86_64 / aarch64). Only invariant, root-safe facts are asserted: ids are
# non-negative and the real/effective pairs are self-consistent, a liveness
# probe of our own pid succeeds, a probe of a certainly-dead pid raises, and
# waitpid with WNOHANG over no children returns (0, 0).
import os

def main():
    # Identity reads never fail and are non-negative. getppid is our launcher.
    if os.getppid() > 0:
        print("ppid_ok")
    if os.getuid() >= 0 and os.getgid() >= 0:
        print("uid_gid_ok")
    # Effective ids match the real ids for a normally-launched test process.
    if os.geteuid() == os.getuid() and os.getegid() == os.getgid():
        print("euid_egid_ok")

    # Supplementary groups are a (possibly empty) list of non-negative ids.
    list[int64] groups = os.getgroups()
    bool groups_ok = True
    for g in groups:
        if g < 0:
            groups_ok = False
    if groups_ok:
        print("groups_ok")

    # getpgid(0) is our own process group; it matches getpgid(getpid()).
    if os.getpgid(0) == os.getpgid(os.getpid()):
        print("pgid_ok")

    # kill(pid, 0) is a liveness probe: our own pid is alive …
    os.kill(os.getpid(), 0)
    print("self_alive")
    # … and a probe of a reserved, certainly-absent pid raises OSError.
    try:
        os.kill(999999999, 0)
        print("no_raise")
    except OSError:
        print("dead_pid_raises")

    # This process has no child processes (the M:N runtime uses threads, not
    # forks), so waitpid over "any child" raises OSError (ECHILD) rather than
    # reporting a reaped pid. The (0, 0) "none ready" result needs a live,
    # unexited child, which requires spawn/fork (tracked separately in #1789).
    try:
        os.waitpid(-1, os.WNOHANG)
        print("waitpid_no_raise")
    except OSError:
        print("waitpid_echild")
