# Golden fixture: logging — configurable line format + stream redirect
# (ticket #101). Output is directed to stdout (sys.stdout_fd()) so the exact
# formatted lines and print ordering are compared through a pipe.
def basic_logging():
    auto named = logging.getLogger("bootstrap")
    named.debug("named logger must not configure root")
    auto h = logging.StreamHandler(sys.stdout_fd())
    logging.basicConfig(handlers=[h], level="DEBUG", format="%(message)s!")
    logging.debug("configured")
    logging.basicConfig(level=logging.ERROR, format="%(message)s?")
    logging.debug("second call ignored")
    logging.basicConfig(
        force=True,
        level=logging.INFO,
        stream=sys.stdout_fd(),
        format="%(message)s.",
    )
    logging.debug("filtered after force")
    logging.info("forced")
    print(h.isClosed())
    try:
        logging.basicConfig(filename="out.log", stream=sys.stdout_fd(), force=True)
        print("accepted conflicting arguments")
    except ValueError:
        print("conflicting arguments")
    logging.info("still configured")
    auto fd, path = fs.mkstemp()
    io.close_fd(fd)
    try:
        logging.basicConfig(force=True, filename=path + "/missing")
        print("accepted an invalid path")
    except OSError:
        print("could not open file")
    logging.basicConfig(
        force=True,
        filename=path,
        filemode="w",
        format="%(message)s",
        datefmt="%H:%M",
    )
    logging.warning("file configured")
    logging.shutdown()
    print(fs.read_file(path), end="")
    os.remove(path)
    logging.basicConfig(force=True, handlers=[])

def main():
    basic_logging()
    logging.set_stream(sys.stdout_fd())
    logging.set_level(logging.DEBUG)
    logging.set_format("[%(levelname)s] %(message)s")
    logging.debug("starting")
    logging.info("hello")
    logging.warning("careful")
    logging.set_format("%(levelname)-8.4s|%(message)6s|%%")
    logging.warning("m")
    logging.set_format("")
    logging.warning("bare")
    for fmt in ["plain", "%(missing)s", "%(message)", "%(message)q", "%(message)*s", "%(message)s %"]:
        try:
            logging.set_format(fmt)
            print("accepted invalid format")
        except ValueError:
            print("invalid format")
    logging.warning("previous format retained")
    print("before")
    logging.warning("middle")
    print("after")
    for fd in [-1, 4294967297]:
        try:
            logging.set_stream(fd)
            print("accepted invalid descriptor")
        except ValueError:
            print("invalid descriptor")
    logging.warning("previous descriptor retained")
    logging.set_format("%(message)s")
    logging.warning("user %s failed %03d times (%.1f%%)", "ann", 3, 12.5)
    logging.log(30, "%(user)-5s!", {"user": "ann"})
    logging.warning("raw % unchanged")
    try:
        raise ValueError("boom")
    except ValueError:
        logging.exception("caught %s", "first")
        logging.error("caught second", exc_info=True)
        logging.exception("without exception detail", exc_info=False)
    logging.set_format("%(name)s %(request)s %(message)s", fields=["request"])
    logging.warning("done", extra={"request": "R1"})
    logging.set_format("%(levelname)s:%(name)s:%(message)s")
    logging.setLevel(logging.WARNING)
    auto leaf = logging.getLogger("service.db.worker")
    auto parent = logging.getLogger(name="service")
    auto same = logging.getLogger("service.db.worker")
    auto middle = parent.getChild("db")
    print(leaf.getParent().getName(), middle.getParent().getName())
    print(leaf.getEffectiveLevel(), leaf.isEnabledFor(10))
    parent.setLevel("DEBUG")
    print(same.getEffectiveLevel(), same.isEnabledFor(10))
    leaf.debug("inherited %d", 1)
    same.setLevel(logging.ERROR)
    leaf.warning("filtered")
    leaf.error("own level")
    leaf.setDisabled(True)
    leaf.error("disabled")
    leaf.setDisabled(False)
    print(logging.root.getName(), logging.getLogger().getName())
    auto console = logging.StreamHandler(stream=sys.stdout_fd())
    console.setLevel(logging.ERROR)
    console.setFormat("%(name)s %(message)s")
    console.setTerminator("")
    console.setName("console")
    leaf.setPropagate(False)
    leaf.addHandler(console)
    leaf.addHandler(console)
    leaf.setLevel(logging.DEBUG)
    print(leaf.hasHandlers(), "console" in logging.getHandlerNames())
    leaf.warning("below handler threshold")
    leaf.error("handler")
    print(" without newline")
    leaf.removeHandler(console)
    print(leaf.hasHandlers())
    console.close()
    auto sink = logging.NullHandler()
    leaf.addHandler(sink)
    leaf.critical("suppressed by null handler")
    leaf.removeHandler(sink)
    print(
        logging.getHandlerByName("console") is None,
        logging.getHandlerByName("unknown") is None,
    )
    auto fd, path = fs.mkstemp()
    io.close_fd(fd)
    auto disk = logging.RotatingFileHandler(path, maxBytes=8, backupCount=2)
    leaf.addHandler(disk)
    leaf.warning("abc")
    leaf.warning("def")
    leaf.warning("ghi")
    disk.flush()
    leaf.removeHandler(disk)
    disk.close()
    print(fs.read_file(path), end="")
    print(fs.read_file(path + ".1"), end="")
    print(fs.read_file(path + ".2"), end="")
    os.remove(path + ".2")
    os.remove(path + ".1")
    auto unrotated = logging.RotatingFileHandler(path, maxBytes=3, backupCount=0)
    leaf.addHandler(unrotated)
    leaf.warning("jkl")
    leaf.removeHandler(unrotated)
    unrotated.close()
    print(fs.read_file(path), end="")
    print(fs.exists(path + ".1"))
    os.remove(path)
    auto formatter = logging.Formatter(
        "%(name)s:%(levelno)03d %(filename)s:%(lineno)d %(funcName)s %(message)s",
    )
    auto record = logging.LogRecord(
        "service.db",
        30,
        "sample",
        pathname="src/sample.zap",
        lineno=42,
        funcName="read",
    )
    print(formatter.format(record))
    print(
        logging.Filter("service").filter(record),
        logging.Filter("serv").filter(record),
    )
    auto filtered = logging.StreamHandler(sys.stdout_fd())
    filtered.setFormatter(formatter)
    filtered.addFilter(logging.Filter("service.db", replacement="redacted"))
    middle.addHandler(filtered)
    middle.setPropagate(False)
    middle.warning("secret")
    auto blocked = logging.Filter("unrelated")
    middle.addFilter(blocked)
    middle.error("rejected at logger")
    middle.removeFilter(blocked)
    try:
        logging.Formatter("%(message)s", style="{")
        print("unsupported style")
    except ValueError:
        print("invalid style")
    logging_extensions()

