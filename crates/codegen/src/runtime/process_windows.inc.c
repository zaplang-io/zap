/* Windows subprocess pipes and process handles (#2535).
 * This fragment is included by os_fs.inc.c after the shared ZapPopen helpers. */

typedef struct {
    zap_iocp_op iocp;
    PollDesc *pd;
    HANDLE event; /* set by the poller, after dequeuing the completion packet */
    HANDLE file;
    int posted; /* process wait callback posted a synthetic packet */
} ZapWinProcIO;

static void zap_win_proc_complete(zap_iocp_op *iocp) {
    ZapWinProcIO *io = (ZapWinProcIO *)iocp;
    PollDesc *pd = io->pd;
    zap_np_lock(&pd->mu);
    SetEvent(io->event);
    np_wake_dir_locked(pd, 1, ZAP_POLL_OK);
    zap_np_unlock(&pd->mu);
}

static int zap_win_proc_errno(DWORD error) {
    switch (error) {
    case ERROR_INVALID_HANDLE: return EBADF;
    case ERROR_BROKEN_PIPE:
    case ERROR_NO_DATA:
    case ERROR_PIPE_NOT_CONNECTED: return EPIPE;
    case ERROR_NOT_ENOUGH_MEMORY:
    case ERROR_OUTOFMEMORY: return ENOMEM;
    default: return zap_win_path_errno(error);
    }
}

static int zap_win_proc_io_init(ZapWinProcIO *io, PollDesc *pd) {
    io->iocp.complete = zap_win_proc_complete;
    io->pd = pd;
    io->event = CreateEventW(NULL, TRUE, FALSE, NULL);
    return io->event ? 0 : zap_win_proc_errno(GetLastError());
}

/* Create the parent's overlapped end and the child's synchronous end. Neither
 * handle is inheritable here; only the spawn helper duplicates the child end
 * into its explicit inheritance list. The instance rejects remote clients
 * and uses a fresh random name. */
static DWORD zap_win_proc_pipe(int writing, HANDLE *parent, HANDLE *child) {
    uint64_t nonce[2];
    if (BCryptGenRandom(NULL, (PUCHAR)nonce, sizeof nonce,
                        BCRYPT_USE_SYSTEM_PREFERRED_RNG) != 0) {
        return ERROR_GEN_FAILURE;
    }
    char name[112];
    snprintf(name, sizeof name, "\\\\.\\pipe\\zap-process-%016llx%016llx",
             (unsigned long long)nonce[0], (unsigned long long)nonce[1]);
    DWORD direction = writing ? PIPE_ACCESS_OUTBOUND : PIPE_ACCESS_INBOUND;
    HANDLE server = CreateNamedPipeA(
        name, direction | FILE_FLAG_OVERLAPPED | FILE_FLAG_FIRST_PIPE_INSTANCE,
        PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
        1, 65536, 65536, 0, NULL);
    if (server == INVALID_HANDLE_VALUE) {
        return GetLastError();
    }
    HANDLE client = CreateFileA(name, writing ? GENERIC_READ : GENERIC_WRITE, 0, NULL,
                                OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, NULL);
    if (client == INVALID_HANDLE_VALUE) {
        DWORD error = GetLastError();
        CloseHandle(server);
        return error;
    }
    // CreateFile connected the server. Binding happens before issuing any I/O.
    DWORD error = zap_iocp_bind(server) ? ERROR_SUCCESS : GetLastError();
    if (error != ERROR_SUCCESS) {
        CloseHandle(client);
        CloseHandle(server);
        return error;
    }
    *parent = server;
    *child = client;
    return ERROR_SUCCESS;
}

static void zap_win_proc_close(HANDLE *handle) {
    if (*handle) {
        CloseHandle(*handle);
        *handle = NULL;
    }
}

