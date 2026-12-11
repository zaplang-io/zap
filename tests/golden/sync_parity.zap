import sync

def fail_once():
    raise ValueError("initializer failed")

def init_once(Atomic[int64] count):
    count.add(1)

def check_waitgroup_and_once():
    auto wg = sync.waitgroup()
    try:
        sync.done(wg)
        raise RuntimeError("accepted underflow")
    except ValueError:
        pass
    sync.wait(wg)
    sync.add(wg, 1)
    try:
        sync.add(wg, -2)
        raise RuntimeError("accepted underflow with work pending")
    except ValueError:
        pass
    sync.done(wg)
    sync.wait(wg)

    sync.add(wg, 9223372036854775807)
    try:
        sync.add(wg, 1)
        raise RuntimeError("accepted overflow")
    except OverflowError:
        pass
    sync.add(wg, -9223372036854775807)
    sync.wait(wg)

    auto once = sync.once()
    try:
        sync.once_end(once)
        raise ValueError("accepted completion without ownership")
    except RuntimeError:
        pass
    try:
        sync.once_do(once, fail_once)
        raise RuntimeError("lost initializer failure")
    except ValueError:
        pass
    auto count = Atomic[int64](0)
    sync.once_do(once, lambda: init_once(count))
    sync.once_do(once, fail_once)
    if count.load() != 1:
        raise RuntimeError("initializer did not succeed exactly once")

    auto recursive = sync.once()
    if not sync.once_begin(recursive):
        raise ValueError("fresh Once was already done")
    try:
        sync.once_begin(recursive)
        raise ValueError("allowed a recursive initializer")
    except RuntimeError:
        pass
    sync.once_abort(recursive)
    if not sync.once_begin(recursive):
        raise ValueError("abort did not allow retry")
    sync.once_end(recursive)
    if sync.once_begin(recursive):
        raise ValueError("completed Once allowed another initializer")
    print("WaitGroup and Once")

def main():
    check_waitgroup_and_once()
