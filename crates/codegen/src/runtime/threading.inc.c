/* zap runtime fragment: threading.inc.c -- one translation unit: #include'd by zaprt.c at a
 * fixed position (order is semantic). NOT a standalone TU; it relies on declarations
 * made earlier in zaprt.c (and may leave a preprocessor #if open for a later
 * fragment). Registered in crates/codegen/src/runtime_manifest.rs; see
 * crates/codegen/FOLDER_ARCHITECTURE.md for the add-a-fragment checklist.
 */
/* ===========================================================================
 * threading — Python-`threading`-shaped OS-thread compatibility (ticket #175)
 * ---------------------------------------------------------------------------
 * A MIGRATION ESCAPE HATCH, explicitly not recommended: idiomatic Zap
 * concurrency is coroutines + channels. This library lets lift-and-shift Python
 * `threading` code keep OS-thread semantics so a future py->zap transpiler can
 * map it by syntax. A `threading.Thread` is NOT a bare pthread: `Thread.start`
 * does `spawn detached __thread_entry(...)`, and that coroutine immediately pins
 * itself to a dedicated OS thread via `zap_threading_pin` (the #172 LockOSThread
 * substrate, with `ded_joinable = 0`). So the thread participates in precise-GC
 * stop-the-world and safepoints and roots its pointers through the ordinary
 * per-coroutine shadow stack exactly like any coroutine — there is no raw
 * OS-thread stack/register set hidden from the collector, and the #120 moving
 * collector's load-at-use reloads apply to it unchanged. The dedicated M has
 * `p == NULL` and is not in `g_ms[]`, so a Thread runs beyond the MAXPROCS cap
 * and is never multiplexed onto a P.
 *
 * Exit semantics (CPython): a non-daemon Thread is awaited at program exit; a
 * daemon Thread is not. Rather than touch the #172 `g_ded_live` barrier, a
 * non-daemon Thread is registered in `g_live` (the root-scope join counter) in
 * `Thread.start` — synchronously, before the coroutine runs, so there is no
 * start race — and deregistered when its body completes; `zap_rt_join_all`
 * already blocks on `g_live` (GC-safe). A daemon Thread is registered in no
 * barrier, so it is abandoned when `main` returns.
 *
 * Every handle below is a GC object (`zap_obj`) with a `ZAP_TD_ATOMIC`
 * descriptor — it holds no traced GC pointers, only an embedded
 * `pthread_mutex_t` and a FIFO `Waiter` queue whose nodes are stack locals of
 * the blocked coroutines (rooted via their shadow chains), exactly as the `sync`
 * module and channels arrange it. Untimed waits use the shared cooperative
 * `copark`/`coready` primitive. Timed waits also park cooperatively.
 * One native timer service wakes waiters on monotonic deadlines on all
 * supported platforms, including those without a deadline-scanning poller.
 * ========================================================================== */

#define ZAP_THREAD_TIMEOUT_MAX 9223372036.0

static void threading_error(int64_t type, const char *message) {
    zap_panic_typed(type, zap_str_new(message, (int64_t)strlen(message)));
}

static int threading_check_timeout(double secs, int lock) {
    if (isnan(secs)) {
        threading_error(ZAP_EXC_VALUE_ERROR, "timeout cannot be NaN");
        return 0;
    }
    if (!isfinite(secs) || secs > ZAP_THREAD_TIMEOUT_MAX) {
        threading_error(ZAP_EXC_OVERFLOW_ERROR, "timeout exceeds threading.TIMEOUT_MAX");
        return 0;
    }
    if (lock && secs < 0.0 && secs != -1.0) {
        threading_error(ZAP_EXC_VALUE_ERROR, "lock timeout must be nonnegative or -1");
        return 0;
    }
    return 1;
}

/* A stack-local record arbitrates between a handoff, timeout and cancellation.
 * The handle lock protects its FIFO; the registry lock protects the deadline
 * and cancellation lists and the outcome. If both locks are needed, acquire
 * the handle first. Expiry and cancellation only touch the registry lock.
 * A handoff skips waiters whose outcome is already decided. */
typedef struct ThreadTimer {
    struct ThreadTimer *next;
    struct ThreadTimer **prev_next;
    Waiter *waiter;
    pthread_mutex_t *handle_mu;
    Waiter **head, **tail;
    double deadline;
    ThreadWaitResult result;
    Scope *scope;
    struct ThreadTimer *cancel_next;
    struct ThreadTimer **cancel_prev_next;
} ThreadTimer;

static pthread_mutex_t g_thread_timer_mu = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t g_thread_timer_cv = PTHREAD_COND_INITIALIZER;
static pthread_t g_thread_timer_thread;
static ThreadTimer *g_thread_timers;
static ThreadTimer *g_thread_cancel_waits;
static int g_thread_timer_started;
static int g_thread_timer_stopped;

static void thread_timer_remove(ThreadTimer *timer) {
    *timer->prev_next = timer->next;
    if (timer->next) {
        timer->next->prev_next = timer->prev_next;
    }
    timer->prev_next = NULL;
}

static void thread_timer_add(ThreadTimer *timer) {
    ThreadTimer **pos = &g_thread_timers;
    while (*pos && (*pos)->deadline <= timer->deadline) {
        pos = &(*pos)->next;
    }
    timer->next = *pos;
    timer->prev_next = pos;
    if (*pos) {
        (*pos)->prev_next = &timer->next;
    }
    *pos = timer;
    if (pos == &g_thread_timers) {
        pthread_cond_signal(&g_thread_timer_cv);
    }
}

