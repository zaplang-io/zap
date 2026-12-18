# Golden fixture: `close` is an ordinary name (#2525). A type declares and
# calls `close()`, `close` works as a field, parameter and keyword label, the
# built-in channel `close(ch)` still closes a channel, and the stdlib objects
# that spelled it `close_()` accept both spellings.
import io


struct Resource:
    str name
    bool close = False

    def close(self) -> str:
        return "closed " + self.name


def shut(bool close) -> str:
    if close:
        return "shut"
    return "open"


def main():
    auto r = Resource(name="r1")
    print(r.close())  # closed r1
    print(r.close)  # False
    auto r2 = Resource(name="r2", close=True)
    print(r2.close)  # True
    print(shut(close=True))  # shut

    channel[int64] ch = channel[int64](3)
    ch <- 1
    ch <- 2
    close(ch)
    auto total = 0
    for j in range(2):
        total = total + <-ch
    print(total)  # 3

    auto s = io.StringIO()
    s.write("x")
    s.close()
    print(s.closed())  # True
    auto b = io.BytesIO()
    b.close_()
    print(b.closed())  # True
