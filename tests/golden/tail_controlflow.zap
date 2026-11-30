# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): 19 cases,
# one compile+link+run cycle. Banner `== case: <stem> ==` localizes a diff.
# Strategy: bin-packed (no symbol rename).

import os
import fs
import io
import datetime

# === case: catchable_1566_array_caught ===
# Golden fixture (#1566, PR2): numeric array[T] N-D indexing and slicing bounds
# are catchable — an out-of-range index raises IndexError and a zero-step slice
# raises ValueError, both handled by a local `except` with `finally` running and
# execution continuing. One failing operation per `try`. The uncaught form is
# `catchable_1566_array_uncaught.zap`.
def c0_main() -> int64:
    auto a = array[int64]([1, 2, 3])
    # 1-D read out of range -> IndexError.
    int64 i = 9
    try:
        auto v = a[i]
    except IndexError as e:
        print("get")
    finally:
        print("fin")
    # 1-D write out of range -> IndexError.
    try:
        a[i] = 7
    except IndexError as e:
        print("set")
    # Full N-D integer index out of range -> IndexError (per-axis check).
    auto m = array[int64]([[1, 2], [3, 4]])
    int64 j = 2
    try:
        auto w = m[0, j]
    except IndexError as e:
        print("ndget")
    # Partial index (rank-reduced view) out of range -> IndexError.
    int64 r = 5
    try:
        auto row = m[r]
    except IndexError as e:
        print("partial")
    # Mixed slice + out-of-range integer axis -> IndexError.
    try:
        auto col = m[:, j]
    except IndexError as e:
        print("mixed")
    # Zero-step slice -> ValueError.
    int64 st = 0
    try:
        auto s = a[::st]
    except ValueError as e:
        print("slice")
    print("continued")
    return 0

# === case: catchable_1566_caught ===
# Golden fixture (#1566): recoverable input/state faults raised inside `try`
# are caught by a matching `except` with the right exception type, the `finally`
# runs, and execution continues past the handler — they no longer abort or
# `exit(1)` the process. One failing operation per `try` (the inventory's rule),
# covering the scalar / string / bytes / sequence / stdlib surfaces of the
# first-cut fix. The uncaught counterpart is `catchable_1566_uncaught.zap`.
def c1_main() -> int64:
    # str.index: absent substring -> ValueError (SPEC §9.2).
    try:
        auto i = "x".index("y")
        print(i)
    except ValueError as e:
        print("str.index")
    finally:
        print("fin")
    # bytes indexing out of range -> IndexError.
    bytes b = b"x"
    int64 bi = 5
    try:
        auto v = b[bi]
    except IndexError as e:
        print("bytes.index")
    # chr() of an invalid Unicode scalar -> ValueError.
    int64 n = -1
    try:
        auto c = chr(n)
    except ValueError as e:
        print("chr")
    # list slice with a zero step -> ValueError.
    list[int64] xs = [1, 2, 3]
    int64 st = 0
    try:
        auto sl = xs[::st]
    except ValueError as e:
        print("list.slice")
    # pop from an empty deque -> IndexError.
    auto d = deque[int64]()
    try:
        auto dv = d.pop()
    except IndexError as e:
        print("deque.pop")
    # pop from an empty heap -> IndexError.
    auto h = heap[int64]()
    try:
        auto hv = h.pop()
    except IndexError as e:
        print("heap.pop")
    # random.randint with reversed bounds -> ValueError.
    try:
        auto r = random.randint(2, 1)
    except ValueError as e:
        print("randint")
    print("continued")
    return 0

# === case: chained_assignment ===
# Golden fixture: chained assignment `a = b = c = v` (#594). The right-hand side
# is evaluated EXACTLY ONCE and assigned to every target, left to right (Python
# semantics). Targets may be names, list/dict subscripts, or struct fields — the
# one evaluated value flows into each. `next_val()` prints once, proving the RHS
# is not re-evaluated per target.
struct Point:
    int64 x
    int64 y

def next_val() -> int64:
    print("called once")
    return 7