static void thread_wait_complete(ThreadTimer *wait, ThreadWaitResult result) {
    wait->result = result;
    if (wait->prev_next) {
        thread_timer_remove(wait);
    }
    if (wait->cancel_prev_next) {
        *wait->cancel_prev_next = wait->cancel_next;
        if (wait->cancel_next) {
            wait->cancel_next->cancel_prev_next = wait->cancel_prev_next;
        }
        wait->cancel_prev_next = NULL;
    }
}

static void scope_cancel_sync(Scope *scope) {
    zap_np_lock(&g_thread_timer_mu);
    ThreadTimer *wait = g_thread_cancel_waits;
    while (wait) {
        ThreadTimer *next = wait->cancel_next;
        if (scope_contains(scope, wait->scope)) {
            thread_wait_complete(wait, THREAD_WAIT_CANCELLED);
            coready(wait->waiter);
        }
        wait = next;
    }
    zap_np_unlock(&g_thread_timer_mu);
}

/* Claim a live waiter while the handle is locked. The caller can then
 * publish ownership or the new predicate before waking it. */
static Waiter *threading_q_pop(Waiter **head, Waiter **tail) {
    Waiter *w;
    while ((w = q_pop(head, tail)) != NULL) {
        ThreadTimer *wait = w->thread_timer;
        zap_np_lock(&g_thread_timer_mu);
        int pending = wait->result == THREAD_WAIT_PENDING;
        if (pending) {
            thread_wait_complete(wait, THREAD_WAIT_READY);
        }
        zap_np_unlock(&g_thread_timer_mu);
        if (pending) {
            return w;
        }
    }
    return NULL;
}

/* A native timed waiter sleeps on the timer mutex, not the handle
 * mutex. Publish the condition variable predicate under the same mutex. */
static void threading_coready(Waiter *w) {
    zap_np_lock(&g_thread_timer_mu);
    coready(w);
    zap_np_unlock(&g_thread_timer_mu);
}

static void sync_wake_observer(Waiter *waiter) {
    race_release_to_waiter(waiter->g);
    threading_coready(waiter);
}

/* The timer service rechecks monotonic time after every wake. Bound each
 * platform wait so even very large user timeouts fit time_t and the native
 * condition variable's duration type. macOS supplies a relative wait. */
static void thread_timer_sleep(double remaining) {
    double chunk = fmin(remaining, 1.0);
    long ns = (long)ceil(chunk * 1e9);
#if defined(__APPLE__)
    struct timespec delay = {ns / 1000000000L, ns % 1000000000L};
    (void)pthread_cond_timedwait_relative_np(&g_thread_timer_cv, &g_thread_timer_mu, &delay);
#else
    struct timespec until;
    clock_gettime(CLOCK_REALTIME, &until);
    ns += until.tv_nsec;
    until.tv_sec += ns / 1000000000L;
    until.tv_nsec = ns % 1000000000L;
    (void)pthread_cond_timedwait(&g_thread_timer_cv, &g_thread_timer_mu, &until);
#endif
}

static void *thread_timer_main(void *unused) {
    (void)unused;
    pthread_mutex_lock(&g_thread_timer_mu);
    while (!g_thread_timer_stopped) {
        ThreadTimer *timer = g_thread_timers;
        if (!timer) {
            pthread_cond_wait(&g_thread_timer_cv, &g_thread_timer_mu);
            continue;
        }
        double remaining = timer->deadline - zap_time_monotonic_seconds();
        if (remaining > 0.0) {
            thread_timer_sleep(remaining);
            continue;
        }
        thread_wait_complete(timer, THREAD_WAIT_EXPIRED);
        coready(timer->waiter);
    }
    pthread_mutex_unlock(&g_thread_timer_mu);
    return NULL;
}

static void threading_timers_shutdown(void) {
    zap_np_lock(&g_thread_timer_mu);
    g_thread_timer_stopped = 1;
    pthread_cond_signal(&g_thread_timer_cv);
    int started = g_thread_timer_started;
    zap_np_unlock(&g_thread_timer_mu);
    if (started) {
        zap_gc_pthread_join(g_thread_timer_thread, NULL);
        g_thread_timer_started = 0;
    }
}

/* copark detected stack exhaustion before publishing the parked state. */
static void thread_timer_unparked(Waiter *w) {
    ThreadTimer *wait = w->thread_timer;
    thread_wait_complete(wait, THREAD_WAIT_FAILED);
    zap_np_unlock(&g_thread_timer_mu);
    zap_np_lock(wait->handle_mu);
    scope_q_remove(wait->head, wait->tail, w);
    zap_np_unlock(wait->handle_mu);
}

/* Negative seconds denotes an untimed wait. Return with neither lock held.
 * A condition wait consumes the outcome only after it reacquires its lock. */
