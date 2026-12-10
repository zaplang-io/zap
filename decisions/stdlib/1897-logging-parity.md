---
title: Typed logging, named loggers, and record handlers
status: Accepted
issue: 1897
date: 2026-12-10
domain: stdlib
supersedes: D-0056 (logging)
superseded-by:
---

# Logging parity (#1897)

`logging` is a bundled module. Its functions and object methods use the
ordinary positional and keyword call grammar.

## Levels and emitters

`DEBUG`, `INFO`, `WARNING`, `ERROR`, and `CRITICAL` are the integer levels
10 through 50 in steps of 10. `NOTSET` is 0. `WARN` and `FATAL` are aliases,
as are the emitters `warn` and `fatal`. `log(level, msg)` takes an integer.
`setLevel(level)` accepts an integer or a registered name and raises
`ValueError` for an unknown name. The module also exposes `set_level`,
`get_level`, `getEffectiveLevel`, and both spellings of `isEnabledFor`.
`disable(level=CRITICAL)` suppresses records through the given level across
all loggers. Records at or below zero are suppressed.

`getLevelName(level)` looks up an integer level, with `Level N` as the
fallback. `addLevelName(level, levelName)` adds a name and selects its display
spelling. `getLevelNamesMapping()` returns an independent `dict[str, int]`.

Emitters take a `str` message. Convert other values with `str(value)`.
A call can pass explicit positional substitutions or one dictionary with
string keys and homogeneous string, integer, float, or bool values. It can
also pass `exc_info=True` and a similarly typed `extra=` mapping. The `msg`,
`exc_info=`, and `extra=` arguments evaluate eagerly. The positional
substitution operands, in contrast, are evaluated only after the level check
passes and in source order: when the record is filtered out they are not
evaluated at all, so their side effects do not run. This differs from CPython,
where the call arguments always evaluate and only the `msg % args` formatting
is deferred. Supported conversions are `%s`, decimal
`%d`/`%i`, real `%f`/`%e`/`%g` and uppercase variants, and `%%`. Width,
alignment, and precision use the same percent parser for messages and record
formats. A mismatch reports one diagnostic to stderr and skips the affected
output. A message with no substitutions is written verbatim.

`exception(msg, ...)` logs at ERROR and defaults `exc_info` to true.
Within an `except` arm, the exception type and message follow the formatted
record. Zap's active exception here follows its lexical catch model. Stack
traces, `stacklevel`, `stack_info`, and explicit argument spreads are outside
this interface.

## Logger hierarchy

`getLogger(name="")` caches objects by name. `logging.root` and
`getLogger()` access the root. Use an explicit dotted component name from
each Zap module. A module can bind the logger once with a declaration such
as `const auto LOG = logging.getLogger("app.worker")`. Zap has no implicit
`__name__`. `getChild(suffix)`, `getChildren()`, `getName()`, and
`getParent()` inspect the hierarchy. The root is its own parent for lookup.

Named loggers at `NOTSET` inherit the nearest configured ancestor's level.
`setDisabled` affects the originating logger. `setPropagate(False)` ends
handler traversal after that logger. Ancestor logger levels and filters do
not recheck an already accepted record. `getDisabled` and `getPropagate`
read these settings. Without a reachable handler, warnings and higher use
the message-only stderr fallback. `LoggerAdapter` is deferred. Pass per-call
context through `extra=`.

## Handlers and configuration

`StreamHandler(stream=sys.stderr_fd())` writes to a caller-owned descriptor.
`FileHandler(filename, mode="a")` owns a UTF-8 byte stream. Mode can be
`"a"` or `"w"`. `RotatingFileHandler(filename, mode="a", maxBytes=0,
backupCount=0)` rolls nonempty files into numbered backups, counting the
terminator in the incoming byte length. Rotation preserves file contents
when `backupCount=0`. `NullHandler()` consumes records without output.
The four constructors return the same opaque handler type.

Loggers support `addHandler`, `removeHandler`, and `hasHandlers`.
Handlers support `setLevel`, `setFormatter`, `setFormat`, `setName`,
`setTerminator`, `flush`, `close`, and `isClosed`. The default terminator
is a newline. An empty terminator is valid. `getHandlerByName(name)` returns
an optional handler and `getHandlerNames()` returns the current name set.
Configuration changes, rotation, and complete writes share the logging
mutex. Standard output and error are flushed before descriptor writes.
File handlers flush each record and close on shutdown and process exit.

