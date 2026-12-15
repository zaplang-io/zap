# #2070: exceptions are first-class values. A caught exception can be stored,
# passed, kept in a collection, sent to another coroutine and raised again
# later, and it is caught by the same `except` clauses as the original, with
# its message, `@exception` fields and cause intact. Exercised across
# `gc.collect()` so the stored objects must stay reachable on both collectors.
import gc

@exception
struct AppError:
    str message
    int64 code

    def describe(self) -> str:
        return f"{self.message}#{self.code}"

@exception(AppError)
struct DbError:
    str message
    int64 code
    str table

def fetch() -> int64:
    raise ValueError("bad")

def fail_db():
    raise DbError("db down", 503, "users")

def capture(fn() f) -> Optional[Exception]:
    try:
        f()
    except Exception as e:
        return Optional.Some(e)
    return Optional.None

def kind(Exception e) -> str:
    if isinstance(e, DbError):
        return "DbError"
    if isinstance(e, AppError):
        return "AppError"
    if isinstance(e, KeyError):
        return "KeyError"
    if isinstance(e, LookupError):
        return "LookupError"
    if isinstance(e, ValueError):
        return "ValueError"
    return "Exception"

def worker(channel[Exception] out):
    try:
        fail_db()
    except AppError as e:
        out <- e

def main():
    # == the issue's example: store, then raise again with its type ==
    Optional[Exception] saved = Optional.None
    try:
        fetch()
    except Exception as e:
        saved = Optional.Some(e)
    gc.collect()
    try:
        raise saved.unwrap()
    except ValueError as v:
        print("ValueError", v)
    except Exception:
        print("Exception")

    # == exception values as variables, lists, fields ==
    Exception err = ValueError("v1")
    list[Exception] errs = [err, KeyError("k1"), AppError("app", 7)]
    errs.append(DbError("d", 1, "t"))
    gc.collect()
    for x in errs:
        print(kind(x), x)
    print(repr(ValueError("v2")))
    print(len(errs))

    # == @exception fields and methods survive storage and re-raise ==
    AppError a = AppError("boom", 42)
    print(a.code, a.message, a.describe())
    a.code = 43
    try:
        raise a
    except AppError as caught:
        print(caught.code, caught.describe())
        print(caught is a)

    # == family: a stored DbError re-raised is caught as AppError ==
    auto got = capture(fail_db)
    gc.collect()
    try:
        raise got.unwrap()
    except AppError as fam:
        print("family", fam.code, kind(fam))

    # == across coroutines ==
    channel[Exception] ch = channel[Exception](1)
    spawn worker(ch)
    Exception remote = <-ch
    gc.collect()
    try:
        raise remote
    except DbError as d:
        print("remote", d.table, d.code)

    # == raise e keeps the type (the SPEC retry shape) ==
    try:
        try:
            raise RuntimeError("inner")
        except Exception as e:
            raise e
    except RuntimeError as r:
        print("kept RuntimeError", r)

    # == cause is kept ==
    try:
        try:
            raise KeyError("first")
        except KeyError as k:
            raise ValueError("second") from k
    except ValueError as v2:
        Exception keep = v2
        gc.collect()
        print(keep, "<-", keep.cause)

    # == compatibility: a caught exception still reads as its message ==
    try:
        fetch()
    except Exception as e:
        str s = e
        print(s.upper(), "ba" in e, e.startswith("b"), len(e), e == "bad")
        print("msg: " + e)
        print(f"f-string {e}")
        print(str(e))
    print(capture(lambda: print("no failure")).is_none())