static ThreadWaitResult threading_park(pthread_mutex_t *mu, Waiter **head, Waiter **tail,
                                       double secs, void *owner, int cancellable) {
    G *g = cur_m ? cur_m->current : NULL;
    Scope *scope = cancellable && g ? g->cancel_scope : NULL;
    Waiter w = {.val = (uint64_t)(uintptr_t)owner};
    ThreadTimer wait = {.waiter = &w, .handle_mu = mu, .head = head, .tail = tail,
                        .scope = scope};
    w.thread_timer = &wait;
    zap_np_lock(&g_thread_timer_mu);
    if (scope && g_is_cancelled()) {
        zap_np_unlock(&g_thread_timer_mu);
        zap_np_unlock(mu);
        return THREAD_WAIT_CANCELLED;
    }
    if (secs == 0.0 || (secs > 0.0 && g_thread_timer_stopped)) {
        zap_np_unlock(&g_thread_timer_mu);
        zap_np_unlock(mu);
        return THREAD_WAIT_EXPIRED;
    }
    if (secs > 0.0 && !g_thread_timer_started) {
        if (zap_gc_pthread_create(&g_thread_timer_thread, NULL, thread_timer_main, NULL) != 0) {
            zap_np_unlock(&g_thread_timer_mu);
            zap_np_unlock(mu);
            return THREAD_WAIT_FAILED;
        }
        g_thread_timer_started = 1;
    }
    q_push(head, tail, &w);
    if (scope) {
        wait.cancel_next = g_thread_cancel_waits;
        wait.cancel_prev_next = &g_thread_cancel_waits;
        if (wait.cancel_next) {
            wait.cancel_next->cancel_prev_next = &wait.cancel_next;
        }
        g_thread_cancel_waits = &wait;
    }
    if (secs > 0.0) {
        wait.deadline = zap_time_monotonic_seconds() + secs;
        thread_timer_add(&wait);
    }
    if (g) {
        g->park_reason = "synchronization";
    }
    /* Keep the registry locked until the scheduler publishes the parked G. */
    zap_np_unlock(mu);
    copark_impl(&g_thread_timer_mu, &w, thread_timer_unparked);
    if (!w.g) {
        pthread_cond_destroy(&w.cv);
    }
    if (wait.result != THREAD_WAIT_READY) {
        zap_np_lock(mu);
        scope_q_remove(head, tail, &w);
        zap_np_unlock(mu);
    }
    return wait.result;
}

static int threading_wait_ready(ThreadWaitResult result) {
    if (result == THREAD_WAIT_CANCELLED) {
        zap_raise(cancelled_exc());
    }
    if (result == THREAD_WAIT_FAILED) {
        threading_error(ZAP_EXC_RUNTIME_ERROR, "could not start synchronization timer");
    }
    return result == THREAD_WAIT_READY;
}

static int copark_timed(pthread_mutex_t *mu, Waiter **head, Waiter **tail,
                        double secs, void *owner) {
    return threading_wait_ready(threading_park(mu, head, tail, fmax(secs, 0.0), owner, 1));
}

/* ---- Thread lifecycle and active registry ------------------------------- */
typedef struct ZapThread {
    pthread_mutex_t mu;
    int started;
    int done;
    int daemon;
    int is_main;
    int64_t ident, native_id;
    G *running;
    void *object;
    ZapCtxNode *locals;
    struct ZapThread *active_next;
    Waiter *wq_head, *wq_tail;
    Waiter *entry_head, *entry_tail;
} ZapThread;

static const int32_t zap_thread_ptrs[] = {
    (int32_t)offsetof(ZapThread, object), (int32_t)offsetof(ZapThread, locals),
};
static const ZapTypeDesc zap_desc_thread = {(int64_t)sizeof(ZapThread), ZAP_TD_PRECISE, 2,
                                           zap_thread_ptrs};
static pthread_mutex_t g_thread_registry_mu = PTHREAD_MUTEX_INITIALIZER;
static ZapThread *g_thread_main, *g_thread_active;
static ZapCtxNode *g_main_thread_locals;
static int64_t g_thread_main_native_id;
static int64_t g_thread_seq = 1;
static int64_t g_thread_name_seq;

int64_t zap_threading_get_native_id(void) {
#if defined(ZAP_PLATFORM_WINDOWS)
    return (int64_t)GetCurrentThreadId();
#elif defined(__APPLE__)
    uint64_t id = 0;
    (void)pthread_threadid_np(NULL, &id);
    return (int64_t)id;
#elif defined(__linux__)
    return (int64_t)syscall(SYS_gettid);
#else
    return (int64_t)(uintptr_t)pthread_self();
#endif
}

__attribute__((constructor)) static void threading_capture_main(void) {
    g_thread_main_native_id = zap_threading_get_native_id();
}

#ifdef ZAP_GC_IMMIX
static void threading_mark_roots(void) {
    /* Registry writers are stopped mutators. Pin the C-held handles. Their
     * precise descriptors trace and update the language objects. */
    zap_gc_mark(g_thread_main);
    zap_gc_mark(g_main_thread_locals);
    for (ZapThread *t = g_thread_active; t; t = t->active_next) {
        zap_gc_mark(t);
    }
}
#endif

void *zap_thread_new(int64_t daemon) {
    ZapThread *t = (ZapThread *)zap_obj(&zap_desc_thread);
    memset(t, 0, sizeof(*t));
    pthread_mutex_init(&t->mu, NULL);
    t->daemon = daemon != 0;
    race_sync_reset(t);
    return t;
}

void *zap_thread_name(void *name) {
    if (name) {
        return name;
    }
    char buf[48];
    int64_t seq = __atomic_add_fetch(&g_thread_name_seq, 1, __ATOMIC_RELAXED);
    int n = snprintf(buf, sizeof(buf), "Thread-%lld", (long long)seq);
    return zap_str_new(buf, n);
}

int64_t zap_thread_daemon(void *tp) {
    ZapThread *t = (ZapThread *)tp;
    zap_np_lock(&t->mu);
    int daemon = t->daemon;
    zap_np_unlock(&t->mu);
    return daemon;
}

void zap_thread_set_daemon(void *tp, int64_t daemon) {
    ZapThread *t = (ZapThread *)tp;
    zap_np_lock(&t->mu);
    if (t->started) {
        zap_np_unlock(&t->mu);
        threading_error(ZAP_EXC_RUNTIME_ERROR, "cannot set daemon status of an active thread");
        return;
    }
    t->daemon = daemon != 0;
    zap_np_unlock(&t->mu);
}

