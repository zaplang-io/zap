/* zap runtime fragment: sync.inc.c -- one translation unit: #include'd by zaprt.c at a
 * fixed position (order is semantic). NOT a standalone TU; it relies on declarations
 * made earlier in zaprt.c (and may leave a preprocessor #if open for a later
 * fragment). Registered in crates/codegen/src/runtime_manifest.rs; see
 * crates/codegen/FOLDER_ARCHITECTURE.md for the add-a-fragment checklist.
 */
/* ===========================================================================
 * sync — coroutine synchronization primitives (ticket #103, D-0032)
 * ---------------------------------------------------------------------------
 * Mutex, WaitGroup, and Once, built on the scheduler's ONE park/wake primitive
 * (`copark`/`coready`) and `Waiter` queue (defined with the channel runtime
 * above) — exactly as channels and the netpoller do. A coroutine that blocks on
 * a contended lock, a `wait()`, or an in-flight `Once` therefore *parks its G
 * and frees its M* rather than tying up an OS thread (design/0005 "a blocked
 * coroutine parks its G"); a non-coroutine (main) thread falls back to a condvar
 * inside `copark` without consuming a worker M.
 *
 * Each handle is a GC object with an embedded `pthread_mutex_t` guarding its
 * small critical section plus a FIFO `Waiter` queue. The handle carries no
 * traced GC pointers of its own: the only pointers it holds are the wait-queue
 * head/tail, and every queued `Waiter` is a stack local of a blocked coroutine,
 * rooted via that coroutine's shadow chain (same arrangement as a channel's
 * send/recv queues, which `ZAP_TD_CHAN` likewise does not trace). So the
 * descriptors are `ZAP_TD_ATOMIC` — nothing inside to scan. The embedded mutex
 * is safe to address across a park because v1 Immix is non-moving (see the GC
 * header) — identical to a channel embedding its own `pthread_mutex_t`.
 *
 * Deferred (noted in the PR, D-0032 completeness): `RWMutex`, lock-free
 * `Atomic[T]` (needs the generic `sync.Atomic[int64]` surface + memory-model
 * atomic/fence lowering), and the exception-safe `with mu.lock():` /
 * `with wg.tracked():` guards (blocked on general context managers, D-0027;
 * `with` currently supports only `expect_raises`). Mutexes are non-reentrant
 * (re-locking deadlocks — a bug, per D-0032).
 * ========================================================================== */

/* Coroutine owners use an aligned G pointer across scheduler migrations.
 * Native callers use the address of an aligned TLS token with bit zero set,
 * so the two identity spaces are disjoint across pthread implementations. */
static __thread uintptr_t sync_native_owner;
static void *thr_self_id(void) {
    M *m = cur_m;
    if (m && m->current) {
        return m->current;
    }
    return (void *)((uintptr_t)&sync_native_owner | (uintptr_t)1);
}

/* ---- Mutex: non-reentrant, FIFO, parks the waiter --------------------------
 * `locked` is handed off directly on unlock: `unlock` dequeues one waiter and
 * wakes it *without clearing* `locked`, so the woken waiter owns the lock on
 * return from `copark` with no re-check and no acquire race. */
typedef struct {
    pthread_mutex_t mu;           /* guards `locked` + the wait queue           */
    int locked;                   /* 1 iff the lock is held                     */
    void *owner;                  /* used for Condition ownership              */
    Waiter *wq_head, *wq_tail;    /* coroutines/threads waiting to acquire      */
} ZapMutex;

static const ZapTypeDesc zap_desc_mutex = {(int64_t)sizeof(ZapMutex), ZAP_TD_ATOMIC, 0, NULL};

void *zap_mutex_new(void) {
    ZapMutex *m = (ZapMutex *)zap_obj(&zap_desc_mutex);
    pthread_mutex_init(&m->mu, NULL);
    m->locked = 0;
    m->owner = NULL;
    m->wq_head = m->wq_tail = NULL;
    race_sync_reset(m);
    return m;
}