Zap uses raw integer descriptors until it has a common stream interface.
Negative and out-of-range descriptors raise `ValueError`. I/O failures
report to stderr. POSIX descriptor writes retry interruptions and wait for
writability after a nonblocking short write. Timed rotation, queue and memory
handlers are deferred.

`basicConfig(*, level=None, format=None, datefmt=None, filename=None,
filemode="a", stream=None, handlers=None, force=False, style="%")` sets
up the root. A second call is ignored while the root has handlers, unless
`force=True`. Filename, stream, and handlers are mutually exclusive. An
open failure raises `OSError` and preserves the existing configuration.
Module emitters implicitly configure the root before filtering, including
when a record is dropped. Calls on logger objects have no such side effect.
`shutdown()` flushes and closes managed handlers. The legacy
`set_stream` and `set_format` configure the default root handler.

### User-defined handlers

`logging.Handler(emit)` takes a Zap function of type
`fn(logging.LogRecord, str)`. It receives the filtered record and the text
produced by its formatter. The handler participates in level checks, name
lookup, filters, propagation, and close just like the built-in handlers.
A custom handler owns the I/O and buffering performed by its emit function.
Built-in stream and file handlers append their configured terminator.

```zap
def forward(logging.LogRecord record, str text):
    print(text)

def main():
    auto output = logging.Handler(emit=forward)
    output.setFormatter(logging.Formatter("%(name)s: %(message)s"))
    logging.getLogger("app").addHandler(output)
    logging.getLogger("app").warning("ready")
```

## Records, formatters, and filters

The default root format is `%(levelname)s:%(name)s:%(message)s`. An empty
format produces the message alone. `set_format(fmt, fields=[...])` declares
additional fields to be supplied in `extra=`. Configuration rejects missing,
unknown, or malformed fields. Templates and record strings preserve NULs.

`Formatter(fmt="", datefmt="", style="%", utc=..., fields=...)` accepts percent-style
record fields. `fields=` declares extra names that the template uses.
Supported fields are `name`, `message`, `msg`, `levelname`,
`levelno`, `asctime`, `pathname`, `filename`, `module`, `lineno`,
`funcName`, `created`, `msecs`, `relativeCreated`, `process`, `processName`,
`thread`, `threadName`, `taskName`, `args`, `exc_info`, `exc_text`, and
`stack_info`. `process` and `thread` are native IDs. The process name
is `MainProcess`, the thread name is `Thread-<native ID>`, and the task name
is the scheduler's coroutine name when available. `args` is a textual
snapshot of the substitutions. `exc_info` holds the exception message
and `exc_text` adds its type. `stack_info` renders as `None`.

The compiler captures the source basename, line, and function for emitter
calls, including imported modules. Default timestamps are local with
millisecond precision. Use `datefmt` for a strftime format, `setUtc` on an
individual formatter, or `logging.setUtc` as the default. Percent formatters
expose `formatTime(record)`, `formatException(record)`, and `usesTime()`.
The record-based `Formatter.format(record)` can also render an explicit
`LogRecord(name, level, msg, pathname="", lineno=0, funcName="")`.

`Formatter(render=callback)` accepts a `fn(logging.LogRecord) -> str`.
Its return value is the complete formatted text before the destination's
terminator. Use `getField(name)` for built-in fields or captured `extra`
values. It returns the textual value and raises `ValueError` for an unknown
name. `withMessage(message)` copies a record with replacement message text,
preserving its original template, arguments, and metadata.

`Filter(name="", replacement=...)` matches a full logger name and its
dotted descendants. An empty name matches all loggers. A replacement
changes the rendered message. Logger filters run once before propagation.
Handler filters modify their own record view. `addFilter` and
`removeFilter` are available on both objects, and `filter(record)` exposes
the prefix and optional callable predicate.

`Filter(predicate=callback)` accepts a `fn(logging.LogRecord) -> bool`.
`Filter(transform=callback)` accepts a
`fn(logging.LogRecord) -> logging.LogRecord`. A filter can combine both.
A false predicate skips that route. A transform replaces the record for
the originating logger or the current handler, depending on where the
filter was installed.

Zap emitter calls run user hooks synchronously on the caller's coroutine.
Native routing snapshots ordered handlers and filter hooks before running
user code. Callbacks run outside the logging mutex and can allocate, log,
or raise through the emitter. Changes to the route take effect on a later
record. Standalone runtime C diagnostics use the native logging path.
Additional percent conversions and brace/dollar styles are deferred.

[Python logging reference](https://docs.python.org/3.13/library/logging.html)