static ZapPopen *zap_win_popen_launch(char **argv, int64_t argc, const ZapDict *env,
                                     const char *cwd, const char *exe, const int64_t specs[3],
                                     int group, int text, int *error) {
    ZapPopen *h = zap_popen_new();
    char *cmdline = zap_win_build_cmdline(argv, argc);
    wchar_t *envblock = env ? zap_win_build_env_block(env) : NULL;
    HANDLE child[3] = {NULL, NULL, NULL};
    HANDLE streams[3] = {NULL, NULL, NULL};
    HANDLE null_device = NULL;
    const DWORD std_ids[3] = {STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE};
    PROCESS_INFORMATION pi = {0};
    DWORD failure = ERROR_SUCCESS;
    if (!h || !cmdline || (env && !envblock)) {
        failure = ERROR_NOT_ENOUGH_MEMORY;
        goto cleanup;
    }
    if (np_ensure() != 0) {
        failure = ERROR_GEN_FAILURE;
        goto cleanup;
    }
    for (int i = 0; i < 3; i++) {
        const int64_t spec = specs[i];
        if (spec == ZAP_PROC_PIPE) {
            failure = zap_win_proc_pipe(i == 0, &h->pipe[i], &child[i]);
            if (failure != ERROR_SUCCESS) goto cleanup;
            h->piped[i] = 1;
            streams[i] = child[i];
        } else if (spec == ZAP_PROC_DEVNULL) {
            if (!null_device) {
                null_device = CreateFileA("NUL", GENERIC_READ | GENERIC_WRITE,
                                          FILE_SHARE_READ | FILE_SHARE_WRITE, NULL,
                                          OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, NULL);
                if (null_device == INVALID_HANDLE_VALUE) {
                    failure = GetLastError();
                    null_device = NULL;
                    goto cleanup;
                }
            }
            streams[i] = null_device;
        } else if (spec == ZAP_PROC_TO_STDOUT) {
            streams[i] = streams[1];
        } else if (spec >= 0) {
            intptr_t native = _get_osfhandle((int)spec);
            if (native == -1 || native == -2) {
                failure = ERROR_INVALID_HANDLE;
                goto cleanup;
            }
            streams[i] = (HANDLE)native;
        } else {
            streams[i] = GetStdHandle(std_ids[i]);
        }
    }
    pthread_mutex_lock(&zap_os_env_lock);
    if (!zap_win_spawn(exe, cmdline, envblock, cwd, streams, group, &pi)) {
        failure = GetLastError();
    }
    pthread_mutex_unlock(&zap_os_env_lock);
cleanup:
    zap_win_proc_close(&null_device);
    for (int i = 0; i < 3; i++) zap_win_proc_close(&child[i]);
    free(cmdline);
    free(envblock);
    if (failure != ERROR_SUCCESS) {
        if (h) {
            for (int i = 0; i < 3; i++) zap_win_proc_close(&h->pipe[i]);
            free(h);
        }
        *error = zap_win_proc_errno(failure);
        return NULL;
    }
    CloseHandle(pi.hThread);
    h->process = pi.hProcess;
    h->pid = pi.dwProcessId;
    h->text = text;
    h->console_group = group;
    return h;
}

/* Caller owns process_mu. Check the signalled state first, since 259 is also
 * a legitimate exit code. */
static int zap_win_proc_reap_locked(ZapPopen *h) {
    if (!h->reaped && WaitForSingleObject(h->process, 0) == WAIT_OBJECT_0) {
        DWORD code;
        if (!GetExitCodeProcess(h->process, &code)) return -1;
        h->returncode = code;
        h->reaped = 1;
        zap_win_proc_close(&h->process);
    }
    return h->reaped;
}

static int zap_win_proc_reap(ZapPopen *h) {
    AcquireSRWLockExclusive(&h->process_mu);
    int done = zap_win_proc_reap_locked(h);
    ReleaseSRWLockExclusive(&h->process_mu);
    return done;
}

static VOID CALLBACK zap_win_proc_wait_callback(PVOID context, BOOLEAN timed_out) {
    (void)timed_out;
    ZapWinProcIO *io = context;
    io->posted = zap_iocp_post(&io->iocp);
    if (!io->posted) zap_win_proc_complete(&io->iocp);
}