def accepts_record(logging.LogRecord record) -> bool:
    return record.getMessage() != "blocked"

def redact_record(logging.LogRecord record) -> logging.LogRecord:
    gc.collect()
    return record.withMessage("redacted " + record.getMessage())

def make_formatter(str prefix) -> fn(logging.LogRecord) -> str:
    fn(logging.LogRecord) -> str format = lambda record: prefix + record.getName() + " " + record.getMessage()
    return format

def failing_predicate(logging.LogRecord record) -> bool:
    raise ValueError(record.getMessage())

def emit_record(logging.LogRecord record, str text):
    print(text)
    print(record.getField("msg"), record.getField("request"))
    assert record.getField("args") == "(42,)"
    assert record.getField("processName") == "MainProcess"
    assert record.getField("threadName").startswith("Thread-")
    assert record.getField("stack_info") == "None"
    if record.getMessage() == "redacted report 42":
        logging.getLogger("nested").info("nested callback")

def logging_extensions():
    auto nested = logging.getLogger("nested")
    nested.setLevel(logging.INFO)
    nested.setPropagate(False)
    auto console = logging.StreamHandler(sys.stdout_fd())
    nested.addHandler(console)

    auto logger = logging.getLogger("callback")
    logger.setPropagate(False)
    logger.setLevel(logging.INFO)
    auto predicate = logging.Filter(predicate=accepts_record)
    auto replacement = logging.Filter(transform=redact_record)
    logger.addFilter(predicate)
    auto handler = logging.Handler(emit=emit_record)
    handler.addFilter(replacement)
    const auto format = logging.Formatter(render=make_formatter("custom "))
    handler.setFormatter(format)
    logger.addHandler(handler)
    auto sibling = logging.StreamHandler(sys.stdout_fd())
    sibling.setFormatter(
        logging.Formatter("sibling %(message)s [%(request)s]", fields=["request"]),
    )
    logger.addHandler(sibling)
    gc.collect()
    logger.error("blocked")
    auto failure = logging.Filter(predicate=failing_predicate)
    logger.addFilter(failure)
    try:
        logger.warning("callback failure")
        assert False
    except ValueError as error:
        assert error == "callback failure"
    logger.removeFilter(failure)
    logger.info("report %d", 42, extra={"request": "R2"})
    logger.removeHandler(handler)
    logger.removeHandler(sibling)
    print(handler.isClosed())
    handler.close()
    print(handler.isClosed())
    auto rejected = logging.Filter(
        predicate=lambda record: record.getMessage() != "blocked",
    )
    assert not rejected.filter(logging.LogRecord("callback", 30, "blocked"))
    auto record = logging.LogRecord("direct", 20, "record")
    print(format.format(record))
    auto timing = logging.Formatter(
        fmt="%(asctime)s %(message)s",
        datefmt="%Y",
        utc=True,
    )
    assert timing.usesTime()
    assert not logging.Formatter("%%(asctime)s %(message)s").usesTime()
    assert len(timing.formatTime(record)) == 4
    assert timing.formatException(record) == ""
