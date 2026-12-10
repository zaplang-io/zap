import worker

def main():
    logging.basicConfig(
        stream=sys.stdout_fd(),
        level=logging.WARNING,
        format="%(levelname)s:%(name)s:%(filename)s:%(lineno)d %(funcName)s: %(message)s",
    )
    logging.getLogger("app").setLevel(logging.INFO)
    worker.report()