static int zap_win_proc_wait(ZapPopen *h, int64_t deadline, int *error) {
    HANDLE process = NULL;
    AcquireSRWLockExclusive(&h->process_mu);
    int done = zap_win_proc_reap_locked(h);
    if (done == 0 &&
        !DuplicateHandle(GetCurrentProcess(), h->process, GetCurrentProcess(), &process,
                         SYNCHRONIZE, FALSE, 0)) {
        done = -1;
    }
    if (done < 0) *error = zap_win_proc_errno(GetLastError());
    ReleaseSRWLockExclusive(&h->process_mu);
    if (done != 0) return done < 0 ? ZAP_PUMP_ERROR : ZAP_PUMP_DONE;

    PollDesc *pd = np_open_completion();
    ZapWinProcIO io = {0};
    HANDLE registration = NULL;
    *error = pd ? zap_win_proc_io_init(&io, pd) : ENOMEM;
    int result = ZAP_PUMP_ERROR;
    if (*error == 0) {
        if (RegisterWaitForSingleObject(&registration, process, zap_win_proc_wait_callback,
                                        &io, INFINITE, WT_EXECUTEONLYONCE)) {
            int status = zap_netpoll_wait(pd, ZAP_POLL_READ, deadline);
            // Stop callbacks, then drain any packet the callback already posted.
            zap_enter_blocking();
            UnregisterWaitEx(registration, INVALID_HANDLE_VALUE);
            if (io.posted) WaitForSingleObject(io.event, INFINITE);
            zap_leave_blocking();
            if (status == ZAP_POLL_OK) {
                done = zap_win_proc_reap(h);
                if (done == 1) result = ZAP_PUMP_DONE;
                else *error = EIO;
            } else if (status == ZAP_POLL_TIMEOUT) {
                result = ZAP_PUMP_DEADLINE;
            } else if (status == ZAP_POLL_CANCELLED) {
                result = ZAP_PUMP_CANCELLED;
            } else {
                *error = EIO;
            }
        } else {
            *error = zap_win_proc_errno(GetLastError());
        }
    }
    if (pd) zap_netpoll_close(pd);
    zap_win_proc_close(&io.event);
    CloseHandle(process);
    return result;
}

static DWORD zap_win_proc_io_submit(ZapWinProcIO *io, HANDLE file, int writing, char *buf,
                                    size_t len) {
    memset(&io->iocp.ov, 0, sizeof io->iocp.ov);
    ResetEvent(io->event);
    DWORD size = len > 65536 ? 65536 : (DWORD)len;
    BOOL ok = writing ? WriteFile(file, buf, size, NULL, &io->iocp.ov)
                      : ReadFile(file, buf, size, NULL, &io->iocp.ov);
    DWORD error = ok ? ERROR_IO_PENDING : GetLastError();
    // Windows queues an IOCP packet for inline success as well as pending I/O.
    if (error == ERROR_IO_PENDING) io->file = file;
    return error;
}

static DWORD zap_win_proc_io_result(ZapWinProcIO *io, DWORD *len, int cancel) {
    DWORD error = ERROR_SUCCESS;
    if (cancel) {
        CancelIoEx(io->file, &io->iocp.ov);
        // Even a cancelled operation owns its OVERLAPPED and buffer until the
        // poller dequeues the packet. A racing success keeps its byte count.
        zap_enter_blocking();
        WaitForSingleObject(io->event, INFINITE);
        zap_leave_blocking();
    }
    if (!GetOverlappedResult(io->file, &io->iocp.ov, len, FALSE)) {
        error = GetLastError();
    }
    io->file = NULL;
    return error;
}

/* One streaming operation. A pipe that ends returns EPIPE, handled as EOF
 * by readers. ECANCELED is internal here and never surfaced as an OSError. */