static void mutex_lock(void *mp, int cancellable) {
    if (cancellable) {
        zap_check_cancel();
    }
    ZapMutex *m = (ZapMutex *)mp;
    void *self = thr_self_id();
    zap_np_lock(&m->mu);
    if (!m->locked) {
        m->locked = 1;
        m->owner = self;
        zap_np_unlock(&m->mu);
        /* --race: acquire edge — join the lock's published clock into this
         * coroutine's vector clock (#678). The previous holder's `unlock`
         * published under the real mutex, so the edge is ordered. */
        zap_race_mutex_acquire(mp);
        return;
    }
    if (threading_wait_ready(threading_park(&m->mu, &m->wq_head, &m->wq_tail,
                                            -1.0, self, cancellable))) {
        zap_race_mutex_acquire(mp);
    }
}

void zap_mutex_lock(void *mp) { mutex_lock(mp, 1); }

/* Try to acquire without blocking: 1 on success, 0 if already held. */
int64_t zap_mutex_trylock(void *mp) {
    ZapMutex *m = (ZapMutex *)mp;
    void *self = thr_self_id();
    zap_np_lock(&m->mu);
    int64_t got = !m->locked;
    if (got) {
        m->locked = 1;
        m->owner = self;
    }
    zap_np_unlock(&m->mu);
    if (got) {
        zap_race_mutex_acquire(mp);
    }
    return got;
}

static void mutex_release_locked(ZapMutex *m) {
    /* Publish the release clock before a waiter can acquire the lock. */
    zap_race_mutex_release(m);
    Waiter *nx = threading_q_pop(&m->wq_head, &m->wq_tail);
    if (nx) {
        m->owner = (void *)(uintptr_t)nx->val;
        threading_coready(nx);
    } else {
        m->locked = 0;
        m->owner = NULL;
    }
}

static int mutex_unlock(void *mp, int require_locked) {
    ZapMutex *m = (ZapMutex *)mp;
    zap_np_lock(&m->mu);
    if (!m->locked && require_locked) {
        zap_np_unlock(&m->mu);
        return 0;
    }
    mutex_release_locked(m);
    zap_np_unlock(&m->mu);
    return 1;
}

void zap_mutex_unlock(void *mp) { (void)mutex_unlock(mp, 0); }

/* ---- WaitGroup: the primary join for fire-and-forget `spawn`s (D-0032) -----
 * `wait()` parks until the counter returns to 0. `done()` is `add(-1)`. A
 * counter update that would underflow or overflow leaves the count intact. */
typedef struct {
    pthread_mutex_t mu;
    int64_t count;
    Waiter *wq_head, *wq_tail;    /* coroutines/threads blocked in `wait()`     */
} ZapWaitGroup;

static const ZapTypeDesc zap_desc_waitgroup = {(int64_t)sizeof(ZapWaitGroup), ZAP_TD_ATOMIC, 0,
                                               NULL};

void *zap_waitgroup_new(void) {
    ZapWaitGroup *w = (ZapWaitGroup *)zap_obj(&zap_desc_waitgroup);
    pthread_mutex_init(&w->mu, NULL);
    w->count = 0;
    w->wq_head = w->wq_tail = NULL;
    race_sync_reset(w);
    return w;
}

void zap_waitgroup_add(void *wp, int64_t n) {
    ZapWaitGroup *w = (ZapWaitGroup *)wp;
    zap_np_lock(&w->mu);
    if (n < -w->count || n > INT64_MAX - w->count) {
        zap_np_unlock(&w->mu);
        const char *message = n < 0 ? "negative WaitGroup counter" : "WaitGroup counter overflow";
        zap_panic_typed(n < 0 ? ZAP_EXC_VALUE_ERROR : ZAP_EXC_OVERFLOW_ERROR,
                        zap_str_new(message, (int64_t)strlen(message)));
        return;
    }
    w->count += n;
    /* --race: a `done()` (decrement) is a release — publish the caller's clock
     * into the group so every `wait()` that returns observes it. Done under
     * `w->mu` and before any `coready` below, so the publish happens-before a
     * woken waiter's acquire (#679). An incrementing `add` carries no edge. */
    if (n < 0) {
        zap_race_wg_release(wp);
    }
    if (w->count == 0) {
        /* Release every waiter; each returns from its `copark`. */
        Waiter *x;
        while ((x = threading_q_pop(&w->wq_head, &w->wq_tail)) != NULL) {
            threading_coready(x);
        }
    }
    zap_np_unlock(&w->mu);
}

