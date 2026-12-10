# Golden fixture: logging — configurable line format + stream redirect
# (ticket #101). Output is directed to stdout (sys.stdout_fd()) so the exact
# formatted lines and print ordering are compared through a pipe.
def main():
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
