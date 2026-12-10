struct SideEffect:
    def __str__(self) -> str:
        print("formatted")
        return "unexpected"

# Golden fixture: logging — leveled emit + threshold filtering (ticket #101).
# Default stream is stderr and the default format is "%(levelname)s:%(name)s:%(message)s"
# (no timestamp, deterministic). The log lines are asserted via the `.stderr`
# companion; stdout carries only the final `get_level()` readback.
def main():
    logging.debug("implicit configuration despite being disabled")
    logging.basicConfig(level=logging.DEBUG)
    logging.debug("later configuration was ignored")
    logging.set_level(logging.DEBUG)
    logging.debug("d1")
    logging.info("i1")
    logging.warning("w1")
    # Raise the threshold: debug/info now dropped, warning and above kept.
    logging.set_level(logging.WARNING)
    logging.debug("drop_me")
    logging.info("drop_me_too")
    logging.warning("w2")
    logging.error("e2")
    logging.log(logging.CRITICAL, "c2")
    print(logging.get_level())
    print(logging.NOTSET, logging.WARN, logging.FATAL)
    print(logging.getLevelName(level=30), logging.getLevelName(17))
    logging.addLevelName(levelName="NOTICE", level=25)
    logging.set_level(level="NOTICE")
    print(
        logging.get_level(),
        logging.isEnabledFor(level=24),
        logging.is_enabled_for(25),
    )
    auto names = logging.getLevelNamesMapping()
    print(names["NOTICE"], names["WARN"], names["FATAL"])
    logging.addLevelName(25, "STATUS")
    print(logging.getLevelName(25), logging.getLevelNamesMapping()["NOTICE"])
    try:
        logging.setLevel("missing")
        print("accepted invalid level")
    except ValueError:
        print("invalid level")
    logging.log(25, "custom")
    logging.disable()
    logging.fatal("disabled")
    logging.disable(level=logging.NOTSET)
    logging.setLevel(-10)
    logging.log(0, "zero")
    logging.log(-5, "negative")
    logging.warn("warning alias")
    logging.fatal("fatal alias")
    logging.setLevel(logging.WARNING)
    logging.debug("never %s", SideEffect())
    logging.warning("%d", "wrong")
    logging.warning("%d %d", 1)
    logging.warning("%(missing)s", {"given": "yes"})