void zap_waitgroup_done(void *wp) { zap_waitgroup_add(wp, -1); }

static int waitgroup_wait(void *wp, double secs) {
    zap_check_cancel();
    ZapWaitGroup *w = (ZapWaitGroup *)wp;
    zap_np_lock(&w->mu);
    if (w->count == 0) {
        zap_race_wg_acquire(wp);
        zap_np_unlock(&w->mu);
        return 1;
    }
    int ready = threading_wait_ready(threading_park(&w->mu, &w->wq_head, &w->wq_tail, secs, NULL, 1));
    if (ready) {
        zap_race_wg_acquire(wp);
    }
    return ready;
}

void zap_waitgroup_wait(void *wp) { (void)waitgroup_wait(wp, -1.0); }

int64_t zap_waitgroup_wait_timeout(void *wp, double secs) {
    return threading_check_timeout(secs, 0) && waitgroup_wait(wp, fmax(secs, 0.0));
}

/* ---- Once: publish a successful initializer once, retry after failure. ----
 * Raw callers own the begin/end/abort lifecycle. Use the callable API to
 * guarantee abort on unwind. */
typedef struct {
    pthread_mutex_t mu;
    int done;
    void *owner;
    Waiter *wq_head, *wq_tail;
} ZapOnce;

static const ZapTypeDesc zap_desc_once = {(int64_t)sizeof(ZapOnce), ZAP_TD_ATOMIC, 0, NULL};

void *zap_once_new(void) {
    ZapOnce *o = (ZapOnce *)zap_obj(&zap_desc_once);
    pthread_mutex_init(&o->mu, NULL);
    o->done = 0;
    o->owner = NULL;
    o->wq_head = o->wq_tail = NULL;
    race_sync_reset(o);
    return o;
}

int64_t zap_once_begin(void *op) {
    zap_check_cancel();
    ZapOnce *o = (ZapOnce *)op;
    void *self = thr_self_id();
    for (;;) {
        zap_np_lock(&o->mu);
        if (o->done || !o->owner) {
            int64_t initialize = !o->done;
            if (initialize) {
                o->owner = self;
            }
            /* Also acquire a failed winner's writes before retrying. */
            zap_race_once_acquire(op);
            zap_np_unlock(&o->mu);
            return initialize;
        }
        if (o->owner == self) {
            zap_np_unlock(&o->mu);
            const char message[] = "recursive Once initialization";
            zap_panic_typed(ZAP_EXC_RUNTIME_ERROR, zap_str_new(message, sizeof message - 1));
            return 0;
        }
        if (!threading_wait_ready(threading_park(&o->mu, &o->wq_head, &o->wq_tail, -1.0, NULL, 1))) {
            return 0;
        }
        zap_check_cancel();
    }
}

static void once_finish(ZapOnce *o, int success) {
    zap_np_lock(&o->mu);
    if (o->owner != thr_self_id()) {
        zap_np_unlock(&o->mu);
        const char message[] = "Once completion requires the current initializer";
        zap_panic_typed(ZAP_EXC_RUNTIME_ERROR, zap_str_new(message, sizeof message - 1));
        return;
    }
    zap_race_once_release(o);
    o->done = success;
    o->owner = NULL;
    Waiter *w;
    while ((w = threading_q_pop(&o->wq_head, &o->wq_tail)) != NULL) {
        threading_coready(w);
    }
    zap_np_unlock(&o->mu);
}

void zap_once_end(void *op) { once_finish(op, 1); }
void zap_once_abort(void *op) { once_finish(op, 0); }

/* Readers share the lock. Writers are handed ownership in FIFO order before
 * queued readers, so a continuous stream of readers cannot starve a writer. */