int64_t zap_thread_ident(void *tp) {
    ZapThread *t = (ZapThread *)tp;
    zap_np_lock(&t->mu);
    int64_t ident = t->ident;
    zap_np_unlock(&t->mu);
    return ident;
}

int64_t zap_thread_native_id(void *tp) {
    ZapThread *t = (ZapThread *)tp;
    zap_np_lock(&t->mu);
    int64_t native_id = t->native_id;
    zap_np_unlock(&t->mu);
    return native_id;
}

/* Register liveness before the coroutine is spawned. */
void zap_thread_register(void *tp) {
    ZapThread *t = (ZapThread *)tp;
    zap_np_lock(&t->mu);
    if (t->started) {
        zap_np_unlock(&t->mu);
        threading_error(ZAP_EXC_RUNTIME_ERROR, "threads can only be started once");
        return;
    }
    t->started = 1;
    int daemon = t->daemon;
    zap_np_unlock(&t->mu);
    if (!daemon) {
        zap_np_lock(&g_live_mu);
        g_live++;
        zap_np_unlock(&g_live_mu);
    }
}

void zap_thread_enter(void *tp, void *object) {
    ZapThread *t = (ZapThread *)tp;
    M *m = cur_m;
    int64_t id = zap_threading_get_native_id();
    zap_np_lock(&t->mu);
    zap_np_lock(&g_thread_registry_mu);
    t->running = m ? m->current : NULL;
    t->ident = __atomic_add_fetch(&g_thread_seq, 1, __ATOMIC_RELAXED);
    t->native_id = id;
    zap_gc_write_barrier(&t->object);
    t->object = object;
    t->active_next = g_thread_active;
    g_thread_active = t;
    zap_np_unlock(&g_thread_registry_mu);
    Waiter *w;
    while ((w = q_pop(&t->entry_head, &t->entry_tail)) != NULL) {
        coready(w);
    }
    zap_np_unlock(&t->mu);
}

void zap_thread_await_entry(void *tp) {
    ZapThread *t = (ZapThread *)tp;
    zap_np_lock(&t->mu);
    if (t->ident != 0) {
        zap_np_unlock(&t->mu);
        return;
    }
    Waiter w = {0};
    q_push(&t->entry_head, &t->entry_tail, &w);
    copark(&t->mu, &w);
}

static ZapThread *threading_current_locked(void) {
    M *m = cur_m;
    if (m && m->current) {
        for (ZapThread *t = g_thread_active; t; t = t->active_next) {
            if (t->running == m->current) {
                return t;
            }
        }
    }
    return g_thread_main;
}

void zap_threading_local_key(void *var) {
    ((ZapCtxVar *)var)->thread_local_key = 1;
}

/* Look up or update a thread-local binding while holding the registry mutex.
 * Ordinary coroutines share the main thread's bindings. Dedicated threads
 * begin with an empty chain and drop the whole chain at completion. */
static ZapCtxNode **thread_local_slot(ZapCtxVar *key) {
    ZapThread *t = threading_current_locked();
    ZapCtxNode **slot = t && !t->is_main ? &t->locals : &g_main_thread_locals;
    while (*slot && (*slot)->var != key) {
        slot = &(*slot)->next;
    }
    return slot;
}

static void *thread_local_get(ZapCtxVar *var) {
    zap_np_lock(&g_thread_registry_mu);
    ZapCtxNode *node = *thread_local_slot(var);
    void *value = node ? node->value_ref : NULL;
    zap_np_unlock(&g_thread_registry_mu);
    return value;
}

static void thread_local_set(ZapCtxVar *var, void *value) {
    zap_np_lock(&g_thread_registry_mu);
    ZapCtxNode **slot = thread_local_slot(var);
    ZapCtxNode *node = *slot;
    if (!node) {
        node = (ZapCtxNode *)zap_obj(&zap_desc_ctxnode);
        node->var = var;
        node->next = NULL;
        zap_gc_write_barrier((void **)slot);
        *slot = node;
    }
    zap_gc_write_barrier(&node->value_ref);
    node->value_ref = value;
    zap_np_unlock(&g_thread_registry_mu);
}

void zap_threading_local_clear(void *key) {
    zap_np_lock(&g_thread_registry_mu);
    ZapCtxNode **slot = thread_local_slot((ZapCtxVar *)key);
    if (*slot) {
        zap_gc_write_barrier((void **)slot);
        *slot = (*slot)->next;
    }
    zap_np_unlock(&g_thread_registry_mu);
}

int64_t zap_threading_get_ident(void) {
    zap_np_lock(&g_thread_registry_mu);
    ZapThread *t = threading_current_locked();
    int64_t id = t ? t->ident : 1;
    zap_np_unlock(&g_thread_registry_mu);
    return id;
}

int64_t zap_threading_has_main(void) {
    zap_np_lock(&g_thread_registry_mu);
    int present = g_thread_main != NULL;
    zap_np_unlock(&g_thread_registry_mu);
    return present;
}

void zap_threading_install_main(void *tp, void *object) {
    ZapThread *t = (ZapThread *)tp;
    zap_np_lock(&g_thread_registry_mu);
    if (!g_thread_main) {
        t->started = 1;
        t->is_main = 1;
        t->ident = 1;
        t->native_id = g_thread_main_native_id;
        zap_gc_write_barrier(&t->object);
        t->object = object;
        g_thread_main = t;
    }
    zap_np_unlock(&g_thread_registry_mu);
}

void *zap_threading_main(void) {
    zap_np_lock(&g_thread_registry_mu);
    void *object = g_thread_main->object;
    zap_np_unlock(&g_thread_registry_mu);
    return object;
}