static int zap_win_proc_transfer(HANDLE file, int writing, char *buf, size_t size, DWORD *n) {
    ZapWinProcIO io = {0};
    PollDesc *pd = np_open_completion();
    if (!pd) return ENOMEM;
    int error = zap_win_proc_io_init(&io, pd);
    if (error == 0) {
        DWORD e = zap_win_proc_io_submit(&io, file, writing, buf, size);
        if (e == ERROR_IO_PENDING) {
            int status = zap_netpoll_wait(pd, ZAP_POLL_READ, 0);
            e = zap_win_proc_io_result(&io, n, status != ZAP_POLL_OK);
            // Cancellation can race a completed transfer. Bytes that moved are
            // reported, since a read consumed them from the pipe and a write
            // delivered them; the pending cancellation surfaces at the next park.
            if (status == ZAP_POLL_CANCELLED && !(e == ERROR_SUCCESS && *n != 0)) {
                e = ERROR_OPERATION_ABORTED;
            }
        }
        if (e != ERROR_SUCCESS) {
            error = e == ERROR_OPERATION_ABORTED ? ECANCELED : zap_win_proc_errno(e);
        }
    }
    zap_netpoll_close(pd);
    zap_win_proc_close(&io.event);
    return error;
}

#if defined(ZAP_WIN_PROC_TEST)
/* The C harness lacks the exception handler generated for a Zap coroutine.
 * Check the cancellation result before a public seam converts it to a throw. */
int zap_win_proc_test_cancelled(int64_t handle, int read_pipe) {
    ZapPopen *h = zap_popen_of(handle);
    if (read_pipe) {
        char byte;
        DWORD n = 0;
        return zap_win_proc_transfer(h->pipe[1], 0, &byte, 1, &n) == ECANCELED;
    }
    int error = 0;
    return zap_win_proc_wait(h, 0, &error) == ZAP_PUMP_CANCELLED;
}
#endif

/* Make room for one piped read; a capture buffer can outlive any number of
 * communicate timeouts and retries. */
static int zap_win_proc_reserve(ZapProcSink *sink) {
    if (sink->cap - sink->len >= 8192) return 1;
    size_t cap = sink->cap ? sink->cap * 2 : 8192;
    if (cap <= sink->len) return 0;
    char *buf = realloc(sink->buf, cap);
    if (!buf) return 0;
    sink->buf = buf;
    sink->cap = cap;
    return 1;
}

static void zap_win_proc_accept(ZapPopen *h, int i, DWORD error, DWORD n, int *io_error) {
    // Credit transferred bytes first: an aborted operation can still report a
    // partial count, and a retry must resume after it rather than repeat it.
    if (n != 0) {
        if (i == 0) h->cin_off += n;
        else if (i == 1) h->cout.len += n;
        else h->cerr.len += n;
    }
    if (error == ERROR_SUCCESS && n != 0) return;
    if (error == ERROR_OPERATION_ABORTED) return; /* retry after the credited bytes */
    if (error != ERROR_SUCCESS && zap_win_proc_errno(error) != EPIPE) {
        if (*io_error == 0) *io_error = zap_win_proc_errno(error);
        return;
    }
    zap_win_proc_close(&h->pipe[i]);
    h->closed[i] = h->eof[i] = 1;
}

