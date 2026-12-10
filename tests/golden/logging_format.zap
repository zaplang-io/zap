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