void *zap_threading_current(void) {
    zap_np_lock(&g_thread_registry_mu);
    void *object = threading_current_locked()->object;
    zap_np_unlock(&g_thread_registry_mu);
    return object;
}

int64_t zap_threading_active_count(void) {
    zap_np_lock(&g_thread_registry_mu);
    int64_t count = 1;
    for (ZapThread *t = g_thread_active; t; t = t->active_next) {
        count++;
    }
    zap_np_unlock(&g_thread_registry_mu);
    return count;
}

void *zap_threading_enumerate(void) {
    ZapList *list = (ZapList *)zap_list_new();
    zap_np_lock(&g_thread_registry_mu);
    zap_list_push_ptr(list, g_thread_main->object);
    for (ZapThread *t = g_thread_active; t; t = t->active_next) {
        zap_list_push_ptr(list, t->object);
    }
    zap_np_unlock(&g_thread_registry_mu);
    return list;
}

/* Called with t->mu held. On error release it before unwinding. */
static int thread_check_join(ZapThread *t) {
    M *m = cur_m;
    if (!t->started) {
        zap_np_unlock(&t->mu);
        threading_error(ZAP_EXC_RUNTIME_ERROR, "cannot join thread before it is started");
        return 0;
    }
    if (t->is_main || (t->running && m && t->running == m->current)) {
        zap_np_unlock(&t->mu);
        threading_error(ZAP_EXC_RUNTIME_ERROR, "cannot join current thread");
        return 0;
    }
    return 1;
}

/* Called from the thread body's `finally`: publish completion (waking joiners)
 * and drop a non-daemon thread's `g_live` reference. */
void zap_thread_finish(void *tp) {
    ZapThread *t = (ZapThread *)tp;
    zap_np_lock(&t->mu);
    zap_race_mutex_release(t);
    t->done = 1;
    int daemon = t->daemon;
    zap_np_lock(&g_thread_registry_mu);
    ZapThread **link = &g_thread_active;
    while (*link && *link != t) {
        link = &(*link)->active_next;
    }
    if (*link) {
        *link = t->active_next;
    }
    t->active_next = NULL;
    t->running = NULL;
    t->object = NULL;
    t->locals = NULL;
    zap_np_unlock(&g_thread_registry_mu);
    Waiter *x;
    while ((x = threading_q_pop(&t->wq_head, &t->wq_tail)) != NULL) {
        threading_coready(x);
    }
    zap_np_unlock(&t->mu);
    if (!daemon) {
        zap_np_lock(&g_live_mu);
        if (--g_live == 0) {
            pthread_cond_broadcast(&g_live_cv);
        }
        zap_np_unlock(&g_live_mu);
    }
}

void zap_thread_join(void *tp) {
    zap_check_cancel();
    ZapThread *t = (ZapThread *)tp;
    zap_np_lock(&t->mu);
    if (!thread_check_join(t)) {
        return;
    }
    if (t->done) {
        zap_race_mutex_acquire(t);
        zap_np_unlock(&t->mu);
        return;
    }
    if (threading_wait_ready(threading_park(&t->mu, &t->wq_head, &t->wq_tail, -1.0, NULL, 1))) {
        zap_race_mutex_acquire(t);
    }
}

/* Join with a timeout (seconds). 1 if the thread finished, 0 on timeout. */
int64_t zap_thread_join_timeout(void *tp, double secs) {
    zap_check_cancel();
    if (!threading_check_timeout(secs, 0)) {
        return 0;
    }
    ZapThread *t = (ZapThread *)tp;
    zap_np_lock(&t->mu);
    if (!thread_check_join(t)) {
        return 0;
    }
    if (t->done) {
        zap_race_mutex_acquire(t);
        zap_np_unlock(&t->mu);
        return 1;
    }
    int joined = copark_timed(&t->mu, &t->wq_head, &t->wq_tail, secs, NULL);
    if (joined) {
        zap_race_mutex_acquire(t);
    }
    return joined;
}

int64_t zap_thread_is_alive(void *tp) {
    ZapThread *t = (ZapThread *)tp;
    zap_np_lock(&t->mu);
    int64_t alive = (t->started && !t->done) ? 1 : 0;
    zap_np_unlock(&t->mu);
    return alive;
}

void zap_thread_lock_release(void *mp) {
    if (!mutex_unlock(mp, 1)) {
        threading_error(ZAP_EXC_RUNTIME_ERROR, "release unlocked lock");
    }
}

/* ---- Lock (non-reentrant) and timed acquire -------------------------------
 * Reuses the `sync.Mutex` runtime (direct handoff on unlock). The timed acquire
 * is handoff-compatible: a woken waiter observes `w.done` under the lock, so a
 * timeout that races the handoff still returns "acquired" rather than losing the
 * lock. */
int64_t zap_mutex_lock_timeout(void *mp, double secs) {
    zap_check_cancel();
    if (!threading_check_timeout(secs, 1)) {
        return 0;
    }
    if (secs == -1.0) {
        zap_mutex_lock(mp);
        return 1;
    }
    ZapMutex *m = (ZapMutex *)mp;
    void *self = thr_self_id();
    zap_np_lock(&m->mu);
    if (!m->locked) {
        m->locked = 1;
        m->owner = self;
        zap_np_unlock(&m->mu);
        zap_race_mutex_acquire(mp);
        return 1;
    }
    int got = copark_timed(&m->mu, &m->wq_head, &m->wq_tail, secs, self);
    if (got) {
        zap_race_mutex_acquire(mp);
    }
    return got;
}

