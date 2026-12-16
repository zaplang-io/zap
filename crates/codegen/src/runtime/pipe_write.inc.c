/* Shared guarded writes for standard I/O and logging. Included by the
 * runtime after the ZapStr layout and preemption hooks are available. */
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <stdio.h>

/* Let guarded I/O report EPIPE to the caller. Darwin can send SIGPIPE to
 * another thread, so enable the kernel's per-open-file protection. Keep that
 * flag set: duplicated descriptors share it and can write concurrently.
 * Other POSIX targets use a temporary thread mask and preserve any pending
 * SIGPIPE that belongs to the caller. */
typedef struct {
#if defined(ZAP_PLATFORM_POSIX) && !defined(__APPLE__)
    sigset_t blocked, previous;
    int was_pending;
#else
    int unused;
#endif
} ZapPipeGuard;

static int zap_pipe_guard_begin(ZapPipeGuard *guard, int64_t fd) {
#if defined(__APPLE__)
    (void)guard;
    int rc;
    do {
        rc = fcntl((int)fd, F_SETNOSIGPIPE, 1);
    } while (rc < 0 && errno == EINTR);
    return rc < 0 ? errno : 0;
#elif defined(ZAP_PLATFORM_POSIX)
    (void)fd;
    zap_np_enter();
    sigemptyset(&guard->blocked);
    sigaddset(&guard->blocked, SIGPIPE);
    int error = pthread_sigmask(SIG_BLOCK, &guard->blocked, &guard->previous);
    if (error) {
        zap_np_leave();
        return error;
    }
    sigset_t pending;
    guard->was_pending = sigpending(&pending) == 0 && sigismember(&pending, SIGPIPE);
#else
    (void)guard;
    (void)fd;
#endif
    return 0;
}

static void zap_pipe_guard_end(ZapPipeGuard *guard, int error) {
#if defined(ZAP_PLATFORM_POSIX) && !defined(__APPLE__)
    sigset_t pending;
    if (error == EPIPE && !guard->was_pending && sigpending(&pending) == 0 &&
        sigismember(&pending, SIGPIPE)) {
        int signal_number;
        (void)sigwait(&guard->blocked, &signal_number);
    }
    (void)pthread_sigmask(SIG_SETMASK, &guard->previous, NULL);
    zap_np_leave();
#else
    (void)guard;
    (void)error;
#endif
}

static int zap_write_remaining(int fd, const char *data, size_t len, size_t *offset) {
    size_t off = *offset;
    while (off < len) {
        size_t chunk = len - off;
        if (chunk > INT_MAX) {
            chunk = INT_MAX;
        }
        ssize_t wrote = write(fd, data + off, chunk);
        if (wrote < 0) {
            if (errno == EINTR) {
                continue;
            }
            return errno;
        }
        if (wrote == 0) {
            return EIO;
        }
        off += (size_t)wrote;
        *offset = off;
    }
    return 0;
}

static int zap_write_all(int fd, const char *data, size_t len) {
    size_t offset = 0;
    return zap_write_remaining(fd, data, len, &offset);
}

/* #1803: a write that bypasses C stdout but lands on fd 1 or fd 2 (a raw
 * io.write, an io.writer drain, a stderr write when both streams share one
 * pipe or file) first pushes out what print has buffered in stdout, so the
 * bytes appear in program order. A failure here belongs to stdout and stays
 * on its error flag for the next print to report. */
static void zap_order_after_stdout(int64_t fd) {
    if (fd == 1 || fd == 2) {
        (void)fflush(stdout);
    }
}

/* Use C stdio for standard outputs so buffered print and explicit fd/stream
 * operations see the same pending bytes. Ordinary descriptors are unbuffered. */
static int zap_output(int fd, const ZapStr *text, int flush) {
    ZapPipeGuard guard;
    int error = zap_pipe_guard_begin(&guard, fd);
    if (error) {
        return error;
    }
    if (fd == 2 && text && text->len > 0) {
        zap_order_after_stdout(fd);
    }
    FILE *stream = fd == 1 ? stdout : fd == 2 ? stderr : NULL;
    if (!stream) {
        error = text ? zap_write_all(fd, text->data, (size_t)text->len) : 0;
    } else {
        if (text && text->len > 0 &&
            fwrite(text->data, 1, (size_t)text->len, stream) != (size_t)text->len) {
            error = errno ? errno : EIO;
        }
        if (!error && flush && fflush(stream) != 0) {
            error = errno ? errno : EIO;
        }
        if (error) {
            clearerr(stream);
        }
    }
    zap_pipe_guard_end(&guard, error);
    return error;
}