def c2_main():
    int64 a = 0
    int64 b = 0
    int64 c = 0
    a = b = c = next_val()
    print(a)
    print(b)
    print(c)

    list[int64] xs = [1, 2, 3]
    xs[0] = xs[2] = 42
    print(xs[0])
    print(xs[1])
    print(xs[2])

    dict[str, int64] d = {"p": 0, "q": 0}
    d["p"] = d["q"] = 5
    print(d["p"])
    print(d["q"])

    Point pt = Point(x=0, y=0)
    pt.x = pt.y = 9
    print(pt.x)
    print(pt.y)

# === case: chained_comparison ===
# Golden fixture: Python-style chained comparison (I#386). A run of two
# or more comparisons at the same level — `a op1 b op2 c ...` — means
# `(a op1 b) and (b op2 c) and ...`: each operand is evaluated exactly once, left
# to right, and evaluation stops at the first link that is False. This is NOT the
# left-associative `(a op1 b) op2 c` (which would compare a bool against `c`).

# A middle operand with an observable effect: it prints a marker when evaluated
# and returns its value. Used to prove every interior operand runs exactly once
# and that a later operand is skipped once a link fails.
def mark(int64 tag, int64 v) -> int64:
    print("eval " + str(tag))
    return v

def c3_main():
    # --- three-way chains, true and false ---
    print(str(1 < 2 < 3))  # True
    print(str(1 < 3 < 2))  # False: 3 < 2 is False
    print(str(3 > 2 > 1))  # True: left-assoc would wrongly compare a bool to 1
    print(str(2 < 1 < 3))  # False: 2 < 1 is False

    # --- longer chains (four operands) ---
    print(str(1 < 2 < 3 < 4))  # True
    print(str(1 < 2 < 3 < 0))  # False: 3 < 0 is False

    # --- mixed operators ---
    print(str(1 <= 1 < 2))  # True
    print(str(5 >= 5 > 2 == 2))  # True
    print(str(1 == 1 != 2))  # True
    print(str(1 < 2 > 5))  # False: 2 > 5 is False

    # --- a single comparison is unchanged ---
    print(str(1 < 2))  # True

    # --- a side-effecting middle operand is evaluated exactly once ---
    print(str(1 < mark(0, 5) < 10))  # eval 0, then True
    print(str(1 < mark(3, 5) < 2))  # eval 3, then False (5 < 2 is False)

    # --- short-circuit: the first link is False, so the last operand never runs ---
    print(str(5 < 1 < mark(2, 9)))  # False, no "eval 2"

    # --- every operand runs once, left to right, when all links are reached ---
    print(str(mark(4, 1) < mark(5, 2) < mark(6, 3)))  # eval 4, 5, 6, then True

    # --- short-circuit on the last link: the final operand is skipped ---
    print(str(mark(7, 1) < mark(8, 0) < mark(9, 5)))  # eval 7, 8, then False

    print("done")

# === case: del_element ===
# Golden fixture: `del` element removal (#595). `del xs[i]` removes a list
# element (negatives count from the end) and `del d[k]` removes a dict entry by
# key, reusing the collection's own storage ops. Behavior matches element
# access: an out-of-range list index raises the same catchable IndexError as a
# read `xs[i]`, and a missing dict key is a no-op (as the non-raising read is).
def c4_main():
    list[int64] xs = [10, 20, 30, 40]
    del xs[1]
    print(len(xs))
    print(xs[0])
    print(xs[1])
    print(xs[2])
    del xs[-1]
    print(len(xs))
    print(xs[1])

    dict[str, int64] d = {"a": 1, "b": 2, "c": 3}
    del d["b"]
    print(len(d))
    print(d.get("a", -1))
    print(d.get("b", -1))
    print(d.get("c", -1))

    # Removing a missing key is a no-op (matches the non-raising dict read).
    del d["zzz"]
    print(len(d))

    # An out-of-range list `del` raises the same IndexError as a read and is
    # catchable (#383, D-0007).
    try:
        del xs[9]
    except Exception as e:
        print(e)
    print("done")

# === case: eoferror ===
# Golden fixture: the EOFError builtin and its place in the hierarchy (ticket
# #1036, D-0215). EOFError is catchable by name, by `except Exception` (it is a
# subclass of Exception, like CPython), and is NOT caught by an unrelated
# `except ValueError`. input()'s end-of-input raise is covered separately by a
# driver test (it needs a piped stdin the golden harness does not provide).
def c5_main():
    try:
        raise EOFError("boom")
    except EOFError:
        print("by-name")

    try:
        raise EOFError("boom")
    except Exception:
        print("by-exception")

    try:
        raise EOFError("boom")
    except ValueError:
        print("wrong")
    except EOFError:
        print("not-valueerror")

