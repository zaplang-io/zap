import logging as logs

const auto LOG = logs.getLogger("app.worker")

def report():
    LOG.info("work %d", 1)