int64_t zap_thread_lock_locked(void *mp) {
    ZapMutex *m = (ZapMutex *)mp;
    zap_np_lock(&m->mu);
    int locked = m->locked;
    zap_np_unlock(&m->mu);
    return locked;
}

/* ---- RLock: reentrant lock, owner-tracked ---------------------------------
 * The owner identity is the current coroutine's G (stable across a pinned
 * Thread's parks/migrations), or the OS thread for a non-coroutine (main). */
typedef struct {
    pthread_mutex_t mu;
    void *owner;               /* current holder id, or NULL if unheld          */
    int64_t count;             /* recursion depth                               */
    Waiter *wq_head, *wq_tail;
} ZapRLock;

static const ZapTypeDesc zap_desc_rlock = {(int64_t)sizeof(ZapRLock), ZAP_TD_ATOMIC, 0, NULL};

/* Reserved `owner` value during an unlock->wake handoff: the lock is not free
 * (racers, including the just-released holder, must park) but not yet claimed by
 * the woken waiter, which overwrites it with its own id. Aligned G pointers
 * and tagged non-null TLS addresses are both distinct from 1. */
#define ZAP_RLOCK_HANDOFF ((void *)(uintptr_t)1)

static void rlock_init(ZapRLock *r) {
    pthread_mutex_init(&r->mu, NULL);
    race_sync_reset(r);
    r->owner = NULL;
    r->count = 0;
    r->wq_head = r->wq_tail = NULL;
}

void *zap_rlock_new(void) {
    ZapRLock *r = (ZapRLock *)zap_obj(&zap_desc_rlock);
    rlock_init(r);
    return r;
}

static void rlock_acquire_depth(ZapRLock *r, int64_t depth, int cancellable) {
    if (cancellable) {
        zap_check_cancel();
    }
    void *self = thr_self_id();
    zap_np_lock(&r->mu);
    if (r->owner == self) {
        r->count += depth;
        zap_np_unlock(&r->mu);
        return;
    }
    if (r->owner == NULL) {
        zap_race_mutex_acquire(r);
        r->owner = self;
        r->count = depth;
        zap_np_unlock(&r->mu);
        return;
    }
    if (!threading_wait_ready(threading_park(&r->mu, &r->wq_head, &r->wq_tail,
                                             -1.0, NULL, cancellable))) {
        return;
    }
    /* Woken by a direct handoff from zap_rlock_unlock: owner is the HANDOFF
     * sentinel and count is already 1; claim it by stamping our id. */
    zap_np_lock(&r->mu);
    zap_race_mutex_acquire(r);
    r->owner = self;
    r->count = depth;
    zap_np_unlock(&r->mu);
}

void zap_rlock_lock(void *rp) { rlock_acquire_depth((ZapRLock *)rp, 1, 1); }

int64_t zap_rlock_trylock(void *rp) {
    ZapRLock *r = (ZapRLock *)rp;
    void *self = thr_self_id();
    zap_np_lock(&r->mu);
    int64_t got = 0;
    if (r->owner == self) {
        r->count++;
        got = 1;
    } else if (r->owner == NULL) {
        zap_race_mutex_acquire(r);
        r->owner = self;
        r->count = 1;
        got = 1;
    }
    zap_np_unlock(&r->mu);
    return got;
}

int64_t zap_rlock_lock_timeout(void *rp, double secs) {
    zap_check_cancel();
    if (!threading_check_timeout(secs, 1)) {
        return 0;
    }
    if (secs == -1.0) {
        zap_rlock_lock(rp);
        return 1;
    }
    ZapRLock *r = (ZapRLock *)rp;
    void *self = thr_self_id();
    zap_np_lock(&r->mu);
    if (r->owner == self || r->owner == NULL) {
        if (r->owner == NULL) {
            zap_race_mutex_acquire(r);
        }
        r->owner = self;
        r->count++;
        zap_np_unlock(&r->mu);
        return 1;
    }
    if (!copark_timed(&r->mu, &r->wq_head, &r->wq_tail, secs, NULL)) {
        return 0;
    }
    zap_np_lock(&r->mu);
    zap_race_mutex_acquire(r);
    r->owner = self;
    zap_np_unlock(&r->mu);
    return 1;
}

int64_t zap_thread_rlock_locked(void *rp) {
    ZapRLock *r = (ZapRLock *)rp;
    zap_np_lock(&r->mu);
    int locked = r->owner != NULL;
    zap_np_unlock(&r->mu);
    return locked;
}

/* Drop all reentrant acquisitions and hand off to the next acquirer. */
static void rlock_release_locked(ZapRLock *r) {
    zap_race_mutex_release(r);
    Waiter *nx = threading_q_pop(&r->wq_head, &r->wq_tail);
    if (nx) {
        r->owner = ZAP_RLOCK_HANDOFF;
        r->count = 1;
        threading_coready(nx);
    } else {
        r->owner = NULL;
        r->count = 0;
    }
}

void zap_rlock_unlock(void *rp) {
    ZapRLock *r = (ZapRLock *)rp;
    void *self = thr_self_id();
    zap_np_lock(&r->mu);
    if (r->owner != self) {
        zap_np_unlock(&r->mu);
        threading_error(ZAP_EXC_RUNTIME_ERROR, "cannot release un-acquired RLock");
        return;
    }
    if (--r->count == 0) {
        rlock_release_locked(r);
    }
    zap_np_unlock(&r->mu);
}

/* ---- Event: a latch; wait blocks until set --------------------------------- */
typedef struct {
    pthread_mutex_t mu;
    int is_set;
    Waiter *wq_head, *wq_tail;
} ZapEvent;