# === case: for_line_in_file ===
# Golden fixture: `for line in file` over the prelude LineReader (#1031, D-0223).
# A buffered reader participates in the D-0048 iterator protocol via io.lines /
# fs.open_reader, so the Python-natural `for line in open(path)` works. Each
# yielded line KEEPS its trailing '\n' (we strip it for printing); a blank line
# is preserved (reads as "\n"), and only true EOF ends the loop. Exercises:
# multi-line incl. a final unterminated line, a preserved blank line, both entry
# points, early break, an empty file (zero iterations), and nested iteration
# with independent readers. Deterministic — no temp path is printed. Cleans up.


def c6_main():
    auto d = fs.mkdtemp()
    auto path = os.path_join(d, "data.txt")
    # Three lines: a blank middle line, and a final line with NO trailing newline.
    fs.write_file(path, "alpha\n\ngamma")

    # 1) for line in fs.open_reader(path): lines keep '\n'; strip for printing.
    auto n = 0
    for line in fs.open_reader(path):
        n = n + 1
        print(line.removesuffix("\n"))
    print(n)  # 3 — the blank middle line is preserved, not read as EOF

    # 2) for line in io.lines(io.reader(fd)): the io-level entry over the same file.
    auto fd = io.open(path, "r")
    for line in io.lines(io.reader(fd)):
        print(line.removesuffix("\n"))
    io.close_fd(fd)

    # 3) early break: stop after the first line.
    for line in fs.open_reader(path):
        print("first=" + line.removesuffix("\n"))
        break

    # 4) empty file yields zero iterations.
    auto empty = os.path_join(d, "empty.txt")
    fs.write_file(empty, "")
    auto m = 0
    for line in fs.open_reader(empty):
        m = m + 1
    print(m)  # 0

    # 5) nested iteration with independent readers: 3 outer lines x 2 inner = 6.
    auto pair = os.path_join(d, "pair.txt")
    fs.write_file(pair, "x\ny")
    auto prod = 0
    for line in fs.open_reader(path):
        for inner in fs.open_reader(pair):
            prod = prod + 1
    print(prod)  # 6

    fs.rmtree(d)

# === case: loop_alloca_hoist ===
# Ticket #91: a local declared inside a long-running loop must not re-`alloca`
# a fresh stack slot on every iteration. Before the fix each loop-body `alloca`
# was emitted in place (a *dynamic* alloca, outside the entry block), so the
# stack pointer advanced once per iteration and never unwound until the call
# returned — millions of iterations overflowed the stack and crashed.
#
# With fixed-size allocas hoisted to the function entry block, the slots for
# `x` and `y` are reserved once per call and reused across iterations, so this
# loop runs to completion. The per-iteration *values* are unchanged (each slot
# is re-`store`d every iteration), so the running total is exact.
#
# GC-independent: reproduces identically under Boehm and the precise Immix GC.
def c7_main():
    auto total = 0
    for i in range(0, 3000000):
        auto x = i
        auto y = x + 1
        total = total + (y - x)
    print(total)

# === case: match_scalar_specialization ===
# Golden fixture for zaplang-io/zap#1326: an impossible nominal-struct match arm
# in a scalar specialization must be elided — no invalid struct field reads, no
# LLVM codegen panic — while the genuine struct specialization keeps the arm and
# its `as` binding. Regression surfaced after #1310 unblocked native inference.

# Destructure a Date through an `as` binding, then feed the binding to a
# field-reading builtin (datetime.combine). With T = Date the arm runs and binds
# `day`; with any scalar T the `Date()` arm is statically impossible, so it is
# dropped and the fallback raises instead of emitting a FieldGet on a scalar.
def promote[T](T value) -> DateTime:
    match value:
        case Date() as day:
            return datetime.combine(day, datetime.time(0, 0, 0))
        case _:
            raise TypeError("expected Date")

# A scalar specialization must compile and route straight to the fallback; the
# generic wrapper proves the dead arm lowered cleanly across several scalar
# kinds (int64/float64/str), catching the TypeError the fallback raises.
def reject[T](T value) -> str:
    try:
        auto promoted = promote(value)
        return datetime.format(promoted)
    except TypeError:
        return "rejected"