typedef struct {
    pthread_mutex_t mu;
    int64_t readers;
    int writer;
    Waiter *read_head, *read_tail;
    Waiter *write_head, *write_tail;
} ZapRWMutex;

static const ZapTypeDesc zap_desc_rwmutex = {
    (int64_t)sizeof(ZapRWMutex), ZAP_TD_ATOMIC, 0, NULL
};

void *zap_rwmutex_new(void) {
    ZapRWMutex *rw = (ZapRWMutex *)zap_obj(&zap_desc_rwmutex);
    pthread_mutex_init(&rw->mu, NULL);
    rw->readers = 0;
    rw->writer = 0;
    rw->read_head = rw->read_tail = rw->write_head = rw->write_tail = NULL;
    race_sync_reset(rw);
    race_sync_reset(&rw->readers);
    return rw;
}

/* Called with mu held. A reader observes preceding writers. Only writers
 * observe the clock accumulated by readers, so readers remain unordered. */
static void rwmutex_wake(ZapRWMutex *rw) {
    if (rw->writer) {
        return;
    }
    if (rw->readers == 0) {
        Waiter *writer = threading_q_pop(&rw->write_head, &rw->write_tail);
        if (writer) {
            rw->writer = 1;
            threading_coready(writer);
            return;
        }
    }
    if (rw->write_head) {
        return;
    }
    Waiter *reader;
    while ((reader = threading_q_pop(&rw->read_head, &rw->read_tail)) != NULL) {
        rw->readers++;
        threading_coready(reader);
    }
}

void zap_rwmutex_rlock(void *rwp) {
    zap_check_cancel();
    ZapRWMutex *rw = (ZapRWMutex *)rwp;
    zap_np_lock(&rw->mu);
    if (!rw->writer && !rw->write_head) {
        rw->readers++;
        zap_np_unlock(&rw->mu);
    } else if (!threading_wait_ready(threading_park(&rw->mu, &rw->read_head, &rw->read_tail,
                                                    -1.0, NULL, 1))) {
        return;
    }
    zap_race_mutex_acquire(rw);
}

void zap_rwmutex_wlock(void *rwp) {
    zap_check_cancel();
    ZapRWMutex *rw = (ZapRWMutex *)rwp;
    zap_np_lock(&rw->mu);
    if (!rw->writer && rw->readers == 0) {
        rw->writer = 1;
        zap_np_unlock(&rw->mu);
    } else {
        ThreadWaitResult result = threading_park(&rw->mu, &rw->write_head, &rw->write_tail,
                                                 -1.0, NULL, 1);
        if (result != THREAD_WAIT_READY) {
            zap_np_lock(&rw->mu);
            rwmutex_wake(rw);
            zap_np_unlock(&rw->mu);
            (void)threading_wait_ready(result);
            return;
        }
    }
    zap_race_mutex_acquire(rw);
    zap_race_mutex_acquire(&rw->readers);
}

void zap_rwmutex_runlock(void *rwp) {
    ZapRWMutex *rw = (ZapRWMutex *)rwp;
    zap_np_lock(&rw->mu);
    if (rw->readers == 0) {
        zap_np_unlock(&rw->mu);
        const char message[] = "cannot release an unheld RWMutex read lock";
        zap_panic_typed(ZAP_EXC_RUNTIME_ERROR, zap_str_new(message, sizeof message - 1));
        return;
    }
    zap_race_mutex_release(&rw->readers);
    rw->readers--;
    rwmutex_wake(rw);
    zap_np_unlock(&rw->mu);
}

void zap_rwmutex_wunlock(void *rwp) {
    ZapRWMutex *rw = (ZapRWMutex *)rwp;
    zap_np_lock(&rw->mu);
    if (!rw->writer) {
        zap_np_unlock(&rw->mu);
        const char message[] = "cannot release an unheld RWMutex write lock";
        zap_panic_typed(ZAP_EXC_RUNTIME_ERROR, zap_str_new(message, sizeof message - 1));
        return;
    }
    zap_race_mutex_release(rw);
    rw->writer = 0;
    rwmutex_wake(rw);
    zap_np_unlock(&rw->mu);
}