static const ZapTypeDesc zap_desc_event = {(int64_t)sizeof(ZapEvent), ZAP_TD_ATOMIC, 0, NULL};

void *zap_event_new(void) {
    ZapEvent *e = (ZapEvent *)zap_obj(&zap_desc_event);
    pthread_mutex_init(&e->mu, NULL);
    e->is_set = 0;
    e->wq_head = e->wq_tail = NULL;
    race_sync_reset(e);
    return e;
}

void zap_event_set(void *ep) {
    ZapEvent *e = (ZapEvent *)ep;
    zap_np_lock(&e->mu);
    zap_race_mutex_release(e);
    e->is_set = 1;
    Waiter *x;
    while ((x = threading_q_pop(&e->wq_head, &e->wq_tail)) != NULL) {
        sync_wake_observer(x);
    }
    zap_np_unlock(&e->mu);
}

void zap_event_clear(void *ep) {
    ZapEvent *e = (ZapEvent *)ep;
    zap_np_lock(&e->mu);
    e->is_set = 0;
    race_sync_reset(e);
    zap_np_unlock(&e->mu);
}

int64_t zap_event_is_set(void *ep) {
    ZapEvent *e = (ZapEvent *)ep;
    zap_np_lock(&e->mu);
    int64_t s = e->is_set ? 1 : 0;
    zap_np_unlock(&e->mu);
    return s;
}

void zap_event_wait(void *ep) {
    zap_check_cancel();
    ZapEvent *e = (ZapEvent *)ep;
    zap_np_lock(&e->mu);
    if (e->is_set) {
        zap_race_mutex_acquire(e);
        zap_np_unlock(&e->mu);
        return;
    }
    (void)threading_wait_ready(threading_park(&e->mu, &e->wq_head, &e->wq_tail, -1.0, NULL, 1));
}

int64_t zap_event_wait_timeout(void *ep, double secs) {
    zap_check_cancel();
    if (!threading_check_timeout(secs, 0)) {
        return 0;
    }
    ZapEvent *e = (ZapEvent *)ep;
    zap_np_lock(&e->mu);
    if (e->is_set) {
        zap_race_mutex_acquire(e);
        zap_np_unlock(&e->mu);
        return 1;
    }
    return copark_timed(&e->mu, &e->wq_head, &e->wq_tail, secs, NULL);
}

/* ---- Semaphore: counting ---------------------------------------------------
 * `release` hands a permit directly to a parked waiter (count stays spent), so
 * a woken `acquire` returns owning a permit with no re-check. */
typedef struct {
    pthread_mutex_t mu;
    int64_t count;
    int64_t bound; /* -1 for an unbounded semaphore */
    Waiter *wq_head, *wq_tail;
} ZapSem;

static const ZapTypeDesc zap_desc_sem = {(int64_t)sizeof(ZapSem), ZAP_TD_ATOMIC, 0, NULL};

static void *sem_new(int64_t n, int bounded) {
    if (n < 0) {
        threading_error(ZAP_EXC_VALUE_ERROR, "semaphore initial value must be nonnegative");
        return NULL;
    }
    ZapSem *s = (ZapSem *)zap_obj(&zap_desc_sem);
    pthread_mutex_init(&s->mu, NULL);
    s->count = n;
    s->bound = bounded ? n : -1;
    s->wq_head = s->wq_tail = NULL;
    race_sync_reset(s);
    return s;
}

void *zap_sem_new(int64_t n) { return sem_new(n, 0); }
void *zap_bounded_sem_new(int64_t n) { return sem_new(n, 1); }

void zap_sem_acquire(void *sp) {
    zap_check_cancel();
    ZapSem *s = (ZapSem *)sp;
    zap_np_lock(&s->mu);
    if (s->count > 0) {
        race_sem_acquire(s);
        s->count--;
        zap_np_unlock(&s->mu);
        return;
    }
    (void)threading_wait_ready(threading_park(&s->mu, &s->wq_head, &s->wq_tail, -1.0, NULL, 1));
}

int64_t zap_sem_acquire_timeout(void *sp, double secs) {
    zap_check_cancel();
    if (!threading_check_timeout(secs, 0)) {
        return 0;
    }
    ZapSem *s = (ZapSem *)sp;
    zap_np_lock(&s->mu);
    if (s->count > 0) {
        race_sem_acquire(s);
        s->count--;
        zap_np_unlock(&s->mu);
        return 1;
    }
    return copark_timed(&s->mu, &s->wq_head, &s->wq_tail, secs, NULL);
}

void zap_sem_release_n(void *sp, int64_t n) {
    if (n < 1) {
        threading_error(ZAP_EXC_VALUE_ERROR, "semaphore release count must be positive");
        return;
    }
    ZapSem *s = (ZapSem *)sp;
    zap_np_lock(&s->mu);
    if (s->bound >= 0 && n > s->bound - s->count) {
        zap_np_unlock(&s->mu);
        threading_error(ZAP_EXC_VALUE_ERROR, "semaphore released too many times");
        return;
    }
    if (n > INT64_MAX - s->count) {
        zap_np_unlock(&s->mu);
        threading_error(ZAP_EXC_OVERFLOW_ERROR, "semaphore permit count overflow");
        return;
    }
    while (n > 0) {
        Waiter *w = threading_q_pop(&s->wq_head, &s->wq_tail);
        if (!w) {
            break;
        }
        sync_wake_observer(w);
        n--;
    }
    race_sem_release(s, s->count, n);
    s->count += n;
    zap_np_unlock(&s->mu);
}

void zap_sem_release(void *sp) { zap_sem_release_n(sp, 1); }