def c8_main():
    # Supported specialization: the Date arm matches and binds `day`.
    auto d = datetime.date(2026, 11, 23)
    auto dt = promote(d)
    print(dt.year)  # 2026
    print(dt.month)  # 11
    print(dt.day)  # 23
    print(dt.hour)  # 0

    # Scalar specializations: the impossible Date arm is elided, fallback raises.
    print(reject(1))  # rejected
    print(reject(3.5))  # rejected
    print(reject("x"))  # rejected

# === case: pass_noop ===
# Golden fixture: `pass` as a general no-op statement (#591). `pass` is accepted
# in every statement context and as the empty struct/enum body spelling, and
# lowers to nothing (no IR). This program runs each context and prints a running
# total so the no-ops are observably inert.
struct Empty:
    pass


enum Nothing:
    pass


def classify(int64 n) -> int64:
    if n > 0:
        pass
    else:
        pass
    return n

def c9_main():
    int64 total = 0
    for i in range(3):
        pass
    total = total + 1
    int64 k = 0
    while k < 2:
        pass
        k = k + 1
    total = total + 1
    try:
        pass
    finally:
        pass
    total = total + 1
    scope:
        pass
    total = total + 1
    print(total)
    print(classify(5))

# === case: regexerror_catchable ===
# Golden fixture (#1582, decisions/lang/1582-regex-error.md): a *runtime* regex
# failure — an invalid pattern that PCRE2 cannot compile, and a bad substitution
# pattern — now raises a dedicated `RegexError` (replacing #1566's provisional
# bare `ValueError`). Because `RegexError` ⊂ `ValueError` ⊂ `Exception`, the same
# fault is caught by `except RegexError`, by `except ValueError` (no migration
# needed for existing handlers), and by `except Exception`. The substitution
# path (`s///`) fails through the same `zap_regex_fail` and is equally catchable.
def c10_main():
    str s = "x"

    # The dedicated type catches the match-compile failure ...
    try:
        auto m = s =~ m/(/
        print("WRONG:no-raise")
    except RegexError:
        print("caught regex")

    # ... and the pre-existing base `except ValueError` still catches it, so no
    # handler written against #1566's provisional type has to change.
    try:
        auto n = s =~ m/(/
        print("WRONG:no-raise")
    except ValueError:
        print("caught value")

    # ... and `except Exception` catches it too.
    try:
        auto p = s =~ m/(/
        print("WRONG:no-raise")
    except Exception:
        print("caught exception")

    # A substitution with a bad pattern raises `RegexError` through the same
    # failure path.
    try:
        auto q = s =~ s/(/x/
        print("WRONG:no-raise")
    except RegexError:
        print("caught subst")

# === case: regexerror_hierarchy ===
# Golden fixture (#1582, decisions/lang/1582-regex-error.md): the user-visible
# exception hierarchy for the dedicated regex error type, pinned with user
# `raise`s so it holds independently of any PCRE2 behaviour:
# RegexError ⊂ ValueError ⊂ Exception, and the distinctions hold in both
# directions (a parent ValueError is NOT caught by a child RegexError clause,
# and neither is caught by an unrelated clause). `except E as e` binds the
# message string.
def c11_main():
    # RegexError is caught by name ...
    try:
        raise RegexError("bad-pattern")
    except RegexError as e:
        print(e)  # bad-pattern

    # ... by its parent ValueError (so existing handlers keep working) ...
    try:
        raise RegexError("as-valueerror")
    except ValueError as e:
        print(e)  # as-valueerror

    # ... and by Exception.
    try:
        raise RegexError("as-exception")
    except Exception as e:
        print(e)  # as-exception

    # A plain ValueError is NOT caught by the child `except RegexError`; it
    # propagates to the enclosing `except ValueError`.
    try:
        try:
            raise ValueError("plain-valueerror")
        except RegexError:
            print("WRONG:regexerror-caught-valueerror")
    except ValueError as e:
        print(e)  # plain-valueerror

    # Neither type is caught by an unrelated clause; the RegexError clause that
    # follows it wins.
    try:
        raise RegexError("not-typeerror")
    except TypeError:
        print("WRONG:typeerror-caught")
    except RegexError as e:
        print(e)  # not-typeerror

# === case: reraise_binding ===
# Golden fixture: `except E as e:` binds the caught exception, and a following
# bare `raise` (#657) re-raises that same exception object — the binding and the
# re-raise observe one and the same exception (type + message preserved). The
# inner handler binds and prints it, then bare-re-raises; the outer handler,
# matching the original `KeyError`, prints it again. Identical messages from
# both handlers show it is the same object flowing through.
def c12_main() -> int64:
    try:
        try:
            raise KeyError("missing")
        except Exception as e:
            print("inner caught:")
            print(e)
            raise
    except KeyError as e2:
        print("outer re-caught KeyError:")
        print(e2)
    return 0

# === case: reraise_finally ===
# Golden fixture: a bare `raise` (#657) inside an `except` handler still runs
# the enclosing `try`'s `finally` on the way out, then the re-raised exception
# propagates to the outer handler. Ordering: the handler prints, the bare
# `raise` re-throws the active exception, `finally` runs during the unwind, and
# the outer `except` finally recovers it (message preserved).
def c13_main() -> int64:
    try:
        try:
            raise RuntimeError("fail")
        except Exception:
            print("handling")
            raise
        finally:
            print("finally ran")
    except Exception as e:
        print("recovered:")
        print(e)
    return 0

# === case: reraise_type_preserved ===
# Golden fixture: a bare `raise` (re-raise, #657, D-0116) inside an `except`
# handler re-raises the *same* in-flight exception, preserving its TYPE. The
# inner handler catches with the base `Exception` and bare-re-raises; the outer
# handler catches specifically `ValueError`. It only matches if the re-raised
# exception is still a `ValueError` (a base `Exception` would not be caught by
# `except ValueError` and would escape uncaught) — so this proves the type
# (and message) survive the re-raise.
def c14_main() -> int64:
    try:
        try:
            raise ValueError("boom")
        except Exception:
            print("inner caught, re-raising")
            raise
    except ValueError as e:
        print("outer caught ValueError:")
        print(e)
    return 0

# === case: short_circuit ===
# Golden fixture: boolean `and` / `or` short-circuit left-to-right, Python-style
# (I#334). The right operand is evaluated only when the left does not already
# decide the result, so the universal guard idiom `bound-check and index` never
# faults, and a side-effecting right operand does not fire when skipped. The
# result is a strict `bool` (D-0022): the surviving operand's truthiness.

# A right operand with an observable effect: it prints a marker when evaluated.
# If short-circuiting works, these markers never appear in the output.
def boom() -> bool:
    print("BOOM")  # must NOT print when short-circuited
    return True

def c15_main():
    list[int64] xs = [1, 2, 3]

    # --- `and` guard: left is False, so `xs[i]` (out of range) is NOT evaluated.
    auto i = 3
    if i < len(xs) and xs[i] == 9:
        print("and-taken")
    else:
        print("and-not-taken")  # expected

    # --- `or` guard: left is True, so `xs[i]` (out of range) is NOT evaluated.
    if i >= len(xs) or xs[i] == 9:
        print("or-taken")  # expected
    else:
        print("or-not-taken")

    # --- `and` short-circuit must skip a side-effecting right operand.
    if False and boom():
        print("unreachable-and")
    else:
        print("and-skipped")  # expected, no BOOM

    # --- `or` short-circuit must skip a side-effecting right operand.
    if True or boom():
        print("or-short")  # expected, no BOOM
    else:
        print("unreachable-or")

    # --- chained `and`: stops at the first falsy operand.
    auto j = 5
    if j > 0 and j < len(xs) and xs[j] == 1:
        print("chain-and-taken")
    else:
        print("chain-and-not-taken")  # expected (j < len(xs) is False)

    # --- chained `or`: stops at the first truthy operand.
    if j < 0 or j >= len(xs) or xs[j] == 1:
        print("chain-or-taken")  # expected (j >= len(xs) is True)
    else:
        print("chain-or-not-taken")

    # --- mixed `a and b or c` parses as `(a and b) or c`.
    # (False and boom()) is False, then `or True` is True; boom() stays skipped.
    if False and boom() or True:
        print("mixed-taken")  # expected, no BOOM
    else:
        print("mixed-not-taken")

    # --- value semantics: `and`/`or` yield a strict bool (D-0022).
    bool a = True and True
    bool b = True and False
    bool c = False or True
    bool d = False or False
    print(str(a))  # True
    print(str(b))  # False
    print(str(c))  # True
    print(str(d))  # False

    print("survived")

# === case: stop_iter ===
# Golden fixture: the Python/StopIteration iterator form (iteration protocol,
# D-0048). `CountIter.__next__` returns the element directly and raises
# StopIteration at exhaustion; the `for` loop catches it once. Sum 0..3 = 6.
struct Count:
    int64 n
    def __iter__(self) -> CountIter:
        return CountIter(cur=0, n=self.n)

struct CountIter:
    int64 cur
    int64 n
    def __iter__(self) -> CountIter:
        return self
    def __next__(self) -> int64:
        if self.cur >= self.n:
            raise StopIteration
        auto v = self.cur
        self.cur = self.cur + 1
        return v

def c16_main():
    auto total = 0
    for x in Count(n=4):
        total = total + x
    print(total)

# === case: try_finally_early_exit ===
# Golden (I#185, guardrail for D-0069): bare `try ... finally` must run `finally`
# on EARLY exits — `return`, `break`, and `continue` — not only on normal/unwind
# paths. I#22 deferred this; I#185's cleanup stack closes the gap so `finally` is
# Python-faithful (always runs). Three independent checks below.
def on_return() -> int64:
    try:
        print("r-body")
        return 1
    finally:
        print("r-finally")
    return 0

def on_break():
    for i in range(0, 3):
        try:
            print("b-body")
            break
        finally:
            print("b-finally")

def on_continue():
    for i in range(0, 2):
        try:
            print("c-body")
            continue
        finally:
            print("c-finally")

def c17_main() -> int64:
    print(on_return())
    on_break()
    on_continue()
    return 0

# === case: walrus ===
# Golden fixture: the walrus assignment-expression `(name := expr)` (#600, epic
# #614 D8). It binds `name` by inference in the lexically enclosing scope and
# evaluates to the operand's value. This exercises all three positions — a
# `while` condition, an `if` condition, and a comprehension `if` filter — and
# shows that each binding outlives its construct and that the operand runs
# exactly once per evaluation (the four "eval" lines count the `while`
# condition's evaluations: three that iterate plus the one that stops it).
def announce(int64 k) -> int64:
    print("eval")
    return k


def c18_main():
    # `while` condition: `m` is bound once per iteration and is visible after.
    int64 k = 0
    while (m := announce(k)) < 3:
        k = k + 1
    print(m)

    # `if` condition: `n` is usable in the branch body and after the `if`.
    list[int64] xs = [10, 20, 30]
    if (n := len(xs)) >= 3:
        print(n)
    print(n + 1)

    # Comprehension `if` filter: `y` is bound per element and, as in Python,
    # leaks to the enclosing scope — so its last value is visible afterwards.
    list[int64] evens = [y for v in xs if (y := v // 10) % 2 == 0]
    print(len(evens))
    print(y)

def main():
    print("== case: catchable_1566_array_caught ==")
    c0_main()
    print("== case: catchable_1566_caught ==")
    c1_main()
    print("== case: chained_assignment ==")
    c2_main()
    print("== case: chained_comparison ==")
    c3_main()
    print("== case: del_element ==")
    c4_main()
    print("== case: eoferror ==")
    c5_main()
    print("== case: for_line_in_file ==")
    c6_main()
    print("== case: loop_alloca_hoist ==")
    c7_main()
    print("== case: match_scalar_specialization ==")
    c8_main()
    print("== case: pass_noop ==")
    c9_main()
    print("== case: regexerror_catchable ==")
    c10_main()
    print("== case: regexerror_hierarchy ==")
    c11_main()
    print("== case: reraise_binding ==")
    c12_main()
    print("== case: reraise_finally ==")
    c13_main()
    print("== case: reraise_type_preserved ==")
    c14_main()
    print("== case: short_circuit ==")
    c15_main()
    print("== case: stop_iter ==")
    c16_main()
    print("== case: try_finally_early_exit ==")
    c17_main()
    print("== case: walrus ==")
    c18_main()