static int zap_win_proc_pump(ZapPopen *h, int64_t deadline, int *io_error) {
    PollDesc *pd = np_open_completion();
    if (!pd) {
        *io_error = ENOMEM;
        return ZAP_PUMP_ERROR;
    }
    ZapWinProcIO ops[3] = {0};
    ZapProcSink *sinks[3] = {NULL, &h->cout, &h->cerr};
    int result = ZAP_PUMP_DONE;
    for (int i = 0; i < 3 && *io_error == 0; i++) {
        if (h->pipe[i]) *io_error = zap_win_proc_io_init(&ops[i], pd);
    }
    while (*io_error == 0) {
        int pending = 0;
        if (g_is_cancelled()) {
            result = ZAP_PUMP_CANCELLED;
            break;
        }
        for (int i = 0; i < 3; i++) {
            ZapWinProcIO *io = &ops[i];
            if (io->file && WaitForSingleObject(io->event, 0) == WAIT_OBJECT_0) {
                DWORD n = 0;
                DWORD error = zap_win_proc_io_result(io, &n, 0);
                zap_win_proc_accept(h, i, error, n, io_error);
            }
            if (!h->pipe[i]) continue;
            if (io->file) {
                pending++;
                continue;
            }
            if (i == 0 && h->cin_off == h->cin_len) {
                zap_win_proc_close(&h->pipe[0]);
                h->closed[0] = 1;
                continue;
            }
            ZapProcSink *sink = sinks[i];
            if (sink && !zap_win_proc_reserve(sink)) {
                *io_error = ENOMEM;
                break;
            }
            char *buf = sink ? sink->buf + sink->len : h->cin_buf + h->cin_off;
            size_t len = sink ? sink->cap - sink->len : h->cin_len - h->cin_off;
            DWORD error = zap_win_proc_io_submit(io, h->pipe[i], i == 0, buf, len);
            if (error == ERROR_IO_PENDING) pending++;
            else zap_win_proc_accept(h, i, error, 0, io_error);
        }
        if (!pending || *io_error) break;
        int status = zap_netpoll_wait(pd, ZAP_POLL_READ, deadline);
        if (status == ZAP_POLL_TIMEOUT) {
            result = ZAP_PUMP_DEADLINE;
            break;
        }
        if (status == ZAP_POLL_CANCELLED) {
            result = ZAP_PUMP_CANCELLED;
            break;
        }
        if (status != ZAP_POLL_OK) {
            *io_error = EIO;
            break;
        }
    }
    for (int i = 0; i < 3; i++) {
        if (ops[i].file) {
            DWORD n = 0;
            DWORD error = zap_win_proc_io_result(&ops[i], &n, 1);
            zap_win_proc_accept(h, i, error, n, io_error);
        }
    }
    zap_netpoll_close(pd);
    for (int i = 0; i < 3; i++) zap_win_proc_close(&ops[i].event);
    if (*io_error) return ZAP_PUMP_ERROR;
    return result == ZAP_PUMP_DONE ? zap_win_proc_wait(h, deadline, io_error) : result;
}

static void zap_win_proc_abort(ZapPopen *h) {
    if (!h->process) return;
    TerminateProcess(h->process, 1);
    zap_enter_blocking();
    WaitForSingleObject(h->process, INFINITE);
    zap_leave_blocking();
    (void)zap_win_proc_reap(h);
    zap_win_proc_close(&h->process);
}

static ZapProc *zap_win_proc_run(const char *op, char **argv, int64_t argc, const ZapDict *env,
                                const char *cwd, const char *exe, int group,
                                int64_t in_spec, int64_t out_spec, int64_t err_spec,
                                const ZapStr *input, int want_in, int64_t deadline) {
    int error = 0;
    const int64_t specs[3] = {want_in ? ZAP_PROC_PIPE : in_spec, out_spec, err_spec};
    ZapPopen *h = zap_win_popen_launch(argv, argc, env, cwd, exe, specs, group, 0, &error);
    const char *program = exe ? exe : argv[0];
    free(argv);
    if (!h) zap_sys_fail_path(op, error, program);
    if (want_in && input->len > 0) {
        h->cin_buf = malloc((size_t)input->len);
        if (!h->cin_buf) {
            error = ENOMEM;
        } else {
            h->cin_len = (size_t)input->len;
            memcpy(h->cin_buf, input->data, h->cin_len);
        }
    }
    int result = error ? ZAP_PUMP_ERROR : zap_win_proc_pump(h, deadline, &error);
    if (result != ZAP_PUMP_DONE) zap_win_proc_abort(h);
    for (int i = 0; i < 3; i++) zap_win_proc_close(&h->pipe[i]);
    free(h->cin_buf);
    if (result == ZAP_PUMP_ERROR || result == ZAP_PUMP_CANCELLED) {
        free(h->cout.buf);
        free(h->cerr.buf);
        free(h);
        if (result == ZAP_PUMP_CANCELLED) zap_raise(cancelled_exc());
        zap_sys_fail_errno(op, error);
    }

    ZapProc *r = (ZapProc *)zap_obj(&zap_desc_proc);
    r->code = h->returncode;
    r->timed_out = result == ZAP_PUMP_DEADLINE;
    r->out = zap_str_new(h->cout.buf ? h->cout.buf : "", (int64_t)h->cout.len);
    r->err = zap_str_new(h->cerr.buf ? h->cerr.buf : "", (int64_t)h->cerr.len);
    free(h->cout.buf);
    free(h->cerr.buf);
    free(h);
    return r;
}
