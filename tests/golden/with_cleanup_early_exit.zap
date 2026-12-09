# An exception from an early-exit cleanup runs the enclosing cleanups and
# reaches the enclosing handler. Each cleanup prints once.
struct CleanupProbe:
    str label
    bool fail
    def __enter__(self) -> CleanupProbe:
        return self
    def __exit__(self):
        print(self.label)
        if self.fail:
            raise ValueError("from inner manager")

def return_through_manager() -> int64:
    with CleanupProbe("outer manager", False):
        try:
            with CleanupProbe("inner manager", True):
                return 1
        except ValueError as e:
            print(e)
            return 2
    return 3

def continue_through_finally():
    for i in range(2):
        with CleanupProbe("outer loop manager", False):
            try:
                continue
            finally:
                print("inner finally")
                raise ValueError("from finally")

def return_through_scope():
    with CleanupProbe("outer scope manager", False):
        scope:
            try:
                return
            finally:
                print("scope finally")
                raise ValueError("from scope")

def main():
    print(return_through_manager())
    try:
        continue_through_finally()
    except ValueError as e:
        print(e)
    try:
        return_through_scope()
    except ValueError as e:
        print(e)