/* ---- Condition: a wait queue and an owned Lock or RLock. ------------------
 * Acquire the queue mutex before releasing the condition lock to park. A
 * notifier holding that lock cannot miss the waiter. */
typedef struct {
    pthread_mutex_t mu;
    ZapRLock default_lock;
    void *external_lock;
    int is_plain_lock;
    Waiter *head, *tail;
} ZapCond;

static const int32_t zap_cond_ptrs[] = {(int32_t)offsetof(ZapCond, external_lock)};
static const ZapTypeDesc zap_desc_cond = {(int64_t)sizeof(ZapCond), ZAP_TD_PRECISE, 1,
                                         zap_cond_ptrs};

void *zap_cond_with_lock(void *lock, int64_t plain) {
    ZapCond *c = (ZapCond *)zap_obj(&zap_desc_cond);
    pthread_mutex_init(&c->mu, NULL);
    if (!lock) {
        rlock_init(&c->default_lock);
    }
    c->external_lock = lock;
    c->is_plain_lock = plain != 0;
    c->head = c->tail = NULL;
    return c;
}

void *zap_cond_new(void) { return zap_cond_with_lock(NULL, 0); }

static ZapRLock *cond_rlock(ZapCond *c) {
    return c->external_lock ? (ZapRLock *)c->external_lock : &c->default_lock;
}

static pthread_mutex_t *cond_lock_guard(ZapCond *c) {
    return c->is_plain_lock ? &((ZapMutex *)c->external_lock)->mu : &cond_rlock(c)->mu;
}

static int64_t cond_owned_depth(ZapCond *c, void *self) {
    if (c->is_plain_lock) {
        ZapMutex *m = (ZapMutex *)c->external_lock;
        return m->owner == self ? 1 : 0;
    }
    ZapRLock *r = cond_rlock(c);
    return r->owner == self ? r->count : 0;
}

static void cond_drop_locked(ZapCond *c, int all) {
    if (c->is_plain_lock) {
        mutex_release_locked((ZapMutex *)c->external_lock);
    } else {
        ZapRLock *r = cond_rlock(c);
        if (all || --r->count == 0) {
            rlock_release_locked(r);
        }
    }
}

static void cond_acquire_depth(ZapCond *c, int64_t depth, int cancellable) {
    if (c->is_plain_lock) {
        mutex_lock(c->external_lock, cancellable);
    } else {
        rlock_acquire_depth(cond_rlock(c), depth, cancellable);
    }
}

void zap_cond_acquire(void *cp) { cond_acquire_depth((ZapCond *)cp, 1, 1); }

int64_t zap_cond_acquire_timeout(void *cp, double secs) {
    ZapCond *c = (ZapCond *)cp;
    return c->is_plain_lock ? zap_mutex_lock_timeout(c->external_lock, secs)
                            : zap_rlock_lock_timeout(cond_rlock(c), secs);
}

void zap_cond_release(void *cp) {
    ZapCond *c = (ZapCond *)cp;
    void *self = thr_self_id();
    pthread_mutex_t *guard = cond_lock_guard(c);
    zap_np_lock(guard);
    if (!cond_owned_depth(c, self)) {
        zap_np_unlock(guard);
        threading_error(ZAP_EXC_RUNTIME_ERROR, "cannot release un-acquired condition lock");
        return;
    }
    cond_drop_locked(c, 0);
    zap_np_unlock(guard);
}

static int cond_wait(ZapCond *c, int timed, double secs) {
    void *self = thr_self_id();
    pthread_mutex_t *guard = cond_lock_guard(c);
    zap_np_lock(&c->mu);
    zap_np_lock(guard);
    int64_t depth = cond_owned_depth(c, self);
    if (!depth) {
        zap_np_unlock(guard);
        zap_np_unlock(&c->mu);
        threading_error(ZAP_EXC_RUNTIME_ERROR, "cannot wait on un-acquired lock");
        return 0;
    }
    cond_drop_locked(c, 1);
    zap_np_unlock(guard);
    ThreadWaitResult result = threading_park(&c->mu, &c->head, &c->tail,
                                             timed ? fmax(secs, 0.0) : -1.0, NULL, 1);
    cond_acquire_depth(c, depth, 0);
    return threading_wait_ready(result);
}

void zap_cond_wait(void *cp) { (void)cond_wait((ZapCond *)cp, 0, 0.0); }

int64_t zap_cond_wait_timeout(void *cp, double secs) {
    return threading_check_timeout(secs, 0) ? cond_wait((ZapCond *)cp, 1, secs) : 0;
}

void zap_threading_validate_timeout(double secs) { (void)threading_check_timeout(secs, 0); }

static void cond_notify_n(ZapCond *c, int64_t n, int all) {
    void *self = thr_self_id();
    pthread_mutex_t *guard = cond_lock_guard(c);
    zap_np_lock(&c->mu);
    zap_np_lock(guard);
    int owned = cond_owned_depth(c, self) != 0;
    zap_np_unlock(guard);
    if (!owned) {
        zap_np_unlock(&c->mu);
        threading_error(ZAP_EXC_RUNTIME_ERROR, "cannot notify on un-acquired lock");
        return;
    }
    while (all || n > 0) {
        Waiter *w = threading_q_pop(&c->head, &c->tail);
        if (!w) {
            break;
        }
        sync_wake_observer(w);
        if (!all) {
            n--;
        }
    }
    zap_np_unlock(&c->mu);
}

void zap_cond_notify(void *cp, int64_t n) { cond_notify_n((ZapCond *)cp, n, 0); }
void zap_cond_notify_all(void *cp) { cond_notify_n((ZapCond *)cp, 0, 1); }
