# Golden fixture: process.check_run + timeout + spawn-failure negatives (#976,
# D-0237). check_run raises RuntimeError on a non-zero exit; a timeout SIGKILLs
# the child and raises TimeoutError; a missing binary raises on spawn.
# (#2048 negative/zero timeouts and #2052 CompletedProcess live in
# process_run_2058.zap.)
def main():
    # check_run on a zero exit returns the CompletedProcess like run.
    auto r0 = process.check_run(["/bin/true"])
    print(r0.returncode)  # 0

    # check_run on a non-zero exit (/bin/false -> 1) raises RuntimeError.
    try:
        auto r1 = process.check_run(["/bin/false"])
        print("no-raise")
    except RuntimeError:
        print("check-raised")

    # timeout kills a long sleeper and raises TimeoutError.
    try:
        auto r2 = process.run(["/bin/sleep", "5"], timeout=0.2)
        print("no-timeout")
    except TimeoutError:
        print("timed-out")

    # a missing binary raises on spawn (catchable).
    try:
        auto r3 = process.run(["/nonexistent/zap-not-a-binary"])
        print("no-spawn-error")
    except Exception:
        print("spawn-failed")
