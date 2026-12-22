/* Minimal Zap runtime (Phase 1).
 *
 * String entry points per design/RUNTIME-ABI.md, and a two-word string object
 * { len, data }. Heap allocation routes through the conservative Boehm
 * collector (ticket #20, D-0009): `GC_MALLOC` for objects that may hold
 * pointers (scanned) and `GC_MALLOC_ATOMIC` for pointer-free byte buffers. The
 * collector is initialized once at startup via a constructor; it scans the
 * stack, registers and globals, so no stack maps or safepoints are needed. The
 * type-descriptor header from the ABI is added when reflection / precise GC
 * land. */
/* ===========================================================================
 * Platform detection (ticket #199, platform epic #158 / Area A5). The runtime
 * is POSIX/Linux-x86_64 today; Windows support is being built out across the
 * Area-A sub-tickets. This block classifies the target and, on Windows, fails
 * the compile with an authoritative, up-to-date map of the remaining gaps so
 * the port is never *silently* broken — the A5 toolchain (this ticket) wires
 * the build/link path and the A1 context-switch seam below, but the runtime
 * itself cannot fully compile for Windows until A1/A2/A3/A4 land.
 *
 * Note: this `zaprt.c` is compiled by `cc`/MinGW only at *program link* time
 * (see build_executable in lib.rs); it is NOT compiled by `cargo build` of the
 * compiler crates. With A1/A2/A3/A4/A5 and now the Immix GC port (I#218) landed,
 * it compiles and links on Windows under BOTH collectors; the `windows-runtime`
 * CI job proves this by building + running the integration harness under each. */
/* The Darwin SDK gates its ucontext declarations on _XOPEN_SOURCE.
 * Keep Darwin extensions available for the rest of the runtime. */
#if defined(__APPLE__)
#ifndef _XOPEN_SOURCE
#define _XOPEN_SOURCE 700
#endif
#ifndef _DARWIN_C_SOURCE
#define _DARWIN_C_SOURCE 1
#endif
#endif
#if defined(_WIN32)
#define ZAP_PLATFORM_WINDOWS 1
#else
#define ZAP_PLATFORM_POSIX 1
#endif

/* AddressSanitizer detection, normalized to one macro. GCC defines
 * __SANITIZE_ADDRESS__; clang exposes it only through __has_feature. The nested
 * form is deliberate: a bare `__has_feature(...)` in a `#if` is a syntax error
 * on compilers that do not define it, so it is reached only when it exists. */
#if defined(__SANITIZE_ADDRESS__)
#define ZAP_ASAN 1
#elif defined(__has_feature)
#if __has_feature(address_sanitizer)
#define ZAP_ASAN 1
#endif
#endif

/* Windows now builds under BOTH collectors. gc-boehm (the conservative fallback)
 * landed with A5/A1/A2/A3/A4; the precise Immix collector — Zap's DEFAULT — is
 * ported to Windows by I#218 (I#158/A-GC): its aligned-block heap in
 * zapgc.inc.c uses `_aligned_malloc`/`_aligned_free` on Windows (the seam there;
 * the allocator never used mmap, so there is no VirtualAlloc reserve/commit
 * layer to carry). The former `#error` that blocked ZAP_GC_IMMIX on Windows is
 * therefore retired. See design/0016-platform-1.0.md. */

/* Python.h must precede the standard headers (it sets feature-test macros).
 * Embedding CPython backs the Python interop (ticket #27, D-0012); the compile
 * flags come from `pkg-config --cflags python3-embed` (see build_executable),
 * and the dev container / CI provide `python3-dev`. (Windows v1 gates CPython
 * off — see build_executable — so this is a POSIX-era dependency; the Windows
 * gate above halts the compile before here regardless.) */
/* CPython embedding is gated OFF for Windows v1 (I#198): there is no reliable
 * `python3-embed.pc` under MinGW-w64, so build_executable omits the CPython
 * cflags/libs on Windows and the `import python` entry points below become
 * catchable-error stubs. Guard the header so the TU compiles without Python.h. */
/* CPython embedding is enabled on POSIX, UNLESS the portable build profile is
 * selected (`zap build --portable` / `ZAP_PORTABLE=1`, I#287): that profile
 * drops libpython so the program is self-contained and statically linkable, and
 * runs on minimal / older-glibc distros such as Amazon Linux 2023 (the AWS
 * `provided.al2023` Lambda base). build_executable then passes `-DZAP_NO_CPYTHON`
 * and omits the `pkg-config python3-embed` cflags/libs, so the `import python`
 * entry points below become the same catchable-error stubs Windows v1 (I#198)
 * uses. Guard the header so the TU still compiles without Python.h. */
#if defined(ZAP_PLATFORM_POSIX) && !defined(ZAP_NO_CPYTHON)
#define ZAP_HAVE_CPYTHON 1
#define PY_SSIZE_T_CLEAN
#include <Python.h>
#endif

/* `NULL` / `size_t` for the code between here and the standard-header block
 * below (e.g. the precise-Immix `GC_get_my_stackbottom` shim). When CPython is
 * embedded, `<Python.h>` above already pulls these in; when it is NOT — the
 * portable profile (`-DZAP_NO_CPYTHON`, I#287) or Windows v1 (I#198) — nothing
 * has yet, so include the freestanding `<stddef.h>` explicitly. It defines no
 * feature-test-gated declarations, so it is safe before the other headers (the
 * "Python.h must precede the standard headers" ordering above is unaffected). */
#include <stddef.h>

#ifndef ZAP_GC_IMMIX
/* `GC_THREADS` must be defined before <gc.h> so the collector is built/used in
 * its thread-aware mode (ticket #25, D-0009/D-0013): it then knows about every
 * coroutine OS thread and scans each one's stack and registers, so live objects
 * reachable only from a running or suspended coroutine are never collected. The
 * coroutine runtime starts threads with `GC_pthread_create` (declared by <gc.h>
 * in this mode) so the collector registers them automatically; channels block
 * on pthread mutex/condvars. The dev container's `libgc-dev` has thread
 * support, and the program links `-lpthread` (see build_executable). */
#define GC_THREADS
#if defined(_WIN32)
/* On Windows, `GC_THREADS` alone selects bdwgc's native-Win32-threads model, under
 * which <gc.h> does NOT declare the `GC_pthread_*` wrappers (gc_config_macros.h:
 * GC_PTHREADS is gated on `!GC_WIN32_THREADS || GC_WIN32_PTHREADS`). The runtime
 * creates coroutine/worker threads with `GC_pthread_create` and links winpthreads
 * (`-lpthread`), so request bdwgc's pthreads-on-Win32 model — this declares the
 * wrappers and makes the collector register each winpthreads thread for stack
 * scanning. MSYS2's `mingw-w64-x86_64-gc` is built with POSIX (winpthreads)
 * thread support, so the wrappers also link. (I#198 / A4.) */
#define GC_WIN32_PTHREADS
#endif
#include <gc.h>
#include <gc/gc_mark.h>
#else
/* Precise Immix GC build (ticket #48, design/0008-precise-gc.md): no Boehm. The
 * scheduler's conservative-GC hooks below (thread registration, stack-bottom
 * tracking, the alloc lock) become inert shims — the precise collector finds
 * roots via the per-coroutine shadow stack, so it needs neither stack scanning
 * nor bdwgc's pthread wrappers. The collector itself is #included at the bottom
 * of this file. */
#include <stdint.h>
#define GC_pthread_create pthread_create
#define GC_pthread_join pthread_join
#define GC_pthread_detach pthread_detach
#define GC_call_with_alloc_lock(fn, arg) ((fn)(arg))
struct GC_stack_base {
    void *mem_base;
};
static void *GC_get_my_stackbottom(struct GC_stack_base *sb) {
    sb->mem_base = NULL;
    return NULL;
}
#endif
#include <complex.h> /* #2247: double _Complex / creal / cimag — the array[complex128] FFI probe */
#include <math.h>
#include <pthread.h>
#include <stdint.h>
/* ucontext (getcontext/makecontext/swapcontext) backs the M:N scheduler's
 * green-thread context switch (ticket #47). Validated on Linux x86_64 and
 * aarch64 (CI, ticket #204); see the scheduler block below for the arch note.
 * POSIX-only: Windows has no ucontext — the A1 context-switch seam
 * (zap_ctx_swap/zap_ctx_make, defined just before the scheduler section) wraps
 * it here and is replaced by a hand-written asm backend on Windows (I#195). */
#if defined(ZAP_PLATFORM_POSIX)
#include <sys/mman.h>
#include <ucontext.h>
#endif
#include <stdio.h>
#include <stdarg.h> /* va_list for the variadic zap_select (D-0031) */
#include <stdlib.h>
#include <string.h>
#include <time.h>   /* clock_gettime for the scheduler idle wait (#47) */
#include <unistd.h> /* sysconf(_SC_NPROCESSORS_ONLN) for the M count (#47) */
#include <signal.h> /* SIGURG / sigaction / pthread_kill: async preemption (#172) */
#include <setjmp.h> /* zap_repl_call: catch an uncaught exception at a REPL entry (I#159) */
#if defined(__linux__)
#include <sys/syscall.h> /* SYS_gettid */
#include <sys/random.h> /* getentropy for the per-process hash seed (#1064) */
#endif

#if defined(ZAP_PLATFORM_WINDOWS)
/* Windows system headers (platform epic #158 / Area A4, I#198). The POSIX
 * subsystems the runtime is built on — process/fs/env (#97), the TCP sockets the
 * netpoller drives (#104), the CSPRNG (#105), and the A3 signal/preempt/fault
 * primitives (#197) — reach Win32 here, behind the `ZAP_PLATFORM_WINDOWS` seam,
 * keeping the POSIX branches byte-for-byte unchanged. `<winsock2.h>` MUST precede
 * `<windows.h>` (otherwise the legacy `<winsock.h>` it pulls in clashes), and
 * WIN32_LEAN_AND_MEAN / NOMINMAX keep windows.h from defining `min`/`max` and the
 * GDI surface that would collide with runtime identifiers. winpthreads provides
 * `<pthread.h>` and a native-HANDLE accessor used by the preempt monitor. */
#define WIN32_LEAN_AND_MEAN 1
#define NOMINMAX 1
#define NOGDI 1
#include <winsock2.h>
#include <ws2tcpip.h>
#include <windows.h>
#include <bcrypt.h>
#include <direct.h> /* _getcwd / _chdir / _mkdir / _rmdir                        */
#include <io.h>     /* _open / _read / _write / _close / _lseeki64 / _access     */
#include <process.h> /* _getpid                                                  */
#include <sys/stat.h>
#include <sys/types.h>
/* A3 (I#197) Windows primitives, implemented in the self-contained zap_win_a3.c
 * and wired into the scheduler/#77 signal/fault sections below (I#198). Declared
 * here, before the first use (the preempt monitor, the signal section, and the
 * per-worker fault headroom in worker_main). */
extern void (*zap_win_preempt_target)(void);
extern int zap_win_preempt_try(void *hthread, uintptr_t lo, uintptr_t hi,
                               volatile int *no_preempt, volatile LONG *in_hijack);
extern void (*zap_win_fault_describe)(char *buf, size_t n);
extern void (*zap_win_stack_fault)(uintptr_t addr);
extern void zap_win_install_fault_filter(void);
extern void zap_win_fault_thread_init(void);
extern int (*zap_win_console_deliver)(int signo);
extern int zap_win_console_install(void);
extern void zap_win_console_uninstall(void);

/* The Zap `Signal` prelude enum uses the Linux signal numbers as its
 * discriminants (crates/syntax/src/parser.rs), and codegen emits those values;
 * the #77 dispatch tables are indexed by them. MinGW-w64's <signal.h> defines a
 * small, differently-numbered subset (SIGINT/SIGILL/SIGFPE/SIGSEGV/SIGTERM happen
 * to match Linux). Define the remaining names to their LINUX values so the signal
 * section compiles and the table indexing stays consistent with codegen; the
 * Windows-reachable subset is only SIGINT/SIGQUIT/SIGTERM (console events, see
 * zap_win_a3.c), and every other discriminant is inert on Windows. */
#ifndef SIGHUP
#define SIGHUP 1
#endif
#ifndef SIGQUIT
#define SIGQUIT 3
#endif
#ifndef SIGBUS
#define SIGBUS 7
#endif
#ifndef SIGKILL
#define SIGKILL 9
#endif
#ifndef SIGUSR1
#define SIGUSR1 10
#endif
#ifndef SIGUSR2
#define SIGUSR2 12
#endif
#ifndef SIGPIPE
#define SIGPIPE 13
#endif
#ifndef SIGALRM
#define SIGALRM 14
#endif
#ifndef SIGCHLD
#define SIGCHLD 17
#endif
#ifndef SIGCONT
#define SIGCONT 18
#endif
#ifndef SIGSTOP
#define SIGSTOP 19
#endif
#ifndef SIGTSTP
#define SIGTSTP 20
#endif
#ifndef SIGURG
#define SIGURG 23
#endif
#ifndef SIGPROF
#define SIGPROF 27
#endif
#ifndef SIGWINCH
#define SIGWINCH 28
#endif
#endif

/* Portable setenv (I#198): POSIX has setenv(name, value, overwrite); the MSVCRT
 * MinGW-w64 links against has no setenv, so route Windows through _putenv_s with
 * the same overwrite semantics. Returns 0 on success, non-zero on failure. Used
 * by the scheduler's MAXPROCS seed and os.setenv. */
static int zap_setenv_compat(const char *name, const char *value, int overwrite) {
#if defined(ZAP_PLATFORM_WINDOWS)
    if (!overwrite && getenv(name) != NULL) {
        return 0;
    }
    return _putenv_s(name, value);
#else
    return setenv(name, value, overwrite);
#endif
}

#if defined(ZAP_PLATFORM_WINDOWS)
/* POSIX reentrant time helpers the datetime section (#99) uses. MinGW-w64 ships
 * the MSVCRT *_s variants (note the reversed argument order) and _mkgmtime for
 * the timegm glibc extension; alias them so the shared civil-time code compiles
 * unchanged. */
static struct tm *zap_win_localtime_r(const time_t *t, struct tm *out) {
    return localtime_s(out, t) == 0 ? out : NULL;
}
static struct tm *zap_win_gmtime_r(const time_t *t, struct tm *out) {
    return gmtime_s(out, t) == 0 ? out : NULL;
}
#define localtime_r zap_win_localtime_r
#define gmtime_r zap_win_gmtime_r
#define timegm _mkgmtime
#endif

/* PCRE2, 8-bit code units (ticket #23, D-0010). Must be defined before the
 * header so the `pcre2_*` names resolve to the 8-bit API. Linked with
 * `-lpcre2-8` (see build_executable). Gated OFF with `-DZAP_NO_PCRE2` (#853)
 * when the program never reaches the regex seam: the `zap_regex_*` entry points
 * below become catchable-error stubs and no libpcre2 is linked, so this header
 * must not be required in that build. */
#if !defined(ZAP_NO_PCRE2)
#define PCRE2_CODE_UNIT_WIDTH 8
#include <pcre2.h>
#endif

/* System zlib (ticket #106, D-0060): DEFLATE with the zlib (RFC 1950, Adler-32)
 * and gzip (RFC 1952, ISO CRC32) wrappers, plus the crc32/adler32 checksums.
 * Linked with `-lz` (see build_executable); the dev container / CI provide
 * `zlib1g-dev` and it ships on macOS. The zlib/gzip section lives at the bottom
 * of this file. Gated OFF with `-DZAP_NO_ZLIB` (#853) when the program never
 * reaches the zlib/gzip seam: those entry points become catchable-error stubs
 * and no libz is linked. */
#if !defined(ZAP_NO_ZLIB)
#include <zlib.h>
#endif

/* ===========================================================================
 * GC abstraction (ticket #48). The runtime and codegen allocate through a
 * small, GC-agnostic surface so the Boehm (default) and precise Immix
 * (`gc-immix`) collectors are interchangeable behind the same call sites:
 *
 *   zap_alloc_desc(desc) — a fixed-size object described by `desc` (codegen
 *       structs, and the runtime's own collection headers).
 *   zap_obj(desc)        — runtime-internal alias of zap_alloc_desc.
 *   zap_buf(n)           — an n-byte leaf buffer with no pointers (string data,
 *       numeric array data, and container element/entry buffers, whose pointer
 *       interiors the owning container traces precisely under Immix).
 *   zap_ptrbuf(n)        — an n-byte buffer that MAY hold pointer words. Under
 *       Boehm it is conservatively scanned; under Immix the owning container
 *       traces it precisely, so it is allocated as a leaf.
 *
 * The TypeDesc is the shared layout contract: codegen emits one per user struct
 * (kind PRECISE with the pointer field byte-offsets); the runtime defines the
 * CONTAINER descriptors below. Both collectors read `.size`; only Immix reads
 * the trace fields. The kind codes are shared so both builds compile. */
typedef struct ZapTypeDesc {
    int64_t size;               /* payload bytes for a fixed-size object        */
    int32_t kind;               /* ZAP_TD_* (see below)                         */
    int32_t n_ptrs;             /* PRECISE: number of pointer offsets           */
    const int32_t *ptr_offsets; /* PRECISE: pointer field byte offsets in payload */
    /* Stable runtime type identity (Any epic #1724, locked #7). `type_id` is a
     * name-hash computed exactly like a custom exception's type-id
     * (`crates/ir/src/lower.rs` `custom_exception_type_id`: FNV-1a, masked to 61
     * bits, +1024). `name` is the human type name. Both are per-type static costs
     * carried on the descriptor itself (not a side table), shared by both GC
     * builds and by codegen's emitted descriptors. Within a whole-program AOT
     * binary, pointer identity of the descriptor *is* type identity (so unbox is a
     * single pointer compare); `type_id` is reserved for a future cross-TU /
     * dynamic-loading need and is NOT consumed by v1 dispatch. Appended at the END
     * so older positional initializers that omit them remain valid (the omitted
     * fields zero-initialise: `type_id == 0`, `name == NULL`). */
    uint64_t type_id;
    const char *name;
} ZapTypeDesc;

enum {
    ZAP_TD_PRECISE = 0,
    ZAP_TD_ATOMIC = 1,
    ZAP_TD_LIST = 2,
    ZAP_TD_DICT = 3,
    ZAP_TD_SET = 4,
    ZAP_TD_HEAP = 5,
    ZAP_TD_CHAN = 6,
    ZAP_TD_ARRAY = 7,
    ZAP_TD_GSTACK = 8,
    ZAP_TD_MATCH = 9,  /* ZapMatch (regex): groups/names buffers of ZapStr*     */
    ZAP_TD_SCOPE = 10, /* Scope: excs buffer of ZapStr* pending failures        */
    ZAP_TD_ATOMICARRAY = 11, /* ZapAtomicArray: slots buffer of CAS-able words  */
    ZAP_TD_DEQUE = 12, /* ZapDeque: ring buffer of element words (#983)         */
    ZAP_TD_BYTEARRAY = 13, /* ZapByteArray: {len,cap,data}; forward the atomic data slot (#1385) */
    /* Any epic #1724. A tagged-inline `Any` scalar leaf (`bool`/`char`/`int*`/
     * `float*`): its value is stored INLINE in the `Any`'s `data` word, never
     * heap-allocated, so an `Any` slot bearing this descriptor carries NO heap
     * pointer and the tracer must skip its `data` word. These descriptors are
     * never stamped into a heap object's header (there is no SCALAR heap object);
     * they only appear as an `Any`'s `desc`. */
    ZAP_TD_SCALAR = 14,
    /* Any epic #1724. The `None` leaf: an `Any` bearing the none-descriptor spans
     * "no value" (so `Optional[Any]` is redundant). Like a scalar leaf, its `data`
     * word carries no heap pointer and the tracer skips it. */
    ZAP_TD_NONE = 15,
    /* Any epic #1724. A boxed `Any` pair `{ const ZapTypeDesc* desc, void* data }`
     * materialised as its own heap cell (e.g. a `list[Any]` element word points at
     * one). The tracer skips word 0 (`desc` is a static global, like an interface
     * `itable`) and consults it to decide whether word 1 (`data`) is a heap
     * pointer to trace/relocate or an inline scalar to skip. */
    ZAP_TD_ANY = 16
};

/* Runtime-internal container descriptors (defined at the bottom of this file). */
extern const ZapTypeDesc zap_desc_atomic;
extern const ZapTypeDesc zap_desc_list;
extern const ZapTypeDesc zap_desc_dict;
extern const ZapTypeDesc zap_desc_set;
extern const ZapTypeDesc zap_desc_heap;
extern const ZapTypeDesc zap_desc_chan;
extern const ZapTypeDesc zap_desc_array;
extern const ZapTypeDesc zap_desc_scope;
extern const ZapTypeDesc zap_desc_gstack;
extern const ZapTypeDesc zap_desc_strobj;  /* ZapStr header (one ptr: data)     */
extern const ZapTypeDesc zap_desc_matchobj;
extern const ZapTypeDesc zap_desc_pyobj;
extern const ZapTypeDesc zap_desc_gobj;    /* scheduler G (precise)             */
extern const ZapTypeDesc zap_desc_ptrs;    /* a generic array-of-pointers buffer */
extern const ZapTypeDesc zap_desc_sigsub;  /* SigSub: {next, chan} (ticket #77)  */
extern const ZapTypeDesc zap_desc_atomicarray; /* AtomicArray[T] (#844)           */
extern const ZapTypeDesc zap_desc_bytearray; /* ZapByteArray (#1385): {len,cap,data} */
extern const ZapTypeDesc zap_desc_ctxvar;  /* ContextVar[T] key object (#1237)   */
extern const ZapTypeDesc zap_desc_ctxnode; /* ContextVar binding node (#1237)    */
extern const ZapTypeDesc zap_desc_ctxtoken;/* ContextVar reset token (#1237)     */

/* Any epic #1724 (`runtime/any.inc.c`). The finite set of inline-scalar leaf
 * descriptors an `Any` can tag, the none-descriptor, and the boxed-pair cell
 * descriptor. Each is a single canonical static global, so pointer identity of
 * the descriptor is type identity within the AOT binary. */
extern const ZapTypeDesc zap_desc_bool;
extern const ZapTypeDesc zap_desc_char;
extern const ZapTypeDesc zap_desc_int8;
extern const ZapTypeDesc zap_desc_int16;
extern const ZapTypeDesc zap_desc_int32;
extern const ZapTypeDesc zap_desc_int64;
extern const ZapTypeDesc zap_desc_float32;
extern const ZapTypeDesc zap_desc_float64;
extern const ZapTypeDesc zap_desc_none; /* the `None` leaf                        */
extern const ZapTypeDesc zap_desc_any;  /* a boxed `Any` pair {desc,data} cell    */
/* True when an `Any` bearing descriptor `d` stores its value INLINE in the `data`
 * word (a scalar leaf or `None`) rather than as a heap pointer. The GC tracer and
 * the unbox path (#1727) consult this to decide whether an `Any`'s `data` word is
 * a heap pointer. Defined in `runtime/any.inc.c`. */
static inline int zap_td_is_inline(const ZapTypeDesc *d);

/* Preemption guard (ticket #172): mark a window in which the current coroutine
 * must not be async-preempted (it is inside a runtime critical section that
 * holds a lock or the allocator). Defined in the scheduler section below; only
 * the Boehm signal-based path consults it, but the paired calls compile on both
 * builds (a harmless no-op when no coroutine is running). */
static void zap_np_enter(void);
static void zap_np_leave(void);
/* The current coroutine's no-preempt counter, or NULL off a coroutine (defined in
 * the scheduler section). A `noinline` call that reads the thread-local FRESH, so
 * a caller may hold the returned pointer across code that cannot park (a libgc
 * call) and use it for both ends of a no-preempt window with ONE thread-local read
 * (I#891: cheaper than two, and immune to a stale thread pointer). */
static __attribute__((noinline)) int *zap_np_slot(void);
static inline void zap_np_begin(int *np) {
    if (np) {
        ++*np;
    }
}
static inline void zap_np_end(int *np) {
    if (np && *np > 0) {
        --*np;
    }
}

/* CPU profiler (ticket #78, D-0058). Defined in the profiler section at the end
 * of this file (it needs the scheduler globals and, under gc-immix, the mutator
 * state from the #included collector). Called earlier here: the SIGUSR2 default
 * handler toggles it, `zap_sched_init` honours the `ZAP_PROFILE` env once the
 * worker Ms exist, and `zap_rt_join_all` stops/flushes and frees it at exit. */
void zap_profile_toggle(void);                /* SIGUSR2 default + zap inspect   */
void zap_profile_start(void);                 /* runtime.profile_start()         */
void zap_profile_stop(void);                  /* runtime.profile_stop()          */
static void zap_profile_env_init(void);       /* parse ZAP_PROFILE* at main top  */
static void zap_profile_env_maybe_start(void);/* auto-start once g_ms exists      */
#if defined(ZAP_PLATFORM_POSIX)
static void zap_install_fault_stack(void);
#endif
static void zap_profile_teardown(void);       /* final free (all workers joined) */

/* Out-of-memory policy (D-0119, #697). A NULL result from the allocator means
 * heap exhaustion, and generated code stores into an allocation result WITHOUT a
 * null check — so an unchecked NULL becomes a wild nil-deref SIGSEGV at address 0
 * instead of a diagnosable error. This one collector-agnostic helper is the
 * single clean exit for every exhaustion path: it prints `zap: out of memory`
 * (an optional `detail` names the failing path) and aborts. `abort()` is the
 * established runtime-fatal convention in this file (see the list-sort, bytes and
 * container paths); it raises SIGABRT for a nonzero exit and leaves a core for
 * triage. OOM is process-fatal, not a catchable Zap exception: the mutator holds
 * unrooted temporaries at the raising allocation site, so unwinding through
 * zap_panic would be unsafe. Under Boehm the wrappers below call it when
 * GC_MALLOC / GC_MALLOC_ATOMIC return NULL (bdwgc's default GC_oom_fn returns 0);
 * under Immix zapgc.inc.c routes its map failures and the ZAP_GC_HEAP_LIMIT cap
 * through it so both collectors fail identically. */
__attribute__((noreturn)) static void zap_oom(const char *detail) {
    if (detail && *detail) {
        fprintf(stderr, "zap: out of memory (%s)\n", detail);
    } else {
        fprintf(stderr, "zap: out of memory\n");
    }
    abort();
}

/* FFI-11a (#2281) — conservatively-scanned C arena gate (collector-uniform, so
 * both the Immix zapgc.inc.c below and the Boehm arena share it; defined ahead of
 * the #include so the Immix file sees it).
 *   `zap_ffi_arena_scan_armed` — read ONCE at startup from ZAP_FFI_ARENA_SCAN; the
 *     explicit opt-in. OFF by default, so the object-start bitmap is never
 *     allocated, the conservative scan pass never runs, and the FFI boundary is
 *     unchanged — the leaf/opaque arena stays the default and byte-identical. The
 *     arm is at startup (not per-arena mid-run) because a conservative candidate
 *     may reference an object allocated BEFORE the arena opened, so the
 *     object-start oracle must cover every allocation since init.
 *   `zap_ffi_scan_active` — count of currently-open scanned arenas; while > 0,
 *     FFI C calls are made GC-synchronous (zap_entersyscall) so the stop-the-world
 *     conservative scan under precise Immix always reads a QUIESCENT arena (the
 *     Appendix-A reentrancy hazard). Maintained on both backends; consulted only
 *     on the Immix FFI boundary (Boehm's STW already scans C stacks/registers). */
static int zap_ffi_arena_scan_armed = 0;
static int zap_ffi_scan_active = 0;
__attribute__((constructor)) static void zap_ffi_arena_scan_read_env(void) {
    const char *e = getenv("ZAP_FFI_ARENA_SCAN");
    if (e && e[0] && e[0] != '0') {
        zap_ffi_arena_scan_armed = 1;
    }
}

/* Scope-bound arena / region allocator (#553, D-0158). Backend-uniform public
 * entry points: the precise-collector implementation is in zapgc.inc.c (pooled
 * non-moving regions, deterministic bulk free); the Boehm implementation is below
 * (cap-accounting over GC allocations). `arena` is an opaque control-block
 * pointer; a NULL alloc result signals cap / heap OOM so codegen raises
 * MemoryError. */
void *zap_arena_open(int64_t size_hint, int64_t cap);
void *zap_arena_alloc_bytes(void *arena, int64_t n);
void *zap_arena_alloc_atomic(void *arena, int64_t size);
void zap_arena_close(void *arena);
/* FFI-11a (#2281): enable the conservative scan for a `c_allocator()` arena.
 * Backend-uniform (Immix: tag arena blocks for the pin-pass scan; Boehm: route the
 * arena's allocations through the scanned `GC_MALLOC` so Boehm's own conservative
 * scan keeps referenced Zap objects live). A no-op unless armed. */
void zap_arena_set_scan(void *arena);
/* Raised (from a generated NULL-check on an arena allocation) when the arena's
 * `cap` is exceeded or the heap is exhausted. A catchable RuntimeError whose
 * message names it a memory error; noreturn. (A first-class MemoryError type is a
 * tracked follow-up — see the #553 epic.) */
void zap_arena_oom(void);

#ifdef ZAP_GC_IMMIX
/* Precise collector entry points (defined in zapgc.inc.c, #included below). */
void *zap_gc_alloc(const ZapTypeDesc *desc);
void *zap_gc_alloc_atomic(int64_t size);
void *zap_gc_alloc_var(const ZapTypeDesc *desc, int64_t size);
void zap_safepoint(void);
void zap_gc_add_root(void **slot);
void zap_gc_add_root_fn(void (*fn)(void));
void zap_gc_write_barrier(void **slot);
void zap_gc_mark(void *payload);
void zap_gc_collect(void);
/* Defined in zapgc.inc.c (#included below) but called earlier in this file
 * (the ticket-#77 SIGUSR1 stats handler), so it needs a forward prototype under
 * gc-immix to avoid an implicit-declaration / conflicting-types warning. */
void zap_gc_stats(int64_t *heap_bytes, int64_t *live_bytes);
/* Full `gc.stats()` snapshot (#2080): heap/live/free/gc_count from one reading.
 * Defined in zapgc.inc.c under gc-immix, here under Boehm. */
void zap_gc_mem_stats(int64_t *heap_bytes, int64_t *live_bytes, int64_t *free_bytes,
                      int64_t *gc_count);
/* Automatic-collection control (#2082): defined in zapgc.inc.c under gc-immix,
 * here under Boehm. disable/enable toggle a process-wide flag; is_enabled and
 * bytes_since return an i64 word. */
void zap_gc_disable(void);
void zap_gc_enable(void);
int64_t zap_gc_is_enabled(void);
int64_t zap_gc_bytes_since(void);
/* Finalizers (ticket #92): register cleanup for an object, run once when it
 * becomes unreachable. `zap_py_wrap` uses it for the CPython-ref DECREF. */
void zap_gc_register_finalizer(void *payload, void (*fn)(void *obj, void *cd), void *cd);
int64_t zap_gc_finalizer_selftest(void); /* internal __gc_finalizer_selftest hook */
/* The per-thread shadow-stack head lives in `zap_shadow_head_tls` (zapgc.inc.c) and
 * is reached ONLY through the `noinline` accessor, never by a cached thread-local
 * address, so a coroutine that migrates OS threads at a safepoint cannot touch the
 * thread it left (I#891; generated code already did, I#159/#568). */
void **zap_shadow_head_addr(void);
#define zap_shadow_head (*zap_shadow_head_addr())
static void zap_enter_blocking(void); /* fwd (defined in zapgc.inc.c)           */
static void zap_leave_blocking(void);
static void zap_mutator_register(void);
static void zap_mutator_unregister(void); /* dedicated-M exit (#172)            */
static int zap_mutator_registered(void);  /* FFI-6 (#546): is THIS thread a registered
                                           * GC mutator? (fwd; defined in zapgc.inc.c) */

static inline void *zap_alloc_desc(const ZapTypeDesc *d) { return zap_gc_alloc(d); }
static inline void *zap_obj(const ZapTypeDesc *d) { return zap_gc_alloc(d); }
static inline void *zap_buf(int64_t n) { return zap_gc_alloc_atomic(n); }
static inline void *zap_ptrbuf(int64_t n) { return zap_gc_alloc_atomic(n); }
/* Scheduler infrastructure arrays (g_ps/g_ms/g_all) are read by the collector
 * directly via C globals, not traced as Zap objects, so they use plain malloc
 * and live for the program's lifetime. */
#define ZAP_INFRA_ALLOC(n) malloc(n)
#else
/* Boehm: a safepoint is a no-op, roots are found conservatively, and every
 * allocation routes to GC_MALLOC / GC_MALLOC_ATOMIC. `desc` carries the size. */
#define zap_safepoint() ((void)0)
#define zap_enter_blocking() ((void)0)
#define zap_leave_blocking() ((void)0)
#define zap_mutator_register() ((void)0)
#define zap_mutator_unregister() ((void)0)
/* Module-level global roots (D-0112, #658 Phase 1): a REAL exported no-op under
 * Boehm, not a macro, because compiler-generated code (`@__zap_init_globals`)
 * emits a `call zap_gc_add_root` for each pointer-typed module global and that
 * symbol must resolve at link time. The conservative collector already scans the
 * static data/BSS segment, so a module global is a root with no registration —
 * hence the empty body. (Under precise Immix the real implementation in
 * zapgc.inc.c records the slot so the collector marks and relocates through it.) */
void zap_gc_add_root(void **slot) { (void)slot; }
#define zap_gc_add_root_fn(fn) ((void)(fn))
/* Module-global write barrier (D-0112, #663): reassigning a mutable module-level
 * pointer global overwrites a permanent root slot. A REAL exported no-op under
 * Boehm, not a macro, because codegen emits a `call zap_gc_write_barrier` at each
 * reassignment site and the symbol must resolve at link time. The conservative
 * collector is non-moving and finds roots by scanning the data segment, so it
 * needs no remembered set — hence the empty body. (Under precise Immix the real
 * implementation in zapgc.inc.c is the record point for a future generational /
 * incremental cycle.) */
void zap_gc_write_barrier(void **slot) { (void)slot; }
#define zap_gc_mark(p) ((void)(p))
/* ZAP_GC_GUARDED_LAYER_BEGIN (Boehm) --------------------------------------------
 * EVERY call into libgc that takes (or may take) the collector's allocator lock
 * lives in this block, bracketed by a no-preempt window, and nothing outside the
 * `ZAP_GC_GUARDED_LAYER_*` blocks may name the raw entry points (a unit test in
 * zapc_codegen enforces it — I#888).
 *
 * Why: the allocator lock is a plain, non-recursive `pthread_mutex_t`. The Boehm
 * async-preemption handler (SIGURG, ticket #172) switches a coroutine away at an
 * arbitrary instruction unless it is inside a no-preempt window (`no_preempt > 0`).
 * A coroutine preempted while inside libgc holds the lock across the switch; the
 * coroutine run next on the SAME OS thread then blocks in its first allocation on
 * a lock its own thread already owns — a self-deadlock that wedges every worker.
 * The allocation helpers were always guarded; `gc.collect()` (`GC_gcollect`, which
 * holds the lock for the whole collection), the finalizer registration, the heap
 * statistics, the raw `zap_alloc`, the scheduler-infrastructure allocations and the
 * thread create/join/detach calls (each takes the lock) were not (I#888: a
 * coroutine preempted just inside `GC_gcollect` hung `gc_switch_alloc_stress`
 * ~7% of runs). */
static inline void *zap_gc_malloc(size_t n) {
    int *np = zap_np_slot();
    zap_np_begin(np);
    void *p = GC_MALLOC(n);
    zap_np_end(np);
    return p;
}
static inline void *zap_gc_malloc_atomic(size_t n) {
    int *np = zap_np_slot();
    zap_np_begin(np);
    void *p = GC_MALLOC_ATOMIC(n);
    zap_np_end(np);
    return p;
}
static inline void zap_gc_collect_guarded(void) {
    int *np = zap_np_slot();
    zap_np_begin(np);
    GC_gcollect();
    zap_np_end(np);
}
static inline void zap_gc_heap_sizes(size_t *heap, size_t *freeb) {
    int *np = zap_np_slot();
    zap_np_begin(np);
    *heap = GC_get_heap_size();
    *freeb = GC_get_free_bytes();
    zap_np_end(np);
}
/* Finalizers (ticket #92): forward to Boehm's registration so the one call site
 * (`zap_py_wrap`) is backend-uniform. Boehm's default finalizer already provides
 * exactly these semantics (one-shot, run when unreachable, outside the GC). */
static inline void zap_gc_register_finalizer(void *payload,
                                             void (*fn)(void *obj, void *cd), void *cd) {
    int *np = zap_np_slot();
    zap_np_begin(np);
    GC_register_finalizer(payload, (GC_finalization_proc)fn, cd, NULL, NULL);
    zap_np_end(np);
}
/* gc.disable()/enable() control (#2082). GC_disable/GC_enable take the allocator
 * lock (they bump GC_dont_gc under it), so they belong in the guarded layer; the
 * caller (zap_gc_disable/enable in zaprt.c) keeps the calls balanced. */
static inline void zap_gc_disable_guarded(void) {
    int *np = zap_np_slot();
    zap_np_begin(np);
    GC_disable();
    zap_np_end(np);
}
static inline void zap_gc_enable_guarded(void) {
    int *np = zap_np_slot();
    zap_np_begin(np);
    GC_enable();
    zap_np_end(np);
}
/* Bytes allocated since the last collection — backs gc.get_count() (#2082). */
static inline int64_t zap_gc_bytes_since_guarded(void) {
    int *np = zap_np_slot();
    zap_np_begin(np);
    int64_t n = (int64_t)GC_get_bytes_since_gc();
    zap_np_end(np);
    return n;
}
/* ZAP_GC_GUARDED_LAYER_END */

/* Every Boehm allocation checks the result: on heap exhaustion GC_MALLOC /
 * GC_MALLOC_ATOMIC return NULL (bdwgc's default GC_oom_fn returns 0), and codegen
 * stores into the returned pointer unchecked (#697), so an unchecked NULL faults
 * as a nil-deref SIGSEGV at address 0. Routing NULL through zap_oom turns that
 * wild fault into a clean `zap: out of memory` abort. */
static inline void *zap_alloc_desc(const ZapTypeDesc *d) {
    void *p = zap_gc_malloc((size_t)d->size);
    if (!p) zap_oom(NULL);
    return p;
}
static inline void *zap_obj(const ZapTypeDesc *d) {
    void *p = zap_gc_malloc((size_t)d->size);
    if (!p) zap_oom(NULL);
    return p;
}
static inline void *zap_buf(int64_t n) {
    void *p = zap_gc_malloc_atomic((size_t)n);
    if (!p) zap_oom(NULL);
    return p;
}
static inline void *zap_ptrbuf(int64_t n) {
    void *p = zap_gc_malloc((size_t)n);
    if (!p) zap_oom(NULL);
    return p;
}
#define ZAP_INFRA_ALLOC(n) zap_gc_malloc(n)
#endif

/* ZAP_GC_GUARDED_LAYER_BEGIN (threads) -------------------------------------------
 * Thread create / detach / join. Under Boehm these are `GC_pthread_*` and take the
 * allocator lock (thread-table update + allocation), and a coroutine can reach them
 * (`dedicated_pin`, the scope timers, the lazily-started pollers) — so they get the
 * same no-preempt window as every other libgc entry point (I#888). Under Immix they
 * are plain pthread calls and the window is a harmless no-op bracket. */
static inline int zap_gc_pthread_create(pthread_t *t, const pthread_attr_t *a,
                                        void *(*fn)(void *), void *arg) {
    int *np = zap_np_slot();
    zap_np_begin(np);
    int rc = GC_pthread_create(t, a, fn, arg);
    zap_np_end(np);
    return rc;
}
static inline int zap_gc_pthread_detach(pthread_t t) {
    int *np = zap_np_slot();
    zap_np_begin(np);
    int rc = GC_pthread_detach(t);
    zap_np_end(np);
    return rc;
}
static inline int zap_gc_pthread_join(pthread_t t, void **rv) {
    int *np = zap_np_slot();
    zap_np_begin(np);
    int rc = GC_pthread_join(t, rv);
    zap_np_end(np);
    return rc;
}
/* Create a RAW OS thread — deliberately NOT via `GC_pthread_create`, so the
 * collector has never seen it (FFI-6 / #546): this is exactly how a C library
 * that spawns its own thread and then invokes a Zap `cfn` callback appears, which
 * the callback's `zap_ffi_cb_enter` must register on the fly. It still belongs in
 * the guarded layer with a no-preempt window (I#888): `pthread_create` takes the
 * allocator lock, and a coroutine preempted inside it would self-deadlock the next
 * allocation on its M. Used by the FFI-6 callback test shim; a real C library's
 * own `pthread_create` is of course outside our runtime entirely. */
static inline int zap_raw_pthread_create(pthread_t *t, const pthread_attr_t *a,
                                         void *(*fn)(void *), void *arg) {
    int *np = zap_np_slot();
    zap_np_begin(np);
    int rc = pthread_create(t, a, fn, arg);
    zap_np_end(np);
    return rc;
}
/* ZAP_GC_GUARDED_LAYER_END */

/* One-object string layout (#837, D-0145). The byte payload is a flexible array
 * member CONTIGUOUS with the header, so a string is a SINGLE GC object (header +
 * bytes), not a header plus a separate char buffer — halving both the allocation
 * count and the live-set tracing cost for string-heavy workloads (e.g. a dict of
 * 200k string keys). The bytes are NOT NUL-terminated; `len` is authoritative.
 *
 * `data` is a flexible array, so `s->data` still reads as a `char *` at every one
 * of the ~300 access sites, and because that address is recomputed from `s` on
 * each access it stays correct after a moving-GC relocation. The string
 * descriptor is therefore ATOMIC (no traced pointer field): the inline bytes are
 * never scanned as pointers, and evacuation copies the whole object by its stored
 * object size. Strings remain immutable and always own their bytes (slice/concat
 * copy), so one contiguous buffer never aliases another object. */
typedef struct {
    int64_t len;
    char data[];
} ZapStr;

/* Allocate a single-object string with room for `len` payload bytes (#837). The
 * caller sets the bytes via `s->data`; `->len` is pre-set. Backend-uniform: the
 * precise collector uses the variable-size entry with the (atomic) string
 * descriptor, so the object's stored size spans the inline bytes; Boehm uses an
 * atomic (pointer-free) block of the same total size. Allocation never collects
 * mid-call (it only flags a pending GC), so the returned raw pointer is stable
 * for the remainder of the calling runtime function. */
extern const ZapTypeDesc zap_desc_strobj;
static ZapStr *zap_str_alloc(int64_t len) {
    if (len < 0) {
        len = 0;
    }
    int64_t total = (int64_t)sizeof(ZapStr) + len;
#ifdef ZAP_GC_IMMIX
    ZapStr *s = (ZapStr *)zap_gc_alloc_var(&zap_desc_strobj, total);
#else
    ZapStr *s = (ZapStr *)zap_gc_malloc_atomic((size_t)total);
    if (!s) {
        zap_oom(NULL);
    }
#endif
    s->len = len;
    return s;
}

#ifndef ZAP_GC_IMMIX
/* ===== object identity: id(x) under Boehm (#2192) ======================== *
 * Boehm is a NON-MOVING collector, so an object's address is stable for its
 * lifetime — yet `id` must behave identically to the moving backend so programs
 * are portable across GC choices (decisions/lang/2192-object-id.md): it returns
 * a lazily-assigned identity HASH, never a raw address. The mechanism is the
 * moving backend's, minus the two parts a non-moving collector does not need:
 *   - NO header-bit flag — Boehm objects carry no Zap object header, so table
 *     PRESENCE is the "has an identity" witness (lookup by address, insert on the
 *     first miss);
 *   - NO relocation migration — addresses never change.
 * The token draw (an xorshift64* stream) and the collision-redraw that keeps the
 * `a is b <=> id(a)==id(b)` uniqueness are identical to the Immix path. The
 * entries are not purged (the conservative collector runs no Zap sweep hook);
 * this is a bounded growth over the set of distinct addresses ever passed to
 * `id` (freed addresses are reused, and a reused address simply re-serves its
 * entry to the new, now-sole-live occupant — still unique among live objects),
 * acceptable for the non-default backend and tracked as a follow-up. */
static pthread_mutex_t zap_id_mu = PTHREAD_MUTEX_INITIALIZER;
static uintptr_t *zap_id_keys = NULL; /* 0 = empty (no tombstones: nothing removed) */
static int64_t *zap_id_tok = NULL;
static size_t zap_id_cap = 0;
static size_t zap_id_len = 0;
static uint64_t zap_id_rng_state = 0x9E3779B97F4A7C15ULL;

static void zap_id_insert_raw(uintptr_t key, int64_t tok);

static void zap_id_grow(void) {
    size_t ncap = zap_id_cap ? zap_id_cap * 2 : 64;
    uintptr_t *okeys = zap_id_keys;
    int64_t *otok = zap_id_tok;
    size_t ocap = zap_id_cap;
    zap_id_keys = (uintptr_t *)calloc(ncap, sizeof(uintptr_t));
    zap_id_tok = (int64_t *)calloc(ncap, sizeof(int64_t));
    if (!zap_id_keys || !zap_id_tok) {
        fprintf(stderr, "zap: out of memory growing the id() identity table\n");
        fflush(stderr);
        _exit(70);
    }
    zap_id_cap = ncap;
    zap_id_len = 0;
    for (size_t i = 0; i < ocap; i++) {
        if (okeys[i] != 0) {
            zap_id_insert_raw(okeys[i], otok[i]);
        }
    }
    free(okeys);
    free(otok);
}

static void zap_id_insert_raw(uintptr_t key, int64_t tok) {
    if ((zap_id_len + 1) * 10 >= zap_id_cap * 7) {
        zap_id_grow();
    }
    size_t mask = zap_id_cap - 1;
    size_t i = (key >> 4) & mask;
    while (zap_id_keys[i] != 0) {
        i = (i + 1) & mask;
    }
    zap_id_keys[i] = key;
    zap_id_tok[i] = tok;
    zap_id_len++;
}

static int zap_id_lookup(uintptr_t key, int64_t *out) {
    if (!zap_id_cap) {
        return 0;
    }
    size_t mask = zap_id_cap - 1;
    size_t i = (key >> 4) & mask;
    while (zap_id_keys[i] != 0) {
        if (zap_id_keys[i] == key) {
            *out = zap_id_tok[i];
            return 1;
        }
        i = (i + 1) & mask;
    }
    return 0;
}

static int zap_id_token_in_use(int64_t tok) {
    for (size_t i = 0; i < zap_id_cap; i++) {
        if (zap_id_keys[i] != 0 && zap_id_tok[i] == tok) {
            return 1;
        }
    }
    return 0;
}

static int64_t zap_id_draw_raw(void) {
    uint64_t x = zap_id_rng_state;
    x ^= x >> 12;
    x ^= x << 25;
    x ^= x >> 27;
    zap_id_rng_state = x;
    uint64_t r = (x * 0x2545F4914F6CDD1DULL) & 0x7FFFFFFFFFFFFFFFULL;
    return (int64_t)(r ? r : 1);
}

static int64_t zap_id_fresh_token(void) {
    int64_t t = zap_id_draw_raw();
    while (zap_id_token_in_use(t)) {
        t = zap_id_draw_raw();
    }
    return t;
}

int64_t zap_object_id(void *payload) {
    if (payload == NULL) {
        return 0;
    }
    pthread_mutex_lock(&zap_id_mu);
    int64_t tok;
    if (!zap_id_lookup((uintptr_t)payload, &tok)) {
        tok = zap_id_fresh_token();
        zap_id_insert_raw((uintptr_t)payload, tok);
    }
    pthread_mutex_unlock(&zap_id_mu);
    return tok;
}

/* Boehm arena (#553, D-0158). The conservative collector is non-moving, so arena
 * objects are "pinned" automatically and there is no region pool to draw from:
 * the arena is a cap-accounting control block over ordinary GC allocations. Leaf-
 * only means the objects hold no pointers; they are reclaimed by the collector
 * when unreachable (the deterministic bulk-free is an Immix-only guarantee). `cap`
 * still bounds total reservation, returning NULL (-> MemoryError) past it. */
typedef struct ZapArena {
    size_t reserved;
    size_t cap;
    int scan; /* FFI-11a (#2281): 1 iff a conservatively-scanned C arena         */
} ZapArena;

void *zap_arena_open(int64_t size_hint, int64_t cap) {
    (void)size_hint; /* no pooled reservation under Boehm */
    ZapArena *a = (ZapArena *)malloc(sizeof(ZapArena));
    if (!a) {
        zap_oom("arena open");
    }
    a->reserved = 0;
    a->cap = cap > 0 ? (size_t)cap : 0;
    a->scan = 0; /* FFI-11a (#2281): leaf by default; set by zap_arena_set_scan   */
    /* A runtime `size > cap` (both set) can never be satisfied (#553, D-0158):
     * fail the open so the generated NULL-check raises. The constant case is a
     * compile error (ZAP5132). */
    if (cap > 0 && size_hint > 0 && size_hint > cap) {
        free(a);
        return NULL;
    }
    return a;
}

static void *zap_arena_boehm_alloc(ZapArena *a, size_t n, int atomic) {
    if (a->cap && a->reserved + n > a->cap) {
        return NULL; /* cap exceeded -> MemoryError */
    }
    /* FFI-11a (#2281): a conservatively-scanned arena must use Boehm's SCANNED
     * allocator so a Zap pointer a trusted leaf library stores in arena memory is
     * found by Boehm's own conservative mark and kept live (Boehm is non-moving,
     * so the address stays stable). A non-scanned (default) arena stays atomic
     * (unscanned), byte-identical with the shipped leaf arena. */
    int use_atomic = atomic && !a->scan;
    void *p = use_atomic ? zap_gc_malloc_atomic(n) : zap_gc_malloc(n);
    if (!p) {
        return NULL; /* heap OOM -> MemoryError */
    }
    a->reserved += n;
    return p;
}

/* FFI-11a (#2281): enable the conservative scan for this arena under Boehm —
 * flip to the scanned allocator and bump the process-wide gate. Idempotent. */
void zap_arena_set_scan(void *arena) {
    ZapArena *a = (ZapArena *)arena;
    if (!a || a->scan) {
        return;
    }
    a->scan = 1;
    __atomic_fetch_add(&zap_ffi_scan_active, 1, __ATOMIC_RELAXED);
}

void *zap_arena_alloc_bytes(void *arena, int64_t n) {
    ZapArena *a = (ZapArena *)arena;
    if (n < 0) {
        n = 0;
    }
    size_t total = sizeof(ZapStr) + (size_t)n;
    ZapStr *s = (ZapStr *)zap_arena_boehm_alloc(a, total, 1 /* atomic/leaf */);
    if (s) {
        s->len = n; /* GC_MALLOC_ATOMIC returns zeroed memory */
    }
    return s;
}

void *zap_arena_alloc_atomic(void *arena, int64_t size) {
    ZapArena *a = (ZapArena *)arena;
    return zap_arena_boehm_alloc(a, (size_t)(size < 0 ? 0 : size), 1 /* atomic/leaf */);
}

void zap_arena_close(void *arena) {
    /* Objects are GC-managed; just drop the cap-accounting control block. */
    ZapArena *a = (ZapArena *)arena;
    if (a && a->scan) {
        __atomic_fetch_sub(&zap_ffi_scan_active, 1, __ATOMIC_RELAXED); /* FFI-11a */
    }
    free(arena);
}
#endif /* !ZAP_GC_IMMIX */

/* A stack-allocated, non-GC string with the one-object layout (#837), for a short
 * COMPILE-TIME-sized borrowed C string passed to a `ZapStr *`-consuming call
 * without touching the GC heap. Kept off the heap so no moving-GC relocation can
 * happen while a transport routine holds the pointer across a blocking park
 * (where a heap string's C pointer would be unrooted). `ident` becomes a
 * `ZapStr *`; `n` MUST be a compile-time constant (fixed-size inline buffer,
 * 8-byte aligned via the leading int64 length). */
#define ZAP_STACK_STR(ident, cstr, n)                                          \
    struct {                                                                   \
        int64_t len;                                                           \
        char data[(n) > 0 ? (n) : 1];                                          \
    } ident##_buf_;                                                            \
    ident##_buf_.len = (int64_t)(n);                                           \
    if ((n) > 0)                                                               \
        memcpy(ident##_buf_.data, (cstr), (size_t)(n));                        \
    ZapStr *ident = (ZapStr *)&ident##_buf_

/* Typed Zap exception values (I#471). The thrown C++ object still carries one
 * pointer, but that pointer now identifies the Zap type and its message.
 * `cause` is the explicit `raise ... from <cause>` chain (#604, D-0103): NULL
 * for an ordinary raise, else the causing exception object. It is traced by the
 * precise descriptor so the chain stays live until the exception is reported. */
typedef struct {
    uint64_t magic;
    int64_t type_id;
    void *message;
    void *cause;
    /* `children` carries the real sub-exception objects of an `ExceptionGroup`
     * (#605, D-0129): a `ZapList` of exception-object pointers, or NULL for a
     * non-group exception. It is what `except* E as eg` splits by type and what
     * `eg.exceptions` iterates. Traced precisely (the list in turn traces its
     * elements), so the whole group stays live while it is in flight. */
    void *children;
    /* `payload` carries the declared struct instance of a package-defined
     * exception (#1432): a `raise TokenEndpointError("m", "invalid_client", 401)`
     * constructs the real `@exception` struct and stashes it here, so a typed
     * catch can read its fields (`failure.error`, `failure.status`) off the
     * payload without parsing the message. NULL for a message-only raise, a
     * built-in exception, or `raise "str"`. Traced precisely, so the struct (and
     * in turn its own pointer fields) stays live while the exception is in
     * flight. The `message` slot still drives `str(e)` and the diagnostic, so
     * existing message-only catches are unchanged. */
    void *payload;
    int64_t os_errno; /* zero if no errno metadata was captured */
    void *os_strerror;
    void *filename;
    void *filename2;
} ZapException;
#define ZAP_EXCEPTION_MAGIC UINT64_C(0x5a41504558434550)
static const int32_t zap_exc_ptr_offsets[] = {
    (int32_t)offsetof(ZapException, message),
    (int32_t)offsetof(ZapException, cause),
    (int32_t)offsetof(ZapException, children),
    (int32_t)offsetof(ZapException, payload),
    (int32_t)offsetof(ZapException, os_strerror),
    (int32_t)offsetof(ZapException, filename),
    (int32_t)offsetof(ZapException, filename2),
};
static const ZapTypeDesc zap_desc_exception = {
    (int64_t)sizeof(ZapException), ZAP_TD_PRECISE, 7, zap_exc_ptr_offsets, 0, "Exception"};
static void *zap_current_exc;

enum {
    ZAP_EXC_BASE = 1,
    ZAP_EXC_EXCEPTION = 2,
    ZAP_EXC_VALUE_ERROR = 3,
    ZAP_EXC_TYPE_ERROR = 4,
    ZAP_EXC_LOOKUP_ERROR = 5,
    ZAP_EXC_INDEX_ERROR = 6,
    ZAP_EXC_KEY_ERROR = 7,
    ZAP_EXC_ARITHMETIC_ERROR = 8,
    ZAP_EXC_ZERO_DIVISION_ERROR = 9,
    ZAP_EXC_RUNTIME_ERROR = 10,
    ZAP_EXC_STOP_ITERATION = 11,
    ZAP_EXC_CANCELLED = 12,
    ZAP_EXC_EXCEPTION_GROUP = 13,
    /* Raised *to the caller* when a `scope(timeout=...)` deadline expires (I#475).
     * The caller is outside the scope and is not itself cancelled, so this is an
     * ordinary catchable exception under `Exception` — distinct from `Cancelled`,
     * which the cancelled children receive and which stays outside `Exception`. */
    ZAP_EXC_SCOPE_TIMEOUT = 14,
    /* Raised by a socket read that exceeds its `net.set_read_timeout` deadline
     * (I#485). Distinct from a clean EOF (an empty `recv` result) so a server can
     * tell an idle/read timeout apart from a peer close. An ordinary catchable
     * exception under `Exception`. */
    ZAP_EXC_TIMEOUT_ERROR = 15,
    /* Raised by a failed `assert` (#374/B7, D-0054). An ordinary catchable
     * exception under `Exception`, so `except AssertionError` (and `except
     * Exception`) catches it; the power-assert diagnostic is its message. */
    ZAP_EXC_ASSERTION_ERROR = 16,
    /* Raised by `input()` at end-of-input (#1034->#1036, D-0215): a clean
     * Ctrl-D / closed-stdin signal, matching CPython's `input()` raising
     * `EOFError`. An ordinary catchable exception under `Exception`. */
    ZAP_EXC_EOF_ERROR = 17,
    /* Raised when an `arena` allocation cannot be satisfied: a `cap` overflow or
     * heap OOM (#553/#882, D-0158, decisions/lang/882-memoryerror-exception.md).
     * An ordinary catchable exception under `Exception` (never `RuntimeError`),
     * matching CPython's `MemoryError`. Replaces the arena v1 stopgap, which
     * raised a `RuntimeError` whose message merely named it a memory error. */
    ZAP_EXC_MEMORY_ERROR = 18,
    /* The generic operating-system / I/O error base (#1311,
     * decisions/lang/1311-filesystem-notfound-error.md). Parent of
     * `FileNotFoundError`; an ordinary catchable exception directly under
     * `Exception`, matching CPython's `OSError` (of which `IOError` is a legacy
     * alias). A filesystem read that fails for any reason other than a missing
     * path — permission denied, a directory where a file was expected, or any
     * other I/O error — raises this type; `except OSError` and `except
     * Exception` both catch it. */
    ZAP_EXC_OS_ERROR = 19,
    /* Raised by a filesystem read whose path does not exist, i.e. `open(2)`
     * fails with `ENOENT` (#1311). A subtype of `OSError` (CPython parity:
     * `FileNotFoundError` ⊂ `OSError` ⊂ `Exception`), so `except
     * FileNotFoundError`, `except OSError`, and `except Exception` all catch it,
     * while a non-missing failure caught by `except OSError` is NOT caught by
     * `except FileNotFoundError`. Lets a caller select defaults for an absent
     * file (e.g. a missing `resolv.conf`) without racing a prior existence
     * check or parsing a localized `strerror` string. */
    ZAP_EXC_FILE_NOT_FOUND_ERROR = 20,
    /* Raised by `http.Client` when a response body would exceed the client's
     * `max_response_bytes` cap (#1448,
     * decisions/stdlib/1448-http-response-body-limit.md). A subtype of `OSError`
     * (`ResponseTooLargeError` ⊂ `OSError` ⊂ `Exception`), so `except
     * ResponseTooLargeError` selects just the over-limit case while `except
     * OSError` and `except Exception` still catch it. An over-size response is an
     * I/O-layer condition, so it shares the `OSError` base rather than inventing
     * a parallel error path. Enforced during the receive across all three framing
     * modes; a body of exactly the limit succeeds and the first byte over it
     * raises this. */
    ZAP_EXC_RESPONSE_TOO_LARGE_ERROR = 21,
    /* Raised when a plain (non-`Optional`) reference is dereferenced while null
     * (#1489 Epic, foundational sub-issue #1492,
     * decisions/lang/1489-null-reference-error.md). A null field read/store,
     * method-call receiver, index base, or for-iteration base used to terminate
     * the process with an uncatchable `SIGSEGV`; this makes it a catchable,
     * located exception instead (Go/Java/C# parity: nil panic / NPE / NRE). An
     * ordinary catchable exception directly under `Exception` (flat, NOT under
     * `RuntimeError` — CPython's `None.attr` → `AttributeError` is likewise flat
     * under `Exception`), so `except NullReferenceError` and `except Exception`
     * both catch it. The message is a located string: the source location is
     * required, and the field name and owning static type are included when
     * known, e.g. `null dereference reading field 'name' of 'Node' at foo.zap:7`.
     * The type/hierarchy/message shape are defined here (#1492); the explicit
     * null-check + throwing_call that raises it at each deref site lands in
     * #1493. `Optional[T]` keeps its own `None`/unwrap path untouched and is out
     * of scope. */
    ZAP_EXC_NULL_REFERENCE_ERROR = 22,
    /* Raised by a regex operation whose pattern cannot be compiled or whose
     * replacement references a bad group (#1582,
     * decisions/lang/1582-regex-error.md). A subtype of `ValueError`
     * (`RegexError` ⊂ `ValueError` ⊂ `Exception`), so `except RegexError`
     * selects just the regex-failure case while `except ValueError` and `except
     * Exception` still catch it — the dedicated type replaces #1566's
     * provisional bare `ValueError` (SPEC §14) without breaking any existing
     * `except ValueError` handler. The message carries the PCRE2 diagnostic
     * (`regex error: <what>: <pcre2 message>`). Raised by `zap_regex_fail`. */
    ZAP_EXC_REGEX_ERROR = 23,
    /* Raised when a runtime-name attribute accessor names a field the receiver's
     * type does not have (#1731, decisions/lang/1724-any-type.md point 10):
     * `getattr(obj, name)` / `setattr(obj, name, value)` on an `@reflect` type
     * where the runtime `name` matches no field. A catchable exception directly
     * under `Exception` (flat, like `TypeError` / `NullReferenceError`), mirroring
     * CPython where `AttributeError` is a sibling of `TypeError` under `Exception`
     * — so `except AttributeError` and `except Exception` both catch it. Distinct
     * from the `TypeError` a `setattr` type-mismatch raises (#1727): a missing
     * attribute is not a type mismatch. The message names the type and attribute,
     * e.g. `'Point' object has no attribute 'z'`. Raised by `zap_attribute_error`. */
    ZAP_EXC_ATTRIBUTE_ERROR = 24,
    /* Raised when a numeric/calendar result leaves the representable range
     * (zaplang-io/zap#1746, #1750): a `datetime` arithmetic result outside
     * year 1..9999, or a `Duration` beyond its ±292-year int64-nanosecond range.
     * CPython's `OverflowError` is a subclass of `ArithmeticError`, so both
     * `except OverflowError` and `except ArithmeticError` catch it. */
    ZAP_EXC_OVERFLOW_ERROR = 25,
    ZAP_EXC_BROKEN_BARRIER_ERROR = 26,
    ZAP_EXC_FILE_EXISTS_ERROR = 27,
    ZAP_EXC_PERMISSION_ERROR = 28,
    ZAP_EXC_IS_A_DIRECTORY_ERROR = 29,
    ZAP_EXC_NOT_A_DIRECTORY_ERROR = 30,
    /* Raised by a `zlib`/`gzip` compression operation on a corrupt, truncated or
     * otherwise failing DEFLATE stream, or for a bad compression level / window
     * (zaplang-io/zap#2102, decisions/stdlib/2100-zlib-parity.md). A catchable
     * exception directly under `Exception` (flat, like CPython's `zlib.error`),
     * so `except zlib.error` selects just the compression-failure case while
     * `except Exception` still catches it. The message carries zlib's return code
     * and `strm.msg` detail. A zlib `Z_MEM_ERROR` / failed scratch allocation
     * raises `MemoryError` instead. Raised by `zap_z_fault` / `zap_z_rc_fault`. */
    ZAP_EXC_ZLIB_ERROR = 31,
    /* Raised by a `linalg` numerical failure — a singular matrix, a
     * non-positive-definite `cholesky`, a non-square / wrong-rank operand, a
     * non-convergent eigen/SVD iteration, or non-finite (inf/NaN) input to an
     * eigensolver (zaplang-io/zap#2139, decisions/stdlib/2139-linalg-error.md).
     * A subtype of `ValueError` (`LinAlgError` ⊂ `ValueError` ⊂ `Exception`),
     * mirroring NumPy's `numpy.linalg.LinAlgError` (a `ValueError` subclass) and
     * the `RegexError` ⊂ `ValueError` precedent (#1582): `except LinAlgError`
     * selects just the linear-algebra failures while `except ValueError` and
     * `except Exception` keep catching them, so the dedicated type is a
     * non-breaking refinement of the bare `ValueError` that #926 raised. Raised
     * by `zap_linalg_err`. Operand *alignment* mismatches (`solve`/`lstsq` a-b
     * shapes) stay plain `ValueError`, as in NumPy. */
    ZAP_EXC_LINALG_ERROR = 32,
    /* Raised by the `http` client for an HTTP protocol fault distinct from a raw
     * transport error (#1992): a non-HTTP/invalid status line, an empty reply, a
     * truncated body, a malformed chunked body, or an invalid/over-long framing
     * header. A subtype of `OSError` (urllib `URLError` ⊂ `OSError` style), so
     * `except HTTPError` selects just the protocol faults while `except OSError`
     * and `except Exception` still catch them, alongside the socket-level
     * connect/DNS/read failures that also raise `OSError`. */
    ZAP_EXC_HTTP_ERROR = 33,
    /* The connection-error subtree (zaplang-io/zap#2394, deferred from #1980),
     * CPython-faithful: `ConnectionError` ⊂ `OSError`, with the four specific
     * socket faults under it. `net` routes a failed syscall to the matching leaf
     * by errno (ECONNREFUSED → refused, etc.) and attaches the OS `errno` to the
     * raised exception; `except OSError` / `except Exception` still catch every
     * one, and `except ConnectionError` catches the whole subtree. Matches
     * CPython's `socket`/`OSError` error model (`e.errno` carried). */
    ZAP_EXC_CONNECTION_ERROR = 34,
    /* `BrokenPipeError` ⊂ `ConnectionError` — EPIPE / ESHUTDOWN on a write to a
     * peer that has closed its receive side. */
    ZAP_EXC_BROKEN_PIPE_ERROR = 35,
    /* `ConnectionAbortedError` ⊂ `ConnectionError` — ECONNABORTED (a connection
     * aborted before/while being accepted). */
    ZAP_EXC_CONNECTION_ABORTED_ERROR = 36,
    /* `ConnectionRefusedError` ⊂ `ConnectionError` — ECONNREFUSED (no listener at
     * the target). */
    ZAP_EXC_CONNECTION_REFUSED_ERROR = 37,
    /* `ConnectionResetError` ⊂ `ConnectionError` — ECONNRESET (the peer reset the
     * connection). */
    ZAP_EXC_CONNECTION_RESET_ERROR = 38,
    /* `gaierror` ⊂ `OSError` (zaplang-io/zap#2394) — a name/address resolution
     * failure from `getaddrinfo` / `getnameinfo`, CPython's `socket.gaierror`.
     * The `errno` slot carries the `EAI_*` code; the message carries
     * `gai_strerror`. Previously these mapped to a plain `OSError`. */
    ZAP_EXC_GAI_ERROR = 39,
    /* The TLS error subtree (zaplang-io/zap#2014, epic #2031),
     * decisions/stdlib/2014-tls-ssl-error.md, CPython `ssl` model. `SSLError` ⊂
     * `OSError` (CPython's `ssl.SSLError` is an `OSError` subclass), so
     * `except OSError` / `except Exception` still catch a TLS failure while
     * `except tls.SSLError` selects just the TLS ones. The `tls` runtime raises
     * this for a handshake / protocol / read / write failure, carrying the
     * OpenSSL error string as the message and (where read) the human-readable
     * reason in the `os_strerror` slot (surfaced as `e.reason`). Module-qualified
     * in source (`tls.SSLError`), like `zlib.error` / `linalg.LinAlgError`. */
    ZAP_EXC_SSL_ERROR = 40,
    /* `tls.SSLCertVerificationError` ⊂ `tls.SSLError` (zaplang-io/zap#2014) — a
     * certificate chain or hostname verification failure. CPython makes it ⊂
     * (`SSLError`, `ValueError`); Zap's single-parent hierarchy places it under
     * `SSLError` only (recorded in the ADR). It carries the
     * `SSL_get_verify_result` code in the `os_errno` slot (surfaced as
     * `e.verify_code`) and `X509_verify_cert_error_string(code)` in the
     * `os_strerror` slot (surfaced as `e.verify_message` / `e.reason`). */
    ZAP_EXC_SSL_CERT_VERIFICATION_ERROR = 41,
    /* `tls.SSLEOFError` ⊂ `tls.SSLError` (zaplang-io/zap#2014, #2017) — the TLS
     * connection was closed abruptly (the peer shut the TCP stream without a
     * TLS `close_notify`). Distinct so a caller can tell a truncation from an
     * ordinary protocol error, mirroring CPython's `ssl.SSLEOFError`. */
    ZAP_EXC_SSL_EOF_ERROR = 42,
    ZAP_EXC_ITIMER_ERROR = 43,
    /* `tls.SSLWantReadError` / `tls.SSLWantWriteError` ⊂ `tls.SSLError`
     * (zaplang-io/zap#2026) — the non-blocking memory-BIO engine (`tls.wrap_bio`
     * / SSLObject) needs more incoming ciphertext (read) or needs its outgoing
     * ciphertext drained (write) before the operation can make progress. The
     * caller pumps the memory BIOs and retries, mirroring CPython's
     * `ssl.SSLWantReadError` / `ssl.SSLWantWriteError`. */
    ZAP_EXC_SSL_WANT_READ_ERROR = 44,
    ZAP_EXC_SSL_WANT_WRITE_ERROR = 45,
    ZAP_EXC_GZIP_BAD_FILE = 46,
    /* The `shutil` copy error leaves (zaplang-io/zap#2016, epic #2011),
     * decisions/stdlib/2016-fs-copy-data-safety.md. Module-qualified in source
     * as `fs.SameFileError` / `fs.SpecialFileError`, mirroring CPython's
     * `shutil.SameFileError` / `shutil.SpecialFileError`. Both ⊂ `OSError`
     * (CPython: `shutil.SameFileError` ⊂ `OSError`, `shutil.SpecialFileError` ⊂
     * `OSError`), so `except OSError` / `except Exception` still catch a copy
     * failure while the leaf selects just the same-file or special-file case.
     * `SameFileError` is raised when `fs.copy` / `fs.copytree` would copy a file
     * onto itself (same device+inode, through any spelling — relative/absolute,
     * hard link or symlink); `SpecialFileError` when a source or destination is a
     * named pipe, socket or device node that `copy` must not stream. Carry the
     * `filename` / `filename2` slots (the two paths) like the errno subtree, but
     * no `errno` (there is no failing syscall). Raised by `zap_fs_same_file_fail`
     * / `zap_fs_special_file_fail`. */
    ZAP_EXC_SAME_FILE_ERROR = 47,
    ZAP_EXC_SPECIAL_FILE_ERROR = 48,
    /* Raised when an AEAD decryption fails authentication — a tampered
     * ciphertext, AAD, nonce, or wrong key (zaplang-io/zap#1950). A subtype of
     * `ValueError` (`crypto.InvalidTag` ⊂ `ValueError` ⊂ `Exception`), mirroring
     * `cryptography.exceptions.InvalidTag` (which is a plain `Exception` in that
     * library, but Zap groups it under `ValueError` like the other
     * module-qualified value faults `linalg.LinAlgError` / `RegexError`, so a
     * pre-existing `except ValueError` keeps catching a decrypt failure while
     * `except crypto.InvalidTag` distinguishes it from a bad key/nonce length —
     * which stays a plain `ValueError`). Raised by the AEAD open path. */
    ZAP_EXC_INVALID_TAG = 49,
    ZAP_EXC_STATISTICS_ERROR = 50,
    /* #1796: raised when a text read decodes bytes that are invalid for the
     * file's encoding under the strict errors policy. A subtype of `ValueError`
     * (CPython: `UnicodeDecodeError` ⊂ `UnicodeError` ⊂ `ValueError`; Zap flattens
     * the intermediate `UnicodeError`), so a pre-existing `except ValueError`
     * keeps catching a decode fault while `except UnicodeDecodeError` selects it. */
    ZAP_EXC_UNICODE_DECODE_ERROR = 51,
    /* #1791/#1796: raised by a file operation in the wrong direction — reading a
     * write-only file, a text read on a binary file, writing a read-only file,
     * and so on. CPython's `io.UnsupportedOperation` is both an `OSError` and a
     * `ValueError`; Zap's single-parent model places it under `ValueError`
     * (the `except ValueError` relied on for closed-file / wrong-mode faults). */
    ZAP_EXC_UNSUPPORTED_OPERATION = 52,
    /* #2073: the `concurrent.futures` failure types. `CancelledError` is what a
     * caller gets from `Future.result()` / `exception()` on a cancelled future
     * (an ordinary `Exception`, distinct from the coroutine-level `Cancelled`,
     * which stays under `BaseException`). `InvalidStateError` is raised by
     * `set_result` / `set_exception` on a finished future. `BrokenExecutor` ⊂
     * `RuntimeError` (CPython) marks an executor that can no longer run work,
     * with the thread-pool leaf `BrokenThreadPool` (a failed `initializer`). */
    ZAP_EXC_CANCELLED_ERROR = 53,
    ZAP_EXC_INVALID_STATE_ERROR = 54,
    ZAP_EXC_BROKEN_EXECUTOR = 55,
    ZAP_EXC_BROKEN_THREAD_POOL = 56,
    ZAP_EXC_ARGUMENT_ERROR = 57,
    ZAP_EXC_JSON_DECODE_ERROR = 58,
    /* #2519: raised by str.encode / bytes(str, encoding) when a character
     * cannot be encoded under the strict errors policy. A subtype of
     * `ValueError` (CPython: `UnicodeEncodeError` ⊂ `UnicodeError` ⊂
     * `ValueError`; Zap flattens `UnicodeError`, as for UnicodeDecodeError). */
    ZAP_EXC_UNICODE_ENCODE_ERROR = 59,
    ZAP_EXC_XML_PARSE_ERROR = 60,
    /* #2053: the `process` (CPython `subprocess`) failure types.
     * `process.SubprocessError` sits under RuntimeError (CPython: Exception) so
     * an `except RuntimeError` written for the former check_run keeps working;
     * `CalledProcessError` and `TimeoutExpired` sit under it, and
     * `TimeoutExpired` is also a `TimeoutError` (a second edge, see
     * zap_exception_is_a). Ids 59 and 60 are left to UnicodeEncodeError (main)
     * and xml.ParseError (#2528). */
    ZAP_EXC_SUBPROCESS_ERROR = 61,
    ZAP_EXC_CALLED_PROCESS_ERROR = 62,
    ZAP_EXC_TIMEOUT_EXPIRED = 63,
    /* #2129: `yaml.YAMLError` sits directly under Exception, as in PyYAML. */
    ZAP_EXC_YAML_ERROR = 64,
};

void *zap_exception_new(int64_t type_id, void *message) {
    ZapException *e = (ZapException *)zap_obj(&zap_desc_exception);
    e->magic = ZAP_EXCEPTION_MAGIC;
    e->type_id = type_id;
    e->message = message;
    e->cause = NULL;
    e->children = NULL;
    e->payload = NULL;
    e->os_errno = 0;
    e->os_strerror = NULL;
    e->filename = NULL;
    e->filename2 = NULL;
    return e;
}

void *zap_exception_message(void *exc) {
    ZapException *e = (ZapException *)exc;
    return e && e->magic == ZAP_EXCEPTION_MAGIC ? e->message : NULL;
}

int64_t zap_exception_errno(const ZapException *e) {
    return e && e->magic == ZAP_EXCEPTION_MAGIC ? e->os_errno : 0;
}
void *zap_exception_strerror(const ZapException *e) {
    return e && e->magic == ZAP_EXCEPTION_MAGIC ? e->os_strerror : NULL;
}
void *zap_exception_filename(const ZapException *e) {
    return e && e->magic == ZAP_EXCEPTION_MAGIC ? e->filename : NULL;
}
void *zap_exception_filename2(const ZapException *e) {
    return e && e->magic == ZAP_EXCEPTION_MAGIC ? e->filename2 : NULL;
}

/* Attach / read the declared struct instance of a package-defined exception
 * (#1432). `payload` is the `@exception` struct built at the raise site; a typed
 * catch reads its fields off this slot. A null/untyped exc is a no-op / NULL. */
void zap_exception_set_payload(void *exc, void *payload) {
    ZapException *e = (ZapException *)exc;
    if (e && e->magic == ZAP_EXCEPTION_MAGIC) {
        e->payload = payload;
    }
}

void *zap_exception_payload(void *exc) {
    ZapException *e = (ZapException *)exc;
    return e && e->magic == ZAP_EXCEPTION_MAGIC ? e->payload : NULL;
}

/* Record the explicit `raise ... from <cause>` chain (#604, D-0103). `cause`
 * is another exception object; a null/untyped exc or cause is a no-op. */
void zap_exception_set_cause(void *exc, void *cause) {
    ZapException *e = (ZapException *)exc;
    if (e && e->magic == ZAP_EXCEPTION_MAGIC) {
        e->cause = cause;
    }
}

/* The causing exception object set by `raise ... from`, or NULL. */
void *zap_exception_cause(void *exc) {
    ZapException *e = (ZapException *)exc;
    return e && e->magic == ZAP_EXCEPTION_MAGIC ? e->cause : NULL;
}

void *zap_str_new(const char *data, int64_t len); /* defined below */

/* The cause's message string, surfaced to Zap as `<caught>.cause` (#604).
 * An empty string when there is no explicit cause, so Zap code can read and
 * print it without a None check. */
void *zap_exception_cause_message(void *exc) {
    void *cause = zap_exception_cause(exc);
    void *msg = cause ? zap_exception_message(cause) : NULL;
    return msg ? msg : zap_str_new("", 0);
}

/* User `@exception(Parent)` family edges (#1278): a member type-id mapped to its
 * declared parent type-id. User exception ids are name-hashes in the >= 1024
 * range; a member with no edge keeps the built-in default parent (Exception).
 *
 * The table is append-only and populated EXCLUSIVELY at startup by
 * `zap_exception_register_parent`, which codegen emits into `@__zap_init_globals`
 * — run once at the very top of `main`, before any user statement and therefore
 * before any coroutine/thread is spawned. After startup it is immutable, so the
 * read in `zap_exception_parent` (reachable concurrently during exception
 * handling) needs no lock. */
typedef struct { int64_t member; int64_t parent; } ZapExcEdge;
static ZapExcEdge *g_exc_edges = NULL;
static size_t g_exc_edge_count = 0;
static size_t g_exc_edge_cap = 0;

void zap_exception_register_parent(int64_t member, int64_t parent) {
    /* Idempotent on the member: sema guarantees a single parent per member, so a
     * repeat registration (there is none today) is simply ignored rather than
     * overwriting or duplicating. */
    for (size_t i = 0; i < g_exc_edge_count; i++) {
        if (g_exc_edges[i].member == member) return;
    }
    if (g_exc_edge_count == g_exc_edge_cap) {
        size_t ncap = g_exc_edge_cap ? g_exc_edge_cap * 2 : 8;
        ZapExcEdge *n = (ZapExcEdge *)realloc(g_exc_edges, ncap * sizeof(ZapExcEdge));
        if (!n) return; /* OOM: table unchanged; family catch degrades to Exception */
        g_exc_edges = n;
        g_exc_edge_cap = ncap;
    }
    g_exc_edges[g_exc_edge_count].member = member;
    g_exc_edges[g_exc_edge_count].parent = parent;
    g_exc_edge_count++;
}

/* The registered parent of a user exception id, or 0 if none (not a member of
 * any `@exception(Parent)` family — i.e. a family root or a family-less
 * `@exception`). */
static int64_t zap_exception_user_parent(int64_t type_id) {
    for (size_t i = 0; i < g_exc_edge_count; i++) {
        if (g_exc_edges[i].member == type_id) return g_exc_edges[i].parent;
    }
    return 0;
}

static int64_t zap_exception_parent(int64_t type_id) {
    switch (type_id) {
    case ZAP_EXC_EXCEPTION: return ZAP_EXC_BASE;
    case ZAP_EXC_VALUE_ERROR: case ZAP_EXC_TYPE_ERROR: case ZAP_EXC_LOOKUP_ERROR:
    case ZAP_EXC_ARITHMETIC_ERROR: case ZAP_EXC_RUNTIME_ERROR:
    case ZAP_EXC_STOP_ITERATION: case ZAP_EXC_EXCEPTION_GROUP:
    case ZAP_EXC_SCOPE_TIMEOUT:
    case ZAP_EXC_ASSERTION_ERROR: case ZAP_EXC_EOF_ERROR:
    case ZAP_EXC_MEMORY_ERROR: case ZAP_EXC_OS_ERROR:
    case ZAP_EXC_NULL_REFERENCE_ERROR: case ZAP_EXC_ATTRIBUTE_ERROR:
    case ZAP_EXC_ZLIB_ERROR:
    case ZAP_EXC_CANCELLED_ERROR: case ZAP_EXC_INVALID_STATE_ERROR:
        return ZAP_EXC_EXCEPTION;
    case ZAP_EXC_YAML_ERROR: return ZAP_EXC_EXCEPTION;
    case ZAP_EXC_INDEX_ERROR: case ZAP_EXC_KEY_ERROR: return ZAP_EXC_LOOKUP_ERROR;
    /* TimeoutError ⊂ OSError (CPython parity; socket.timeout is an alias) and the
     * HTTP protocol error + response-size cap live under OSError too (#1992). */
    case ZAP_EXC_FILE_NOT_FOUND_ERROR: case ZAP_EXC_RESPONSE_TOO_LARGE_ERROR:
    case ZAP_EXC_FILE_EXISTS_ERROR: case ZAP_EXC_PERMISSION_ERROR:
    case ZAP_EXC_IS_A_DIRECTORY_ERROR: case ZAP_EXC_NOT_A_DIRECTORY_ERROR:
    case ZAP_EXC_TIMEOUT_ERROR: case ZAP_EXC_HTTP_ERROR:
    /* #2394: ConnectionError and gaierror are direct children of OSError. */
    case ZAP_EXC_CONNECTION_ERROR: case ZAP_EXC_GAI_ERROR:
    /* #2014: tls.SSLError is a direct child of OSError (CPython ssl model). */
    case ZAP_EXC_SSL_ERROR:
    case ZAP_EXC_ITIMER_ERROR: case ZAP_EXC_GZIP_BAD_FILE:
    /* #2016: the shutil copy error leaves are direct children of OSError
     * (CPython shutil.SameFileError / SpecialFileError ⊂ OSError). */
    case ZAP_EXC_SAME_FILE_ERROR: case ZAP_EXC_SPECIAL_FILE_ERROR:
        return ZAP_EXC_OS_ERROR;
    /* #2014/#2026: the TLS error leaves all sit under tls.SSLError. */
    case ZAP_EXC_SSL_CERT_VERIFICATION_ERROR: case ZAP_EXC_SSL_EOF_ERROR:
    case ZAP_EXC_SSL_WANT_READ_ERROR: case ZAP_EXC_SSL_WANT_WRITE_ERROR:
        return ZAP_EXC_SSL_ERROR;
    /* #2394: the four specific socket faults sit under ConnectionError. */
    case ZAP_EXC_BROKEN_PIPE_ERROR: case ZAP_EXC_CONNECTION_ABORTED_ERROR:
    case ZAP_EXC_CONNECTION_REFUSED_ERROR: case ZAP_EXC_CONNECTION_RESET_ERROR:
        return ZAP_EXC_CONNECTION_ERROR;
    case ZAP_EXC_REGEX_ERROR: case ZAP_EXC_LINALG_ERROR:
    case ZAP_EXC_INVALID_TAG: case ZAP_EXC_STATISTICS_ERROR:
    case ZAP_EXC_UNICODE_DECODE_ERROR: case ZAP_EXC_UNSUPPORTED_OPERATION:
    case ZAP_EXC_ARGUMENT_ERROR: case ZAP_EXC_JSON_DECODE_ERROR:
    case ZAP_EXC_UNICODE_ENCODE_ERROR:
    case ZAP_EXC_XML_PARSE_ERROR:
        return ZAP_EXC_VALUE_ERROR;
    case ZAP_EXC_BROKEN_BARRIER_ERROR: case ZAP_EXC_BROKEN_EXECUTOR:
    case ZAP_EXC_SUBPROCESS_ERROR:
        return ZAP_EXC_RUNTIME_ERROR;
    case ZAP_EXC_CALLED_PROCESS_ERROR: case ZAP_EXC_TIMEOUT_EXPIRED:
        return ZAP_EXC_SUBPROCESS_ERROR;
    case ZAP_EXC_BROKEN_THREAD_POOL: return ZAP_EXC_BROKEN_EXECUTOR;
    case ZAP_EXC_ZERO_DIVISION_ERROR: case ZAP_EXC_OVERFLOW_ERROR:
        return ZAP_EXC_ARITHMETIC_ERROR;
    case ZAP_EXC_CANCELLED: return ZAP_EXC_BASE;
    default:
        /* A user exception id (>= 1024): thread through its declared
         * `@exception(Parent)` family edge (#1278) if it has one, else default
         * to Exception. A built-in arm above always wins, so user families never
         * perturb the built-in hierarchy. */
        if (type_id >= 1024) {
            int64_t p = zap_exception_user_parent(type_id);
            return p ? p : ZAP_EXC_EXCEPTION;
        }
        return 0;
    }
}

int64_t zap_exception_is_a(void *exc, int64_t expected) {
    if (!exc) return 0;
    ZapException *e = (ZapException *)exc;
    if (e->magic != ZAP_EXCEPTION_MAGIC) return 0;
    int64_t actual = e->type_id;
    /* #2053: process.TimeoutExpired has a second base, TimeoutError (so an
     * `except TimeoutError` written for the former run timeout still catches
     * it); walk that chain too. */
    if (actual == ZAP_EXC_TIMEOUT_EXPIRED) {
        for (int64_t t = ZAP_EXC_TIMEOUT_ERROR; t != 0; t = zap_exception_parent(t)) {
            if (t == expected) return 1;
        }
    }
    while (actual != 0) {
        if (actual == expected) return 1;
        actual = zap_exception_parent(actual);
    }
    return 0;
}

/* Runtime startup: initialize the collector before any Zap code runs. Under
 * Boehm this is `GC_INIT`; under Immix it registers the main OS thread (which
 * runs top-level Zap) as a mutator for the stop-the-world handshake. */
__attribute__((constructor)) static void zap_gc_init(void) {
#ifdef ZAP_GC_IMMIX
    zap_mutator_register();
#else
    GC_INIT();
#endif
}

/* Legacy untyped allocation. Retained for ABI/source stability; under the
 * precise collector every real allocation is descriptor-typed (codegen emits a
 * descriptor for structs and closures), so this is used only for the Boehm
 * build. */
void *zap_alloc(int64_t size) {
#ifdef ZAP_GC_IMMIX
    /* No descriptor: treat as a pointer-free leaf. Codegen does not emit raw
     * zap_alloc under gc-immix (it calls zap_alloc_desc), so this is a safety
     * net rather than a hot path. */
    return zap_gc_alloc_atomic(size);
#else
    void *p = zap_gc_malloc((size_t)size); /* guarded: I#888 */
    if (!p) zap_oom(NULL); /* unchecked NULL would nil-deref in generated code (#697) */
    return p;
#endif
}

/* ---------------------------------------------------------------------------
 * Uniform GC control surface (ticket #77 signals, backend-agnostic): one symbol
 * each backend implements, so a SIGUSR1 "force GC + memory stats" handler (and
 * any future runtime introspection) calls it without `#ifdef`-ing per backend.
 *   - zap_gc_collect(): force a full collection now.
 *   - zap_gc_stats(heap_bytes, live_bytes): current mapped-heap bytes and the
 *     live/used bytes as of the last collection (best-effort per backend).
 *   - zap_gc_mem_stats(heap, live, free, gc_count): the full `gc.stats()`
 *     snapshot, all four read from one reading so they are mutually consistent
 *     (#2080).
 *   - zap_gc_count(): number of collections run so far (GC cycle count).
 * The Immix implementations live in zapgc.inc.c (included below); the Boehm
 * ones wrap bdwgc here. */
int64_t zap_gc_count(void);
#ifndef ZAP_GC_IMMIX
/* gc.disable()/enable() control (#2082). A plain process-wide flag (Python's
 * model, not a nesting counter). bdwgc's GC_disable/GC_enable form a counter, so
 * we only ever toggle it on a real state change (CAS-free: the ctl mutex
 * serializes the flag and the paired libgc calls) to keep that counter balanced.
 * zap_gc_ctl_mu is a leaf lock — never taken by the allocator and never held
 * across a coroutine park — so holding it across the guarded GC_gcollect in
 * zap_gc_collect cannot self-deadlock an M. */
static int zap_gc_user_disabled = 0;
static pthread_mutex_t zap_gc_ctl_mu = PTHREAD_MUTEX_INITIALIZER;
/* Force a full collection NOW even while automatic collection is disabled: under
 * GC_disable bdwgc's GC_gcollect is a no-op, so bracket it with a matched
 * enable/disable (net-zero on bdwgc's counter) while holding the ctl mutex so no
 * concurrent disable/enable can unbalance it. Python collects while disabled;
 * this gives both backends that behaviour. */
void zap_gc_collect(void) {
    pthread_mutex_lock(&zap_gc_ctl_mu);
    if (zap_gc_user_disabled) {
        zap_gc_enable_guarded();
        zap_gc_collect_guarded(); /* I#888: no-preempt window inside */
        zap_gc_disable_guarded();
    } else {
        zap_gc_collect_guarded(); /* I#888: no-preempt window inside */
    }
    pthread_mutex_unlock(&zap_gc_ctl_mu);
}
void zap_gc_disable(void) {
    pthread_mutex_lock(&zap_gc_ctl_mu);
    if (!zap_gc_user_disabled) {
        zap_gc_user_disabled = 1;
        zap_gc_disable_guarded();
    }
    pthread_mutex_unlock(&zap_gc_ctl_mu);
}
void zap_gc_enable(void) {
    pthread_mutex_lock(&zap_gc_ctl_mu);
    if (zap_gc_user_disabled) {
        zap_gc_user_disabled = 0;
        zap_gc_enable_guarded();
    }
    pthread_mutex_unlock(&zap_gc_ctl_mu);
}
int64_t zap_gc_is_enabled(void) {
    pthread_mutex_lock(&zap_gc_ctl_mu);
    int64_t on = zap_gc_user_disabled ? 0 : 1;
    pthread_mutex_unlock(&zap_gc_ctl_mu);
    return on;
}
int64_t zap_gc_bytes_since(void) { return zap_gc_bytes_since_guarded(); }
void zap_gc_stats(int64_t *heap_bytes, int64_t *live_bytes) {
    size_t heap, freeb;
    zap_gc_heap_sizes(&heap, &freeb);
    if (heap_bytes) {
        *heap_bytes = (int64_t)heap;
    }
    if (live_bytes) {
        *live_bytes = (int64_t)(heap > freeb ? heap - freeb : 0);
    }
}
int64_t zap_gc_count(void) { return (int64_t)GC_get_gc_no(); }
/* Full `gc.stats()` snapshot (#2080). bdwgc reports genuinely-free bytes, so on
 * Boehm free_bytes never counts allocated or reserved memory; live_bytes is
 * heap - free and therefore INCLUDES unreachable garbage not yet collected (the
 * documented cross-collector difference — Immix's live_bytes is marked bytes as
 * of the last collection). heap, free and the cycle count are read back-to-back
 * (bdwgc has no single combined query); arena objects under Boehm are ordinary
 * GC allocations, live while reachable, so they are never in free_bytes. */
void zap_gc_mem_stats(int64_t *heap_bytes, int64_t *live_bytes, int64_t *free_bytes,
                      int64_t *gc_count) {
    size_t heap, freeb;
    zap_gc_heap_sizes(&heap, &freeb);
    if (heap_bytes) {
        *heap_bytes = (int64_t)heap;
    }
    if (live_bytes) {
        *live_bytes = (int64_t)(heap > freeb ? heap - freeb : 0);
    }
    if (free_bytes) {
        *free_bytes = (int64_t)freeb;
    }
    if (gc_count) {
        *gc_count = (int64_t)GC_get_gc_no();
    }
}
#endif

/* Descriptor-typed allocation the compiler calls for struct / closure objects
 * (ticket #48). Exposed with C linkage so codegen can declare and call it. */
void *zap_alloc_typed(const ZapTypeDesc *desc) { return zap_alloc_desc(desc); }

void *zap_str_new(const char *data, int64_t len) {
    if (len < 0) {
        len = 0;
    }
    ZapStr *s = zap_str_alloc(len);
    if (len > 0) {
        memcpy(s->data, data, (size_t)len);
    }
    return s;
}

/* Complex scalars are immutable, pointer-free GC objects. Keeping their two
 * doubles behind a stable pointer makes the ABI uniform for calls, locals and
 * return values on every native target. */
typedef struct {
    double re;
    double im;
} ZapComplex;
void zap_panic(void *exc);
void zap_raise(void *exc);
void zap_panic_typed(int64_t type_id, void *message);
/* Defined in the runtime fragments (json.inc.c / array.inc.c), included AFTER
 * the dict code below — forward-declared here for the `d[k]` KeyError message
 * (#2174), which renders the missing key the way CPython's `KeyError: <repr>`
 * does: `zap_str_repr` for a `str` key, `zap_f64_to_str` for a `float` key. */
void *zap_str_repr(void *sp);
void *zap_f64_to_str(double v);

static ZapComplex *zap_complex_alloc(double re, double im) {
    ZapComplex *z = (ZapComplex *)zap_buf((int64_t)sizeof(ZapComplex));
    z->re = re;
    z->im = im;
    return z;
}

void *zap_complex_new(double re, double im) { return zap_complex_alloc(re, im); }
void *zap_complex_from_f64(double re) { return zap_complex_alloc(re, 0.0); }
/* Parse a Python-style complex literal (#1657): `re`, `im j`, or `re +/- im j`,
 * with optional surrounding whitespace and one layer of parens. A malformed
 * string raises a catchable ValueError, like `float(str)`. */
void *zap_complex_from_str(void *sp) {
    const ZapStr *s = (const ZapStr *)sp;
#define ZAP_CX_WS(c)                                                           \
    ((c) == ' ' || (c) == '\t' || (c) == '\n' || (c) == '\r' || (c) == '\f' || \
     (c) == '\v')
    int64_t a = 0, b = s->len;
    while (a < b && ZAP_CX_WS((unsigned char)s->data[a])) a++;
    while (b > a && ZAP_CX_WS((unsigned char)s->data[b - 1])) b--;
    if (b - a >= 2 && s->data[a] == '(' && s->data[b - 1] == ')') {
        a++;
        b--;
        while (a < b && ZAP_CX_WS((unsigned char)s->data[a])) a++;
        while (b > a && ZAP_CX_WS((unsigned char)s->data[b - 1])) b--;
    }
    int64_t n = b - a;
    if (n < 0) n = 0;
    char stackbuf[128];
    char *buf = stackbuf;
    char *heap = NULL;
    if ((size_t)n >= sizeof(stackbuf)) {
        heap = (char *)malloc((size_t)n + 1);
        if (!heap) abort();
        buf = heap;
    }
    memcpy(buf, s->data + a, (size_t)n);
    buf[n] = '\0';
    int bad = (n == 0);
    for (int64_t i = 0; !bad && i < n; i++)
        if (ZAP_CX_WS((unsigned char)buf[i])) bad = 1;
    double re = 0.0, im = 0.0;
    if (!bad) {
        char *p = buf;
        char *end = NULL;
        double x = strtod(p, &end);
        if (end == p) {
            bad = 1; /* no leading number (e.g. "j") */
        } else if (*end == 'j' || *end == 'J') {
            if (end[1] != '\0') bad = 1; /* trailing junk after `j` */
            else im = x;                 /* pure imaginary, e.g. "2j" */
        } else if (*end == '\0') {
            re = x; /* pure real, e.g. "1.5" */
        } else if (*end == '+' || *end == '-') {
            re = x;
            char *end2 = NULL;
            double y = strtod(end, &end2); /* the sign is part of the imaginary */
            if (end2 == end || !(*end2 == 'j' || *end2 == 'J') || end2[1] != '\0')
                bad = 1; /* e.g. "1+j", "1+2", "1+2j3" */
            else
                im = y;
        } else {
            bad = 1;
        }
    }
    if (heap) free(heap);
    if (bad)
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_str_new("complex() arg is a malformed string", 35));
#undef ZAP_CX_WS
    return zap_complex_new(re, im);
}
void *zap_complex_add(void *ap, void *bp) {
    const ZapComplex *a = (const ZapComplex *)ap;
    const ZapComplex *b = (const ZapComplex *)bp;
    return zap_complex_alloc(a->re + b->re, a->im + b->im);
}
void *zap_complex_sub(void *ap, void *bp) {
    const ZapComplex *a = (const ZapComplex *)ap;
    const ZapComplex *b = (const ZapComplex *)bp;
    return zap_complex_alloc(a->re - b->re, a->im - b->im);
}
void *zap_complex_mul(void *ap, void *bp) {
    const ZapComplex *a = (const ZapComplex *)ap;
    const ZapComplex *b = (const ZapComplex *)bp;
    return zap_complex_alloc(a->re * b->re - a->im * b->im,
                             a->re * b->im + a->im * b->re);
}
void *zap_complex_div(void *ap, void *bp) {
    const ZapComplex *a = (const ZapComplex *)ap;
    const ZapComplex *b = (const ZapComplex *)bp;
    double d = b->re * b->re + b->im * b->im;
    if (d == 0.0) {
        zap_panic_typed(ZAP_EXC_ZERO_DIVISION_ERROR,
                        zap_str_new("complex division by zero", 24));
    }
    return zap_complex_alloc((a->re * b->re + a->im * b->im) / d,
                             (a->im * b->re - a->re * b->im) / d);
}
void *zap_complex_pow(void *ap, void *bp) {
    const ZapComplex *a = (const ZapComplex *)ap;
    const ZapComplex *b = (const ZapComplex *)bp;
    double radius = hypot(a->re, a->im);
    if (radius == 0.0) {
        if (b->re == 0.0 && b->im == 0.0) {
            return zap_complex_alloc(1.0, 0.0);
        }
        return zap_complex_alloc(0.0, 0.0);
    }
    double log_r = log(radius);
    double theta = atan2(a->im, a->re);
    double magnitude = exp(b->re * log_r - b->im * theta);
    double phase = b->im * log_r + b->re * theta;
    return zap_complex_alloc(magnitude * cos(phase), magnitude * sin(phase));
}
int64_t zap_complex_eq(void *ap, void *bp) {
    const ZapComplex *a = (const ZapComplex *)ap;
    const ZapComplex *b = (const ZapComplex *)bp;
    return a->re == b->re && a->im == b->im;
}
int64_t zap_complex_truthy(void *p) {
    const ZapComplex *z = (const ZapComplex *)p;
    return z->re != 0.0 || z->im != 0.0;
}
void *zap_complex_neg(void *p) {
    const ZapComplex *z = (const ZapComplex *)p;
    return zap_complex_alloc(-z->re, -z->im);
}
/* Part accessors (#2153). `.real`/`.imag` read a lane back as f64; both lanes
 * (signed zero, inf, nan) are returned verbatim. `conjugate` negates only the
 * imaginary lane; `abs` is the magnitude; `angle` is the phase atan2(im, re),
 * in radians (deg == 0) or degrees (deg != 0). */
double zap_complex_real(void *p) { return ((const ZapComplex *)p)->re; }
double zap_complex_imag(void *p) { return ((const ZapComplex *)p)->im; }
void *zap_complex_conjugate(void *p) {
    const ZapComplex *z = (const ZapComplex *)p;
    return zap_complex_alloc(z->re, -z->im);
}
double zap_complex_abs(void *p) {
    const ZapComplex *z = (const ZapComplex *)p;
    return hypot(z->re, z->im);
}
double zap_complex_angle(void *p, int64_t deg) {
    const ZapComplex *z = (const ZapComplex *)p;
    double a = atan2(z->im, z->re);
    return deg ? a * (180.0 / 3.14159265358979323846) : a;
}
void *zap_complex_to_str(void *p) {
    const ZapComplex *z = (const ZapComplex *)p;
    char buf[128];
    int n = snprintf(buf, sizeof(buf), "(%g%+gj)", z->re, z->im);
    return zap_str_new(buf, (int64_t)n);
}

/* Arbitrary precision integers use immutable base-2^32 limbs in pointer-free
 * GC objects. Temporary limb buffers use malloc and only the final result is
 * published to the GC, so intermediate C locals never need to be traced. */
typedef struct {
    int32_t sign;
    uint32_t n;
    uint32_t limb[];
} ZapBigInt;

typedef struct {
    uint32_t n;
    uint32_t *limb;
} ZapBigRaw;

static void zap_big_trim(ZapBigRaw *a) {
    while (a->n && a->limb[a->n - 1] == 0) a->n--;
}
static int zap_big_cmp_abs(const ZapBigInt *a, const ZapBigInt *b) {
    if (a->n != b->n) return a->n < b->n ? -1 : 1;
    for (uint32_t i = a->n; i; i--) {
        if (a->limb[i - 1] != b->limb[i - 1])
            return a->limb[i - 1] < b->limb[i - 1] ? -1 : 1;
    }
    return 0;
}
static ZapBigInt *zap_big_make(int sign, const uint32_t *limbs, uint32_t n) {
    while (n && limbs[n - 1] == 0) n--;
    ZapBigInt *v = (ZapBigInt *)zap_buf((int64_t)(sizeof(ZapBigInt) + n * sizeof(uint32_t)));
    v->sign = n ? (sign < 0 ? -1 : 1) : 0;
    v->n = n;
    if (n) memcpy(v->limb, limbs, n * sizeof(uint32_t));
    return v;
}
static ZapBigRaw zap_big_raw_copy(const ZapBigInt *a) {
    ZapBigRaw r = {a->n, NULL};
    if (r.n) {
        r.limb = (uint32_t *)calloc(r.n, sizeof(uint32_t));
        if (!r.limb) abort();
        memcpy(r.limb, a->limb, r.n * sizeof(uint32_t));
    }
    return r;
}
static ZapBigRaw zap_big_raw_mul(const uint32_t *a, uint32_t an,
                                const uint32_t *b, uint32_t bn) {
    ZapBigRaw r = {an + bn, NULL};
    r.limb = (uint32_t *)calloc(r.n ? r.n : 1, sizeof(uint32_t));
    if (!r.limb) abort();
    for (uint32_t i = 0; i < an; i++) {
        uint64_t carry = 0;
        for (uint32_t j = 0; j < bn; j++) {
            uint64_t x = (uint64_t)a[i] * b[j] + r.limb[i + j] + carry;
            r.limb[i + j] = (uint32_t)x;
            carry = x >> 32;
        }
        uint32_t k = i + bn;
        while (carry && k < r.n) {
            uint64_t x = (uint64_t)r.limb[k] + carry;
            r.limb[k++] = (uint32_t)x;
            carry = x >> 32;
        }
    }
    zap_big_trim(&r);
    return r;
}
static int zap_big_raw_cmp(const uint32_t *a, uint32_t an,
                           const uint32_t *b, uint32_t bn) {
    if (an != bn) return an < bn ? -1 : 1;
    for (uint32_t i = an; i; i--) {
        if (a[i - 1] != b[i - 1]) return a[i - 1] < b[i - 1] ? -1 : 1;
    }
    return 0;
}
static void zap_big_raw_sub(uint32_t *a, uint32_t *an,
                            const uint32_t *b, uint32_t bn) {
    uint64_t borrow = 0;
    for (uint32_t i = 0; i < *an; i++) {
        uint64_t av = a[i];
        uint64_t bv = (i < bn ? b[i] : 0) + borrow;
        a[i] = (uint32_t)(av - bv);
        borrow = av < bv;
    }
    while (*an && a[*an - 1] == 0) (*an)--;
}
static void zap_big_raw_add(uint32_t *a, uint32_t *an,
                            const uint32_t *b, uint32_t bn, uint32_t cap) {
    uint64_t carry = 0;
    uint32_t n = *an > bn ? *an : bn;
    for (uint32_t i = 0; i < n; i++) {
        uint64_t x = (i < *an ? a[i] : 0) + (uint64_t)(i < bn ? b[i] : 0) + carry;
        a[i] = (uint32_t)x;
        carry = x >> 32;
    }
    *an = n;
    if (carry && n < cap) a[(*an)++] = (uint32_t)carry;
}
/* Unsigned raw divmod on base-2^32 little-endian limb buffers. Computes
 * q = a / b and r = a % b (both non-negative). The inputs are trimmed
 * magnitudes (top limb non-zero, or length 0 for zero); the outputs are
 * trimmed and malloc-allocated so callers can free()/realloc() them.
 *
 * Historically this walked the dividend bit-by-bit, shifting every active
 * remainder limb on each of `an*32` steps (cost ~ numerator_bits *
 * remainder_limbs). A near-equal-length division with a one-limb quotient
 * therefore paid a full bit-length scan — the pidigits hot path (#1084).
 *
 * This is a word-wise long division: a single-limb fast path (schoolbook
 * division by a scalar) and, for multi-limb divisors, Knuth Algorithm D
 * (TAOCP vol. 2, 4.3.1): normalize so the divisor's top limb has its high
 * bit set, estimate each quotient limb from the top two numerator limbs
 * over the top divisor limb (with the two-limb correction), multiply-and-
 * subtract, add back on the rare over-estimate, then de-normalize the
 * remainder. A small quotient now costs ~O(n) limb operations. Sign and
 * floor/modulo semantics are applied by the signed wrapper and are
 * unchanged. */
static void zap_big_raw_divmod(const uint32_t *a, uint32_t an,
                               const uint32_t *b, uint32_t bn,
                               ZapBigRaw *q, ZapBigRaw *r) {
    /* Divide-by-zero: defensive — the signed wrapper already raises before
     * reaching here. Return 0/0 with freeable buffers. */
    if (!bn) {
        q->n = 0; q->limb = (uint32_t *)calloc(1, sizeof(uint32_t));
        r->n = 0; r->limb = (uint32_t *)calloc(1, sizeof(uint32_t));
        if (!q->limb || !r->limb) abort();
        return;
    }
    /* a < b (also covers a == 0): quotient 0, remainder = a. */
    if (zap_big_raw_cmp(a, an, b, bn) < 0) {
        q->n = 0; q->limb = (uint32_t *)calloc(1, sizeof(uint32_t));
        r->limb = (uint32_t *)calloc(an ? an : 1, sizeof(uint32_t));
        if (!q->limb || !r->limb) abort();
        if (an) memcpy(r->limb, a, an * sizeof(uint32_t));
        r->n = an; zap_big_trim(r);
        return;
    }
    /* Single-limb divisor: schoolbook long division by a scalar. */
    if (bn == 1) {
        uint32_t d = b[0];
        q->limb = (uint32_t *)calloc(an, sizeof(uint32_t));
        if (!q->limb) abort();
        q->n = an;
        uint64_t rem = 0;
        for (uint32_t i = an; i; i--) {
            uint64_t cur = (rem << 32) | a[i - 1];
            q->limb[i - 1] = (uint32_t)(cur / d);
            rem = cur % d;
        }
        zap_big_trim(q);
        r->limb = (uint32_t *)calloc(1, sizeof(uint32_t));
        if (!r->limb) abort();
        r->limb[0] = (uint32_t)rem;
        r->n = rem ? 1 : 0;
        return;
    }
    /* Knuth Algorithm D. Here an >= bn >= 2. */
    uint32_t m = an, n = bn;
    int s = 0;
    for (uint32_t top = b[n - 1]; !(top & 0x80000000u); top <<= 1) s++;
    uint32_t *vn = (uint32_t *)calloc(n, sizeof(uint32_t));
    uint32_t *un = (uint32_t *)calloc((size_t)m + 1, sizeof(uint32_t));
    if (!vn || !un) abort();
    /* Normalize the divisor so vn[n-1] has its high bit set. */
    for (uint32_t i = n - 1; i; i--)
        vn[i] = (b[i] << s) | (s ? (uint32_t)((uint64_t)b[i - 1] >> (32 - s)) : 0u);
    vn[0] = b[0] << s;
    /* Normalize the dividend by the same shift (gains one high limb). */
    un[m] = s ? (uint32_t)((uint64_t)a[m - 1] >> (32 - s)) : 0u;
    for (uint32_t i = m - 1; i; i--)
        un[i] = (a[i] << s) | (s ? (uint32_t)((uint64_t)a[i - 1] >> (32 - s)) : 0u);
    un[0] = a[0] << s;

    q->limb = (uint32_t *)calloc((size_t)(m - n) + 1, sizeof(uint32_t));
    if (!q->limb) abort();
    q->n = m - n + 1;

    const uint64_t BASE = 0x100000000ull;
    for (uint32_t j = m - n + 1; j--;) {
        /* Estimate quotient limb from the top two numerator limbs. */
        uint64_t num = (uint64_t)un[j + n] * BASE + un[j + n - 1];
        uint64_t qhat = num / vn[n - 1];
        uint64_t rhat = num % vn[n - 1];
        while (qhat >= BASE ||
               qhat * vn[n - 2] > rhat * BASE + un[j + n - 2]) {
            qhat--;
            rhat += vn[n - 1];
            if (rhat >= BASE) break;
        }
        /* Multiply divisor by qhat and subtract from the numerator window. */
        int64_t k = 0;
        for (uint32_t i = 0; i < n; i++) {
            uint64_t p = qhat * vn[i];
            int64_t t = (int64_t)un[j + i] - k - (int64_t)(uint32_t)p;
            un[j + i] = (uint32_t)t;
            k = (int64_t)(p >> 32) - (t >> 32);
        }
        int64_t t = (int64_t)un[j + n] - k;
        un[j + n] = (uint32_t)t;
        /* Over-estimate (by at most one): add the divisor back. */
        if (t < 0) {
            qhat--;
            uint64_t carry = 0;
            for (uint32_t i = 0; i < n; i++) {
                uint64_t sum = (uint64_t)un[j + i] + vn[i] + carry;
                un[j + i] = (uint32_t)sum;
                carry = sum >> 32;
            }
            un[j + n] = (uint32_t)(un[j + n] + carry);
        }
        q->limb[j] = (uint32_t)qhat;
    }
    zap_big_trim(q);
    /* De-normalize the remainder: r = (normalized remainder) >> s. */
    r->limb = (uint32_t *)calloc(n, sizeof(uint32_t));
    if (!r->limb) abort();
    for (uint32_t i = 0; i < n; i++)
        r->limb[i] = s ? (uint32_t)((un[i] >> s) | ((uint64_t)un[i + 1] << (32 - s)))
                       : un[i];
    r->n = n; zap_big_trim(r);
    free(un); free(vn);
}
static ZapBigInt *zap_big_parse_chars(const char *s, int64_t len) {
    int sign = 1;
    int64_t i = 0;
    if (i < len && (s[i] == '-' || s[i] == '+')) {
        if (s[i++] == '-') sign = -1;
    }
    unsigned radix = 10;
    if (i + 1 < len && s[i] == '0') {
        if (s[i + 1] == 'x' || s[i + 1] == 'X') radix = 16;
        else if (s[i + 1] == 'o' || s[i + 1] == 'O') radix = 8;
        else if (s[i + 1] == 'b' || s[i + 1] == 'B') radix = 2;
        if (radix != 10) i += 2;
    }
    uint32_t cap = (uint32_t)(len * 2 / 8 + 2);
    uint32_t *limbs = (uint32_t *)calloc(cap, sizeof(uint32_t));
    if (!limbs) abort();
    uint32_t n = 0;
    int saw_digit = 0;
    for (; i < len; i++) {
        unsigned char c = (unsigned char)s[i];
        if (c == '_') continue;
        unsigned d = c >= '0' && c <= '9' ? c - '0'
                   : c >= 'a' && c <= 'f' ? c - 'a' + 10
                   : c >= 'A' && c <= 'F' ? c - 'A' + 10 : radix;
        if (d >= radix) {
            free(limbs);
            /* `bigint(str)` on a malformed string raises a catchable ValueError
             * (#1657), like `int(str)`. The literal path is lexer-validated, so it
             * never reaches here. */
            zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                            zap_str_new("invalid literal for bigint", 26));
            return NULL;
        }
        saw_digit = 1;
        uint64_t carry = d;
        for (uint32_t j = 0; j < n; j++) {
            uint64_t x = (uint64_t)limbs[j] * radix + carry;
            limbs[j] = (uint32_t)x;
            carry = x >> 32;
        }
        if (carry && n < cap) limbs[n++] = (uint32_t)carry;
    }
    if (!saw_digit) {
        free(limbs);
        const char message[] = "invalid literal for bigint";
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(message, sizeof message - 1));
        return NULL;
    }
    ZapBigInt *v = zap_big_make(sign, limbs, n);
    free(limbs);
    return v;
}
void *zap_bigint_from_str(void *sp) {
    const ZapStr *s = (const ZapStr *)sp;
    return zap_big_parse_chars(s->data, s->len);
}
void *zap_bigint_from_i64(int64_t x) {
    uint64_t mag = x < 0 ? (uint64_t)(-(x + 1)) + 1 : (uint64_t)x;
    uint32_t limbs[2] = {(uint32_t)mag, (uint32_t)(mag >> 32)};
    return zap_big_make(x < 0 ? -1 : 1, limbs, limbs[1] ? 2 : limbs[0] ? 1 : 0);
}
/* Zero-extend an UNSIGNED fixed-width source (uint8/16/32/64, usize) to its
 * true unsigned magnitude (#2283). The signed `zap_bigint_from_i64` reinterprets
 * the bit pattern, so a `uint64` above INT64_MAX arrived as a negative int64 and
 * built the wrong value (`bigint(uint64 max)` was -1); lowering routes an
 * unsigned source here instead. `x == 0` trims to the canonical zero (sign 0). */
void *zap_bigint_from_u64(uint64_t x) {
    uint32_t limbs[2] = {(uint32_t)x, (uint32_t)(x >> 32)};
    return zap_big_make(1, limbs, limbs[1] ? 2 : limbs[0] ? 1 : 0);
}
void *zap_bigint_from_f64(double x) {
    if (!isfinite(x)) zap_panic(zap_str_new("cannot convert non-finite float to bigint", 41));
    char buf[384];
    int n = snprintf(buf, sizeof(buf), "%.0f", trunc(x));
    return zap_big_parse_chars(buf, n);
}
/* bigint -> float64, rounded once to nearest with ties to even (#2503), like
 * CPython's float(int). The top 64 significant bits are converted by the C
 * u64 -> double conversion; any nonzero bit below them is folded into the
 * lowest kept bit as a sticky bit, which preserves the rounding decision
 * because 64 bits leave 11 bits below the binary64 guard bit. A magnitude
 * that rounds to 2**1024 or beyond raises OverflowError. */
double zap_bigint_to_f64(void *p) {
    const ZapBigInt *a = (const ZapBigInt *)p;
    if (a->n == 0) return 0.0;
    uint32_t top = a->limb[a->n - 1];
    int top_bits = 0;
    while (top_bits < 32 && (top >> top_bits) != 0) top_bits++;
    int64_t bits = (int64_t)(a->n - 1) * 32 + top_bits;
    uint64_t mantissa = 0;
    int64_t shift = bits > 64 ? bits - 64 : 0;
    for (int64_t b = 63; b >= 0; b--) {
        int64_t pos = shift + b;
        if (pos >= bits) continue;
        uint64_t bit = (a->limb[pos / 32] >> (pos % 32)) & 1u;
        mantissa |= bit << b;
    }
    if (shift > 0) {
        int sticky = 0;
        int64_t whole = shift / 32;
        for (int64_t i = 0; i < whole && !sticky; i++) sticky = a->limb[i] != 0;
        if (!sticky && shift % 32) {
            sticky = (a->limb[whole] & ((1u << (shift % 32)) - 1u)) != 0;
        }
        mantissa |= (uint64_t)sticky;
    }
    double x = (double)mantissa;
    if (shift > 0) {
        if (shift > 2000) {
            x = HUGE_VAL;
        } else {
            x = ldexp(x, (int)shift);
        }
    }
    if (isinf(x)) {
        const char message[] = "int too large to convert to float";
        zap_panic_typed(ZAP_EXC_OVERFLOW_ERROR,
                        zap_str_new(message, sizeof message - 1));
    }
    return a->sign < 0 ? -x : x;
}
int64_t zap_bigint_to_i64(void *p) {
    const ZapBigInt *a = (const ZapBigInt *)p;
    if (a->n > 2 || (a->n == 2 &&
        ((a->sign >= 0 && a->limb[1] > 0x7fffffffU) ||
         (a->sign < 0 && (a->limb[1] > 0x80000000U ||
          (a->limb[1] == 0x80000000U && a->limb[0] != 0)))))) {
        const char message[] = "bigint does not fit in int64";
        zap_panic_typed(ZAP_EXC_OVERFLOW_ERROR,
                        zap_str_new(message, sizeof message - 1));
    }
    uint64_t mag = a->n ? a->limb[0] : 0;
    if (a->n > 1) mag |= (uint64_t)a->limb[1] << 32;
    if (a->sign < 0) return mag == (1ULL << 63) ? INT64_MIN : -(int64_t)mag;
    return (int64_t)mag;
}
/* bigint -> uint64 (#2283): the exact value for a bigint in [0, 2^64). Unlike
 * the fixed-width `int64(uint64)` reinterpret, bigint -> fixed-width is
 * RANGE-CHECKED in both sign directions (matching the signed `to_i64` above),
 * so a negative bigint or one >= 2^64 raises a catchable OverflowError (a
 * subclass of ArithmeticError, CPython parity) rather than wrapping. `n <= 2`
 * is always representable: the two limbs hold the full low 64 bits, and uint64
 * max is exactly the all-ones two-limb value. */
uint64_t zap_bigint_to_u64(void *p) {
    const ZapBigInt *a = (const ZapBigInt *)p;
    if (a->sign < 0) {
        zap_panic_typed(ZAP_EXC_OVERFLOW_ERROR,
            zap_str_new("cannot convert negative bigint to uint64", 40));
    }
    if (a->n > 2) {
        zap_panic_typed(ZAP_EXC_OVERFLOW_ERROR,
            zap_str_new("bigint does not fit in uint64", 29));
    }
    uint64_t mag = a->n ? a->limb[0] : 0;
    if (a->n > 1) mag |= (uint64_t)a->limb[1] << 32;
    return mag;
}
int32_t zap_bigint_to_i32(void *p) {
    const ZapBigInt *a = (const ZapBigInt *)p;
    if (a->n > 1 || (a->n == 1 &&
        ((a->sign >= 0 && a->limb[0] > INT32_MAX) ||
         (a->sign < 0 && a->limb[0] > (uint32_t)INT32_MAX + 1u)))) {
        zap_panic(zap_str_new("bigint does not fit in int32", 28));
    }
    uint32_t mag = a->n ? a->limb[0] : 0;
    if (a->sign < 0) return mag == 0x80000000u ? INT32_MIN : -(int32_t)mag;
    return (int32_t)mag;
}
int64_t zap_bigint_cmp(void *ap, void *bp) {
    const ZapBigInt *a = (const ZapBigInt *)ap;
    const ZapBigInt *b = (const ZapBigInt *)bp;
    if (a->sign != b->sign) return a->sign < b->sign ? -1 : 1;
    return a->sign < 0 ? -zap_big_cmp_abs(a, b) : zap_big_cmp_abs(a, b);
}
void *zap_bigint_neg(void *p) {
    const ZapBigInt *a = (const ZapBigInt *)p;
    return zap_big_make(-a->sign, a->limb, a->n);
}
void *zap_bigint_add(void *ap, void *bp) {
    const ZapBigInt *a = (const ZapBigInt *)ap, *b = (const ZapBigInt *)bp;
    uint32_t cap = (a->n > b->n ? a->n : b->n) + 1;
    uint32_t *out = (uint32_t *)calloc(cap, sizeof(uint32_t)); if (!out) abort();
    uint32_t n = a->n;
    if (!a->sign) { memcpy(out,b->limb,b->n*4); n=b->n; }
    else if (!b->sign) memcpy(out,a->limb,a->n*4);
    else if (a->sign && b->sign && a->sign == b->sign) {
        memcpy(out,a->limb,a->n*4); n=a->n;
        zap_big_raw_add(out,&n,b->limb,b->n,cap);
    } else if (a->sign && b->sign && a->sign != b->sign) {
        int c = zap_big_cmp_abs(a,b);
        const ZapBigInt *big = c >= 0 ? a : b, *small = c >= 0 ? b : a;
        memcpy(out,big->limb,big->n*4); n=big->n;
        zap_big_raw_sub(out,&n,small->limb,small->n);
    }
    int sign = !a->sign ? b->sign : !b->sign ? a->sign :
               a->sign == b->sign ? a->sign : zap_big_cmp_abs(a,b) >= 0 ? a->sign : b->sign;
    ZapBigInt *v = zap_big_make(sign,out,n); free(out); return v;
}
void *zap_bigint_sub(void *ap, void *bp) {
    const ZapBigInt *b = (const ZapBigInt *)bp;
    /* The operand is immutable; subtract through magnitude/sign cases. */
    const ZapBigInt *a = (const ZapBigInt *)ap;
    uint32_t cap = (a->n > b->n ? a->n : b->n) + 1;
    uint32_t *out=(uint32_t *)calloc(cap,sizeof(uint32_t)); if(!out) abort();
    uint32_t n=a->n;
    int bs=-b->sign;
    if(!a->sign){memcpy(out,b->limb,b->n*4);n=b->n;}
    else if(!b->sign)memcpy(out,a->limb,a->n*4);
    else if(a->sign==bs){memcpy(out,a->limb,a->n*4);zap_big_raw_add(out,&n,b->limb,b->n,cap);}
    else {int c=zap_big_cmp_abs(a,b);const ZapBigInt*big=c>=0?a:b,*small=c>=0?b:a;memcpy(out,big->limb,big->n*4);n=big->n;zap_big_raw_sub(out,&n,small->limb,small->n);}
    int sign=!a->sign?bs:!b->sign?a->sign:a->sign==bs?a->sign:zap_big_cmp_abs(a,b)>=0?a->sign:bs;
    ZapBigInt*v=zap_big_make(sign,out,n);free(out);return v;
}
void *zap_bigint_mul(void *ap, void *bp) {
    const ZapBigInt *a=(const ZapBigInt*)ap,*b=(const ZapBigInt*)bp;
    ZapBigRaw r=zap_big_raw_mul(a->limb,a->n,b->limb,b->n);
    ZapBigInt*v=zap_big_make(a->sign*b->sign,r.limb,r.n);free(r.limb);return v;
}
static void zap_big_divmod_signed(const ZapBigInt*a,const ZapBigInt*b,ZapBigRaw*q,ZapBigRaw*r,int*qs,int*rs){
    if(!b->sign)zap_panic_typed(ZAP_EXC_ZERO_DIVISION_ERROR,zap_str_new("integer division or modulo by zero",34));
    zap_big_raw_divmod(a->limb,a->n,b->limb,b->n,q,r);
    *qs=a->sign*b->sign;*rs=a->sign;
    if(a->sign!=b->sign&&r->n){
        /* floor quotient: |q| += 1, |r| = |b| - |r|; remainder follows b. */
        uint64_t carry=1;for(uint32_t i=0;i<q->n&&carry;i++){uint64_t x=(uint64_t)q->limb[i]+carry;q->limb[i]=(uint32_t)x;carry=x>>32;}
        if(carry){q->limb=(uint32_t*)realloc(q->limb,(q->n+1)*4);q->limb[q->n++]=(uint32_t)carry;}
        uint32_t *tmp=(uint32_t*)calloc(b->n+1,4);if(!tmp)abort();memcpy(tmp,b->limb,b->n*4);uint32_t tn=b->n;zap_big_raw_sub(tmp,&tn,r->limb,r->n);free(r->limb);r->limb=tmp;r->n=tn;*rs=b->sign;
    }else *rs=b->sign;
}
void *zap_bigint_floordiv(void *ap,void *bp){const ZapBigInt*a=ap,*b=bp;ZapBigRaw q,r;int qs,rs;zap_big_divmod_signed(a,b,&q,&r,&qs,&rs);ZapBigInt*v=zap_big_make(qs,q.limb,q.n);free(q.limb);free(r.limb);return v;}
void *zap_bigint_mod(void *ap,void *bp){const ZapBigInt*a=ap,*b=bp;ZapBigRaw q,r;int qs,rs;zap_big_divmod_signed(a,b,&q,&r,&qs,&rs);ZapBigInt*v=zap_big_make(rs,r.limb,r.n);free(q.limb);free(r.limb);return v;}
void *zap_bigint_pow(void *bp, void *ep) {
    const ZapBigInt *b = bp;
    const ZapBigInt *e = ep;
    int negative = b->sign < 0 && e->n && (e->limb[0] & 1);
    if (e->sign < 0) {
        if (!b->sign) {
            zap_panic(zap_str_new("zero cannot be raised to a negative power", 41));
            return NULL;
        }
        if (b->n == 1 && b->limb[0] == 1) return zap_bigint_from_i64(negative ? -1 : 1);
        return zap_bigint_from_i64(negative ? -1 : 0);
    }
    if (!e->sign) return zap_bigint_from_i64(1);
    if (!b->sign || (b->n == 1 && b->limb[0] == 1)) {
        return zap_bigint_from_i64(negative ? -1 : b->sign != 0);
    }
    ZapBigRaw acc = {1, calloc(1, sizeof(uint32_t))};
    ZapBigRaw base = zap_big_raw_copy(b);
    if (!acc.limb) abort();
    acc.limb[0] = 1;
    for (uint32_t i = 0; i < e->n; i++) {
        uint32_t bits = e->limb[i];
        for (uint32_t bit = 0; bit < 32; bit++) {
            if (bits & 1) {
                ZapBigRaw product = zap_big_raw_mul(acc.limb, acc.n, base.limb, base.n);
                free(acc.limb);
                acc = product;
            }
            bits >>= 1;
            if (i + 1 == e->n && !bits) break;
            ZapBigRaw squared = zap_big_raw_mul(base.limb, base.n, base.limb, base.n);
            free(base.limb);
            base = squared;
        }
    }
    ZapBigInt *v = zap_big_make(negative ? -1 : 1, acc.limb, acc.n);
    free(acc.limb);
    free(base.limb);
    return v;
}
int64_t zap_bigint_truthy(void*p){return ((ZapBigInt*)p)->sign!=0;}
void *zap_bigint_to_str(void*p){const ZapBigInt*a=p;if(!a->sign)return zap_str_new("0",1);ZapBigRaw r=zap_big_raw_copy(a);uint32_t *chunks=(uint32_t*)calloc(r.n*2+1,4);if(!chunks)abort();uint32_t cn=0;while(r.n){uint64_t rem=0;for(uint32_t i=r.n;i;i--){uint64_t x=(rem<<32)|r.limb[i-1];r.limb[i-1]=(uint32_t)(x/1000000000u);rem=x%1000000000u;}zap_big_trim(&r);chunks[cn++]=(uint32_t)rem;}size_t cap=(size_t)cn*9+2;char*buf=(char*)malloc(cap);if(!buf)abort();size_t n=0;if(a->sign<0)buf[n++]='-';n+=(size_t)snprintf(buf+n,cap-n,"%u",chunks[cn-1]);for(uint32_t i=cn-1;i;i--)n+=(size_t)snprintf(buf+n,cap-n,"%09u",chunks[i-1]);void*s=zap_str_new(buf,(int64_t)n);free(buf);free(chunks);free(r.limb);return s;}

/* bin()/oct()/hex() integer base formatting (#1384). Python sign-magnitude: a
 * negative value is "-0b101", never two's-complement; the `0b`/`0o`/`0x` prefix
 * is chosen by `base` (2/8/16). Digits are lowercase, matching CPython. These
 * never raise — the base is a compile-time constant and the operand is already
 * known to be an integer (sema). */
static const char *zap_base_prefix(int32_t base) {
    return base == 2 ? "0b" : (base == 8 ? "0o" : "0x");
}
static const char ZAP_BASE_DIGITS[] = "0123456789abcdef";

/* Unsigned: the true magnitude, no sign (a `uint64` above INT64_MAX prints its
 * real value). */
void *zap_uint_to_base(uint64_t v, int32_t base) {
    char tmp[64];
    int ti = 0;
    if (v == 0) tmp[ti++] = '0';
    while (v) {
        tmp[ti++] = ZAP_BASE_DIGITS[v % (uint64_t)base];
        v /= (uint64_t)base;
    }
    const char *pfx = zap_base_prefix(base);
    char out[70];
    int o = 0;
    out[o++] = pfx[0];
    out[o++] = pfx[1];
    while (ti) out[o++] = tmp[--ti];
    return zap_str_new(out, o);
}

/* Signed: a leading '-' then the magnitude. `-(uint64_t)v` yields the correct
 * magnitude even for INT64_MIN (whose positive does not fit in int64). */
void *zap_int_to_base(int64_t v, int32_t base) {
    int neg = v < 0;
    uint64_t mag = neg ? -(uint64_t)v : (uint64_t)v;
    char tmp[64];
    int ti = 0;
    if (mag == 0) tmp[ti++] = '0';
    while (mag) {
        tmp[ti++] = ZAP_BASE_DIGITS[mag % (uint64_t)base];
        mag /= (uint64_t)base;
    }
    const char *pfx = zap_base_prefix(base);
    char out[70];
    int o = 0;
    if (neg) out[o++] = '-';
    out[o++] = pfx[0];
    out[o++] = pfx[1];
    while (ti) out[o++] = tmp[--ti];
    return zap_str_new(out, o);
}

/* bigint: short division by `base` over a mutable copy of the base-2^32 limbs
 * (the `zap_bigint_to_str` pattern, dividing by 2/8/16 instead of 1e9), least
 * significant digit first, then reversed with prefix + sign. */
void *zap_bigint_to_base(void *p, int32_t base) {
    const ZapBigInt *a = (const ZapBigInt *)p;
    const char *pfx = zap_base_prefix(base);
    if (!a->sign) {
        char z[3] = {pfx[0], pfx[1], '0'};
        return zap_str_new(z, 3);
    }
    ZapBigRaw r = zap_big_raw_copy(a);
    /* base 2 is the widest: up to 32 digits per 32-bit limb. */
    size_t cap = (size_t)r.n * 32 + 1;
    char *digits = (char *)malloc(cap);
    if (!digits) abort();
    size_t dn = 0;
    while (r.n) {
        uint64_t rem = 0;
        for (uint32_t i = r.n; i; i--) {
            uint64_t x = (rem << 32) | r.limb[i - 1];
            r.limb[i - 1] = (uint32_t)(x / (uint64_t)base);
            rem = x % (uint64_t)base;
        }
        zap_big_trim(&r);
        digits[dn++] = ZAP_BASE_DIGITS[rem];
    }
    char *out = (char *)malloc(dn + 3);
    if (!out) abort();
    size_t o = 0;
    if (a->sign < 0) out[o++] = '-';
    out[o++] = pfx[0];
    out[o++] = pfx[1];
    while (dn) out[o++] = digits[--dn];
    void *s = zap_str_new(out, (int64_t)o);
    free(out);
    free(digits);
    free(r.limb);
    return s;
}

void *zap_str_concat(void *a, void *b) {
    ZapStr *x = (ZapStr *)a;
    ZapStr *y = (ZapStr *)b;
    int64_t n = x->len + y->len;
    /* Allocation never collects mid-call, so x/y stay put while we copy (#837). */
    ZapStr *s = zap_str_alloc(n);
    memcpy(s->data, x->data, (size_t)x->len);
    memcpy(s->data + x->len, y->data, (size_t)y->len);
    return s;
}

/* `str * n` / `bytes * n` repetition (#2176, part of #2171): a fresh `ZapStr`
 * whose payload is the operand's bytes repeated `count` times — CPython
 * sequence-repetition semantics. `str` and `bytes` share the one-buffer
 * `ZapStr` layout, so one helper serves both (the caller types the result as
 * `str` or `bytes`). `count <= 0` (or an empty operand) yields the empty
 * sequence. The result is a NEW object that never aliases the operand.
 * Allocation never collects mid-call, so `s` stays put while we copy (#837).
 * A `len * count` that overflows `int64_t` is an unmaterializable repeat and
 * raises a catchable `MemoryError` (CPython raises `OverflowError`/`MemoryError`
 * here); the lowering calls this through an invoke so `try/except` can catch. */
void *zap_str_repeat(void *sp, int64_t count) {
    ZapStr *s = (ZapStr *)sp;
    if (count <= 0 || s->len == 0) {
        return zap_str_alloc(0);
    }
    int64_t n;
    if (__builtin_mul_overflow(s->len, count, &n)) {
        zap_panic_typed(ZAP_EXC_MEMORY_ERROR,
                        zap_str_new("repeated sequence is too long", 29));
    }
    ZapStr *out = zap_str_alloc(n);
    char *dst = out->data;
    for (int64_t i = 0; i < count; i++) {
        memcpy(dst, s->data, (size_t)s->len);
        dst += s->len;
    }
    return out;
}

/* Single-pass join of `n` strings into one heap `ZapStr` (#839; folds in the
 * #837 lever-3(b) f-string join: one allocation for the whole fold, not one per
 * pairwise concat). Distinct from `zap_str_join` (the `str.join(list)` method
 * below). Allocation never collects mid-call, so the `parts` pointers stay put
 * while we copy. `n == 0` yields the empty string. */
void *zap_strbuild(ZapStr **parts, int64_t n) {
    int64_t total = 0;
    for (int64_t i = 0; i < n; i++) {
        total += parts[i]->len;
    }
    ZapStr *s = zap_str_alloc(total);
    char *dst = s->data;
    for (int64_t i = 0; i < n; i++) {
        int64_t l = parts[i]->len;
        memcpy(dst, parts[i]->data, (size_t)l);
        dst += l;
    }
    return s;
}

/* Escape-analysis fast path (#839): build the joined string into a caller-
 * provided inline stack buffer `buf` of `cap` payload bytes (the one-object
 * `ZapStr {int64 len; char data[]}` layout, #838) when the summed length fits,
 * returning `buf` itself — no GC heap allocation. When it does not fit, spill to
 * a normal heap `zap_strbuild`. Pointer-free/atomic and never relocated, exactly
 * like the `ZAP_STACK_STR` borrowed-string helper above; safe because the result
 * is proven not to escape its creating function. */
void *zap_strbuild_into(void *buf, int64_t cap, ZapStr **parts, int64_t n) {
    int64_t total = 0;
    for (int64_t i = 0; i < n; i++) {
        total += parts[i]->len;
    }
    if (total > cap) {
        return zap_strbuild(parts, n);
    }
    ZapStr *s = (ZapStr *)buf;
    s->len = total;
    char *dst = s->data;
    for (int64_t i = 0; i < n; i++) {
        int64_t l = parts[i]->len;
        memcpy(dst, parts[i]->data, (size_t)l);
        dst += l;
    }
    return s;
}

void zap_print_str(void *s) {
    ZapStr *z = (ZapStr *)s;
    fwrite(z->data, 1, (size_t)z->len, stdout);
}

/* --- scalar numeric helpers (ticket #19 / T9) ---
 *
 * `**` (power) and `//` (floor division) lower to these calls so codegen stays
 * mechanical and the semantics live in one place. */

/* Integer power by binary exponentiation. The result stays integer (the static
 * type of `int ** int`, D-0019), so a negative exponent yields the floor of the
 * true fractional power: 0 for |base| > 1, and the sign-tracking +/-1 for
 * base == -1. Overflow wraps (two's complement, D-0019). */
int64_t zap_ipow(int64_t base, int64_t exp) {
    if (exp < 0) {
        /* Integer `**` with a negative exponent has no integer result (the
         * true value is fractional). Rather than silently floor to 0, raise a
         * catchable ValueError; use a float base (`2.0 ** -1`) for a real
         * power. Type-honest: `int ** int` stays `int` (epic #374, B2;
         * decision tracked in #743). */
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
            zap_str_new("negative exponent not supported for integer **; use a float base", 64));
    }
    int64_t result = 1;
    int64_t b = base;
    uint64_t e = (uint64_t)exp;
    while (e != 0) {
        if (e & 1u) {
            result *= b;
        }
        e >>= 1;
        if (e != 0) {
            b *= b;
        }
    }
    return result;
}

/* Floating-point power via libm. */
double zap_powf(double base, double exp) { return pow(base, exp); }

/* Integer `**` with a statically-constant NEGATIVE exponent (#2177). CPython
 * promotes `int ** <negative>` to a float (`2 ** -1 == 0.5`), so the lowering
 * types this form as `f64` and routes it here with the base widened to double
 * and the (negative) exponent as an int64. `0 ** <negative>` has no value — the
 * true result is 1/0 — so, like CPython, it raises a catchable
 * `ZeroDivisionError` ("0.0 cannot be raised to a negative power") rather than
 * returning an infinity; the lowering therefore emits an `invoke` so a
 * surrounding `try`/`except` catches it. A non-zero (possibly negative) base
 * goes through libm `pow`, which is exact for these integer exponents:
 * `(-2) ** -1 == -0.5`, `10 ** -2 == 0.01`. */
double zap_ipow_neg(double base, int64_t exp) {
    if (base == 0.0) {
        zap_panic_typed(ZAP_EXC_ZERO_DIVISION_ERROR,
            zap_str_new("0.0 cannot be raised to a negative power", 40));
    }
    return pow(base, (double)exp);
}

/* Forward declaration: `zap_panic` (the `raise`/unwind entry point) is defined
 * further down with the exception glue, but the built-in fault paths above it —
 * integer divide/modulo by zero (EXC-3) and the collection out-of-range faults
 * (#398/#383) — route their faults through it so `except` can catch them. */
void zap_panic(void *exc);

/* Floor division for signed integers (Python semantics, D-0024): rounds toward
 * negative infinity. C `/` truncates toward zero, so correct the quotient when
 * the remainder is non-zero and the operand signs differ. Division by zero is a
 * **catchable** built-in fault (EXC-3, D-0007): it unwinds through `zap_panic`
 * like `raise`, so a `try`/`except` around the `//` catches it (the lowering
 * emits an `invoke`, mirroring the index faults of #398/#383). */
int64_t zap_ifloordiv(int64_t a, int64_t b) {
    if (b == 0) {
        zap_panic_typed(ZAP_EXC_ZERO_DIVISION_ERROR, zap_str_new("integer division or modulo by zero", 34));
    }
    if (a == INT64_MIN && b == -1) {
        /* The true quotient (+2^63) is unrepresentable in int64 and the
         * hardware `idiv` traps (SIGFPE) on this case. Wrap to INT64_MIN,
         * consistent with Zap's wrapping int64 (D-0019), instead of aborting
         * the process (epic #374, issue #742). */
        return INT64_MIN;
    }
    int64_t q = a / b;
    int64_t r = a % b;
    if (r != 0 && ((r < 0) != (b < 0))) {
        q -= 1;
    }
    return q;
}

/* Floor division for floats (Python semantics, D-0024): floor(a / b). Matches
 * CPython's result for finite operands; division by zero follows IEEE-754
 * (+/-inf or NaN) rather than faulting. */
double zap_ffloordiv(double a, double b) { return floor(a / b); }

/* Floored modulo for signed integers (Python semantics, D-0024): the result
 * takes the sign of the divisor, consistent with `zap_ifloordiv` so that the
 * identity `a == (a // b) * b + (a % b)` holds. C `%` truncates toward zero
 * (sign of the dividend), so correct the remainder when it is non-zero and the
 * operand signs differ. Modulo by zero is a **catchable** built-in fault (EXC-3,
 * D-0007) raised with the same message as floor division. */
int64_t zap_imod(int64_t a, int64_t b) {
    if (b == 0) {
        zap_panic_typed(ZAP_EXC_ZERO_DIVISION_ERROR, zap_str_new("integer division or modulo by zero", 34));
    }
    if (b == -1) {
        /* `a % -1 == 0` for every `a`; special-cased so that INT64_MIN % -1
         * does not trap the hardware `idiv` (SIGFPE). Wrapping int64 (D-0019,
         * epic #374, issue #742). */
        return 0;
    }
    int64_t r = a % b;
    if (r != 0 && ((r < 0) != (b < 0))) {
        r += b;
    }
    return r;
}

/* True (float) division. Division by zero raises a catchable ZeroDivisionError
 * (CPython parity, #374/#743) instead of yielding IEEE inf/nan. The lowering
 * emits a plain inline `fdiv` when the divisor is a known-nonzero literal, so
 * this helper is called only when the divisor is not a safe constant. */
double zap_fdiv(double a, double b) {
    if (b == 0.0) {
        zap_panic_typed(ZAP_EXC_ZERO_DIVISION_ERROR, zap_str_new("float division by zero", 22));
    }
    return a / b;
}

/* Floored float modulo (Python semantics, #374/#751): the result takes the sign
 * of the divisor, consistent with floored float `//` (`zap_ffloordiv`), so the
 * identity `a == (a // b) * b + (a % b)` holds for floats as it does for ints
 * (`zap_imod`). C `fmod` truncates toward zero (sign of the dividend), so correct
 * the remainder when it is non-zero and the operand signs differ; when it is
 * zero, give the zero the sign of the divisor (CPython's `float_rem`). Modulo by
 * zero is a catchable ZeroDivisionError (EXC-3, D-0007), like float division by
 * zero. (nan/inf operands fall through `fmod` unchanged — the sign comparison is
 * false for a nan remainder, so it is returned as-is.) */
double zap_ffmod(double a, double b) {
    if (b == 0.0) {
        zap_panic_typed(ZAP_EXC_ZERO_DIVISION_ERROR, zap_str_new("float modulo", 12));
    }
    double r = fmod(a, b);
    if (r != 0.0) {
        if ((b < 0.0) != (r < 0.0)) {
            r += b;
        }
    } else {
        r = copysign(0.0, b);
    }
    return r;
}

/* Left shift with a validated count (#374/#740). A negative count raises a
 * catchable ValueError (CPython). Zap's int is a wrapping int64, so a count >=
 * 64 shifts every bit out and is defined as 0 rather than being LLVM poison.
 * The lowering emits a plain inline shift when the count is a literal in 0..63,
 * so this helper is called only for a non-constant / out-of-range count. The
 * in-range shift is done on the unsigned bit-pattern to avoid signed-shift UB. */
int64_t zap_ishl(int64_t a, int64_t count) {
    if (count < 0) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new("negative shift count", 20));
    }
    if (count >= 64) {
        return 0;
    }
    return (int64_t)((uint64_t)a << (uint64_t)count);
}

/* Arithmetic right shift with a validated count (#374/#740). A negative count
 * raises a catchable ValueError (CPython). A count >= 64 saturates to the sign
 * bit (0 for a non-negative value, -1 for a negative one) — the limit of an
 * arithmetic shift under wrapping int64. */
int64_t zap_ishr(int64_t a, int64_t count) {
    if (count < 0) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new("negative shift count", 20));
    }
    if (count >= 64) {
        return a < 0 ? -1 : 0;
    }
    return a >> count;
}

/* Unsigned integer helpers (#552). The i64-word operands carry unsigned values
 * (lowering promotes unsigned arithmetic to a 64-bit width and wraps modulo
 * 2^64), so each reinterprets its words as `uint64_t`. Divide/modulo by zero is
 * the same catchable ZeroDivisionError as the signed path; there is no INT64_MIN
 * overflow case for unsigned division. `//` is a plain truncating `udiv` (floor
 * == truncation when both operands are non-negative) and `%` a plain `urem`. */
int64_t zap_udiv(int64_t a, int64_t b) {
    uint64_t ua = (uint64_t)a, ub = (uint64_t)b;
    if (ub == 0) {
        zap_panic_typed(ZAP_EXC_ZERO_DIVISION_ERROR, zap_str_new("integer division or modulo by zero", 34));
    }
    return (int64_t)(ua / ub);
}
int64_t zap_umod(int64_t a, int64_t b) {
    uint64_t ua = (uint64_t)a, ub = (uint64_t)b;
    if (ub == 0) {
        zap_panic_typed(ZAP_EXC_ZERO_DIVISION_ERROR, zap_str_new("integer division or modulo by zero", 34));
    }
    return (int64_t)(ua % ub);
}
/* Unsigned power by binary exponentiation, wrapping modulo 2^64 (#552). The
 * exponent is unsigned, so there is no negative-exponent case (unlike
 * `zap_ipow`); it cannot raise. */
int64_t zap_upow(int64_t base, int64_t exp) {
    uint64_t result = 1, b = (uint64_t)base, e = (uint64_t)exp;
    while (e != 0) {
        if (e & 1u) {
            result *= b;
        }
        e >>= 1;
        if (e != 0) {
            b *= b;
        }
    }
    return (int64_t)result;
}
/* Python built-in pow(base, exp, mod): integer modular exponentiation (#1381).
 * `exp` must be non-negative (a modular inverse for a negative exponent is a
 * follow-up) and `mod` must be non-zero; both raise a catchable ValueError
 * otherwise. The result takes the sign of the modulus, matching Python (and
 * Zap's floored `%`). The running product is kept in __int128 so the
 * intermediate `result * b` never overflows (both operands are < |mod| <=
 * 2^63). */
int64_t zap_imodpow(int64_t base, int64_t exp, int64_t mod) {
    if (mod == 0) {
        static const char m[] = "pow() 3rd argument (modulus) cannot be 0";
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(m, sizeof(m) - 1));
    }
    if (exp < 0) {
        static const char m[] = "pow() with 3 arguments requires a non-negative exponent";
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(m, sizeof(m) - 1));
    }
    __int128 am = (__int128)mod;
    if (am < 0) am = -am; /* |mod| */
    __int128 b = (__int128)base % am;
    if (b < 0) b += am; /* b in [0, |mod|) */
    __int128 result = (__int128)1 % am; /* 0 when |mod| == 1 */
    uint64_t e = (uint64_t)exp;
    while (e != 0) {
        if (e & 1u) result = (result * b) % am;
        e >>= 1;
        if (e != 0) b = (b * b) % am;
    }
    int64_t r = (int64_t)result; /* in [0, |mod|) */
    if (mod < 0 && r != 0) r = r - (int64_t)am; /* sign of the modulus */
    return r;
}
/* Logical right shift with a validated count (#552), the unsigned counterpart of
 * `zap_ishr`: zero-fills from the left. A negative count raises a catchable
 * ValueError; a count >= 64 shifts every bit out and is defined as 0 (not LLVM
 * poison), consistent with `zap_ishl`. */
int64_t zap_ushr(int64_t a, int64_t count) {
    if (count < 0) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new("negative shift count", 20));
    }
    if (count >= 64) {
        return 0;
    }
    return (int64_t)((uint64_t)a >> (uint64_t)count);
}
/* Clamp an unsigned subscript index to the signed index word (#552). An
 * unsigned index zero-extends, so it is non-negative by construction: a small
 * width (`uint8`/`uint16`/`uint32`) always fits in `[0, 2^32)` and reaches a
 * collection's bounds check unchanged. Only a `uint64`/`usize` can exceed
 * `INT64_MAX`; such a value would reinterpret to a negative `int64` and be
 * mistaken for a from-the-end index (`xs[-1]`). No real collection has `2^63`
 * elements, so any such value is out of range: clamp it to `INT64_MAX`, which
 * is `>=` every possible length, so the collection's own bounds check raises
 * `IndexError` instead of silently wrapping from the end. This helper never
 * raises; the raise happens in the normal bounds check downstream. */
int64_t zap_uindex(int64_t i) {
    uint64_t u = (uint64_t)i;
    return u > (uint64_t)INT64_MAX ? INT64_MAX : (int64_t)u;
}

int64_t zap_str_len(void *s) { return ((ZapStr *)s)->len; }

/* ---------------------------------------------------------------------------
 * Collections (ticket #21, design/RUNTIME-ABI.md §"Collection layout").
 *
 * Elements, keys and values are stored as uniform 8-byte words so one core
 * implementation serves every element type: integers/bools fit directly, and
 * reference types (str, structs, nested collections) fit as pointer bits. The
 * typed `_i64` / `_ptr` / `_str` wrappers below are the ABI surface the
 * compiler calls; they only convert at the boundary and delegate to the core.
 *
 * Buffers are allocated with GC_MALLOC (pointer-scanned, not atomic) so stored
 * reference words keep their targets alive under the conservative collector.
 * ------------------------------------------------------------------------- */

/* list[T]: [ len | cap | data ], amortized-doubling growth. */
typedef struct {
    int64_t len;
    int64_t cap;
    int64_t *data; /* `cap` element words */
    uint8_t elem_ptr; /* 1 iff elements are GC pointers (set by _ptr push) */
} ZapList;

void *zap_list_new(void) {
    ZapList *l = (ZapList *)zap_obj(&zap_desc_list);
    l->len = 0;
    l->cap = 0;
    l->data = NULL;
    return l;
}

/* AtomicArray[T] (#844, D-01xx): a fixed-capacity array of atomically CAS-able
 * machine-word slots, the pointer-array primitive the field-based `Atomic[T]`
 * (D-0066) could not provide. Each slot is one 8-byte word; `load`/`store`/`cas`
 * are seq_cst (`__atomic_*`), matching `Atomic[T]`. `elem_ptr` records whether
 * the slots hold GC references (set from the monomorphized element type), so the
 * collector traces + forwards each slot exactly like a `list[T]` of pointers
 * (ZAP_TD_ATOMICARRAY trace in zapgc.inc.c). The `slots` buffer is allocated with
 * `zap_ptrbuf` (pointer-scanned under conservative Boehm, precisely traced under
 * moving Immix) so stored references stay alive under BOTH collectors — the
 * correctness invariant from D-0078 §4.4 (every stored pointer in a genuine
 * reference slot, never a packed integer). Capacity is fixed at construction;
 * there is no growth, so a slot address is stable across the lifetime (only the
 * buffer itself may be relocated at STW, between atomic ops, which reload it). */
typedef struct {
    int64_t cap;      /* number of slots (fixed)                               */
    int64_t *slots;   /* `cap` word slots; CAS-able; may hold GC pointers      */
    uint8_t elem_ptr; /* 1 iff slots hold GC references (traced + forwarded)   */
} ZapAtomicArray;

void *zap_atomicarray_new(int64_t cap, int64_t elem_is_ptr) {
    if (cap < 0) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_str_new("AtomicArray capacity must be >= 0", 33));
    }
    ZapAtomicArray *a = (ZapAtomicArray *)zap_obj(&zap_desc_atomicarray);
    a->cap = cap;
    a->elem_ptr = elem_is_ptr ? 1 : 0;
    /* zero-init: unused slots read as 0 / None. `zap_ptrbuf` (GC_MALLOC_ATOMIC
     * under Immix) does not guarantee zeroed memory, so memset explicitly. */
    int64_t *slots = (int64_t *)zap_ptrbuf(cap * (int64_t)sizeof(int64_t));
    if (cap > 0) {
        memset(slots, 0, (size_t)cap * sizeof(int64_t));
    }
    a->slots = slots;
    return a;
}

int64_t zap_atomicarray_len(void *ap) { return ((ZapAtomicArray *)ap)->cap; }

/* Out-of-range access raises a catchable Zap exception (#383), like list
 * indexing. The index is reported as written. */
static void zap_atomicarray_bounds(ZapAtomicArray *a, int64_t i) {
    if (i < 0 || i >= a->cap) {
        char msg[96];
        int n = snprintf(msg, sizeof(msg),
                         "AtomicArray index %lld out of range (len %lld)",
                         (long long)i, (long long)a->cap);
        zap_panic_typed(ZAP_EXC_INDEX_ERROR,
                        zap_str_new(msg, n < 0 ? 0 : (int64_t)n));
    }
}

/* Core i64-word ops. The reference (`_ptr`) entry points below are thin bitwise
 * wrappers (a GC pointer is one machine word), kept as separate symbols so
 * lowering can pass/return a `ptr` value with no ptr<->int cast at the IR
 * boundary — the same typed-entry-point split channel send/recv uses
 * (`zap_chan_send_i64` vs `_ptr`). */
int64_t zap_atomicarray_load_i64(void *ap, int64_t i) {
    ZapAtomicArray *a = (ZapAtomicArray *)ap;
    zap_atomicarray_bounds(a, i);
    return __atomic_load_n(&a->slots[i], __ATOMIC_SEQ_CST);
}

void zap_atomicarray_store_i64(void *ap, int64_t i, int64_t word) {
    ZapAtomicArray *a = (ZapAtomicArray *)ap;
    zap_atomicarray_bounds(a, i);
    __atomic_store_n(&a->slots[i], word, __ATOMIC_SEQ_CST);
}

/* seq_cst compare-and-swap: store `desired` iff slot i currently equals
 * `expected`; return 1 on success, 0 otherwise. `__atomic_compare_exchange_n`
 * writes the observed value back into its expected arg on failure, so a local
 * copy is used to leave the caller's value untouched. */
int64_t zap_atomicarray_cas_i64(void *ap, int64_t i, int64_t expected,
                                int64_t desired) {
    ZapAtomicArray *a = (ZapAtomicArray *)ap;
    zap_atomicarray_bounds(a, i);
    int64_t exp = expected;
    /* `weak` = 0 (strong CAS); the runtime C has no <stdbool.h>, so a plain 0. */
    return __atomic_compare_exchange_n(&a->slots[i], &exp, desired, 0,
                                       __ATOMIC_SEQ_CST, __ATOMIC_SEQ_CST)
               ? 1
               : 0;
}

void *zap_atomicarray_load_ptr(void *ap, int64_t i) {
    return (void *)(intptr_t)zap_atomicarray_load_i64(ap, i);
}

void zap_atomicarray_store_ptr(void *ap, int64_t i, void *v) {
    zap_atomicarray_store_i64(ap, i, (int64_t)(intptr_t)v);
}

int64_t zap_atomicarray_cas_ptr(void *ap, int64_t i, void *expected,
                                void *desired) {
    return zap_atomicarray_cas_i64(ap, i, (int64_t)(intptr_t)expected,
                                   (int64_t)(intptr_t)desired);
}

static void zap_list_grow(ZapList *l) {
    int64_t cap = l->cap < 4 ? 4 : l->cap * 2;
    int64_t *data = (int64_t *)zap_ptrbuf((int64_t)cap * (int64_t)sizeof(int64_t));
    if (l->len > 0) {
        memcpy(data, l->data, (size_t)l->len * sizeof(int64_t));
    }
    l->data = data;
    l->cap = cap;
}

static void zap_list_push(ZapList *l, int64_t word) {
    if (l->len == l->cap) {
        zap_list_grow(l);
    }
    l->data[l->len++] = word;
}

/* Normalize a (possibly negative) list index and bounds-check it, returning the
 * resolved non-negative index. Negative indices count from the end (`xs[-1]` is
 * the last element), mirroring strings (`zap_str_index`, #398) and CPython.
 *
 * Out-of-range access raises a catchable Zap exception (#383): the fault
 * unwinds through `zap_panic` like `raise`, so a `try/except` around the
 * indexing intercepts it (and an uncaught one still terminates non-zero via
 * `zap_uncaught`). Matches D-0007 ("built-in faults ... try/except handles
 * them") and CPython's `IndexError`. The error reports the index as written. */
static int64_t zap_list_norm(ZapList *l, int64_t i) {
    int64_t orig = i;
    if (i < 0) {
        i += l->len;
    }
    if (i < 0 || i >= l->len) {
        char buf[96];
        int n = snprintf(buf, sizeof buf, "list index %lld out of range (len %lld)",
                         (long long)orig, (long long)l->len);
        if (n < 0) {
            n = 0;
        }
        if (n >= (int)sizeof buf) {
            n = (int)sizeof buf - 1;
        }
        zap_panic_typed(ZAP_EXC_INDEX_ERROR, zap_str_new(buf, (int64_t)n));
    }
    return i;
}

static int64_t zap_list_at(ZapList *l, int64_t i) {
    return l->data[zap_list_norm(l, i)];
}

void zap_list_push_i64(void *l, int64_t v) { zap_list_push((ZapList *)l, v); }
void zap_list_push_ptr(void *l, void *v) {
    ((ZapList *)l)->elem_ptr = 1; /* precise GC: elements are pointers (#48) */
    zap_list_push((ZapList *)l, (int64_t)(intptr_t)v);
}
/* `list[float]` (I#569): a `double` element shares the uniform 8-byte word, so
 * it is stored by reinterpreting its bits as the `int64_t` word (as the REPL
 * float slot does, I#252). The elements are not GC pointers, so `elem_ptr` stays
 * 0 and the collector never follows them. */
void zap_list_push_f64(void *l, double v) {
    union {
        int64_t i;
        double d;
    } u;
    u.d = v;
    zap_list_push((ZapList *)l, u.i);
}
int64_t zap_list_get_i64(void *l, int64_t i) { return zap_list_at((ZapList *)l, i); }
void *zap_list_get_ptr(void *l, int64_t i) {
    return (void *)(intptr_t)zap_list_at((ZapList *)l, i);
}
double zap_list_get_f64(void *l, int64_t i) {
    union {
        int64_t i;
        double d;
    } u;
    u.i = zap_list_at((ZapList *)l, i);
    return u.d;
}
void zap_list_set_i64(void *l, int64_t i, int64_t v) {
    int64_t k = zap_list_norm((ZapList *)l, i); /* normalize + bounds-check */
    ((ZapList *)l)->data[k] = v;
}
void zap_list_set_ptr(void *l, int64_t i, void *v) {
    ((ZapList *)l)->elem_ptr = 1;
    int64_t k = zap_list_norm((ZapList *)l, i); /* normalize + bounds-check */
    ((ZapList *)l)->data[k] = (int64_t)(intptr_t)v;
}
void zap_list_set_f64(void *l, int64_t i, double v) {
    union {
        int64_t i;
        double d;
    } u;
    u.d = v;
    int64_t k = zap_list_norm((ZapList *)l, i); /* normalize + bounds-check */
    ((ZapList *)l)->data[k] = u.i;
}
int64_t zap_list_len(void *l) { return ((ZapList *)l)->len; }

/* `==` for two variadic `tuple[T]` values (#1474): element-wise equality over
 * the two frozen list buffers, by an element-kind tag (0 = i64 word incl.
 * bool/char/enum, 1 = f64, 2 = str/bytes `ZapStr` pointer). Unequal lengths are
 * unequal; otherwise every element must match. Returns 1 (equal) / 0.
 * `zap_str_eq` is defined later (array.inc.c), so forward-declare it to avoid an
 * implicit `int` declaration conflicting with its real `int64_t` signature. */
int64_t zap_str_eq(void *a, void *b);
int64_t zap_vartuple_eq(void *a, void *b, int32_t kind) {
    int64_t na = zap_list_len(a);
    int64_t nb = zap_list_len(b);
    if (na != nb) {
        return 0;
    }
    for (int64_t i = 0; i < na; i++) {
        switch (kind) {
        case 1: {
            double x = zap_list_get_f64(a, i);
            double y = zap_list_get_f64(b, i);
            if (x != y) {
                return 0;
            }
            break;
        }
        case 2:
            if (!zap_str_eq(zap_list_get_ptr(a, i), zap_list_get_ptr(b, i))) {
                return 0;
            }
            break;
        default: /* 0: plain 64-bit word */
            if (zap_list_get_i64(a, i) != zap_list_get_i64(b, i)) {
                return 0;
            }
            break;
        }
    }
    return 1;
}

/* Reinterpret a `double` as the uniform 8-byte collection word and back (#800).
 * A float dict value, channel element, or heap element shares the same storage
 * word as an `i64` element (as `list[float]` does, I#569); these helpers carry
 * the bits across without changing the value, and the elements are not GC
 * pointers so the collector never follows them. */
static int64_t zap_f64_bits(double v) {
    union {
        int64_t i;
        double d;
    } u;
    u.d = v;
    return u.i;
}
static double zap_f64_from_bits(int64_t w) {
    union {
        int64_t i;
        double d;
    } u;
    u.i = w;
    return u.d;
}

/* Canonicalize a `float64` dict KEY / set MEMBER and reject NaN (#803, D-0138).
 * Zap floats are value words with no object identity, so Python's identity-based
 * `nan`-as-key behaviour cannot be reproduced; any NaN used as a key/member
 * therefore raises a CATCHABLE `ValueError` (via `zap_panic_typed`, the same
 * mechanism as float division-by-zero), never a silent slot or a process abort.
 * A finite key is canonicalized `-0.0 -> +0.0` so `0.0` and `-0.0` collide to one
 * slot (Python `==` parity). The returned word is the canonical IEEE bits, which
 * the dict/set then store, hash, and compare as a plain `i64` word (KEY_I64):
 * after canonicalization and NaN rejection, float equality IS bit equality, so no
 * new keykind or per-element comparator is needed. `msg`/`len` name the position
 * ("...dict key" / "...set member") for the raised exception. */
static int64_t zap_f64_key_word(double v, const char *msg, int64_t len) {
    if (isnan(v)) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(msg, len));
    }
    if (v == 0.0) {
        v = 0.0; /* collapse -0.0 to +0.0 (both compare == 0.0) */
    }
    return zap_f64_bits(v);
}

/* Fixed messages for the two NaN-rejection positions (#803). */
#define ZAP_F64_DICT_KEY_NAN "NaN cannot be used as a dict key"
#define ZAP_F64_SET_MEM_NAN "NaN cannot be used as a set member"

/* Hash-key canonicalization for a `float`/`float64` FIELD of a value aggregate
 * (value struct / tuple) used as a dict key or set member (D-0139/#808). The
 * aggregate's auto-derived `__hash__` composes its fields' hashes; a float field
 * inherits the #803 key semantics — `-0.0` canonicalized to `+0.0` and `NaN`
 * rejected as a catchable `ValueError` — exactly as a bare float key does, so two
 * aggregates equal under the derived `__eq__` (where `-0.0 == 0.0`) hash equal.
 * Non-`static`: the generated `__hash__` calls it by name. */
int64_t zap_f64_value_key_word(double v) {
    return zap_f64_key_word(v, ZAP_F64_DICT_KEY_NAN,
                            (int64_t)sizeof(ZAP_F64_DICT_KEY_NAN) - 1);
}

/* Numeric hash for a `Hashable` existential key (#2300), CPython's
 * `_Py_HashDouble` (Objects/pyhash.c). A `set[Hashable]` / `dict[Hashable, _]`
 * boxes every numeric key (int widths, `bool`, `char`, tier-1 enum, float) with
 * its value's `double` image and hashes it here, so a value and its equal float
 * hash identically — `hash(1) == hash(1.0) == hash(True)` — which, with the
 * by-value `$hashbox.__eq__`, collapses them to one key (the numeric key
 * identity ADR #2300 locks, mirroring cross-type equality #2179).
 *
 * Unlike `zap_f64_value_key_word` (a dict[float,_] key word that REJECTS NaN
 * with a catchable ValueError) this is non-raising: it is invoked indirectly by
 * the collection runtime through the `$hashbox` itable, off the Zap exception
 * path, so a NaN key must not abort — it hashes to 0 (two NaN keys then never
 * compare equal, so each is its own bucket-chained entry, as in CPython). The
 * reduction is modulo the Mersenne prime 2**61-1, giving integral doubles the
 * same hash the CPython `int` hash would. */
int64_t zap_numeric_key_hash(double v) {
    const uint64_t modulus = ((uint64_t)1 << 61) - 1; /* _PyHASH_MODULUS */
    const int bits = 61;                              /* _PyHASH_BITS */
    const int64_t inf_hash = 314159;                  /* _PyHASH_INF */
    if (!isfinite(v)) {
        if (isnan(v)) {
            return 0;
        }
        return v > 0 ? inf_hash : -inf_hash;
    }
    int e;
    int sign = 1;
    double m = frexp(v, &e); /* v = m * 2**e, 0.5 <= |m| < 1 (or m == 0) */
    if (m < 0) {
        sign = -1;
        m = -m;
    }
    uint64_t x = 0;
    while (m != 0.0) {
        x = ((x << 28) & modulus) | (x >> (bits - 28));
        m *= 268435456.0; /* 2**28 */
        e -= 28;
        uint64_t y = (uint64_t)m; /* pull out the integer part of m */
        m -= (double)y;
        x += y;
        if (x >= modulus) {
            x -= modulus;
        }
    }
    /* adjust for the exponent; e may be negative */
    e = e % bits;
    if (e < 0) {
        e += bits;
    }
    x = ((x << e) & modulus) | (x >> (bits - e));
    int64_t result = (int64_t)x * sign;
    if (result == -1) {
        result = -2; /* CPython reserves -1 for "error" */
    }
    return result;
}

/* `del xs[i]` (#595): remove the element at index `i`, shifting the tail down
 * one slot. The index is normalized (negatives count from the end) and bounds-
 * checked by `zap_list_norm`, so an out-of-range `del` raises the same catchable
 * `IndexError` as a read `xs[i]`. Element-type-agnostic: it moves uniform 8-byte
 * words, so it serves every `list[T]` (the precise collector still sees only the
 * live prefix because `len` shrinks and the vacated tail word is cleared). */
void zap_list_del_at(void *lp, int64_t i) {
    ZapList *l = (ZapList *)lp;
    int64_t k = zap_list_norm(l, i); /* normalize + bounds-check (IndexError) */
    for (int64_t j = k; j + 1 < l->len; j++) {
        l->data[j] = l->data[j + 1];
    }
    l->len--;
    l->data[l->len] = 0; /* don't pin the removed referent for the collector */
}

/* Insert a word at index `i`, shifting the tail right (#977). `i` is clamped to
 * `[0, len]` — a negative index counts from the end, and both ends saturate —
 * so `insert` never raises (CPython `list.insert`). The typed wrappers below
 * mirror `zap_list_push_*`. */
static void zap_list_insert_word(ZapList *l, int64_t i, int64_t word) {
    if (i < 0) {
        i += l->len;
        if (i < 0) {
            i = 0;
        }
    }
    if (i > l->len) {
        i = l->len;
    }
    if (l->len == l->cap) {
        zap_list_grow(l);
    }
    for (int64_t j = l->len; j > i; j--) {
        l->data[j] = l->data[j - 1];
    }
    l->data[i] = word;
    l->len++;
}
void zap_list_insert_i64(void *lp, int64_t i, int64_t v) {
    zap_list_insert_word((ZapList *)lp, i, v);
}
void zap_list_insert_ptr(void *lp, int64_t i, void *v) {
    ((ZapList *)lp)->elem_ptr = 1; /* precise GC: elements are pointers (#48) */
    zap_list_insert_word((ZapList *)lp, i, (int64_t)(intptr_t)v);
}
void zap_list_insert_f64(void *lp, int64_t i, double v) {
    union {
        int64_t i;
        double d;
    } u;
    u.d = v;
    zap_list_insert_word((ZapList *)lp, i, u.i);
}

/* Remove every element (#977, CPython `list.clear`); the freed slots are zeroed
 * so the precise collector does not pin removed referents. */
void zap_list_clear(void *lp) {
    ZapList *l = (ZapList *)lp;
    for (int64_t j = 0; j < l->len; j++) {
        l->data[j] = 0;
    }
    l->len = 0;
}

/* Shallow copy: a fresh list with the same element words (shared referents) and
 * the same `elem_ptr` kind, so the precise collector traces the copy correctly.
 * Used by `sorted()` (ticket #336) to leave its input untouched. */
void *zap_list_copy(void *lp) {
    ZapList *l = (ZapList *)lp;
    ZapList *o = (ZapList *)zap_list_new();
    if (l->len > 0) {
        o->data = (int64_t *)zap_ptrbuf((int64_t)l->len * (int64_t)sizeof(int64_t));
        memcpy(o->data, l->data, (size_t)l->len * sizeof(int64_t));
        o->len = l->len;
        o->cap = l->len;
        o->elem_ptr = l->elem_ptr;
    }
    return o;
}

/* list.pop([i]) (#1095): remove and RETURN the element at index `i`, shifting
 * the tail down one slot (CPython `list.pop`). `has_index == 0` pops the LAST
 * element in O(1) (the loop below runs zero times — no shift). A negative index
 * counts from the end. An out-of-range index, or a pop from an empty list,
 * raises a CATCHABLE `IndexError` (via `zap_list_norm` for the indexed form, or
 * the explicit empty check below) — so the lowering MUST `invoke` these so a
 * `try`/`except` can catch it. Element-type-agnostic: it moves uniform 8-byte
 * words, and the vacated tail slot is zeroed so the precise collector does not
 * pin the removed referent. The returned word is handed back through the typed
 * wrappers below, mirroring `zap_list_get_*`, so every `list[T]` element kind
 * (int, bytes/str, pointer/struct reference, float) round-trips with no bit
 * change. This helper is a GC leaf (no alloc on the success path, no call into
 * compiled Zap), so the element words stay rooted via the live list. */
static int64_t zap_list_pop_word(ZapList *l, int64_t i, int64_t has_index) {
    int64_t k;
    if (has_index) {
        k = zap_list_norm(l, i); /* normalize + bounds-check (IndexError) */
    } else {
        if (l->len == 0) {
            zap_panic_typed(ZAP_EXC_INDEX_ERROR,
                            zap_str_new("pop from empty list", 19));
        }
        k = l->len - 1;
    }
    int64_t w = l->data[k];
    for (int64_t j = k; j + 1 < l->len; j++) {
        l->data[j] = l->data[j + 1];
    }
    l->len--;
    l->data[l->len] = 0; /* don't pin the removed referent for the collector */
    return w;
}
int64_t zap_list_pop_i64(void *lp, int64_t i, int64_t has_index) {
    return zap_list_pop_word((ZapList *)lp, i, has_index);
}
void *zap_list_pop_ptr(void *lp, int64_t i, int64_t has_index) {
    return (void *)(intptr_t)zap_list_pop_word((ZapList *)lp, i, has_index);
}
double zap_list_pop_f64(void *lp, int64_t i, int64_t has_index) {
    return zap_f64_from_bits(zap_list_pop_word((ZapList *)lp, i, has_index));
}

/* list.reverse() (#1095): reverse the elements in place (CPython
 * `list.reverse`). An element-type-agnostic word swap over the whole list; a GC
 * leaf (no alloc, no call into compiled Zap), so the element words stay rooted
 * via the live list for its duration. `elem_ptr` is unchanged — the same
 * referents, in the opposite order. */
void zap_list_reverse(void *lp) {
    ZapList *l = (ZapList *)lp;
    int64_t a = 0;
    int64_t b = l->len - 1;
    while (a < b) {
        int64_t t = l->data[a];
        l->data[a] = l->data[b];
        l->data[b] = t;
        a++;
        b--;
    }
}

/* list[T] slice `xs[lo:hi:step]` -> a NEW list (a copy, D-0030; contrast array
 * slices, which are views). Python bounds: negatives count from the end, out-of-
 * range clamps (no fault — unlike indexing), and `step` may be negative. The
 * element words are copied verbatim and `elem_ptr` is inherited, so the precise
 * collector traces the copy correctly and the operation is element-type-agnostic
 * (one entry point serves both the i64 and ptr element kinds). The slice-bound
 * clamps (`zap_slice_pos`/`zap_slice_neg`) are shared with `zap_str_slice` and
 * are defined with the string helpers below; forward-declare them here. */
static int64_t zap_slice_pos(int64_t v, int64_t n);
static int64_t zap_slice_neg(int64_t v, int64_t n);
/* `zap_shape_err` is defined with the shape ops (#511) but used earlier by the
 * advanced-indexing slice normalizer (#510); forward-declare it. */
static void zap_shape_err(const char *m);
void *zap_list_slice(void *lp, int64_t lo, int64_t hi, int64_t step, int64_t has_lo,
                     int64_t has_hi, int64_t has_step) {
    ZapList *l = (ZapList *)lp;
    int64_t n = l->len;
    int64_t st = has_step ? step : 1;
    if (st == 0) {
        /* #1566: a zero step is a catchable ValueError (matches CPython and the
         * extended-slice-assignment length-mismatch path below). */
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new("slice step cannot be zero", 25));
    }
    int64_t start;
    int64_t stop;
    if (st > 0) {
        start = has_lo ? zap_slice_pos(lo, n) : 0;
        stop = has_hi ? zap_slice_pos(hi, n) : n;
    } else {
        start = has_lo ? zap_slice_neg(lo, n) : n - 1;
        stop = has_hi ? zap_slice_neg(hi, n) : -1;
    }
    ZapList *o = (ZapList *)zap_list_new();
    o->elem_ptr = l->elem_ptr;
    for (int64_t k = start; (st > 0) ? (k < stop) : (k > stop); k += st) {
        zap_list_push(o, l->data[k]);
    }
    return o;
}

/* Sliced assignment `xs[lo:hi:step] = ys` (#1005, Python semantics). The right-
 * hand side `ys` is a list; its elements are snapshotted first so an aliasing
 * assignment (`xs[:] = xs`) and the in-place tail shift are both safe. A step-1
 * slice is a splice — the region [start, stop) is replaced by all of `ys`, so
 * the list may grow or shrink. An extended slice (step != 1) requires the number
 * of selected indices to equal `len(ys)` (else a catchable ValueError) and
 * assigns element-wise. Element words are copied verbatim and the pointer-ness
 * is inherited, so the op is element-kind-agnostic (int64 / ptr / float). No
 * parking and allocation never collects mid-call, so the snapshot and the list's
 * own element words stay valid throughout. */
void zap_list_set_slice(void *lp, void *yp, int64_t lo, int64_t hi, int64_t step,
                        int64_t has_lo, int64_t has_hi, int64_t has_step) {
    ZapList *l = (ZapList *)lp;
    ZapList *ys = (ZapList *)yp;
    int64_t n = l->len;
    int64_t st = has_step ? step : 1;
    if (st == 0) {
        /* #1566: zero step is a catchable ValueError (see zap_list_slice). */
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new("slice step cannot be zero", 25));
    }
    /* Snapshot the RHS elements up front (aliasing-safe). */
    int64_t m = ys->len;
    int64_t *src = NULL;
    if (m > 0) {
        src = (int64_t *)zap_ptrbuf(m * (int64_t)sizeof(int64_t));
        memcpy(src, ys->data, (size_t)m * sizeof(int64_t));
    }
    if (st == 1) {
        int64_t start = has_lo ? zap_slice_pos(lo, n) : 0;
        int64_t stop = has_hi ? zap_slice_pos(hi, n) : n;
        if (stop < start) {
            stop = start; /* empty region: a pure insertion at `start` */
        }
        int64_t remove = stop - start;
        int64_t newlen = n - remove + m;
        while (l->cap < newlen) {
            zap_list_grow(l);
        }
        /* Shift the tail [stop, n) to sit after the inserted block. */
        if (n - stop > 0) {
            memmove(&l->data[start + m], &l->data[stop],
                    (size_t)(n - stop) * sizeof(int64_t));
        }
        if (m > 0) {
            memcpy(&l->data[start], src, (size_t)m * sizeof(int64_t));
        }
        l->len = newlen;
    } else {
        int64_t start;
        int64_t stop;
        if (st > 0) {
            start = has_lo ? zap_slice_pos(lo, n) : 0;
            stop = has_hi ? zap_slice_pos(hi, n) : n;
        } else {
            start = has_lo ? zap_slice_neg(lo, n) : n - 1;
            stop = has_hi ? zap_slice_neg(hi, n) : -1;
        }
        int64_t count = 0;
        for (int64_t k = start; (st > 0) ? (k < stop) : (k > stop); k += st) {
            count++;
        }
        if (count != m) {
            char msg[128];
            int msglen = snprintf(msg, sizeof(msg),
                                  "attempt to assign sequence of size %lld to extended "
                                  "slice of size %lld",
                                  (long long)m, (long long)count);
            zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(msg, msglen));
        }
        int64_t j = 0;
        for (int64_t k = start; (st > 0) ? (k < stop) : (k > stop); k += st) {
            l->data[k] = src[j++];
        }
    }
    if (ys->elem_ptr && m > 0) {
        l->elem_ptr = 1;
    }
}

/* dict[K, V]: open-addressing hash table with linear probing.
 * Key kind (int64 vs str) is passed per call; a dict is homogeneous, so this is
 * stable across a given dict's lifetime. */
/* KEY_FN (operator overloading, D-0047): a user-struct key, hashed/compared
 * through the type's own `__hash__`/`__eq__`, which the dict/set stores as
 * function pointers. `__hash__(self) -> i64` and `__eq__(a, b) -> bool` match the
 * ZIR-generated signatures (an LLVM `i1` return maps to C `_Bool`). */
enum { KEY_I64 = 0, KEY_STR = 1, KEY_FN = 2 };

typedef int64_t (*ZapHashFn)(void *self);
typedef _Bool (*ZapEqFn)(void *a, void *b);

/* Bucketed / SoA table layout (#840, D-0156). The old flat `ZapEntry[]` dragged
 * a whole 32-byte entry (state + key + val + cached hash) into cache for every
 * probed slot. The table now stores a single `zap_ptrbuf` buffer carved into
 * four parallel regions — a dense one-byte TAG stream, then keys, then values,
 * then cached hashes — so a probe scans only the 1-byte tag stream (64 slots per
 * cache line, SIMD-friendly) and touches a key/val/hash word only on a tag hit.
 *
 * The tag is the top 8 bits of the hash, biased out of the two reserved sentinel
 * values so a real key's tag can never alias EMPTY/TOMB: a mismatching tag
 * rejects a slot with one byte compare, and a tag MATCH always falls through to
 * the definitive compare (the full cached hash gates the str/struct key compare;
 * an int key compares its word directly — equality there needs no hash gate, so
 * the int fast path never reads the `hashes` region at all, #840). */
enum { ZAP_TAG_EMPTY = 0, ZAP_TAG_TOMB = 1 }; /* reserved sentinels; real tag >= 2 */

/* Top-8 hash bits, biased into [2,255] so a real tag never equals a sentinel. */
static inline uint8_t zap_tag(uint64_t h) {
    uint8_t t = (uint8_t)(h >> 56);
    return t < 2 ? (uint8_t)(t + 2) : t;
}

typedef struct {
    int64_t len;
    int64_t cap; /* number of slots; always a power of two or 0 */
    /* ONE buffer: tags[cap] (1B) | keys[cap] (8B) | vals[cap] (8B) | hashes[cap]
     * (8B) = 25*cap bytes. `cap` is a power of two, so every 8-byte region is
     * naturally aligned. NULL while cap == 0. */
    void *buf;
    void *hashfn; /* struct keys only (KEY_FN): the type's __hash__ / __eq__ */
    void *eqfn;
    uint8_t key_ptr; /* keys are GC pointers (str/struct) */
    uint8_t val_ptr; /* values are GC pointers */
    /* Tombstoned slots left by `del d[k]`. Counted with `len` against the load
     * factor so a probe always meets an EMPTY slot: without it, rounds of
     * insert/delete of distinct keys turned every EMPTY slot into a tombstone
     * and the next probe for a missing key looped forever (found with #2480).
     * A rehash drops every tombstone. */
    int64_t tombs;
    /* `popitem()` scan start (#2505): the slot the last `popitem()` removed.
     * The next one scans down from just below it, so draining a dict with
     * repeated `popitem()` is linear overall instead of quadratic. Only a hint:
     * a miss below it wraps to the top of the table. */
    int64_t pop_hint;
} ZapDict;

/* SoA region accessors. Each RE-READS `d->buf` and `d->cap`, so if a KEY_FN
 * `__hash__`/`__eq__` callback relocated the buffer under a moving collector the
 * next access picks up the new address — the same discipline the flat layout got
 * from re-reading `d->entries[j]` each iteration. The callback-free int/str
 * paths have no intervening store, so the optimiser hoists these loads. */
static inline uint8_t *zap_d_tags(const ZapDict *d) { return (uint8_t *)d->buf; }
static inline int64_t *zap_d_keys(const ZapDict *d) {
    return (int64_t *)((char *)d->buf + d->cap);
}
static inline int64_t *zap_d_vals(const ZapDict *d) {
    return (int64_t *)((char *)d->buf + d->cap * 9);
}
static inline uint64_t *zap_d_hashes(const ZapDict *d) {
    return (uint64_t *)((char *)d->buf + d->cap * 17);
}
/* Bytes backing a `cap`-slot table (tags + keys + vals + hashes). */
static inline int64_t zap_d_bytes(int64_t cap) { return cap * 25; }

void *zap_dict_new(void) {
    ZapDict *d = (ZapDict *)zap_obj(&zap_desc_dict);
    d->len = 0;
    d->cap = 0;
    d->buf = NULL;
    d->hashfn = NULL;
    d->eqfn = NULL;
    d->tombs = 0;
    d->pop_hint = 0;
    return d;
}

/* ---------------------------------------------------------------------------
 * wyhash (final v3) — the dict/set string-key hash and the @derive(Hash) /
 * value-struct string-field hash (#1064). Public domain (Wang Yi,
 * https://github.com/wangyi-fudan/wyhash). Vendored as the portable SCALAR
 * implementation only: the 64x64->128 multiply uses `__uint128_t` (supported on
 * x86_64 + aarch64), reads are unaligned-safe via `memcpy`, and there is NO SIMD
 * and NO CPU-feature dispatch — so this is a standalone runtime primitive, NOT
 * under the #139/#947 ISA-accel facility. It replaces the former byte-at-a-time
 * FNV-1a: wyhash keeps FNV's collision quality but drops its serial
 * multiply/xor dependency chain, which measured ~3-5x slower at 16B and up to
 * ~31x at 1KB on the perf box (see #1064).
 * ------------------------------------------------------------------------- */
#if defined(__GNUC__) || defined(__clang__)
#define ZAP_WY_LIKELY(x) __builtin_expect(x, 1)
#define ZAP_WY_UNLIKELY(x) __builtin_expect(x, 0)
#else
#define ZAP_WY_LIKELY(x) (x)
#define ZAP_WY_UNLIKELY(x) (x)
#endif

/* 64x64 -> 128 multiply, folded back into *A (low word) and *B (high word). */
static inline void zap_wymum(uint64_t *A, uint64_t *B) {
#if defined(__SIZEOF_INT128__)
    __uint128_t r = *A;
    r *= *B;
    *A = (uint64_t)r;
    *B = (uint64_t)(r >> 64);
#else
    /* Portable 32x32 fallback (not expected on the supported targets). */
    uint64_t ha = *A >> 32, hb = *B >> 32, la = (uint32_t)*A, lb = (uint32_t)*B;
    uint64_t rh = ha * hb, rm0 = ha * lb, rm1 = hb * la, rl = la * lb;
    uint64_t t = rl + (rm0 << 32), c = t < rl;
    uint64_t lo = t + (rm1 << 32);
    c += lo < t;
    uint64_t hi = rh + (rm0 >> 32) + (rm1 >> 32) + c;
    *A = lo;
    *B = hi;
#endif
}

/* MUM mix: multiply then xor-fold the two halves. */
static inline uint64_t zap_wymix(uint64_t A, uint64_t B) {
    zap_wymum(&A, &B);
    return A ^ B;
}

/* Little-endian reads. The supported targets are little-endian; a big-endian
 * build byte-swaps so a value still hashes identically within its own process,
 * which is all the seed-domain contract requires. */
#if defined(__BYTE_ORDER__) && __BYTE_ORDER__ == __ORDER_BIG_ENDIAN__
static inline uint64_t zap_wyr8(const uint8_t *p) {
    uint64_t v;
    memcpy(&v, p, 8);
    return __builtin_bswap64(v);
}
static inline uint64_t zap_wyr4(const uint8_t *p) {
    uint32_t v;
    memcpy(&v, p, 4);
    return __builtin_bswap32(v);
}
#else
static inline uint64_t zap_wyr8(const uint8_t *p) {
    uint64_t v;
    memcpy(&v, p, 8);
    return v;
}
static inline uint64_t zap_wyr4(const uint8_t *p) {
    uint32_t v;
    memcpy(&v, p, 4);
    return v;
}
#endif
static inline uint64_t zap_wyr3(const uint8_t *p, size_t k) {
    return (((uint64_t)p[0]) << 16) | (((uint64_t)p[k >> 1]) << 8) | p[k - 1];
}

/* The default wyhash secret (final v3 constants). */
static const uint64_t zap_wy_secret[4] = {
    0x2d358dccaa6c78a5ull, 0x8bb84b93962eacc9ull, 0x4b33a62ed433d4a3ull,
    0x4d5a2da51de1aa47ull};

static inline uint64_t zap_wyhash(const void *key, size_t len, uint64_t seed) {
    const uint8_t *p = (const uint8_t *)key;
    const uint64_t *secret = zap_wy_secret;
    seed ^= zap_wymix(seed ^ secret[0], secret[1]);
    uint64_t a, b;
    if (ZAP_WY_LIKELY(len <= 16)) {
        if (ZAP_WY_LIKELY(len >= 4)) {
            a = (zap_wyr4(p) << 32) | zap_wyr4(p + ((len >> 3) << 2));
            b = (zap_wyr4(p + len - 4) << 32) |
                zap_wyr4(p + len - 4 - ((len >> 3) << 2));
        } else if (ZAP_WY_LIKELY(len > 0)) {
            a = zap_wyr3(p, len);
            b = 0;
        } else {
            a = b = 0;
        }
    } else {
        size_t i = len;
        if (ZAP_WY_UNLIKELY(i > 48)) {
            uint64_t see1 = seed, see2 = seed;
            do {
                seed =
                    zap_wymix(zap_wyr8(p) ^ secret[1], zap_wyr8(p + 8) ^ seed);
                see1 = zap_wymix(zap_wyr8(p + 16) ^ secret[2],
                                 zap_wyr8(p + 24) ^ see1);
                see2 = zap_wymix(zap_wyr8(p + 32) ^ secret[3],
                                 zap_wyr8(p + 40) ^ see2);
                p += 48;
                i -= 48;
            } while (ZAP_WY_LIKELY(i > 48));
            seed ^= see1 ^ see2;
        }
        while (ZAP_WY_UNLIKELY(i > 16)) {
            seed = zap_wymix(zap_wyr8(p) ^ secret[1], zap_wyr8(p + 8) ^ seed);
            i -= 16;
            p += 16;
        }
        a = zap_wyr8(p + i - 16);
        b = zap_wyr8(p + i - 8);
    }
    a ^= secret[1];
    b ^= seed;
    zap_wymum(&a, &b);
    return zap_wymix(a ^ secret[0] ^ len, b ^ secret[1]);
}

/* Per-process hash seed (#1064): captured once at startup and inherited across
 * `fork` (a C constructor runs per process image, not per fork). Seeding closes
 * the unseeded hash-flooding exposure of the former FNV str hash and makes str
 * hashes differ across independent processes (Python-like) — a persisted str
 * hash is therefore invalid; use a named digest instead. `ZAPHASHSEED=<uint>`
 * pins a fixed seed (0 allowed) for reproducible runs / goldens, à la
 * PYTHONHASHSEED; unset (or empty / "random") keeps a random per-process seed.
 * The fork / exec / multiprocessing seed-domain semantics, and the DECISIONS.md
 * entry, are owned by the maintainer (see #1064). */
static uint64_t zap_hash_seed = 0;

static uint64_t zap_hash_os_seed(void) {
    uint64_t s = 0;
#if defined(__APPLE__)
    arc4random_buf(&s, sizeof s);
#elif defined(__linux__)
    if (getentropy(&s, sizeof s) != 0) {
        s = (uint64_t)time(NULL) ^ ((uint64_t)clock() << 21);
    }
#elif defined(ZAP_PLATFORM_WINDOWS)
    if (BCryptGenRandom(NULL, (PUCHAR)&s, (ULONG)sizeof s,
                        BCRYPT_USE_SYSTEM_PREFERRED_RNG) != 0) {
        s = (uint64_t)time(NULL) ^ ((uint64_t)clock() << 21);
    }
#else
    s = (uint64_t)time(NULL) ^ ((uint64_t)clock() << 21);
#endif
    return s;
}

__attribute__((constructor)) static void zap_hash_seed_init(void) {
    const char *env = getenv("ZAPHASHSEED");
    if (env != NULL && env[0] != '\0' && strcmp(env, "random") != 0) {
        /* A fixed seed for reproducible runs (PYTHONHASHSEED-style, #1064). */
        zap_hash_seed = (uint64_t)strtoull(env, NULL, 10);
    } else {
        zap_hash_seed = zap_hash_os_seed();
    }
}

static uint64_t zap_hash_i64(int64_t k) {
    /* splitmix64 finalizer — cheap, good dispersion. */
    uint64_t x = (uint64_t)k + 0x9e3779b97f4a7c15ULL;
    x = (x ^ (x >> 30)) * 0xbf58476d1ce4e5b9ULL;
    x = (x ^ (x >> 27)) * 0x94d049bb133111ebULL;
    return x ^ (x >> 31);
}

static uint64_t zap_hash_str(const ZapStr *s) {
    /* wyhash, seeded per process (#1064). Collision quality matches the former
     * byte-at-a-time FNV-1a; throughput is far higher on the 4-32B identifier /
     * JSON-field keys dicts see most. The in-table cached-hash design (#837) and
     * the KEY_STR compare path are unchanged — only the hash function changed. */
    return zap_wyhash(s->data, (size_t)s->len, zap_hash_seed);
}

/* `noinline` (#841, D-0149): keeping the key hash out of line keeps the dict
 * fast path (zap_dict_get) tiny — otherwise the string-key FNV loop folds into
 * the inlinable fast path and puffs the typed wrapper back over LLVM's inline
 * threshold, so the LTO cross-module inliner declines to pull it into a hot loop
 * (observed: the wrapper stayed ~220 bytes and out of line). The hash is needed
 * on every probe regardless, so an out-of-line call here costs little, and the
 * set/resize callers are unaffected. */
__attribute__((noinline)) static uint64_t zap_key_hash(int64_t key, int keykind,
                                                       void *hashfn) {
    if (keykind == KEY_FN) {
        /* User struct key: hash via the type's __hash__ (D-0047). */
        return (uint64_t)((ZapHashFn)hashfn)((void *)(intptr_t)key);
    }
    return keykind == KEY_STR ? zap_hash_str((const ZapStr *)(intptr_t)key)
                              : zap_hash_i64(key);
}

static int zap_key_eq(int64_t a, int64_t b, int keykind, void *eqfn) {
    if (keykind == KEY_FN) {
        /* Identical objects are the same collection key even when their value
         * comparison is false, as for a quiet Decimal NaN. */
        return a == b || ((ZapEqFn)eqfn)((void *)(intptr_t)a, (void *)(intptr_t)b);
    }
    if (keykind != KEY_STR) {
        return a == b;
    }
    const ZapStr *x = (const ZapStr *)(intptr_t)a;
    const ZapStr *y = (const ZapStr *)(intptr_t)b;
    return x->len == y->len && memcmp(x->data, y->data, (size_t)x->len) == 0;
}

/* Hashing helpers for @derive(Hash)/@derive(Ord) generated dunders (operator
 * overloading, D-0047). `__hash__` combines each field's hash with
 * `zap_hash_combine`; `__cmp__` compares string fields with `zap_str_cmp`. */
int64_t zap_i64_hash(int64_t k) { return (int64_t)zap_hash_i64(k); }
int64_t zap_str_hash(void *s) { return (int64_t)zap_hash_str((const ZapStr *)s); }
int64_t zap_hash_combine(int64_t acc, int64_t h) {
    /* Mix one field hash into the accumulator with wyhash's MUM primitive
     * (#1064), for consistency with the str/key hash and stronger avalanche than
     * the former FNV-multiply + splitmix64. Field order matters (non-commutative)
     * and small values spread out. Seedless and deterministic: the per-process
     * seed enters a derived/hand-written struct hash only through its str fields'
     * hashes, so two structs equal within a run hash equal (a == b ⟹
     * hash(a) == hash(b), D-0047). The xor constant keeps combine(0, 0) off 0. */
    return (int64_t)zap_wymix((uint64_t)acc ^ 0x9e3779b97f4a7c15ULL,
                              (uint64_t)h);
}

/* Structural hash of a variadic `tuple[T]` (#1474): fold the per-element hashes
 * (by element-kind tag: 0 = i64 word, 1 = f64, 2 = str/bytes `ZapStr`) with
 * `zap_hash_combine`, in order — so two tuples equal under `zap_vartuple_eq`
 * hash equal (a == b => hash(a) == hash(b); collisions are acceptable). An f64
 * element canonicalises -0.0 -> +0.0 before hashing, matching the `==` that
 * treats them equal. */
int64_t zap_vartuple_hash(void *buf, int32_t kind) {
    int64_t n = zap_list_len(buf);
    int64_t acc = 0;
    for (int64_t i = 0; i < n; i++) {
        uint64_t h;
        switch (kind) {
        case 1: {
            double d = zap_list_get_f64(buf, i) + 0.0; /* -0.0 -> +0.0 */
            int64_t bits;
            memcpy(&bits, &d, sizeof bits);
            h = zap_hash_i64(bits);
            break;
        }
        case 2:
            h = zap_hash_str((const ZapStr *)zap_list_get_ptr(buf, i));
            break;
        default: /* 0: plain 64-bit word */
            h = zap_hash_i64(zap_list_get_i64(buf, i));
            break;
        }
        acc = zap_hash_combine(acc, (int64_t)h);
    }
    return acc;
}

/* `tuple[T] + tuple[T]` (#1475) and `list[T] + list[T]` (#2173) concatenation:
 * a fresh list buffer with `a`'s elements then `b`'s, copied by the element-kind
 * tag (0 = i64 word, 1 = f64, 2 = any pointer word — str/bytes/nested/struct).
 * A `tuple[T]` and a `list[T]` share the same underlying buffer representation,
 * so the one runtime serves both; the result is a plain list buffer (the caller
 * types it as a tuple or a list). Both operands share the element kind (sema). */
void *zap_vartuple_concat(void *a, void *b, int32_t kind) {
    void *out = zap_list_new();
    void *srcs[2] = {a, b};
    for (int s = 0; s < 2; s++) {
        void *src = srcs[s];
        int64_t n = zap_list_len(src);
        for (int64_t i = 0; i < n; i++) {
            switch (kind) {
            case 1:
                zap_list_push_f64(out, zap_list_get_f64(src, i));
                break;
            case 2:
                zap_list_push_ptr(out, zap_list_get_ptr(src, i));
                break;
            default: /* 0: plain 64-bit word */
                zap_list_push_i64(out, zap_list_get_i64(src, i));
                break;
            }
        }
    }
    return out;
}

/* `list[T] * n` repetition (#2176, part of #2171): a fresh `list[T]` holding the
 * operand's elements repeated `count` times — CPython sequence-repetition
 * semantics. `count <= 0` yields an empty list, and the result is a NEW list
 * that never aliases or mutates the operand (each element word is copied; a
 * reference element copies the reference, a shallow repeat). Elements copy by
 * the element-kind tag (0 = plain i64 word, 1 = `f64`, 2 = pointer word),
 * exactly like `zap_vartuple_concat`. A `len * count` that overflows `int64_t`
 * raises a catchable `MemoryError` (the lowering invokes this so `try/except`
 * can catch). The fresh list's buffer is a GC root, so the copied reference
 * elements stay live. */
void *zap_list_repeat(void *lp, int64_t count, int32_t kind) {
    void *out = zap_list_new();
    int64_t n = zap_list_len(lp);
    if (count <= 0 || n == 0) {
        return out;
    }
    int64_t total;
    if (__builtin_mul_overflow(n, count, &total)) {
        zap_panic_typed(ZAP_EXC_MEMORY_ERROR,
                        zap_str_new("repeated sequence is too long", 29));
    }
    (void)total; /* only the overflow flag matters; growth re-amortizes cap */
    for (int64_t rep = 0; rep < count; rep++) {
        for (int64_t i = 0; i < n; i++) {
            switch (kind) {
            case 1:
                zap_list_push_f64(out, zap_list_get_f64(lp, i));
                break;
            case 2:
                zap_list_push_ptr(out, zap_list_get_ptr(lp, i));
                break;
            default: /* 0: plain 64-bit word */
                zap_list_push_i64(out, zap_list_get_i64(lp, i));
                break;
            }
        }
    }
    return out;
}
/* Lexicographic byte comparison of two strings, returning -1 / 0 / +1. */
int64_t zap_str_cmp(void *ap, void *bp) {
    const ZapStr *a = (const ZapStr *)ap;
    const ZapStr *b = (const ZapStr *)bp;
    int64_t n = a->len < b->len ? a->len : b->len;
    int c = memcmp(a->data, b->data, (size_t)n);
    if (c < 0) {
        return -1;
    }
    if (c > 0) {
        return 1;
    }
    if (a->len < b->len) {
        return -1;
    }
    if (a->len > b->len) {
        return 1;
    }
    return 0;
}

/* ---------------------------------------------------------------------------
 * Stable list sort (ticket #336, design/RUNTIME-ABI.md §"list.sort / sorted").
 * Defined here, after `zap_str_cmp`, so the str comparator is in scope (the heap
 * section below relies on the same ordering).
 *
 * `zap_list_sort_by` sorts `dst` in place using a parallel `keys` list of the
 * same length: element `dst[i]` is ordered by key `keys[i]`. The no-key cases
 * (`xs.sort()` / `sorted(xs)`) pass `keys == dst`, so elements are compared by
 * their own word; a `key=` projection passes a separately-built key list (the
 * compiler builds it in compiled code, where the growing list is a GC root — a
 * C loop calling back into Zap could not hold it safely across a safepoint).
 *
 * The sort is a stable bottom-up merge over an index permutation: the key array
 * is fully read to order the indices *before* any element is moved, so aliasing
 * `keys == dst` is safe. It makes NO call back into compiled Zap and allocates
 * only non-GC scratch, so no safepoint runs inside it and every element/key
 * word stays rooted (through `dst`/`keys`) for the whole sort.
 *
 * `cmp_kind` selects how two key words compare: ZAP_SORT_I64 is a signed 64-bit
 * compare (int/bool), ZAP_SORT_STR a byte-wise `ZapStr` compare, and
 * ZAP_SORT_F64 the float total order. `reverse` flips
 * the order while preserving stability (equal keys keep their input order, as in
 * Python's `reverse=True`). ------------------------------------------------- */
int64_t zap_f64_total_cmp(double a, double b);

enum { ZAP_SORT_I64 = 0, ZAP_SORT_STR = 1, ZAP_SORT_F64 = 2 };

/* Three-way compare of two key words under `cmp_kind`. */
static int64_t zap_sort_cmp(int64_t a, int64_t b, int64_t cmp_kind) {
    if (cmp_kind == ZAP_SORT_STR) {
        return zap_str_cmp((void *)(intptr_t)a, (void *)(intptr_t)b);
    }
    if (cmp_kind == ZAP_SORT_F64) {
        return zap_f64_total_cmp(zap_f64_from_bits(a), zap_f64_from_bits(b));
    }
    return (a < b) ? -1 : (a > b ? 1 : 0);
}

/* Stable merge sort of the index array `idx[0..n)` by `keys[idx[.]]`. `tmp` is
 * caller-provided scratch of `n` words. Equal keys keep their relative order
 * (take from the left run on a tie), which holds under `reverse` too since the
 * tie branch is independent of the sign flip. */
static void zap_sort_indices(int64_t *idx, int64_t *tmp, int64_t n,
                             const int64_t *keys, int64_t cmp_kind, int64_t reverse) {
    for (int64_t width = 1; width < n; width *= 2) {
        for (int64_t lo = 0; lo < n; lo += 2 * width) {
            int64_t mid = lo + width < n ? lo + width : n;
            int64_t hi = lo + 2 * width < n ? lo + 2 * width : n;
            int64_t i = lo, j = mid, k = lo;
            while (i < mid && j < hi) {
                int64_t c = zap_sort_cmp(keys[idx[i]], keys[idx[j]], cmp_kind);
                if (reverse) {
                    c = -c;
                }
                if (c <= 0) {
                    tmp[k++] = idx[i++]; /* <= keeps the left (earlier) run first */
                } else {
                    tmp[k++] = idx[j++];
                }
            }
            while (i < mid) {
                tmp[k++] = idx[i++];
            }
            while (j < hi) {
                tmp[k++] = idx[j++];
            }
        }
        memcpy(idx, tmp, (size_t)n * sizeof(int64_t));
    }
}

void zap_list_sort_by(void *dstp, void *keysp, int64_t cmp_kind, int64_t reverse) {
    ZapList *dst = (ZapList *)dstp;
    ZapList *keys = (ZapList *)keysp;
    int64_t n = dst->len;
    if (n < 2) {
        return;
    }
    /* All scratch is plain C memory, freed before returning: this routine makes
     * no allocation that can trigger a collection, so raw buffers are safe. The
     * three scratch buffers are allocated before any element is read or moved,
     * so a failure here can release whatever already succeeded and raise without
     * having disturbed `dst`/`keys`. */
    int64_t *idx = (int64_t *)malloc((size_t)n * sizeof(int64_t));
    int64_t *tmp = (int64_t *)malloc((size_t)n * sizeof(int64_t));
    int64_t *out = (int64_t *)malloc((size_t)n * sizeof(int64_t));
    if (!idx || !tmp || !out) {
        /* A bounded/temp-buffer allocation failure is a recoverable
         * `MemoryError` (#1598, SPEC §10), not a fail-stop: `list.sort` and
         * `sorted` lower through an invoke so a `try`/`except MemoryError`
         * catches it, and the input list is untouched (still sortable again).
         * Release any sibling allocation that did succeed before unwinding;
         * `free(NULL)` is a no-op. Distinct from the GC's own heap-exhaustion
         * fail-stop abort (D-0119). */
        free(idx);
        free(tmp);
        free(out);
        const char *m = "out of memory sorting a list";
        zap_panic_typed(ZAP_EXC_MEMORY_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    }
    for (int64_t i = 0; i < n; i++) {
        idx[i] = i;
    }
    zap_sort_indices(idx, tmp, n, keys->data, cmp_kind, reverse);
    /* Gather the permuted elements, then write them back in one pass — reading
     * every element before overwriting keeps a `keys == dst` alias correct. */
    for (int64_t i = 0; i < n; i++) {
        out[i] = dst->data[idx[i]];
    }
    memcpy(dst->data, out, (size_t)n * sizeof(int64_t));
    free(idx);
    free(tmp);
    free(out);
}

/* Comparator sort for an ordered value-struct list (zaplang-io/zap#2329): order
 * `dst` by the element type's three-way `__cmp__` (D-0047), handed in as `cmpfn`
 * (a `int64 __cmp__(void *a, void *b)` returning -1 / 0 / +1). This is what makes
 * `list[Uuid]` / `list[Date]` / `list[Time]` and any `@derive(Ord)` struct
 * sortable directly, matching the `< <= > >=` operators — the word-compare
 * `zap_list_sort_by` above never consults `__cmp__`.
 *
 * Unlike `zap_list_sort_by` (a GC leaf), this calls BACK into compiled Zap, so a
 * moving collector may run at `cmpfn`'s safepoint and relocate `dst->data`. The
 * routine therefore holds NO raw element pointer and NO raw `dst->data` base
 * across a `cmpfn` call — it re-reads `dst->data[...]` fresh for every
 * comparison, the same discipline the struct-keyed dict uses when a KEY_FN
 * `__hash__`/`__eq__` callback may relocate its buffer. It sorts an index
 * permutation in plain `malloc` scratch (indices, not pointers — relocation
 * immune); the gather/writeback runs AFTER all comparisons (no callback), so it
 * may cache `dst->data` there.
 *
 * `reverse` flips the order while preserving stability (equal elements keep input
 * order), exactly like `zap_list_sort_by`. A `cmpfn` that raises unwinds through
 * this C frame (the runtime is built with `-fexceptions`, #841); the caller
 * `invoke`s it so a surrounding `try` catches, and the three scratch buffers are
 * the only loss on that exceptional path. */
typedef int64_t (*ZapCmpFn)(void *, void *);

/* Stable bottom-up merge of the index array `idx[0..n)` by `cmpfn` over
 * `keys->data[idx[.]]`, re-reading `dst->data` on every access so a relocation
 * during `cmpfn` is picked up. `tmp` is caller scratch of `n` words. */
static void zap_sort_indices_cmp(int64_t *idx, int64_t *tmp, int64_t n, ZapList *keys,
                                 ZapCmpFn cmpfn, int64_t reverse) {
    for (int64_t width = 1; width < n; width *= 2) {
        for (int64_t lo = 0; lo < n; lo += 2 * width) {
            int64_t mid = lo + width < n ? lo + width : n;
            int64_t hi = lo + 2 * width < n ? lo + 2 * width : n;
            int64_t i = lo, j = mid, k = lo;
            while (i < mid && j < hi) {
                /* Re-read keys->data each side: a cmpfn below may have relocated
                 * the backing buffer under a moving collector. */
                void *a = (void *)(intptr_t)keys->data[idx[i]];
                void *b = (void *)(intptr_t)keys->data[idx[j]];
                int64_t c = cmpfn(a, b);
                if (reverse ? c >= 0 : c <= 0) {
                    tmp[k++] = idx[i++]; /* <= keeps the left (earlier) run first */
                } else {
                    tmp[k++] = idx[j++];
                }
            }
            while (i < mid) {
                tmp[k++] = idx[i++];
            }
            while (j < hi) {
                tmp[k++] = idx[j++];
            }
        }
        memcpy(idx, tmp, (size_t)n * sizeof(int64_t));
    }
}

void zap_list_sort_cmp(void *dstp, void *keysp, void *cmpfnp, int64_t reverse) {
    ZapList *dst = (ZapList *)dstp;
    ZapList *keys = (ZapList *)keysp;
    ZapCmpFn cmpfn = (ZapCmpFn)cmpfnp;
    int64_t n = dst->len;
    if (n < 2) {
        return;
    }
    int64_t *idx = (int64_t *)malloc((size_t)n * sizeof(int64_t));
    int64_t *tmp = (int64_t *)malloc((size_t)n * sizeof(int64_t));
    int64_t *out = (int64_t *)malloc((size_t)n * sizeof(int64_t));
    if (!idx || !tmp || !out) {
        /* Recoverable MemoryError (#1598), like zap_list_sort_by: the input is
         * untouched (still sortable). free(NULL) is a no-op. */
        free(idx);
        free(tmp);
        free(out);
        const char *m = "out of memory sorting a list";
        zap_panic_typed(ZAP_EXC_MEMORY_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    }
    for (int64_t i = 0; i < n; i++) {
        idx[i] = i;
    }
    zap_sort_indices_cmp(idx, tmp, n, keys, cmpfn, reverse);
    /* Gather + write back: no callback runs here, so caching dst->data is safe
     * (its final post-sort address). Reading every element before overwriting
     * keeps the permutation correct. */
    for (int64_t i = 0; i < n; i++) {
        out[i] = dst->data[idx[i]];
    }
    memcpy(dst->data, out, (size_t)n * sizeof(int64_t));
    free(idx);
    free(tmp);
    free(out);
}

/* Cumulative count of dict/set table reallocations (regrows), bumped by every
 * `*_resize_to` below. Not a language surface: read from a program only through
 * the internal `__ht_resize_count()` builtin (#1083), which lets the capacity /
 * reserve goldens assert that a pre-sized table performs ZERO regrows while
 * inserting up to the hinted number of entries — a deterministic check that a
 * wall-clock timing never could be. */
static int64_t zap_ht_resize_count_v = 0;
int64_t zap_ht_resize_count(void) { return zap_ht_resize_count_v; }

/* Smallest power-of-two capacity that holds >= `n` entries below the 0.75 load
 * factor without a regrow, shared by dict and set (identical layout policy). The
 * insert path regrows when `(len+1)*4 >= cap*3`, so holding `n` entries with no
 * regrow needs `n*4 < cap*3`, i.e. `cap > 4n/3`; `want = n + n/3 + 1` is a lower
 * bound strictly greater than `4n/3` (the `+1` clears the exact-boundary case
 * such as n=3 -> 4n/3=4 needing cap>4), rounded up to a power of two, minimum 8
 * (the organic table's first size). `n <= 0` means "use the default" (returns 0,
 * so the caller leaves an empty table untouched).
 *
 * Space guard (#1083, consistent with the #697/D-0119 clean-abort OOM policy):
 * the backing buffer is `25*cap` (dict) / `17*cap` (set) bytes, so a hint past
 * ~1<<56 slots could never be allocated and the `want`/pow2 arithmetic would
 * itself overflow int64 — fail through `zap_oom` exactly as an organically
 * growing table would when the heap is exhausted. OOM is process-fatal, not a
 * catchable exception (the mutator may hold GC locks), so pre-sizing aborts the
 * same way an organic grow to that size would; it is never a try/except-able
 * error. */
static int64_t zap_ht_cap_for(int64_t n) {
    if (n <= 0) {
        return 0;
    }
    if (n > ((int64_t)1 << 56)) {
        zap_oom("hash-table capacity hint too large");
    }
    int64_t want = n + n / 3 + 1;
    int64_t cap = 8;
    while (cap < want) {
        cap <<= 1;
    }
    return cap;
}

/* Rehash from each entry's cached hash (#837) — no keykind needed, since the
 * stored hash word is already correct regardless of key kind. `ncap` is the
 * target slot count (a power of two): the doubling `zap_dict_resize` and the
 * capacity-hint `zap_dict_reserve` (#1083) share this one rehash routine so a
 * pre-sized table is byte-for-byte what an organically grown one would be. */
static void zap_dict_resize_to(ZapDict *d, int64_t ncap) {
    zap_ht_resize_count_v++;
    void *nbuf = zap_ptrbuf(zap_d_bytes(ncap));
    uint8_t *ntags = (uint8_t *)nbuf;
    int64_t *nkeys = (int64_t *)((char *)nbuf + ncap);
    int64_t *nvals = (int64_t *)((char *)nbuf + ncap * 9);
    uint64_t *nhashes = (uint64_t *)((char *)nbuf + ncap * 17);
    memset(ntags, ZAP_TAG_EMPTY, (size_t)ncap);
    if (d->cap) {
        /* `zap_ptrbuf` never collects mid-call and resize makes no other call, so
         * the old and new raw buffers stay put for the whole rehash. */
        uint8_t *otags = zap_d_tags(d);
        int64_t *okeys = zap_d_keys(d);
        int64_t *ovals = zap_d_vals(d);
        uint64_t *ohashes = zap_d_hashes(d);
        for (int64_t i = 0; i < d->cap; i++) {
            if (otags[i] < 2) { /* ZAP_TAG_EMPTY or ZAP_TAG_TOMB: drop (reclaims tombstones) */
                continue;
            }
            /* Rehash from the cached hash (#837): the key bytes are unchanged, so
             * the stored hash word is still correct — no FNV loop / __hash__ call,
             * and tombstones are not carried over. */
            uint64_t h = ohashes[i];
            int64_t j = (int64_t)(h & (uint64_t)(ncap - 1));
            while (ntags[j] != ZAP_TAG_EMPTY) {
                j = (j + 1) & (ncap - 1);
            }
            ntags[j] = otags[i];
            nkeys[j] = okeys[i];
            nvals[j] = ovals[i];
            nhashes[j] = h;
        }
    }
    d->buf = nbuf;
    d->cap = ncap;
    d->tombs = 0;
}

/* Grow when the live entries alone pass the load factor; otherwise the table is
 * full of tombstones from deletes, and a rehash at the same capacity reclaims
 * them all. */
static void zap_dict_resize(ZapDict *d) {
    int64_t ncap;
    if (d->cap < 8) {
        ncap = 8;
    } else if ((d->len + 1) * 4 >= d->cap * 3 / 2) {
        ncap = d->cap * 2;
    } else {
        ncap = d->cap;
    }
    zap_dict_resize_to(d, ncap);
}

/* Pre-size the table so the next ~`n` inserts do not regrow (#1083). A hint, not
 * a hard bound: rounds `n` up to the pow2 size policy, grows an existing live
 * table (rehashing its entries, losing none), never shrinks (a no-op when the
 * table is already big enough), and treats `n <= 0` as "use the default". Both
 * the `capacity=` constructor keyword and the `reserve(n)` method lower to this. */
void zap_dict_reserve(void *dp, int64_t n) {
    ZapDict *d = (ZapDict *)dp;
    int64_t want = zap_ht_cap_for(n);
    if (want > d->cap) {
        zap_dict_resize_to(d, want);
    }
}

static void zap_dict_set(void *dp, int64_t key, int keykind, int64_t val) {
    ZapDict *d = (ZapDict *)dp;
    /* load factor 0.75, counting tombstones so a probe always terminates */
    if (d->cap == 0 || (d->len + d->tombs + 1) * 4 >= d->cap * 3) {
        zap_dict_resize(d);
    }
    /* Compute the hash (KEY_FN runs the user `__hash__`, which may relocate the
     * buffer) BEFORE taking the region bases. */
    uint64_t h = zap_key_hash(key, keykind, d->hashfn);
    uint8_t t = zap_tag(h);
    int64_t j = (int64_t)(h & (uint64_t)(d->cap - 1));
    int64_t tomb = -1;
    uint8_t *tags = zap_d_tags(d);
    while (tags[j] != ZAP_TAG_EMPTY) {
        /* Reject on the 1-byte tag first; only a tag hit touches a key/hash. An
         * int key compares its word directly (no hash gate needed); a str/struct
         * key gates the (expensive) memcmp / __eq__ on the full cached hash (#837,
         * #840). Re-derive the bases each use so a KEY_FN compare that relocated
         * the buffer is picked up (the int/str path has no such call). */
        if (tags[j] == t) {
            if (keykind == KEY_I64) {
                if (zap_d_keys(d)[j] == key) {
                    zap_d_vals(d)[j] = val; /* overwrite existing key */
                    return;
                }
            } else if (zap_d_hashes(d)[j] == h &&
                       zap_key_eq(zap_d_keys(d)[j], key, keykind, d->eqfn)) {
                zap_d_vals(d)[j] = val; /* overwrite existing key */
                return;
            }
            tags = zap_d_tags(d); /* a KEY_FN __eq__ may have moved the buffer */
        } else if (tags[j] == ZAP_TAG_TOMB && tomb < 0) {
            tomb = j;
        }
        j = (j + 1) & (d->cap - 1);
    }
    if (tomb >= 0) {
        j = tomb;
        d->tombs--;
    }
    zap_d_tags(d)[j] = t;
    zap_d_keys(d)[j] = key;
    zap_d_vals(d)[j] = val;
    zap_d_hashes(d)[j] = h;
    d->len++;
}

/* Missing-key get returns 0 (null word): this is the non-raising `.get(k[,
 * default])` backing. The raising `d[k]` subscript (KeyError on a miss, #2174)
 * is `zap_dict_index` below; membership is `zap_dict_has`. */
/* Dict get is split into a small inlinable FAST path and an out-of-line SLOW
 * path (#841, D-0149). The fast path handles the common case — the key is found
 * at the FIRST probe by word/pointer IDENTITY — in a few instructions, and
 * tail-calls the slow path for everything else (value comparison, probing,
 * tombstones, misses, and user-struct keys). `always_inline` lets the fast path
 * fold into the typed `zap_dict_get_*` wrappers, so under the LTO build LLVM's
 * cross-module inliner pulls it into the generated hot loop; the slow path is
 * `noinline` so it never bloats that inlinable fast path (a monolithic get is
 * far over the inline threshold and would be left out of line, defeating the
 * point — the measurement in #841). This also helps the ordinary object-link
 * build: the wrapper now carries the fast check inline. */
__attribute__((noinline)) static int64_t zap_dict_get_slow(void *dp, int64_t key,
                                                            int keykind, uint64_t h) {
    ZapDict *d = (ZapDict *)dp;
    uint8_t t = zap_tag(h);
    int64_t j = (int64_t)(h & (uint64_t)(d->cap - 1));
    uint8_t *tags = zap_d_tags(d);
    while (tags[j] != ZAP_TAG_EMPTY) {
        /* 1-byte tag reject; a tag hit compares an int key word directly, or
         * gates a str/struct key's compare on the full cached hash (#837, #840). */
        if (tags[j] == t) {
            if (keykind == KEY_I64) {
                if (zap_d_keys(d)[j] == key) {
                    return zap_d_vals(d)[j];
                }
            } else if (zap_d_hashes(d)[j] == h &&
                       zap_key_eq(zap_d_keys(d)[j], key, keykind, d->eqfn)) {
                return zap_d_vals(d)[j];
            }
            tags = zap_d_tags(d); /* a KEY_FN __eq__ may have moved the buffer */
        }
        j = (j + 1) & (d->cap - 1);
    }
    return 0;
}

__attribute__((always_inline)) static inline int64_t zap_dict_get(void *dp, int64_t key,
                                                                  int keykind) {
    ZapDict *d = (ZapDict *)dp;
    if (d->cap == 0) {
        return 0;
    }
    uint64_t h = zap_key_hash(key, keykind, d->hashfn);
    uint8_t t = zap_tag(h);
    int64_t j = (int64_t)(h & (uint64_t)(d->cap - 1));
    /* Fast path: first probe, tag hit, key found by IDENTITY. For int keys the
     * key word IS the value, so identity == equality (and no hash gate is
     * needed). For string keys, identical ZapStr pointers (interned literals,
     * D-0145, or any same-object key) are value-equal, so a repeated `d["k"]`
     * short-circuits with no byte compare. Identity is only ever a SUFFICIENT
     * condition here; anything it does not settle — a different object needing a
     * real compare, a probe past the first slot, a tombstone, or a miss — falls
     * through to the slow path's full `zap_key_eq`. User-struct keys (KEY_FN)
     * always take the slow path so a custom `__eq__` is always consulted. */
    if (keykind != KEY_FN && zap_d_tags(d)[j] == t && zap_d_keys(d)[j] == key) {
        return zap_d_vals(d)[j];
    }
    return zap_dict_get_slow(dp, key, keykind, h);
}

int64_t zap_dict_len(void *d) { return ((ZapDict *)d)->len; }

void zap_dict_set_i64_i64(void *d, int64_t k, int64_t v) {
    zap_dict_set(d, k, KEY_I64, v);
}
void zap_dict_set_i64_ptr(void *d, int64_t k, void *v) {
    ((ZapDict *)d)->val_ptr = 1;
    zap_dict_set(d, k, KEY_I64, (int64_t)(intptr_t)v);
}
void zap_dict_set_str_i64(void *d, void *k, int64_t v) {
    ((ZapDict *)d)->key_ptr = 1;
    zap_dict_set(d, (int64_t)(intptr_t)k, KEY_STR, v);
}
void zap_dict_set_str_ptr(void *d, void *k, void *v) {
    ((ZapDict *)d)->key_ptr = 1;
    ((ZapDict *)d)->val_ptr = 1;
    zap_dict_set(d, (int64_t)(intptr_t)k, KEY_STR, (int64_t)(intptr_t)v);
}
int64_t zap_dict_get_i64_i64(void *d, int64_t k) {
    return zap_dict_get(d, k, KEY_I64);
}
void *zap_dict_get_i64_ptr(void *d, int64_t k) {
    return (void *)(intptr_t)zap_dict_get(d, k, KEY_I64);
}
int64_t zap_dict_get_str_i64(void *d, void *k) {
    return zap_dict_get(d, (int64_t)(intptr_t)k, KEY_STR);
}
void *zap_dict_get_str_ptr(void *d, void *k) {
    return (void *)(intptr_t)zap_dict_get(d, (int64_t)(intptr_t)k, KEY_STR);
}

/* Struct-keyed dict (operator overloading, D-0047): the key is a struct pointer,
 * hashed/compared through the type's `__hash__`/`__eq__`, passed in as `hashfn`
 * and `eqfn`. They are stored on the dict so resize/probe can reach them. */
void zap_dict_set_fn_i64(void *dp, void *k, int64_t v, void *hashfn, void *eqfn) {
    ZapDict *d = (ZapDict *)dp;
    d->key_ptr = 1;
    d->hashfn = hashfn;
    d->eqfn = eqfn;
    zap_dict_set(dp, (int64_t)(intptr_t)k, KEY_FN, v);
}
void zap_dict_set_fn_ptr(void *dp, void *k, void *v, void *hashfn, void *eqfn) {
    ZapDict *d = (ZapDict *)dp;
    d->key_ptr = 1;
    d->val_ptr = 1;
    d->hashfn = hashfn;
    d->eqfn = eqfn;
    zap_dict_set(dp, (int64_t)(intptr_t)k, KEY_FN, (int64_t)(intptr_t)v);
}
int64_t zap_dict_get_fn_i64(void *dp, void *k, void *hashfn, void *eqfn) {
    ZapDict *d = (ZapDict *)dp;
    d->hashfn = hashfn;
    d->eqfn = eqfn;
    return zap_dict_get(dp, (int64_t)(intptr_t)k, KEY_FN);
}
void *zap_dict_get_fn_ptr(void *dp, void *k, void *hashfn, void *eqfn) {
    ZapDict *d = (ZapDict *)dp;
    d->hashfn = hashfn;
    d->eqfn = eqfn;
    return (void *)(intptr_t)zap_dict_get(dp, (int64_t)(intptr_t)k, KEY_FN);
}

/* `dict[K, float64]` — a float VALUE (#800). The value shares the uniform 8-byte
 * word via a bit reinterpret (like `list[float]`, I#569); it is not a GC pointer,
 * so `val_ptr` stays 0 and the collector never follows it. Hashing/equality are
 * unaffected — only the *key* is hashed, and a float key is a separate follow-up.
 * One setter/getter per key kind (`i64`/`str`/`fn`); a missing key reads back as
 * `0.0` (the null word reinterpreted), matching the non-raising `i64` read. */
void zap_dict_set_i64_f64(void *d, int64_t k, double v) {
    zap_dict_set(d, k, KEY_I64, zap_f64_bits(v));
}
void zap_dict_set_str_f64(void *d, void *k, double v) {
    ((ZapDict *)d)->key_ptr = 1;
    zap_dict_set(d, (int64_t)(intptr_t)k, KEY_STR, zap_f64_bits(v));
}
void zap_dict_set_fn_f64(void *dp, void *k, double v, void *hashfn, void *eqfn) {
    ZapDict *d = (ZapDict *)dp;
    d->key_ptr = 1;
    d->hashfn = hashfn;
    d->eqfn = eqfn;
    zap_dict_set(dp, (int64_t)(intptr_t)k, KEY_FN, zap_f64_bits(v));
}
double zap_dict_get_i64_f64(void *d, int64_t k) {
    return zap_f64_from_bits(zap_dict_get(d, k, KEY_I64));
}
double zap_dict_get_str_f64(void *d, void *k) {
    return zap_f64_from_bits(zap_dict_get(d, (int64_t)(intptr_t)k, KEY_STR));
}

/* ---- Borrowed-bytes dict probes (#1082) ---------------------------------- */
/* Probe a str-keyed dict with a non-owning view `(backing, byte_off, byte_len)`
 * instead of an owned `ZapStr` key: NO transient key allocation and NO root.
 * The hash (seeded wyhash, #1064) and the per-slot compare operate on the
 * borrowed bytes directly, so the result is byte-for-byte identical to the
 * `zap_dict_get_str_*` / `zap_dict_contains_str` path with the materialized key.
 * Returns the matching slot index, or -1. */
static int64_t zap_dict_sv_slot(ZapDict *d, const char *data, int64_t len) {
    if (d->cap == 0) {
        return -1;
    }
    uint64_t h = zap_wyhash(data, (size_t)len, zap_hash_seed);
    uint8_t t = zap_tag(h);
    int64_t j = (int64_t)(h & (uint64_t)(d->cap - 1));
    uint8_t *tags = zap_d_tags(d);
    while (tags[j] != ZAP_TAG_EMPTY) {
        /* 1-byte tag reject, then gate the byte compare on the full cached hash
         * (#837), exactly like the owned str-key slow path. */
        if (tags[j] == t && zap_d_hashes(d)[j] == h) {
            const ZapStr *k = (const ZapStr *)(intptr_t)zap_d_keys(d)[j];
            if (k->len == len && memcmp(k->data, data, (size_t)len) == 0) {
                return j;
            }
        }
        j = (j + 1) & (d->cap - 1);
    }
    return -1;
}
static int64_t zap_dict_sv_word(void *dp, void *bp, int64_t off, int64_t len) {
    ZapDict *d = (ZapDict *)dp;
    int64_t j = zap_dict_sv_slot(d, ((const ZapStr *)bp)->data + off, len);
    return j < 0 ? 0 : zap_d_vals(d)[j];
}
int64_t zap_dict_get_strview_i64(void *dp, void *bp, int64_t off, int64_t len) {
    return zap_dict_sv_word(dp, bp, off, len);
}
void *zap_dict_get_strview_ptr(void *dp, void *bp, int64_t off, int64_t len) {
    return (void *)(intptr_t)zap_dict_sv_word(dp, bp, off, len);
}
double zap_dict_get_strview_f64(void *dp, void *bp, int64_t off, int64_t len) {
    return zap_f64_from_bits(zap_dict_sv_word(dp, bp, off, len));
}
int64_t zap_dict_contains_strview(void *dp, void *bp, int64_t off, int64_t len) {
    ZapDict *d = (ZapDict *)dp;
    return zap_dict_sv_slot(d, ((const ZapStr *)bp)->data + off, len) >= 0 ? 1 : 0;
}
double zap_dict_get_fn_f64(void *dp, void *k, void *hashfn, void *eqfn) {
    ZapDict *d = (ZapDict *)dp;
    d->hashfn = hashfn;
    d->eqfn = eqfn;
    return zap_f64_from_bits(zap_dict_get(dp, (int64_t)(intptr_t)k, KEY_FN));
}

/* `dict[float64, V]` — a float KEY (#803, D-0138). The key word is the canonical
 * IEEE bits of `k` (`-0.0 -> +0.0`, NaN rejected with a catchable ValueError) via
 * `zap_f64_key_word`, then stored/hashed/compared as a plain i64 word (KEY_I64) —
 * so `0.0` and `-0.0` collide and float equality is bit equality. The key is not
 * a GC pointer, so `key_ptr` stays 0. One setter/getter per value kind
 * (i64 / ptr / f64); a missing key reads back as the null word (0 / NULL / 0.0),
 * matching the non-raising `i64`/`str`-keyed read. */
#define ZAP_DICT_F64_KEY(k) \
    zap_f64_key_word((k), ZAP_F64_DICT_KEY_NAN, (int64_t)sizeof(ZAP_F64_DICT_KEY_NAN) - 1)
void zap_dict_set_f64_i64(void *d, double k, int64_t v) {
    zap_dict_set(d, ZAP_DICT_F64_KEY(k), KEY_I64, v);
}
void zap_dict_set_f64_ptr(void *d, double k, void *v) {
    ((ZapDict *)d)->val_ptr = 1;
    zap_dict_set(d, ZAP_DICT_F64_KEY(k), KEY_I64, (int64_t)(intptr_t)v);
}
void zap_dict_set_f64_f64(void *d, double k, double v) {
    zap_dict_set(d, ZAP_DICT_F64_KEY(k), KEY_I64, zap_f64_bits(v));
}
int64_t zap_dict_get_f64_i64(void *d, double k) {
    return zap_dict_get(d, ZAP_DICT_F64_KEY(k), KEY_I64);
}
void *zap_dict_get_f64_ptr(void *d, double k) {
    return (void *)(intptr_t)zap_dict_get(d, ZAP_DICT_F64_KEY(k), KEY_I64);
}
double zap_dict_get_f64_f64(void *d, double k) {
    return zap_f64_from_bits(zap_dict_get(d, ZAP_DICT_F64_KEY(k), KEY_I64));
}

/* ---- `d[k]` subscript: raise KeyError on a miss (#2174) ------------------- */
/* The subscript form `d[k]` must raise a catchable `KeyError` on an absent key
 * (D-0007 / #1566), matching CPython, instead of the silent zero/null word that
 * `zap_dict_get_*` returns. The non-raising `zap_dict_get_*` family stays the
 * backing for `.get(k[, default])`, whose documented contract IS to return a
 * default on a miss — so the two paths are deliberately distinct runtime entry
 * points. On a HIT the value word is returned verbatim and reinterpreted by the
 * typed wrappers below exactly like `zap_dict_get_*`, so every value kind
 * (int / ptr / float) round-trips with no bit change. The ZIR lowering emits
 * these through an `invoke` (`throwing_call`) so `try`/`except KeyError` in the
 * calling frame catches the raise (the #1566 unwind-edge requirement). */

/* repr-kind selector for the `KeyError: <repr(key)>` message. The integer path
 * also covers `bool`/`char`/`enum` keys (their physical word prints decimal — a
 * documented v1 simplification vs. CPython's `True`/`'c'`/`Name.X`); a
 * struct/tuple (`fn`) key uses a generic placeholder rather than running its
 * `__repr__` from the runtime. */
enum { ZAP_KREPR_INT = 0, ZAP_KREPR_STR = 1, ZAP_KREPR_F64 = 2, ZAP_KREPR_GENERIC = 3 };

/* Render the absent key as CPython's `KeyError` message does — `repr(key)`:
 * decimal for an integer word, the quoted `str` repr for a string key, the
 * float repr for a float key. */
static void *zap_dict_key_repr(int64_t key, int keyrepr) {
    switch (keyrepr) {
    case ZAP_KREPR_STR:
        return zap_str_repr((void *)(intptr_t)key);
    case ZAP_KREPR_F64:
        return zap_f64_to_str(zap_f64_from_bits(key));
    case ZAP_KREPR_GENERIC:
        return zap_str_new("<key>", 5);
    default: {
        char buf[24];
        int n = snprintf(buf, sizeof(buf), "%lld", (long long)key);
        return zap_str_new(buf, n < 0 ? 0 : (int64_t)n);
    }
    }
}

/* `d[k]` mirrors `zap_dict_get`'s FAST/SLOW split (#841, D-0149) so the hot
 * subscript read stays as cheap as `.get()`: the `always_inline` fast path below
 * settles a first-probe identity hit inline (and folds into the typed wrappers
 * and, under LTO, the caller's hot loop), tail-calling this `noinline` slow path
 * for everything else — a value compare, a later probe, a tombstone, a struct
 * (`fn`) key, or a MISS. On a hit the slot's value word is returned; on a miss a
 * catchable `KeyError` whose message is `repr(key)` is raised. `keyrepr` drives
 * only that message (`zap_panic_typed` does not return).
 *
 * `cold` (on top of `noinline`): the slow path — a value compare, a later probe,
 * or a raise — is the rare case, so the optimizer keeps it off the fast path's
 * straight-line code and biases branch layout toward the hit. (Note: because the
 * typed `zap_dict_index_*` wrapper can now throw, it is not `nounwind`, so unlike
 * the non-raising `zap_dict_get_*` it is not folded across the program↔runtime
 * boundary by whole-program LTO under the precise collector — the `lto` test
 * therefore probes the still-inlinable `.get()` fast path. The default
 * object-link build calls the wrapper out of line either way, so there is no
 * change there; LTO is opt-in.) */
__attribute__((noinline, cold)) static int64_t zap_dict_index_slow(void *dp, int64_t key,
                                                                   int keykind, int keyrepr,
                                                                   uint64_t h) {
    ZapDict *d = (ZapDict *)dp;
    if (d->cap != 0) {
        uint8_t t = zap_tag(h);
        int64_t j = (int64_t)(h & (uint64_t)(d->cap - 1));
        uint8_t *tags = zap_d_tags(d);
        while (tags[j] != ZAP_TAG_EMPTY) {
            if (tags[j] == t) {
                if (keykind == KEY_I64) {
                    if (zap_d_keys(d)[j] == key) {
                        return zap_d_vals(d)[j];
                    }
                } else if (zap_d_hashes(d)[j] == h &&
                           zap_key_eq(zap_d_keys(d)[j], key, keykind, d->eqfn)) {
                    return zap_d_vals(d)[j];
                }
                tags = zap_d_tags(d); /* a KEY_FN __eq__ may have moved the buffer */
            }
            j = (j + 1) & (d->cap - 1);
        }
    }
    zap_panic_typed(ZAP_EXC_KEY_ERROR, zap_dict_key_repr(key, keyrepr));
    return 0; /* unreachable: zap_panic_typed never returns */
}

__attribute__((always_inline)) static inline int64_t zap_dict_index(void *dp, int64_t key,
                                                                    int keykind, int keyrepr) {
    ZapDict *d = (ZapDict *)dp;
    if (d->cap != 0) {
        uint64_t h = zap_key_hash(key, keykind, d->hashfn);
        /* Same first-probe identity fast path as `zap_dict_get` (int key word IS
         * the value, interned/same-object str pointers are value-equal); a
         * struct (`fn`) key always takes the slow path so a custom `__eq__` is
         * consulted. Everything the fast path does not settle — including a miss
         * — falls to the slow path, which raises `KeyError` when the key is
         * absent. */
        uint8_t t = zap_tag(h);
        int64_t j = (int64_t)(h & (uint64_t)(d->cap - 1));
        if (keykind != KEY_FN && zap_d_tags(d)[j] == t && zap_d_keys(d)[j] == key) {
            return zap_d_vals(d)[j];
        }
        return zap_dict_index_slow(dp, key, keykind, keyrepr, h);
    }
    /* An empty table always misses. */
    zap_panic_typed(ZAP_EXC_KEY_ERROR, zap_dict_key_repr(key, keyrepr));
    return 0; /* unreachable */
}

int64_t zap_dict_index_i64_i64(void *d, int64_t k) {
    return zap_dict_index(d, k, KEY_I64, ZAP_KREPR_INT);
}
void *zap_dict_index_i64_ptr(void *d, int64_t k) {
    return (void *)(intptr_t)zap_dict_index(d, k, KEY_I64, ZAP_KREPR_INT);
}
double zap_dict_index_i64_f64(void *d, int64_t k) {
    return zap_f64_from_bits(zap_dict_index(d, k, KEY_I64, ZAP_KREPR_INT));
}
int64_t zap_dict_index_str_i64(void *d, void *k) {
    return zap_dict_index(d, (int64_t)(intptr_t)k, KEY_STR, ZAP_KREPR_STR);
}
void *zap_dict_index_str_ptr(void *d, void *k) {
    return (void *)(intptr_t)zap_dict_index(d, (int64_t)(intptr_t)k, KEY_STR, ZAP_KREPR_STR);
}
double zap_dict_index_str_f64(void *d, void *k) {
    return zap_f64_from_bits(zap_dict_index(d, (int64_t)(intptr_t)k, KEY_STR, ZAP_KREPR_STR));
}
int64_t zap_dict_index_fn_i64(void *dp, void *k, void *hashfn, void *eqfn) {
    ZapDict *d = (ZapDict *)dp;
    d->hashfn = hashfn;
    d->eqfn = eqfn;
    return zap_dict_index(dp, (int64_t)(intptr_t)k, KEY_FN, ZAP_KREPR_GENERIC);
}
void *zap_dict_index_fn_ptr(void *dp, void *k, void *hashfn, void *eqfn) {
    ZapDict *d = (ZapDict *)dp;
    d->hashfn = hashfn;
    d->eqfn = eqfn;
    return (void *)(intptr_t)zap_dict_index(dp, (int64_t)(intptr_t)k, KEY_FN, ZAP_KREPR_GENERIC);
}
double zap_dict_index_fn_f64(void *dp, void *k, void *hashfn, void *eqfn) {
    ZapDict *d = (ZapDict *)dp;
    d->hashfn = hashfn;
    d->eqfn = eqfn;
    return zap_f64_from_bits(zap_dict_index(dp, (int64_t)(intptr_t)k, KEY_FN, ZAP_KREPR_GENERIC));
}
int64_t zap_dict_index_f64_i64(void *d, double k) {
    return zap_dict_index(d, ZAP_DICT_F64_KEY(k), KEY_I64, ZAP_KREPR_F64);
}
void *zap_dict_index_f64_ptr(void *d, double k) {
    return (void *)(intptr_t)zap_dict_index(d, ZAP_DICT_F64_KEY(k), KEY_I64, ZAP_KREPR_F64);
}
double zap_dict_index_f64_f64(void *d, double k) {
    return zap_f64_from_bits(zap_dict_index(d, ZAP_DICT_F64_KEY(k), KEY_I64, ZAP_KREPR_F64));
}

/* `del d[k]` (#595): remove the entry for `key` by tombstoning its slot, reusing
 * the same open-addressing probe as `zap_dict_set`/`zap_dict_get`. A ZAP_TAG_TOMB
 * tag keeps later keys on the same probe chain reachable; the slot is reclaimed on
 * the next resize. A missing key is a silent no-op. (CPython's `del d[k]` raises
 * `KeyError` on a miss; the `d[k]` *read* now does (#2174, `zap_dict_index`), but
 * aligning `del` is a separate follow-up.) The vacated key/value words are
 * cleared so the collector does not pin the removed referents. */
static void zap_dict_del(void *dp, int64_t key, int keykind) {
    ZapDict *d = (ZapDict *)dp;
    if (d->cap == 0) {
        return;
    }
    uint64_t h = zap_key_hash(key, keykind, d->hashfn);
    uint8_t t = zap_tag(h);
    int64_t j = (int64_t)(h & (uint64_t)(d->cap - 1));
    uint8_t *tags = zap_d_tags(d);
    while (tags[j] != ZAP_TAG_EMPTY) {
        if (tags[j] == t &&
            (keykind == KEY_I64
                 ? (zap_d_keys(d)[j] == key)
                 : (zap_d_hashes(d)[j] == h &&
                    zap_key_eq(zap_d_keys(d)[j], key, keykind, d->eqfn)))) {
            zap_d_tags(d)[j] = ZAP_TAG_TOMB; /* keeps the probe chain reachable */
            zap_d_keys(d)[j] = 0;            /* clear referents so GC can reclaim */
            zap_d_vals(d)[j] = 0;
            d->len--;
            d->tombs++;
            return;
        }
        if (tags[j] == t) {
            tags = zap_d_tags(d); /* a KEY_FN __eq__ may have moved the buffer */
        }
        j = (j + 1) & (d->cap - 1);
    }
}

void zap_dict_del_i64(void *d, int64_t k) { zap_dict_del(d, k, KEY_I64); }
void zap_dict_del_str(void *d, void *k) {
    zap_dict_del(d, (int64_t)(intptr_t)k, KEY_STR);
}
void zap_dict_del_fn(void *dp, void *k, void *hashfn, void *eqfn) {
    ZapDict *d = (ZapDict *)dp;
    d->hashfn = hashfn;
    d->eqfn = eqfn;
    zap_dict_del(dp, (int64_t)(intptr_t)k, KEY_FN);
}
/* `del d[k]` for a float-keyed dict (#803): canonicalize + NaN-reject the key,
 * then tombstone its i64-word slot. A missing key is a no-op (like the other key
 * kinds); a NaN key raises before the probe. */
void zap_dict_del_f64(void *d, double k) {
    zap_dict_del(d, ZAP_DICT_F64_KEY(k), KEY_I64);
}

/* --- dict enumeration / membership / copy (ticket #299) ---------------------
 * A dict is an open-addressing hash table with no insertion-order tracking, so
 * enumeration order is unspecified (hash/probe order) — the same guarantee the
 * json object-key walker documents (D-0059). The key/value word kind (int64 vs
 * pointer) is known statically by codegen, which picks the matching entry
 * point; keys/values are collected with the typed list push so the snapshot
 * list's element tag is set and precise GC still traces pointer elements even
 * if the source dict later dies. */

/* Presence probe (distinct from `zap_dict_get`, whose 0 is ambiguous with a
 * stored 0 word): report whether `key` has a live slot. */
static int zap_dict_has(void *dp, int64_t key, int keykind) {
    ZapDict *d = (ZapDict *)dp;
    if (d->cap == 0) {
        return 0;
    }
    uint64_t h = zap_key_hash(key, keykind, d->hashfn);
    uint8_t t = zap_tag(h);
    int64_t j = (int64_t)(h & (uint64_t)(d->cap - 1));
    uint8_t *tags = zap_d_tags(d);
    while (tags[j] != ZAP_TAG_EMPTY) {
        if (tags[j] == t) {
            if (keykind == KEY_I64) {
                if (zap_d_keys(d)[j] == key) {
                    return 1;
                }
            } else if (zap_d_hashes(d)[j] == h &&
                       zap_key_eq(zap_d_keys(d)[j], key, keykind, d->eqfn)) {
                return 1;
            }
            tags = zap_d_tags(d); /* a KEY_FN __eq__ may have moved the buffer */
        }
        j = (j + 1) & (d->cap - 1);
    }
    return 0;
}

/* Enumeration snapshots. `zap_list_push_*` allocates, but allocation never
 * relocates the dict buffer (Immix only flags a wanted collection mid-alloc;
 * Boehm is non-moving), so the region bases are cached once. A full slot is
 * `tag >= 2` (ZAP_TAG_EMPTY / ZAP_TAG_TOMB are the two reserved low values). */
void *zap_dict_keys_i64(void *dp) {
    ZapDict *d = (ZapDict *)dp;
    void *out = zap_list_new();
    uint8_t *tags = zap_d_tags(d);
    int64_t *keys = zap_d_keys(d);
    for (int64_t i = 0; i < d->cap; i++) {
        if (tags[i] >= 2) {
            zap_list_push_i64(out, keys[i]);
        }
    }
    return out;
}
void *zap_dict_keys_ptr(void *dp) {
    ZapDict *d = (ZapDict *)dp;
    void *out = zap_list_new();
    uint8_t *tags = zap_d_tags(d);
    int64_t *keys = zap_d_keys(d);
    for (int64_t i = 0; i < d->cap; i++) {
        if (tags[i] >= 2) {
            zap_list_push_ptr(out, (void *)(intptr_t)keys[i]);
        }
    }
    return out;
}
/* `.keys()` / `for k in d` of a `dict[float64, V]` (#803): each key word is the
 * canonical IEEE bits, so reinterpret it as a `double` into a fresh `list[float64]`
 * (typed push sets the `f64` element tag so read-back yields a `double`). */
void *zap_dict_keys_f64(void *dp) {
    ZapDict *d = (ZapDict *)dp;
    void *out = zap_list_new();
    uint8_t *tags = zap_d_tags(d);
    int64_t *keys = zap_d_keys(d);
    for (int64_t i = 0; i < d->cap; i++) {
        if (tags[i] >= 2) {
            zap_list_push_f64(out, zap_f64_from_bits(keys[i]));
        }
    }
    return out;
}
void *zap_dict_values_i64(void *dp) {
    ZapDict *d = (ZapDict *)dp;
    void *out = zap_list_new();
    uint8_t *tags = zap_d_tags(d);
    int64_t *vals = zap_d_vals(d);
    for (int64_t i = 0; i < d->cap; i++) {
        if (tags[i] >= 2) {
            zap_list_push_i64(out, vals[i]);
        }
    }
    return out;
}
void *zap_dict_values_ptr(void *dp) {
    ZapDict *d = (ZapDict *)dp;
    void *out = zap_list_new();
    uint8_t *tags = zap_d_tags(d);
    int64_t *vals = zap_d_vals(d);
    for (int64_t i = 0; i < d->cap; i++) {
        if (tags[i] >= 2) {
            zap_list_push_ptr(out, (void *)(intptr_t)vals[i]);
        }
    }
    return out;
}
/* `.values()` of a `dict[K, float64]` (#800): snapshot the float value words into
 * a fresh `list[float64]` via the typed float push, so the list's element tag is
 * `f64` and read-back reinterprets each word as a `double`. */
void *zap_dict_values_f64(void *dp) {
    ZapDict *d = (ZapDict *)dp;
    void *out = zap_list_new();
    uint8_t *tags = zap_d_tags(d);
    int64_t *vals = zap_d_vals(d);
    for (int64_t i = 0; i < d->cap; i++) {
        if (tags[i] >= 2) {
            zap_list_push_f64(out, zap_f64_from_bits(vals[i]));
        }
    }
    return out;
}
int64_t zap_dict_contains_i64(void *d, int64_t k) {
    return zap_dict_has(d, k, KEY_I64);
}
int64_t zap_dict_contains_str(void *d, void *k) {
    return zap_dict_has(d, (int64_t)(intptr_t)k, KEY_STR);
}
int64_t zap_dict_contains_fn(void *dp, void *k, void *hashfn, void *eqfn) {
    ZapDict *d = (ZapDict *)dp;
    d->hashfn = hashfn;
    d->eqfn = eqfn;
    return zap_dict_has(dp, (int64_t)(intptr_t)k, KEY_FN);
}
/* `k in d` for a float-keyed dict (#803): canonicalize + NaN-reject, then probe
 * the i64-word slot. A NaN key raises (catchable) rather than reporting absence. */
int64_t zap_dict_contains_f64(void *d, double k) {
    return zap_dict_has(d, ZAP_DICT_F64_KEY(k), KEY_I64);
}

/* Shallow copy: a fresh dict with the same entries. Key and value words are
 * copied verbatim, so referenced objects (str/struct/nested collections) are
 * shared, not cloned — letting a caller extend a map without mutating the
 * original (e.g. default headers + per-call overrides). */
void *zap_dict_copy(void *sp) {
    ZapDict *s = (ZapDict *)sp;
    ZapDict *d = (ZapDict *)zap_dict_new();
    d->key_ptr = s->key_ptr;
    d->val_ptr = s->val_ptr;
    d->hashfn = s->hashfn;
    d->eqfn = s->eqfn;
    if (s->cap == 0) {
        return d;
    }
    /* One contiguous buffer: copy all four regions verbatim in a single memcpy
     * (slot layout and slot indices are preserved, so no rehash is needed). No
     * allocation/callback runs between the alloc and the copy, so both raw
     * buffers stay put. */
    void *nbuf = zap_ptrbuf(zap_d_bytes(s->cap));
    memcpy(nbuf, s->buf, (size_t)zap_d_bytes(s->cap));
    d->buf = nbuf;
    d->cap = s->cap;
    d->len = s->len;
    d->tombs = s->tombs;
    return d;
}

/* --- dict.clear() / dict.popitem() (#2505) ---------------------------------
 * `clear()` drops the table: an empty dict is the `cap == 0` state a fresh
 * dict starts in, so the next insert allocates a new table and aliases of the
 * dict see it emptied. The key kind and struct-key functions are kept.
 *
 * `popitem()` is three steps so the lowering reads the key and value words
 * with the typed accessors (int / ptr / float) and builds the `(k, v)` tuple:
 * `zap_dict_popitem_slot` returns the index of a live slot (raising a
 * catchable `KeyError` on an empty dict, CPython's message), the
 * `zap_dict_slot_{key,val}_*` accessors read it, and `zap_dict_remove_slot`
 * tombstones it like `del d[k]`. Which entry is popped is unspecified (#1066):
 * the dict has no insertion order. */
void zap_dict_clear(void *dp) {
    ZapDict *d = (ZapDict *)dp;
    d->buf = NULL;
    d->cap = 0;
    d->len = 0;
    d->tombs = 0;
    d->pop_hint = 0;
}

int64_t zap_dict_popitem_slot(void *dp) {
    ZapDict *d = (ZapDict *)dp;
    if (d->len == 0) {
        static const char msg[] = "'popitem(): dictionary is empty'";
        zap_panic_typed(ZAP_EXC_KEY_ERROR, zap_str_new(msg, sizeof msg - 1));
    }
    const uint8_t *tags = zap_d_tags(d);
    int64_t start = (d->pop_hint > 0 && d->pop_hint <= d->cap) ? d->pop_hint : d->cap;
    for (int64_t i = start - 1; i >= 0; i--) {
        if (tags[i] >= 2) {
            d->pop_hint = i;
            return i;
        }
    }
    for (int64_t i = d->cap - 1; i >= start; i--) {
        if (tags[i] >= 2) {
            d->pop_hint = i;
            return i;
        }
    }
    return 0; /* unreachable: len > 0 means a live slot exists */
}

int64_t zap_dict_slot_key_i64(void *dp, int64_t j) { return zap_d_keys((ZapDict *)dp)[j]; }
void *zap_dict_slot_key_ptr(void *dp, int64_t j) {
    return (void *)(intptr_t)zap_d_keys((ZapDict *)dp)[j];
}
double zap_dict_slot_key_f64(void *dp, int64_t j) {
    return zap_f64_from_bits(zap_d_keys((ZapDict *)dp)[j]);
}
int64_t zap_dict_slot_val_i64(void *dp, int64_t j) { return zap_d_vals((ZapDict *)dp)[j]; }
void *zap_dict_slot_val_ptr(void *dp, int64_t j) {
    return (void *)(intptr_t)zap_d_vals((ZapDict *)dp)[j];
}
double zap_dict_slot_val_f64(void *dp, int64_t j) {
    return zap_f64_from_bits(zap_d_vals((ZapDict *)dp)[j]);
}

void zap_dict_remove_slot(void *dp, int64_t j) {
    ZapDict *d = (ZapDict *)dp;
    zap_d_tags(d)[j] = ZAP_TAG_TOMB; /* keeps later probe chains reachable */
    zap_d_keys(d)[j] = 0;            /* clear referents so GC can reclaim */
    zap_d_vals(d)[j] = 0;
    d->len--;
    d->tombs++;
}

/* set[T]: a dict without values — open-addressing hash table of element words.
 * Shares the key hashing/equality above (RUNTIME-ABI: "dict and set can share
 * hashing"). Elements are uniform 8-byte words, like dict keys; the element
 * kind (int64 vs str) is passed per call and is stable for a given set.
 *
 * Same SoA table as the dict (#840, D-0156), minus the values region: one buffer
 * carved into tags[cap] (1B) | keys[cap] (8B) | hashes[cap] (8B) = 17*cap bytes.
 * A probe scans the dense tag stream; a tag hit compares an int element directly
 * or gates the str/struct compare on the cached hash (which also lets resize
 * rehash without an FNV/__hash__ recompute — a small gain over the pre-#840 set,
 * which had no cached hash). */
typedef struct {
    int64_t len;
    int64_t cap; /* number of slots; always a power of two or 0 */
    void *buf;   /* tags[cap] | keys[cap] | hashes[cap]; NULL while cap == 0 */
    void *hashfn; /* struct elements only (KEY_FN): the type's __hash__/__eq__ */
    void *eqfn;
    uint8_t elem_ptr; /* elements are GC pointers (str/struct) */
    /* Tombstoned slots (#2480: `remove`/`discard`/`pop` delete). Counted with
     * `len` against the load factor so a probe always meets an EMPTY slot; a
     * rehash drops every tombstone. */
    int64_t tombs;
    /* `pop()` scan start (#2480), so repeated pops do not rescan the drained
     * prefix of the table (amortized O(1), like CPython's set finger). */
    int64_t finger;
} ZapSet;

static inline uint8_t *zap_s_tags(const ZapSet *s) { return (uint8_t *)s->buf; }
static inline int64_t *zap_s_keys(const ZapSet *s) {
    return (int64_t *)((char *)s->buf + s->cap);
}
static inline uint64_t *zap_s_hashes(const ZapSet *s) {
    return (uint64_t *)((char *)s->buf + s->cap * 9);
}
static inline int64_t zap_s_bytes(int64_t cap) { return cap * 17; }

void *zap_set_new(void) {
    ZapSet *s = (ZapSet *)zap_obj(&zap_desc_set);
    s->len = 0;
    s->cap = 0;
    s->buf = NULL;
    s->hashfn = NULL;
    s->eqfn = NULL;
    s->tombs = 0;
    s->finger = 0;
    return s;
}

/* Target-capacity rehash shared by the doubling `zap_set_resize` and the
 * capacity-hint `zap_set_reserve` (#1083); see `zap_dict_resize_to`. */
static void zap_set_resize_to(ZapSet *s, int64_t ncap) {
    zap_ht_resize_count_v++;
    void *nbuf = zap_ptrbuf(zap_s_bytes(ncap));
    uint8_t *ntags = (uint8_t *)nbuf;
    int64_t *nkeys = (int64_t *)((char *)nbuf + ncap);
    uint64_t *nhashes = (uint64_t *)((char *)nbuf + ncap * 9);
    memset(ntags, ZAP_TAG_EMPTY, (size_t)ncap);
    if (s->cap) {
        uint8_t *otags = zap_s_tags(s);
        int64_t *okeys = zap_s_keys(s);
        uint64_t *ohashes = zap_s_hashes(s);
        for (int64_t i = 0; i < s->cap; i++) {
            if (otags[i] < 2) {
                continue; /* empty or tomb: a rehash drops tombstones (#2480) */
            }
            uint64_t h = ohashes[i];
            int64_t j = (int64_t)(h & (uint64_t)(ncap - 1));
            while (ntags[j] != ZAP_TAG_EMPTY) {
                j = (j + 1) & (ncap - 1);
            }
            ntags[j] = otags[i];
            nkeys[j] = okeys[i];
            nhashes[j] = h;
        }
    }
    s->buf = nbuf;
    s->cap = ncap;
    s->tombs = 0;
    s->finger = 0;
}

/* Grow when live members alone pass the load factor; otherwise (the table is
 * full of tombstones from deletes, #2480) rehash in place at the same capacity,
 * which reclaims every tombstone. */
static void zap_set_resize(ZapSet *s) {
    int64_t ncap;
    if (s->cap < 8) {
        ncap = 8;
    } else if ((s->len + 1) * 4 >= s->cap * 3 / 2) {
        ncap = s->cap * 2;
    } else {
        ncap = s->cap;
    }
    zap_set_resize_to(s, ncap);
}

/* Pre-size the set table so the next ~`n` adds do not regrow (#1083); the set
 * twin of `zap_dict_reserve` (same hint semantics, same pow2 policy). */
void zap_set_reserve(void *sp, int64_t n) {
    ZapSet *s = (ZapSet *)sp;
    int64_t want = zap_ht_cap_for(n);
    if (want > s->cap) {
        zap_set_resize_to(s, want);
    }
}

static void zap_set_add(void *sp, int64_t key, int keykind) {
    ZapSet *s = (ZapSet *)sp;
    /* load factor 0.75, counting tombstones so a probe always terminates */
    if (s->cap == 0 || (s->len + s->tombs + 1) * 4 >= s->cap * 3) {
        zap_set_resize(s);
    }
    uint64_t h = zap_key_hash(key, keykind, s->hashfn);
    uint8_t t = zap_tag(h);
    int64_t j = (int64_t)(h & (uint64_t)(s->cap - 1));
    uint8_t *tags = zap_s_tags(s);
    /* A member is only ever stored once, so a tombstone met on the probe is
     * NOT reused: the probe must still reach EMPTY to rule out a duplicate. The
     * first tombstone is remembered and filled when the member is new. */
    int64_t tomb = -1;
    while (tags[j] != ZAP_TAG_EMPTY) {
        if (tags[j] == ZAP_TAG_TOMB && tomb < 0) {
            tomb = j;
        }
        if (tags[j] == t) {
            if (keykind == KEY_I64) {
                if (zap_s_keys(s)[j] == key) {
                    return; /* already present */
                }
            } else if (zap_s_hashes(s)[j] == h &&
                       zap_key_eq(zap_s_keys(s)[j], key, keykind, s->eqfn)) {
                return; /* already present */
            }
            tags = zap_s_tags(s); /* a KEY_FN __eq__ may have moved the buffer */
        }
        j = (j + 1) & (s->cap - 1);
    }
    if (tomb >= 0) {
        j = tomb;
        s->tombs--;
    }
    zap_s_tags(s)[j] = t;
    zap_s_keys(s)[j] = key;
    zap_s_hashes(s)[j] = h;
    s->len++;
}

static int64_t zap_set_contains(void *sp, int64_t key, int keykind) {
    ZapSet *s = (ZapSet *)sp;
    if (s->cap == 0) {
        return 0;
    }
    uint64_t h = zap_key_hash(key, keykind, s->hashfn);
    uint8_t t = zap_tag(h);
    int64_t j = (int64_t)(h & (uint64_t)(s->cap - 1));
    uint8_t *tags = zap_s_tags(s);
    while (tags[j] != ZAP_TAG_EMPTY) {
        if (tags[j] == t) {
            if (keykind == KEY_I64) {
                if (zap_s_keys(s)[j] == key) {
                    return 1;
                }
            } else if (zap_s_hashes(s)[j] == h &&
                       zap_key_eq(zap_s_keys(s)[j], key, keykind, s->eqfn)) {
                return 1;
            }
            tags = zap_s_tags(s); /* a KEY_FN __eq__ may have moved the buffer */
        }
        j = (j + 1) & (s->cap - 1);
    }
    return 0;
}

int64_t zap_set_len(void *s) { return ((ZapSet *)s)->len; }

void zap_set_add_i64(void *s, int64_t v) { zap_set_add(s, v, KEY_I64); }
void zap_set_add_str(void *s, void *v) {
    ((ZapSet *)s)->elem_ptr = 1;
    zap_set_add(s, (int64_t)(intptr_t)v, KEY_STR);
}
/* Struct-keyed set (operator overloading, D-0047). */
void zap_set_add_fn(void *sp, void *v, void *hashfn, void *eqfn) {
    ZapSet *s = (ZapSet *)sp;
    s->elem_ptr = 1;
    s->hashfn = hashfn;
    s->eqfn = eqfn;
    zap_set_add(sp, (int64_t)(intptr_t)v, KEY_FN);
}
int64_t zap_set_contains_fn(void *sp, void *v, void *hashfn, void *eqfn) {
    ZapSet *s = (ZapSet *)sp;
    s->hashfn = hashfn;
    s->eqfn = eqfn;
    return zap_set_contains(sp, (int64_t)(intptr_t)v, KEY_FN);
}
int64_t zap_set_contains_i64(void *s, int64_t v) {
    return zap_set_contains(s, v, KEY_I64);
}
int64_t zap_set_contains_str(void *s, void *v) {
    return zap_set_contains(s, (int64_t)(intptr_t)v, KEY_STR);
}
/* `set[float64]` — a float MEMBER (#803, D-0138). The member word is the
 * canonical IEEE bits of `v` (`-0.0 -> +0.0`, NaN rejected with a catchable
 * ValueError) via `zap_f64_key_word`, then stored/hashed/compared as a plain i64
 * word (KEY_I64), so `0.0` and `-0.0` collapse to one member. A member is not a
 * GC pointer, so `elem_ptr` stays 0 and `zap_set_items` snapshots the float words
 * verbatim (read back as `double` via the `f64` list element tag at the iteration
 * site). `set` has no element-removal entry point today, so the NaN-on-delete
 * rule is carried by the dict `del` path (D-0138). */
#define ZAP_SET_F64_MEM(v) \
    zap_f64_key_word((v), ZAP_F64_SET_MEM_NAN, (int64_t)sizeof(ZAP_F64_SET_MEM_NAN) - 1)
void zap_set_add_f64(void *s, double v) {
    zap_set_add(s, ZAP_SET_F64_MEM(v), KEY_I64);
}
int64_t zap_set_contains_f64(void *s, double v) {
    return zap_set_contains(s, ZAP_SET_F64_MEM(v), KEY_I64);
}

/* --- set mutation (#2480): discard / remove / pop / clear / copy ------------
 * Python's set mutation surface. A deleted member's slot is tombstoned
 * (ZAP_TAG_TOMB) so later members on the same probe chain stay reachable; the
 * tombstone counts against the load factor (`tombs`) and is reclaimed by the next
 * rehash. The member word is cleared so the collector does not pin it. The
 * set-algebra methods (`union`, `difference_update`, ...) are composed in the
 * lowering from these primitives plus `add`/`contains`/`items`, so no runtime
 * routine holds a fresh GC object across a user `__hash__`/`__eq__` callback. */

/* Remove `key` if present; 1 when it was a member, else 0. */
static int64_t zap_set_discard(void *sp, int64_t key, int keykind) {
    ZapSet *s = (ZapSet *)sp;
    if (s->cap == 0 || s->len == 0) {
        return 0;
    }
    uint64_t h = zap_key_hash(key, keykind, s->hashfn);
    uint8_t t = zap_tag(h);
    int64_t j = (int64_t)(h & (uint64_t)(s->cap - 1));
    uint8_t *tags = zap_s_tags(s);
    while (tags[j] != ZAP_TAG_EMPTY) {
        if (tags[j] == t) {
            int hit;
            if (keykind == KEY_I64) {
                hit = zap_s_keys(s)[j] == key;
            } else {
                hit = zap_s_hashes(s)[j] == h &&
                      zap_key_eq(zap_s_keys(s)[j], key, keykind, s->eqfn);
            }
            if (hit) {
                zap_s_tags(s)[j] = ZAP_TAG_TOMB;
                zap_s_keys(s)[j] = 0;
                s->len--;
                s->tombs++;
                return 1;
            }
            tags = zap_s_tags(s); /* a KEY_FN __eq__ may have moved the buffer */
        }
        j = (j + 1) & (s->cap - 1);
    }
    return 0;
}

int64_t zap_set_discard_i64(void *s, int64_t v) { return zap_set_discard(s, v, KEY_I64); }
int64_t zap_set_discard_str(void *s, void *v) {
    return zap_set_discard(s, (int64_t)(intptr_t)v, KEY_STR);
}
int64_t zap_set_discard_fn(void *sp, void *v, void *hashfn, void *eqfn) {
    ZapSet *s = (ZapSet *)sp;
    s->hashfn = hashfn;
    s->eqfn = eqfn;
    return zap_set_discard(sp, (int64_t)(intptr_t)v, KEY_FN);
}
int64_t zap_set_discard_f64(void *s, double v) {
    return zap_set_discard(s, ZAP_SET_F64_MEM(v), KEY_I64);
}

/* `remove(x)`: like discard, but a missing member raises a catchable
 * `KeyError` whose message is `repr(x)` (CPython's `KeyError: 5`). */
void zap_set_remove_i64(void *s, int64_t v) {
    if (!zap_set_discard(s, v, KEY_I64)) {
        zap_panic_typed(ZAP_EXC_KEY_ERROR, zap_dict_key_repr(v, ZAP_KREPR_INT));
    }
}
void zap_set_remove_str(void *s, void *v) {
    if (!zap_set_discard(s, (int64_t)(intptr_t)v, KEY_STR)) {
        zap_panic_typed(ZAP_EXC_KEY_ERROR,
                        zap_dict_key_repr((int64_t)(intptr_t)v, ZAP_KREPR_STR));
    }
}
void zap_set_remove_fn(void *sp, void *v, void *hashfn, void *eqfn) {
    if (!zap_set_discard_fn(sp, v, hashfn, eqfn)) {
        zap_panic_typed(ZAP_EXC_KEY_ERROR,
                        zap_dict_key_repr((int64_t)(intptr_t)v, ZAP_KREPR_GENERIC));
    }
}
void zap_set_remove_f64(void *s, double v) {
    int64_t w = ZAP_SET_F64_MEM(v);
    if (!zap_set_discard(s, w, KEY_I64)) {
        zap_panic_typed(ZAP_EXC_KEY_ERROR, zap_dict_key_repr(w, ZAP_KREPR_F64));
    }
}

/* `pop()`: remove and return an arbitrary member; an empty set raises a
 * catchable `KeyError('pop from an empty set')`. The scan resumes at `finger`. */
static int64_t zap_set_pop_word(void *sp) {
    ZapSet *s = (ZapSet *)sp;
    if (s->len == 0) {
        const char *m = "'pop from an empty set'";
        zap_panic_typed(ZAP_EXC_KEY_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    }
    uint8_t *tags = zap_s_tags(s);
    int64_t j = s->finger & (s->cap - 1);
    while (tags[j] < 2) {
        j = (j + 1) & (s->cap - 1);
    }
    int64_t w = zap_s_keys(s)[j];
    tags[j] = ZAP_TAG_TOMB;
    zap_s_keys(s)[j] = 0;
    s->len--;
    s->tombs++;
    s->finger = (j + 1) & (s->cap - 1);
    return w;
}
int64_t zap_set_pop_i64(void *s) { return zap_set_pop_word(s); }
void *zap_set_pop_ptr(void *s) { return (void *)(intptr_t)zap_set_pop_word(s); }
double zap_set_pop_f64(void *s) { return zap_f64_from_bits(zap_set_pop_word(s)); }

/* `clear()`: drop every member (the table is released, like CPython). */
void zap_set_clear(void *sp) {
    ZapSet *s = (ZapSet *)sp;
    s->len = 0;
    s->cap = 0;
    s->buf = NULL;
    s->tombs = 0;
    s->finger = 0;
}

/* `copy()`: a new set with the same members (shallow). The cached hashes are
 * copied with the table, so no `__hash__` runs and no callback can collect. */
void *zap_set_copy(void *sp) {
    ZapSet *s = (ZapSet *)sp;
    ZapSet *r = (ZapSet *)zap_set_new();
    s = (ZapSet *)sp;
    r->hashfn = s->hashfn;
    r->eqfn = s->eqfn;
    r->elem_ptr = s->elem_ptr;
    if (s->len > 0) {
        zap_set_resize_to(r, s->cap);
        s = (ZapSet *)sp;
        /* Same capacity, slot for slot, tombstones included: every member keeps
         * its probe position, so its chain from the home slot is unchanged. */
        memcpy(r->buf, s->buf, (size_t)zap_s_bytes(s->cap));
        r->len = s->len;
        r->tombs = s->tombs;
    }
    return r;
}

/* Snapshot the live elements into a fresh list (element words copied verbatim),
 * so `for x in s` can reuse the list iterator. Iteration order is unspecified. */
void *zap_set_items(void *sp) {
    ZapSet *s = (ZapSet *)sp;
    ZapList *out = (ZapList *)zap_list_new();
    uint8_t *tags = zap_s_tags(s);
    int64_t *keys = zap_s_keys(s);
    for (int64_t i = 0; i < s->cap; i++) {
        if (tags[i] >= 2) { /* full slot (ZAP_TAG_EMPTY / ZAP_TAG_TOMB are < 2) */
            zap_list_push(out, keys[i]);
        }
    }
    return out;
}

#include "runtime/heap.inc.c"

/* ---------------------------------------------------------------------------
 * Numeric arrays (ticket #24, design/0002-arrays.md, design/RUNTIME-ABI.md
 * §"Collection layout": `array[T]`).
 *
 * A dense, contiguous, fixed-dtype buffer over the dtypes `f64` and `i64`
 * (8-byte element words) and `uint8`/`bool` (1-byte words; ticket #49, image
 * data and masks). The object carries its dtype and an N-D row-major shape
 * (`ndim` + `dims`, #500): rank-1 arrays set `ndim = 1`, and `array_new_nd`
 * builds a rank-`n` array whose `dims` multiply to the element count. A full
 * multi-axis index `m[i, j]` folds through `zap_array_row` (partial index ->
 * rank-reduced view) down to a rank-1 view and a 1-D get; strided views layer
 * on later without an ABI break.
 *
 * The element buffer is pointer-free, so it is allocated with GC_MALLOC_ATOMIC
 * (the collector need not scan it); the shape (`dims`) is likewise atomic. The
 * element-wise kernels (`a + b`, `a * 2.0`, ..., and mixed-dtype promotion) are
 * *not* here: codegen lowers them to explicit LLVM vector operations (SIMD)
 * over `zap_array_data` buffers, which is the point of tickets #24/#49. The
 * runtime only provides construction, element access, length, and scalar
 * reductions. `uint8`/`bool` elements cross the ABI as `int64_t` words (get
 * zero-extends, set truncates to a byte / normalizes to 0|1).
 *
 * Deferred: strided views, broadcasting beyond a scalar, and N-D (axis-0)
 * array slicing. N-D shape + multi-axis indexing are supported (#500);
 * contiguous 1-D views and full-shape checks are supported (I#476). */
/* The full dtype matrix (#503 f32/i32, #890 i8/i16 + u16/u32/u64). Codes 0..=3
 * are the original dtypes (ABI-stable, must match `Dtype::code` in ir_core). */
enum {
    DTYPE_F64 = 0,
    DTYPE_I64 = 1,
    DTYPE_U8 = 2,
    DTYPE_BOOL = 3,
    DTYPE_F32 = 4,
    DTYPE_I32 = 5,
    DTYPE_I8 = 6,
    DTYPE_I16 = 7,
    DTYPE_U16 = 8,
    DTYPE_U32 = 9,
    DTYPE_U64 = 10,
    DTYPE_COMPLEX = 11 /* complex128: two contiguous f64 lanes (re, im), 16 bytes */
};

typedef struct {
    int64_t dtype;      /* one of DTYPE_* above */
    int64_t ndim;       /* static rank >= 1 (#500); 1 for a plain 1-D array */
    int64_t *dims;      /* `ndim` row-major dimensions; dims[0] is len(a) */
    int64_t *strides;   /* per-axis element strides (#502); NULL == contiguous */
    void *data;         /* GC buffer base; `off` elements precede this array's first */
    int64_t off;        /* element offset of this array's first element into `data` */
} ZapArray;
/* `off` is a non-zero element offset only for a slice *view* (D-0030): a view
 * shares its parent's `data` buffer (pointing at the buffer BASE, not into its
 * middle — the precise collector forwards `data` as an object start under
 * evacuation, so an interior pointer would corrupt), carrying its window as
 * `off` (first element) + `dims[0]` (length). All element access adds `off`, and
 * `zap_array_data` returns the window base so the SIMD kernels stay contiguous.
 *
 * `strides` (#502, D-0171) is NULL for every contiguous array — the common case,
 * every constructed array — meaning canonical row-major strides (the element
 * stride of axis k is the product of the dims below it, axis ndim-1 being 1). A
 * NON-NULL `strides` marks a strided *view* (a stepped/reversed/N-D slice): it
 * holds one signed element stride per axis, so element (i0..i_{n-1}) lives at
 * `data[off + Σ i_k·strides[k]]`. Bulk kernels (element-wise ops, reductions)
 * never read strided storage directly — they call `zap_array_contig`, which
 * returns a contiguous array unchanged and compacts a strided view to a fresh
 * contiguous copy first; only scalar get/set, indexing, and the view builders
 * are stride-aware (so a write through a strided view still aliases the parent). */

/* Bytes per stored element, by dtype width (#503/#890). */
static size_t zap_array_elem_size(int64_t dtype) {
    switch (dtype) {
    case DTYPE_U8:
    case DTYPE_BOOL:
    case DTYPE_I8:
        return 1;
    case DTYPE_I16:
    case DTYPE_U16:
        return 2;
    case DTYPE_F32:
    case DTYPE_I32:
    case DTYPE_U32:
        return 4;
    case DTYPE_COMPLEX: /* two f64 lanes (re, im) */
        return 16;
    default: /* f64 / i64 / u64 */
        return 8;
    }
}

/* The total number of elements = product of all `ndim` dimensions (row-major,
 * N-D, #500). For a 1-D array this is `dims[0]`; an empty axis makes it 0. The
 * contiguous buffer always holds exactly this many elements starting at `off`. */
static int64_t zap_array_count_of(const ZapArray *a) {
    int64_t n = 1;
    for (int64_t k = 0; k < a->ndim; k++) {
        n *= a->dims[k];
    }
    return n;
}

void *zap_array_new(int64_t dtype, int64_t len) {
    ZapArray *a = (ZapArray *)zap_obj(&zap_desc_array);
    int64_t *dims = (int64_t *)zap_buf(sizeof(int64_t));
    dims[0] = len;
    /* All current dtypes are pointer-free; the buffer never holds pointers. */
    size_t esz = zap_array_elem_size(dtype);
    void *data = zap_buf((size_t)(len > 0 ? len : 0) * esz);
    a->dtype = dtype;
    a->ndim = 1;
    a->dims = dims;
    a->strides = NULL; /* contiguous (#502) */
    a->data = data;
    a->off = 0;
    return a;
}

/* N-D construction (#500, D-0164). Allocate a rank-`ndim` array whose buffer
 * holds `total` elements (= product of the dims the caller is about to set).
 * The dims buffer is zeroed; codegen fills each axis with `zap_array_set_dim`
 * and then fills the elements by flat (row-major) index with `zap_array_set_*`.
 * Splitting construction this way keeps every runtime entry point fixed-arity
 * (the shape is static per construction site but has no uniform ABI word). */
void *zap_array_new_nd(int64_t dtype, int64_t ndim, int64_t total) {
    if (ndim < 1) {
        ndim = 1;
    }
    ZapArray *a = (ZapArray *)zap_obj(&zap_desc_array);
    int64_t *dims = (int64_t *)zap_buf((size_t)ndim * sizeof(int64_t));
    for (int64_t k = 0; k < ndim; k++) {
        dims[k] = 0;
    }
    size_t esz = zap_array_elem_size(dtype);
    void *data = zap_buf((size_t)(total > 0 ? total : 0) * esz);
    a->dtype = dtype;
    a->ndim = ndim;
    a->dims = dims;
    a->strides = NULL; /* contiguous (#502); dims are filled by set_dim */
    a->data = data;
    a->off = 0;
    return a;
}

void zap_array_set_dim(void *ap, int64_t axis, int64_t size) {
    ((ZapArray *)ap)->dims[axis] = size;
}

/* Allocate a result array with the SAME shape (ndim + dims) as `src` but a
 * possibly different `out_dtype` — the element-wise kernels' result buffer
 * (#500). The dims buffer is copied (never aliased: a fresh buffer avoids an
 * interior GC pointer, like a slice view's `off`), and the data buffer is sized
 * for the full element count so N-D kernels stay flat over the whole shape. */
void *zap_array_new_like(void *srcp, int64_t out_dtype) {
    ZapArray *src = (ZapArray *)srcp;
    ZapArray *a = (ZapArray *)zap_obj(&zap_desc_array);
    int64_t ndim = src->ndim;
    int64_t *dims = (int64_t *)zap_buf((size_t)ndim * sizeof(int64_t));
    int64_t total = 1;
    for (int64_t k = 0; k < ndim; k++) {
        dims[k] = src->dims[k];
        total *= dims[k];
    }
    size_t esz = zap_array_elem_size(out_dtype);
    void *data = zap_buf((size_t)(total > 0 ? total : 0) * esz);
    a->dtype = out_dtype;
    a->ndim = ndim;
    a->dims = dims;
    a->strides = NULL; /* fresh contiguous result (#502) */
    a->data = data;
    a->off = 0;
    return a;
}

/* `len(a)` is the length of the FIRST axis (NumPy `len`), not the total element
 * count — `dims[0]` for every rank. The total is `zap_array_count`. */
int64_t zap_array_len(void *a) { return ((ZapArray *)a)->dims[0]; }

/* `a.ndim` — the static rank; `a.shape[k]` / offset math reads `a.dims[axis]`;
 * `a.size` — the total element count (product of all dims, #500). */
int64_t zap_array_ndim(void *a) { return ((ZapArray *)a)->ndim; }
int64_t zap_array_count(void *a) { return zap_array_count_of((ZapArray *)a); }
int64_t zap_array_dim(void *ap, int64_t axis) {
    ZapArray *a = (ZapArray *)ap;
    if (axis < 0 || axis >= a->ndim) {
        char buf[96];
        int n = snprintf(buf, sizeof(buf), "array axis %lld out of range (ndim %lld)",
                         (long long)axis, (long long)a->ndim);
        if (n < 0) {
            n = 0;
        }
        if (n > (int)sizeof(buf) - 1) {
            n = (int)sizeof(buf) - 1;
        }
        zap_panic_typed(ZAP_EXC_INDEX_ERROR, zap_str_new(buf, (int64_t)n));
    }
    return a->dims[axis];
}

/* A partial index `m[i]` on a rank-n (n >= 2) array -> a rank-(n-1) **view**
 * sharing the parent buffer (#500, D-0030 view semantics). Row-major: axis 0 is
 * the outermost, so row `i` begins `i * stride0` elements in, where `stride0` is
 * the product of the trailing dims. The new header copies `dims[1..n]` into a
 * fresh buffer (never an interior pointer into the parent's dims) and advances
 * `off`; `data` stays at the shared base. A full multi-axis index `m[i, j]` is
 * lowered as a fold of rows down to a rank-1 view followed by a 1-D get, so this
 * is only ever called with n >= 2. Python-style out-of-range raises a catchable
 * `IndexError` (#1566), matching 1-D `a[i]`. */
/* The effective element stride of `axis` (#502): an explicit per-axis stride for
 * a view, else the canonical row-major stride (product of the dims below it). */
static int64_t zap_array_stride_of(const ZapArray *a, int64_t axis) {
    if (a->strides) {
        return a->strides[axis];
    }
    int64_t s = 1;
    for (int64_t k = axis + 1; k < a->ndim; k++) {
        s *= a->dims[k];
    }
    return s;
}

/* Map a flat logical index into a rank-1 array/view to its physical element
 * offset into `data` (#502). A rank-1 strided view steps by `strides[0]`; every
 * other case (a contiguous array of any rank, including the flat fill during N-D
 * construction) is dense, so the flat index is the offset past `off`. Still used
 * by the accel RNG shuffle (`runtime/accel/random.inc.c`), which walks a rank-1
 * target; scalar get/set now go through `zap_array_phys_nd` (#894). */
static int64_t zap_array_phys(const ZapArray *a, int64_t i) {
    if (a->strides && a->ndim == 1) {
        return a->off + i * a->strides[0];
    }
    return a->off + i;
}

/* Map a row-major flat logical index over the WHOLE N-D shape to its physical
 * element offset into `data`, honoring per-axis strides for a view of any rank
 * (#502/#510). This is the single element-addressing primitive for scalar
 * get/set: they call it with the whole-shape flat index that a full integer
 * index `m[i, j, ...]` lowers to (Horner over the axis dims, #894), and in-place
 * advanced-index assignment calls it while writing into real storage that may
 * itself be a strided view (so it cannot compact first).
 *
 * The fast paths keep it exactly as cheap as the rank-1-only `zap_array_phys`
 * for every shape a scalar get/set actually lands on:
 *   - contiguous (`strides == NULL`), ANY rank  -> `off + flat` (the common
 *     case: every constructed array, and every full index into one);
 *   - a rank-1 strided view -> `off + flat * strides[0]` (a single multiply, no
 *     modulo — so hot element access through `a[::2]` does NOT regress).
 * Only a strided view of rank >= 2 (e.g. a transposed array indexed in full)
 * takes the general per-axis decode loop, which still allocates nothing — the
 * #894 win is that it never folds through an allocated rank-1 row view. */
static int64_t zap_array_phys_nd(const ZapArray *a, int64_t flat) {
    if (!a->strides) {
        return a->off + flat;
    }
    if (a->ndim == 1) {
        return a->off + flat * a->strides[0];
    }
    int64_t off = a->off, rem = flat;
    for (int64_t k = a->ndim - 1; k >= 0; k--) {
        int64_t c = rem % a->dims[k];
        rem /= a->dims[k];
        off += c * a->strides[k];
    }
    return off;
}

/* Per-axis bounds check for a full integer index `m[i0, i1, ...]` (#894). The
 * fast path computes the whole-shape flat offset inline (Horner over the dims)
 * rather than folding through an allocated rank-1 row view, so each axis index
 * is validated here against THAT axis's own length — exactly the per-axis check
 * the former `zap_array_row` / `zap_array_index_axis` fold performed (so e.g.
 * `m[0, 5]` on a (3, 3) array still raises, instead of silently reading the flat
 * slot 5). Out-of-range raises a catchable `IndexError` (#1566), matching 1-D
 * `a[i]`. Returns the validated index so the lowering can
 * thread it straight into the offset arithmetic. */
int64_t zap_array_ckidx(void *ap, int64_t axis, int64_t i) {
    ZapArray *a = (ZapArray *)ap;
    int64_t dim = a->dims[axis];
    if (i < 0 || i >= dim) {
        char buf[96];
        int m = snprintf(buf, sizeof(buf), "array index %lld out of range (len %lld)",
                         (long long)i, (long long)dim);
        if (m < 0) {
            m = 0;
        }
        if (m > (int)sizeof(buf) - 1) {
            m = (int)sizeof(buf) - 1;
        }
        zap_panic_typed(ZAP_EXC_INDEX_ERROR, zap_str_new(buf, (int64_t)m));
    }
    return i;
}

/* Compact a possibly-strided array to a contiguous one (#502): returns `a`
 * unchanged when it is already contiguous (`strides == NULL`), else allocates a
 * fresh contiguous array and copies the elements in row-major order by walking
 * the strided layout with an odometer over the dims. Bulk kernels (element-wise
 * ops, reductions) call this at entry so their inner loops stay contiguous and
 * oblivious to views; the copy is read-only, so no aliasing is lost (those
 * operations already produce fresh results). */
void *zap_array_contig(void *ap) {
    ZapArray *a = (ZapArray *)ap;
    if (!a->strides) {
        return a; /* already contiguous */
    }
    int64_t ndim = a->ndim;
    int64_t total = zap_array_count_of(a);
    ZapArray *r = (ZapArray *)zap_obj(&zap_desc_array);
    int64_t *dims = (int64_t *)zap_buf((size_t)ndim * sizeof(int64_t));
    for (int64_t k = 0; k < ndim; k++) {
        dims[k] = a->dims[k];
    }
    size_t esz = zap_array_elem_size(a->dtype);
    char *dst = (char *)zap_buf((size_t)(total > 0 ? total : 0) * esz);
    r->dtype = a->dtype;
    r->ndim = ndim;
    r->dims = dims;
    r->strides = NULL;
    r->data = dst;
    r->off = 0;
    /* Odometer over the N-D index space, gathering each element in row-major
     * order. `coord` counts the dims; `phys` tracks the strided source offset. */
    const char *base = (const char *)a->data + (size_t)a->off * esz;
    int64_t *coord = (int64_t *)zap_buf((size_t)ndim * sizeof(int64_t));
    for (int64_t k = 0; k < ndim; k++) {
        coord[k] = 0;
    }
    for (int64_t i = 0; i < total; i++) {
        int64_t phys = 0;
        for (int64_t k = 0; k < ndim; k++) {
            phys += coord[k] * a->strides[k];
        }
        memcpy(dst + (size_t)i * esz, base + (size_t)phys * esz, esz);
        for (int64_t k = ndim - 1; k >= 0; k--) { /* increment the odometer */
            if (++coord[k] < a->dims[k]) {
                break;
            }
            coord[k] = 0;
        }
    }
    return r;
}

/* Integer-index `axis` of `a`, dropping it: `m[i]` is `index_axis(a, 0, i)`
 * (#500/#502). Shares the parent buffer base (GC-safe) and advances `off` by
 * `i` strides of that axis; the surviving axes keep their effective strides, so
 * a contiguous axis-0 index stays contiguous (NULL strides) while any other case
 * carries explicit strides. Out-of-range raises a catchable `IndexError`
 * (#1566), like 1-D `a[i]`. */
void *zap_array_index_axis(void *ap, int64_t axis, int64_t i) {
    ZapArray *a = (ZapArray *)ap;
    int64_t dim = a->dims[axis];
    if (i < 0 || i >= dim) {
        char buf[96];
        int m = snprintf(buf, sizeof(buf), "array index %lld out of range (len %lld)",
                         (long long)i, (long long)dim);
        if (m < 0) {
            m = 0;
        }
        if (m > (int)sizeof(buf) - 1) {
            m = (int)sizeof(buf) - 1;
        }
        zap_panic_typed(ZAP_EXC_INDEX_ERROR, zap_str_new(buf, (int64_t)m));
    }
    int64_t ndim = a->ndim - 1;
    ZapArray *v = (ZapArray *)zap_obj(&zap_desc_array);
    int64_t *dims = (int64_t *)zap_buf((size_t)(ndim > 0 ? ndim : 1) * sizeof(int64_t));
    int64_t ri = 0;
    for (int64_t k = 0; k < a->ndim; k++) {
        if (k != axis) {
            dims[ri++] = a->dims[k];
        }
    }
    int64_t off = a->off + i * zap_array_stride_of(a, axis);
    /* A contiguous axis-0 index keeps a contiguous sub-block; otherwise the
     * surviving axes need explicit strides. */
    int64_t *strides = NULL;
    if (a->strides || axis != 0) {
        strides = (int64_t *)zap_buf((size_t)(ndim > 0 ? ndim : 1) * sizeof(int64_t));
        int64_t si = 0;
        for (int64_t k = 0; k < a->ndim; k++) {
            if (k != axis) {
                strides[si++] = zap_array_stride_of(a, k);
            }
        }
    }
    v->dtype = a->dtype;
    v->ndim = ndim;
    v->dims = dims;
    v->strides = strides;
    v->data = a->data;
    v->off = off;
    return v;
}

/* `m[i]` on a rank-n (n >= 2) array: the leading-axis integer index, kept as a
 * thin alias of `index_axis(a, 0, i)` for the codegen that still emits it. */
void *zap_array_row(void *ap, int64_t i) { return zap_array_index_axis(ap, 0, i); }

/* The raw element buffer at this array's first element; codegen's SIMD kernels
 * index this directly from 0. Valid only for a CONTIGUOUS array (strides NULL) —
 * the kernels pass every operand through `zap_array_contig` first (#502). */
void *zap_array_data(void *a) {
    ZapArray *arr = (ZapArray *)a;
    return (char *)arr->data + (size_t)arr->off * zap_array_elem_size(arr->dtype);
}

/* A contiguous 1-D slice `a[lo:hi]` (step 1) -> a NEW array header SHARING the
 * parent's buffer (D-0030): mutations through either alias. Python bounds
 * (negatives from the end, out-of-range clamps). Stepped / reversed / N-D slices
 * go through `zap_array_slice_axis` instead (#502). */
void *zap_array_slice(void *ap, int64_t lo, int64_t hi, int64_t has_lo, int64_t has_hi) {
    ZapArray *a = (ZapArray *)ap;
    int64_t n = a->dims[0];
    int64_t start = has_lo ? zap_slice_pos(lo, n) : 0;
    int64_t stop = has_hi ? zap_slice_pos(hi, n) : n;
    int64_t len = stop > start ? stop - start : 0;
    ZapArray *v = (ZapArray *)zap_obj(&zap_desc_array);
    int64_t *dims = (int64_t *)zap_buf(sizeof(int64_t));
    dims[0] = len;
    v->dtype = a->dtype;
    v->ndim = 1;
    v->dims = dims;
    /* A step-1 slice of a contiguous 1-D array stays contiguous; of a strided
     * view it inherits the parent's stride. */
    if (a->strides) {
        int64_t *st = (int64_t *)zap_buf(sizeof(int64_t));
        st[0] = a->strides[0];
        v->strides = st;
    } else {
        v->strides = NULL;
    }
    v->data = a->data;
    v->off = a->off + start * zap_array_stride_of(a, 0);
    return v;
}

/* Slice `axis` of `a`, KEEPING it (#502): the general basic-indexing primitive
 * for a stepped/reversed 1-D slice (`a[::2]`, `a[::-1]`), an N-D axis-0 window
 * (`m[lo:hi]`), or a sliced axis inside a multi-axis index (`m[:, j]` folds the
 * integer axes with `index_axis` and the sliced axes here). Python slice
 * semantics (negative bounds, sign-dependent defaults, clamping); a zero step is
 * a fatal error, matching list slicing. The surviving axis gets an explicit
 * stride (`parent_stride * step`), so the result is a strided view unless it is a
 * step-1 window of an already-contiguous axis-0. */
void *zap_array_slice_axis(void *ap, int64_t axis, int64_t lo, int64_t hi,
                           int64_t step, int64_t has_lo, int64_t has_hi,
                           int64_t has_step) {
    ZapArray *a = (ZapArray *)ap;
    int64_t n = a->dims[axis];
    int64_t st = has_step ? step : 1;
    if (st == 0) {
        /* #1566: a zero step is a catchable ValueError (matches list/str/bytes). */
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new("slice step cannot be zero", 25));
    }
    int64_t start, stop;
    if (st > 0) {
        start = has_lo ? zap_slice_pos(lo, n) : 0;
        stop = has_hi ? zap_slice_pos(hi, n) : n;
    } else {
        start = has_lo ? zap_slice_neg(lo, n) : n - 1;
        stop = has_hi ? zap_slice_neg(hi, n) : -1;
    }
    int64_t len = 0;
    if (st > 0) {
        len = stop > start ? (stop - start + st - 1) / st : 0;
    } else {
        len = start > stop ? (start - stop + (-st) - 1) / (-st) : 0;
    }
    int64_t pstride = zap_array_stride_of(a, axis);
    int64_t ndim = a->ndim;
    ZapArray *v = (ZapArray *)zap_obj(&zap_desc_array);
    int64_t *dims = (int64_t *)zap_buf((size_t)ndim * sizeof(int64_t));
    for (int64_t k = 0; k < ndim; k++) {
        dims[k] = a->dims[k];
    }
    dims[axis] = len;
    int64_t off = a->off + start * pstride;
    int64_t *strides = NULL;
    if (a->strides || st != 1 || axis != 0) {
        strides = (int64_t *)zap_buf((size_t)ndim * sizeof(int64_t));
        for (int64_t k = 0; k < ndim; k++) {
            strides[k] = zap_array_stride_of(a, k);
        }
        strides[axis] = pstride * st;
    }
    v->dtype = a->dtype;
    v->ndim = ndim;
    v->dims = dims;
    v->strides = strides;
    v->data = a->data;
    v->off = off;
    return v;
}

/* Out-of-range access raises a catchable `IndexError` (#1566), matching the
 * list bounds behaviour above (shape-mismatch exceptions are a separate item). */
/* The typed get/set bound is the TOTAL element count (product of all dims), not
 * `dims[0]`: these take a FLAT element index into the contiguous window. That is
 * how N-D construction fills the buffer (flat 0..count), and for a rank-1 array
 * or a rank-1 row view (the only shapes a full-index get/set ever lands on after
 * row folding) the count equals `dims[0]`, so 1-D behaviour is unchanged. A
 * partial index is bounds-checked per axis in `zap_array_row` instead. */
static void zap_array_bounds(ZapArray *a, int64_t i) {
    int64_t n = zap_array_count_of(a);
    if (i < 0 || i >= n) {
        char buf[96];
        int k = snprintf(buf, sizeof(buf), "array index %lld out of range (len %lld)",
                         (long long)i, (long long)n);
        if (k < 0) {
            k = 0;
        }
        if (k > (int)sizeof(buf) - 1) {
            k = (int)sizeof(buf) - 1;
        }
        zap_panic_typed(ZAP_EXC_INDEX_ERROR, zap_str_new(buf, (int64_t)k));
    }
}

/* Validate both operands before a SIMD kernel reads either data buffer. The
 * element-wise kernels run flat over the full element count, so equal shapes
 * mean equal `ndim` and equal `dims` on every axis (#500; broadcasting across
 * unequal shapes is a follow-up, #501). A mismatch raises a catchable
 * `ValueError` (D-0007) before either buffer is read. */
void zap_array_check_shape(void *left, void *right) {
    ZapArray *a = (ZapArray *)left;
    ZapArray *b = (ZapArray *)right;
    int ok = a->ndim == b->ndim;
    for (int64_t k = 0; ok && k < a->ndim; k++) {
        ok = a->dims[k] == b->dims[k];
    }
    if (!ok) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_str_new("array shape mismatch", 20));
    }
}

/* ---------------------------------------------------------------------------
 * Broadcasting (#501, D-0165). NumPy semantics: shapes are right-aligned, and
 * each aligned axis must be equal, or one side 1 (stretched), or missing (the
 * lower-rank operand gets implicit leading 1s). The result rank is the larger
 * rank; each result dim is the larger of the two aligned dims.
 *
 * `a`'s length on result axis `k` (rank `r` = result rank): an axis past the
 * left edge of `a` is an implicit 1, as is a genuine size-1 (stretched) axis. */
static int64_t zap_array_bcast_dim(const ZapArray *a, int64_t r, int64_t k) {
    int64_t ax = k - (r - a->ndim);
    return ax < 0 ? 1 : a->dims[ax];
}

/* Window-relative contiguous row-major stride of `a`'s own axis `ax`
 * (product of the trailing dims); the element step when that axis increments. */
static int64_t zap_array_axis_stride(const ZapArray *a, int64_t ax) {
    int64_t s = 1;
    for (int64_t k = ax + 1; k < a->ndim; k++) {
        s *= a->dims[k];
    }
    return s;
}

int64_t zap_array_broadcastable(void *ap, void *bp) {
    ZapArray *a = (ZapArray *)ap;
    ZapArray *b = (ZapArray *)bp;
    int64_t r = a->ndim > b->ndim ? a->ndim : b->ndim;
    for (int64_t k = 0; k < r; k++) {
        int64_t da = zap_array_bcast_dim(a, r, k);
        int64_t db = zap_array_bcast_dim(b, r, k);
        if (da != db && da != 1 && db != 1) {
            return 0;
        }
    }
    return 1;
}

/* Raise a catchable ValueError when the operands cannot broadcast together
 * (#508 overlap). Emitted as a throwing call before the kernel, so the kernel
 * may assume compatibility. */
void zap_array_broadcast_check(void *ap, void *bp) {
    if (!zap_array_broadcastable(ap, bp)) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_str_new("array shape mismatch", 20));
    }
}

/* 1 iff the two arrays have identical ndim and dims (the fast, no-broadcast
 * path — the element buffers line up element-for-element). */
int64_t zap_array_same_shape(void *ap, void *bp) {
    ZapArray *a = (ZapArray *)ap;
    ZapArray *b = (ZapArray *)bp;
    if (a->ndim != b->ndim) {
        return 0;
    }
    for (int64_t k = 0; k < a->ndim; k++) {
        if (a->dims[k] != b->dims[k]) {
            return 0;
        }
    }
    return 1;
}

/* Allocate the element-wise result for a broadcast of `a` and `b` with dtype
 * `out_dtype`: rank = max rank, each dim = the larger aligned dim. Compatibility
 * must already have been checked (`zap_array_broadcast_check`). */
void *zap_array_broadcast_new(void *ap, void *bp, int64_t out_dtype) {
    ZapArray *a = (ZapArray *)ap;
    ZapArray *b = (ZapArray *)bp;
    int64_t r = a->ndim > b->ndim ? a->ndim : b->ndim;
    if (r < 1) {
        r = 1;
    }
    ZapArray *res = (ZapArray *)zap_obj(&zap_desc_array);
    int64_t *dims = (int64_t *)zap_buf((size_t)r * sizeof(int64_t));
    int64_t total = 1;
    for (int64_t k = 0; k < r; k++) {
        int64_t da = zap_array_bcast_dim(a, r, k);
        int64_t db = zap_array_bcast_dim(b, r, k);
        /* A size-1 axis stretches to the OTHER dim — which may be 0, so the
         * result is `da==1 ? db : da`, not `max(da, db)` (a `(0,)`/`(1,)` pair
         * broadcasts to an empty result, never a 1-element read of an empty
         * buffer). Compatibility (`da==db || da==1 || db==1`) is already checked. */
        dims[k] = (da == 1) ? db : da;
        total *= dims[k];
    }
    size_t esz = zap_array_elem_size(out_dtype);
    res->dtype = out_dtype;
    res->ndim = r;
    res->dims = dims;
    res->data = zap_buf((size_t)(total > 0 ? total : 0) * esz);
    res->off = 0;
    return res;
}

/* For a result flat index `f` into the broadcast result `res`, compute the
 * window-relative element offsets into `a` and `b` (stretched/missing axes
 * contribute 0, so they re-read the same element). The offsets are relative to
 * each operand's window base — the kernel's data pointers come from
 * `zap_array_data`, which already includes each array's `off`. */
void zap_array_bcast_offsets(void *ap, void *bp, void *resp, int64_t f,
                             int64_t *off_a, int64_t *off_b) {
    ZapArray *a = (ZapArray *)ap;
    ZapArray *b = (ZapArray *)bp;
    ZapArray *res = (ZapArray *)resp;
    int64_t r = res->ndim;
    int64_t oa = 0, ob = 0;
    int64_t rem = f;
    for (int64_t k = r - 1; k >= 0; k--) {
        int64_t idx = rem % res->dims[k];
        rem /= res->dims[k];
        int64_t aax = k - (r - a->ndim);
        if (aax >= 0 && a->dims[aax] != 1) {
            oa += idx * zap_array_axis_stride(a, aax);
        }
        int64_t bax = k - (r - b->ndim);
        if (bax >= 0 && b->dims[bax] != 1) {
            ob += idx * zap_array_axis_stride(b, bax);
        }
    }
    *off_a = oa;
    *off_b = ob;
}

/* The element step of operand `a` along the result's INNERMOST axis (#896): 0
 * when that axis is stretched (a size-1 or missing axis — the same value repeats
 * across the inner row, so the vectorized kernel splats it), else its contiguous
 * row-major stride, which for the last axis of a contiguous operand is 1 (the
 * kernel vector-loads). The broadcast kernel precomputes this once per operand,
 * then walks each inner row with `base + k * step` — no per-element offset call. */
int64_t zap_array_bcast_inner_stride(void *ap, void *resp) {
    ZapArray *a = (ZapArray *)ap;
    ZapArray *res = (ZapArray *)resp;
    int64_t r = res->ndim;
    int64_t aax = (r - 1) - (r - a->ndim); /* a's own last axis, == a->ndim - 1 */
    if (aax >= 0 && a->dims[aax] != 1)
        return zap_array_axis_stride(a, aax);
    return 0;
}

/* The typed get/set/sum for every numeric dtype (#49/#503/#890). Each integer
 * dtype crosses the ABI as an `int64_t` word: `get` sign/zero-extends the stored
 * element (the signedness of `ctype` picks which), `set` truncates (wraps mod
 * 2^width, D-0005), and `sum` accumulates in `int64_t` over the whole N-D
 * element window (#500). Each float dtype crosses as a `double`: `get` widens,
 * `set` narrows, `sum` accumulates in `double`. `bool` is special-cased below. */
/* Raised by `min`/`max` on an empty array (NumPy's "zero-size array to
 * reduction operation" — a catchable ValueError, #507). `sum`/`prod`/`mean`
 * have well-defined empty results (0 / 1 / nan) and never raise. */
static void zap_array_empty_reduce(void) {
    zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                    zap_str_new("reduction of an empty array", 27));
}

/* --- vectorized contiguous reducers (#911, D-0177) -----------------------
 * Each reducer runs an 8-way-unrolled body over the dense buffer: eight
 * independent accumulator lanes so the reduction is not a single latency-bound
 * dependency chain, which both hides FMA/add latency AND lets the compiler pack
 * the lanes into a SIMD vector at -O2. The lanes are horizontally combined,
 * then a scalar loop handles the final `n % 8` tail (so this also serves tiny
 * arrays, where `nb == 0` and only the tail runs).
 *
 * Numerics: integer add/mul is associative modulo 2^width, so integer sum/prod
 * are BIT-IDENTICAL to the old left-fold regardless of lane order. min/max are
 * order-independent for non-NaN data (float NaN handling stays unspecified, as
 * before). Floating-point sum/prod differ from the strict left-to-right fold
 * only by IEEE-754 reassociation — within tolerance, and the accepted cost of
 * vectorizing a bandwidth-bound reduction (#909). The accumulator TYPE is a
 * macro parameter because the public contracts differ: whole-array integer sum
 * widens to int64 and float reductions accumulate in double, while an axis=
 * reduction keeps the element width. Each caller instantiates and names the
 * helper it needs; min/max assume `n >= 1` (callers guard empty first). */
#define ZAP_SUMFN(name, ctype, accT)                                           \
    static accT name(const ctype *d, int64_t n) {                              \
        accT s0 = 0, s1 = 0, s2 = 0, s3 = 0, s4 = 0, s5 = 0, s6 = 0, s7 = 0;   \
        int64_t i = 0, nb = n & ~(int64_t)7;                                   \
        for (; i < nb; i += 8) {                                               \
            s0 += (accT)d[i];                                                  \
            s1 += (accT)d[i + 1];                                              \
            s2 += (accT)d[i + 2];                                              \
            s3 += (accT)d[i + 3];                                              \
            s4 += (accT)d[i + 4];                                              \
            s5 += (accT)d[i + 5];                                              \
            s6 += (accT)d[i + 6];                                              \
            s7 += (accT)d[i + 7];                                              \
        }                                                                      \
        accT s = ((s0 + s1) + (s2 + s3)) + ((s4 + s5) + (s6 + s7));            \
        for (; i < n; i++)                                                     \
            s += (accT)d[i];                                                   \
        return s;                                                              \
    }
#define ZAP_PRODFN(name, ctype, accT)                                          \
    static accT name(const ctype *d, int64_t n) {                              \
        accT p0 = 1, p1 = 1, p2 = 1, p3 = 1, p4 = 1, p5 = 1, p6 = 1, p7 = 1;   \
        int64_t i = 0, nb = n & ~(int64_t)7;                                   \
        for (; i < nb; i += 8) {                                               \
            p0 *= (accT)d[i];                                                  \
            p1 *= (accT)d[i + 1];                                              \
            p2 *= (accT)d[i + 2];                                              \
            p3 *= (accT)d[i + 3];                                              \
            p4 *= (accT)d[i + 4];                                              \
            p5 *= (accT)d[i + 5];                                              \
            p6 *= (accT)d[i + 6];                                              \
            p7 *= (accT)d[i + 7];                                              \
        }                                                                      \
        accT p = ((p0 * p1) * (p2 * p3)) * ((p4 * p5) * (p6 * p7));            \
        for (; i < n; i++)                                                     \
            p *= (accT)d[i];                                                   \
        return p;                                                              \
    }
#define ZAP_MINMAXFN(name, ctype, accT, CMP)                                   \
    static accT name(const ctype *d, int64_t n) {                              \
        accT m0 = (accT)d[0], m1 = m0, m2 = m0, m3 = m0, m4 = m0, m5 = m0,     \
             m6 = m0, m7 = m0;                                                 \
        int64_t i = 0, nb = n & ~(int64_t)7;                                   \
        for (; i < nb; i += 8) {                                               \
            accT v;                                                            \
            v = (accT)d[i];     if (v CMP m0) m0 = v;                          \
            v = (accT)d[i + 1]; if (v CMP m1) m1 = v;                          \
            v = (accT)d[i + 2]; if (v CMP m2) m2 = v;                          \
            v = (accT)d[i + 3]; if (v CMP m3) m3 = v;                          \
            v = (accT)d[i + 4]; if (v CMP m4) m4 = v;                          \
            v = (accT)d[i + 5]; if (v CMP m5) m5 = v;                          \
            v = (accT)d[i + 6]; if (v CMP m6) m6 = v;                          \
            v = (accT)d[i + 7]; if (v CMP m7) m7 = v;                          \
        }                                                                      \
        accT m = m0;                                                           \
        if (m1 CMP m) m = m1;                                                  \
        if (m2 CMP m) m = m2;                                                  \
        if (m3 CMP m) m = m3;                                                  \
        if (m4 CMP m) m = m4;                                                  \
        if (m5 CMP m) m = m5;                                                  \
        if (m6 CMP m) m = m6;                                                  \
        if (m7 CMP m) m = m7;                                                  \
        for (; i < n; i++) {                                                   \
            accT v = (accT)d[i];                                               \
            if (v CMP m) m = v;                                                \
        }                                                                      \
        return m;                                                              \
    }
/* The reducers an axis= path and both whole-array paths share: a width-keeping
 * sum (`csum`), a double sum for mean (`dsum`), and width-keeping prod/min/max.
 * Instantiated once per dtype for EVERY reducible suffix (incl. bool, whose
 * axis= path reduces its 0/1 bytes arithmetically in uint8, exactly as before).
 * The whole-array-only accumulators (int64 sum; double prod/min/max for floats)
 * are emitted inside the access macros so an unused one is never generated. */
#define ZAP_AXIS_REDUCE_HELPERS(suffix, ctype)                                 \
    ZAP_SUMFN(zap_csum_##suffix, ctype, ctype)                                 \
    ZAP_SUMFN(zap_dsum_##suffix, ctype, double)                                \
    ZAP_PRODFN(zap_prodc_##suffix, ctype, ctype)                               \
    ZAP_MINMAXFN(zap_minc_##suffix, ctype, ctype, <)                           \
    ZAP_MINMAXFN(zap_maxc_##suffix, ctype, ctype, >)

/* get/set are stride-aware (`zap_array_phys_nd`) so a write through a strided view
 * aliases the parent; the reducers compact a strided view first
 * (`zap_array_contig`, a no-op when contiguous) so their inner loop stays a
 * dense `data + off` walk (#502). */
#define ZAP_ARRAY_INT_ACCESS(suffix, ctype)                                    \
    int64_t zap_array_get_##suffix(void *ap, int64_t i) {                      \
        ZapArray *a = (ZapArray *)ap;                                          \
        zap_array_bounds(a, i);                                                \
        return (int64_t)((const ctype *)a->data)[zap_array_phys_nd(a, i)];        \
    }                                                                          \
    void zap_array_set_##suffix(void *ap, int64_t i, int64_t v) {             \
        ZapArray *a = (ZapArray *)ap;                                          \
        zap_array_bounds(a, i);                                               \
        ((ctype *)a->data)[zap_array_phys_nd(a, i)] = (ctype)v;                  \
    }                                                                          \
    /* Whole-array integer sum widens to int64 (no per-width wrap), unlike the  \
     * axis= sum which keeps the element width. */                            \
    ZAP_SUMFN(zap_isum_##suffix, ctype, int64_t)                              \
    int64_t zap_array_sum_##suffix(void *ap) {                                \
        ZapArray *a = (ZapArray *)zap_array_contig(ap);                       \
        const ctype *d = (const ctype *)a->data + a->off;                     \
        return zap_isum_##suffix(d, zap_array_count_of(a));                   \
    }                                                                          \
    /* prod/min/max accumulate in `ctype` so each matches NumPy's per-dtype    \
     * result: an integer product wraps modulo 2^width, and min/max compare    \
     * with the operand's own signedness (widening an unsigned value to int64  \
     * would misorder values above INT64_MAX). The result crosses the ABI as   \
     * an int64 word, like get/sum. */                                         \
    int64_t zap_array_prod_##suffix(void *ap) {                               \
        ZapArray *a = (ZapArray *)zap_array_contig(ap);                       \
        const ctype *d = (const ctype *)a->data + a->off;                     \
        return (int64_t)zap_prodc_##suffix(d, zap_array_count_of(a));         \
    }                                                                          \
    int64_t zap_array_min_##suffix(void *ap) {                                \
        ZapArray *a = (ZapArray *)zap_array_contig(ap);                       \
        const ctype *d = (const ctype *)a->data + a->off;                     \
        int64_t n = zap_array_count_of(a);                                    \
        if (n == 0)                                                           \
            zap_array_empty_reduce();                                         \
        return (int64_t)zap_minc_##suffix(d, n);                              \
    }                                                                          \
    int64_t zap_array_max_##suffix(void *ap) {                                \
        ZapArray *a = (ZapArray *)zap_array_contig(ap);                       \
        const ctype *d = (const ctype *)a->data + a->off;                     \
        int64_t n = zap_array_count_of(a);                                    \
        if (n == 0)                                                           \
            zap_array_empty_reduce();                                         \
        return (int64_t)zap_maxc_##suffix(d, n);                              \
    }                                                                          \
    /* mean accumulates in double and returns f64 (empty -> nan, no raise);    \
     * the lowering narrows to f32 for an f32 source. */                       \
    double zap_array_mean_##suffix(void *ap) {                                \
        ZapArray *a = (ZapArray *)zap_array_contig(ap);                       \
        const ctype *d = (const ctype *)a->data + a->off;                     \
        int64_t n = zap_array_count_of(a);                                    \
        return zap_dsum_##suffix(d, n) / (double)n;                           \
    }

#define ZAP_ARRAY_FLOAT_ACCESS(suffix, ctype)                                  \
    double zap_array_get_##suffix(void *ap, int64_t i) {                       \
        ZapArray *a = (ZapArray *)ap;                                          \
        zap_array_bounds(a, i);                                                \
        return (double)((const ctype *)a->data)[zap_array_phys_nd(a, i)];        \
    }                                                                          \
    void zap_array_set_##suffix(void *ap, int64_t i, double v) {              \
        ZapArray *a = (ZapArray *)ap;                                         \
        zap_array_bounds(a, i);                                               \
        ((ctype *)a->data)[zap_array_phys_nd(a, i)] = (ctype)v;                  \
    }                                                                          \
    /* Float reductions accumulate in double (so an f32 sum does not lose      \
     * precision), returning f64; the lowering narrows to f32 for an f32       \
     * source. The axis= sum keeps the element width (see the axis helpers). */ \
    ZAP_PRODFN(zap_dprod_##suffix, ctype, double)                             \
    ZAP_MINMAXFN(zap_dmin_##suffix, ctype, double, <)                         \
    ZAP_MINMAXFN(zap_dmax_##suffix, ctype, double, >)                         \
    double zap_array_sum_##suffix(void *ap) {                                 \
        ZapArray *a = (ZapArray *)zap_array_contig(ap);                       \
        const ctype *d = (const ctype *)a->data + a->off;                     \
        return zap_dsum_##suffix(d, zap_array_count_of(a));                   \
    }                                                                          \
    double zap_array_prod_##suffix(void *ap) {                                \
        ZapArray *a = (ZapArray *)zap_array_contig(ap);                       \
        const ctype *d = (const ctype *)a->data + a->off;                     \
        return zap_dprod_##suffix(d, zap_array_count_of(a));                  \
    }                                                                          \
    double zap_array_min_##suffix(void *ap) {                                 \
        ZapArray *a = (ZapArray *)zap_array_contig(ap);                       \
        const ctype *d = (const ctype *)a->data + a->off;                     \
        int64_t n = zap_array_count_of(a);                                    \
        if (n == 0)                                                           \
            zap_array_empty_reduce();                                         \
        return zap_dmin_##suffix(d, n);                                       \
    }                                                                          \
    double zap_array_max_##suffix(void *ap) {                                 \
        ZapArray *a = (ZapArray *)zap_array_contig(ap);                       \
        const ctype *d = (const ctype *)a->data + a->off;                     \
        int64_t n = zap_array_count_of(a);                                    \
        if (n == 0)                                                           \
            zap_array_empty_reduce();                                         \
        return zap_dmax_##suffix(d, n);                                       \
    }                                                                          \
    double zap_array_mean_##suffix(void *ap) {                                \
        ZapArray *a = (ZapArray *)zap_array_contig(ap);                       \
        const ctype *d = (const ctype *)a->data + a->off;                     \
        int64_t n = zap_array_count_of(a);                                    \
        return zap_dsum_##suffix(d, n) / (double)n;                           \
    }

/* The shared width-keeping reducers, one set per dtype (bool's set drives its
 * axis= path, which reduces 0/1 bytes arithmetically in uint8 — unchanged). */
ZAP_AXIS_REDUCE_HELPERS(f64, double)
ZAP_AXIS_REDUCE_HELPERS(f32, float)
ZAP_AXIS_REDUCE_HELPERS(i64, int64_t)
ZAP_AXIS_REDUCE_HELPERS(i32, int32_t)
ZAP_AXIS_REDUCE_HELPERS(i16, int16_t)
ZAP_AXIS_REDUCE_HELPERS(i8, int8_t)
ZAP_AXIS_REDUCE_HELPERS(u8, uint8_t)
ZAP_AXIS_REDUCE_HELPERS(u16, uint16_t)
ZAP_AXIS_REDUCE_HELPERS(u32, uint32_t)
ZAP_AXIS_REDUCE_HELPERS(u64, uint64_t)
ZAP_AXIS_REDUCE_HELPERS(bool, uint8_t)

ZAP_ARRAY_FLOAT_ACCESS(f64, double)
ZAP_ARRAY_FLOAT_ACCESS(f32, float)
ZAP_ARRAY_INT_ACCESS(i64, int64_t)
ZAP_ARRAY_INT_ACCESS(i32, int32_t)
ZAP_ARRAY_INT_ACCESS(i16, int16_t)
ZAP_ARRAY_INT_ACCESS(i8, int8_t)
ZAP_ARRAY_INT_ACCESS(u8, uint8_t)
ZAP_ARRAY_INT_ACCESS(u16, uint16_t)
ZAP_ARRAY_INT_ACCESS(u32, uint32_t)
ZAP_ARRAY_INT_ACCESS(u64, uint64_t)

/* `bool` is a 0/1 byte: `set` normalizes any nonzero to 1, `get`/`sum` read it
 * back as 0/1 (distinct from `uint8`, which stores the raw byte). */
int64_t zap_array_get_bool(void *ap, int64_t i) {
    ZapArray *a = (ZapArray *)ap;
    zap_array_bounds(a, i);
    return ((const uint8_t *)a->data)[zap_array_phys_nd(a, i)] ? 1 : 0;
}
void zap_array_set_bool(void *ap, int64_t i, int64_t v) {
    ZapArray *a = (ZapArray *)ap;
    zap_array_bounds(a, i);
    ((uint8_t *)a->data)[zap_array_phys_nd(a, i)] = v ? 1 : 0;
}
int64_t zap_array_sum_bool(void *ap) {
    ZapArray *a = (ZapArray *)zap_array_contig(ap);
    const uint8_t *d = (const uint8_t *)a->data + a->off;
    int64_t n = zap_array_count_of(a);
    int64_t s = 0;
    for (int64_t i = 0; i < n; i++) {
        s += d[i] ? 1 : 0;
    }
    return s;
}

/* Forward declarations: the generic element load/store are defined further down
 * (with the matmul kernels), but the complex-array helpers below read a real
 * operand through `mm_load_f` and store an f64 magnitude through `arr_store_f`. */
static double mm_load_f(const ZapArray *a, int64_t i);
static void arr_store_f(ZapArray *a, int64_t i, double v);

/* --- complex128 arrays (#938) --------------------------------------------
 * A complex element is 16 bytes: two contiguous f64 lanes (re, im). Unlike the
 * scalar dtypes, a complex element is not a single SIMD lane, so the lowering
 * routes EVERY complex-array operation here rather than through the inline
 * element-wise kernel. get/set are stride-aware (the physical element index from
 * `zap_array_phys_nd` selects a 2-double slot); `a[i]` materialises a heap
 * `ZapComplex`. */
void *zap_array_get_complex(void *ap, int64_t i) {
    ZapArray *a = (ZapArray *)ap;
    zap_array_bounds(a, i);
    int64_t p = zap_array_phys_nd(a, i);
    const double *d = (const double *)a->data;
    return zap_complex_new(d[2 * p], d[2 * p + 1]);
}
void zap_array_set_complex(void *ap, int64_t i, void *zp) {
    ZapArray *a = (ZapArray *)ap;
    zap_array_bounds(a, i);
    int64_t p = zap_array_phys_nd(a, i);
    const ZapComplex *z = (const ZapComplex *)zp;
    double *d = (double *)a->data;
    d[2 * p] = z->re;
    d[2 * p + 1] = z->im;
}
/* Read element `i` (flat; caller has contiguated) of ANY numeric array as a
 * complex pair: a real dtype yields (value, 0); a complex dtype reads both
 * lanes. Lets element-wise ops mix a real and a complex operand. */
static void zap_cx_load(const ZapArray *a, int64_t i, double *re, double *im) {
    if (a->dtype == DTYPE_COMPLEX) {
        const double *d = (const double *)a->data + 2 * a->off;
        *re = d[2 * i];
        *im = d[2 * i + 1];
    } else {
        *re = mm_load_f(a, i);
        *im = 0.0;
    }
}
/* Store into a freshly allocated (contiguous, off == 0) complex result. */
static void zap_cx_store(ZapArray *res, int64_t i, double re, double im) {
    double *d = (double *)res->data;
    d[2 * i] = re;
    d[2 * i + 1] = im;
}
static void zap_cx_op(int64_t op, double ar, double ai, double br, double bi,
                      double *rr, double *ri) {
    switch (op) {
    case 0: /* add */
        *rr = ar + br;
        *ri = ai + bi;
        break;
    case 1: /* sub */
        *rr = ar - br;
        *ri = ai - bi;
        break;
    case 2: /* mul */
        *rr = ar * br - ai * bi;
        *ri = ar * bi + ai * br;
        break;
    default: { /* div */
        double den = br * br + bi * bi;
        *rr = (ar * br + ai * bi) / den;
        *ri = (ai * br - ar * bi) / den;
    }
    }
}
static ZapArray *zap_cx_alloc_like(const ZapArray *a, int64_t dtype) {
    int64_t n = zap_array_count_of(a);
    ZapArray *res = (ZapArray *)zap_array_new_nd(dtype, a->ndim, n);
    for (int64_t k = 0; k < a->ndim; k++)
        zap_array_set_dim(res, k, a->dims[k]);
    return res;
}
static int zap_cx_same_shape(const ZapArray *a, const ZapArray *b) {
    if (a->ndim != b->ndim)
        return 0;
    for (int64_t k = 0; k < a->ndim; k++)
        if (a->dims[k] != b->dims[k])
            return 0;
    return 1;
}
/* array ⊗ array -> complex array; either operand may be a real dtype (promotes
 * to complex) or complex. First cut: equal shapes only — the lowering's
 * `zap_array_broadcast_check` has rejected rank/axis incompatibility, and this
 * refuses an unequal (dim-stretch) shape rather than miscompute (complex
 * broadcasting is a follow-up). op: 0 add, 1 sub, 2 mul, 3 div. */
void *zap_array_cbinop(void *ap, void *bp, int64_t op) {
    ZapArray *a = (ZapArray *)zap_array_contig(ap);
    ZapArray *b = (ZapArray *)zap_array_contig(bp);
    if (!zap_cx_same_shape(a, b))
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_str_new("complex array element-wise op requires equal "
                                    "shapes (broadcasting is not supported yet)",
                                    75));
    int64_t n = zap_array_count_of(a);
    ZapArray *res = zap_cx_alloc_like(a, DTYPE_COMPLEX);
    for (int64_t i = 0; i < n; i++) {
        double ar, ai, br, bi, rr, ri;
        zap_cx_load(a, i, &ar, &ai);
        zap_cx_load(b, i, &br, &bi);
        zap_cx_op(op, ar, ai, br, bi, &rr, &ri);
        zap_cx_store(res, i, rr, ri);
    }
    return res;
}
/* array ⊗ complex-scalar -> complex array. `scalar_lhs` computes `scalar op
 * a[i]` (the non-commutative - and /); else `a[i] op scalar`. A real scalar is
 * passed as a `ZapComplex` with a zero imaginary part by the lowering. */
void *zap_array_cbinop_cs(void *ap, void *zp, int64_t op, int64_t scalar_lhs) {
    ZapArray *a = (ZapArray *)zap_array_contig(ap);
    const ZapComplex *z = (const ZapComplex *)zp;
    int64_t n = zap_array_count_of(a);
    ZapArray *res = zap_cx_alloc_like(a, DTYPE_COMPLEX);
    for (int64_t i = 0; i < n; i++) {
        double ar, ai, rr, ri;
        zap_cx_load(a, i, &ar, &ai);
        if (scalar_lhs)
            zap_cx_op(op, z->re, z->im, ar, ai, &rr, &ri);
        else
            zap_cx_op(op, ar, ai, z->re, z->im, &rr, &ri);
        zap_cx_store(res, i, rr, ri);
    }
    return res;
}
/* conj(a) -> complex array (negates the imaginary lane; a real input lifts to a
 * complex array with a zero imaginary part). */
void *zap_array_conj(void *ap) {
    ZapArray *a = (ZapArray *)zap_array_contig(ap);
    int64_t n = zap_array_count_of(a);
    ZapArray *res = zap_cx_alloc_like(a, DTYPE_COMPLEX);
    for (int64_t i = 0; i < n; i++) {
        double re, im;
        zap_cx_load(a, i, &re, &im);
        zap_cx_store(res, i, re, -im);
    }
    return res;
}
/* abs(a) -> f64 array of magnitudes sqrt(re^2 + im^2). */
void *zap_array_cabs(void *ap) {
    ZapArray *a = (ZapArray *)zap_array_contig(ap);
    int64_t n = zap_array_count_of(a);
    ZapArray *res = zap_cx_alloc_like(a, DTYPE_F64);
    for (int64_t i = 0; i < n; i++) {
        double re, im;
        zap_cx_load(a, i, &re, &im);
        arr_store_f(res, i, sqrt(re * re + im * im));
    }
    return res;
}
/* real(a) / imag(a) -> a fresh f64 array of the same shape (#2153). A COPY, not
 * a writable view (decisions/lang/2153-complex-parts.md): the f64 lane of each
 * complex element is extracted into a new contiguous buffer. A real-dtype input
 * yields its own values for `real` and zeros for `imag` (zap_cx_load gives
 * im == 0), though the lowering routes a real-dtype array elsewhere. Signed
 * zero / inf / nan lanes are copied verbatim. `want_imag` selects the lane. */
static void *zap_array_part(void *ap, int want_imag) {
    ZapArray *a = (ZapArray *)zap_array_contig(ap);
    int64_t n = zap_array_count_of(a);
    ZapArray *res = zap_cx_alloc_like(a, DTYPE_F64);
    for (int64_t i = 0; i < n; i++) {
        double re, im;
        zap_cx_load(a, i, &re, &im);
        arr_store_f(res, i, want_imag ? im : re);
    }
    return res;
}
void *zap_array_real(void *ap) { return zap_array_part(ap, 0); }
void *zap_array_imag(void *ap) { return zap_array_part(ap, 1); }
/* zeros_like(a) -> a fresh array of the SAME dtype and shape, all elements 0
 * (#2153): the real-dtype `.imag` result. zap_array_new_nd's buffer is a GC
 * atomic allocation; zero it explicitly so the result is +0.0 / 0 regardless of
 * collector. */
void *zap_array_zeros_like(void *ap) {
    /* Only the shape/dtype are needed, so a strided input is not contiguated. */
    ZapArray *a = (ZapArray *)ap;
    int64_t n = zap_array_count_of(a);
    ZapArray *res = zap_cx_alloc_like(a, a->dtype);
    size_t bytes = (size_t)n * zap_array_elem_size(a->dtype);
    if (bytes) memset(res->data, 0, bytes);
    return res;
}
/* angle(a, deg) -> f64 array of per-element phase atan2(im, re) (#2153), in
 * radians (deg == 0) or degrees (deg != 0). A real-dtype element has im == 0,
 * so the angle is 0 for x >= 0 and pi for x < 0, as np.angle gives. */
void *zap_array_angle(void *ap, int64_t deg) {
    ZapArray *a = (ZapArray *)zap_array_contig(ap);
    int64_t n = zap_array_count_of(a);
    ZapArray *res = zap_cx_alloc_like(a, DTYPE_F64);
    double scale = deg ? (180.0 / 3.14159265358979323846) : 1.0;
    for (int64_t i = 0; i < n; i++) {
        double re, im;
        zap_cx_load(a, i, &re, &im);
        arr_store_f(res, i, atan2(im, re) * scale);
    }
    return res;
}
/* -a (unary negation) -> complex array (negate both lanes; a real input lifts to
 * complex with a zero imaginary part). */
void *zap_array_cneg(void *ap) {
    ZapArray *a = (ZapArray *)zap_array_contig(ap);
    int64_t n = zap_array_count_of(a);
    ZapArray *res = zap_cx_alloc_like(a, DTYPE_COMPLEX);
    for (int64_t i = 0; i < n; i++) {
        double re, im;
        zap_cx_load(a, i, &re, &im);
        zap_cx_store(res, i, -re, -im);
    }
    return res;
}
/* Whole-array complex sum -> a complex scalar. */
void *zap_array_sum_complex(void *ap) {
    ZapArray *a = (ZapArray *)zap_array_contig(ap);
    int64_t n = zap_array_count_of(a);
    double sr = 0.0, si = 0.0;
    for (int64_t i = 0; i < n; i++) {
        double re, im;
        zap_cx_load(a, i, &re, &im);
        sr += re;
        si += im;
    }
    return zap_complex_new(sr, si);
}
/* Whole-array complex product -> a complex scalar (#938): the running product of
 * every element, started at 1 + 0i (the empty product, matching NumPy's
 * prod([]) == 1). Complex multiply with the usual (ar*br - ai*bi, ar*bi + ai*br). */
void *zap_array_prod_complex(void *ap) {
    ZapArray *a = (ZapArray *)zap_array_contig(ap);
    int64_t n = zap_array_count_of(a);
    double pr = 1.0, pi = 0.0;
    for (int64_t i = 0; i < n; i++) {
        double re, im, nr, ni;
        zap_cx_load(a, i, &re, &im);
        nr = pr * re - pi * im;
        ni = pr * im + pi * re;
        pr = nr;
        pi = ni;
    }
    return zap_complex_new(pr, pi);
}
/* Whole-array complex mean -> a complex scalar (#938): the element sum divided by
 * the count, per lane. An empty array divides 0 by 0, yielding nan lanes, matching
 * NumPy's mean([]) == nan (no raise). */
void *zap_array_mean_complex(void *ap) {
    ZapArray *a = (ZapArray *)zap_array_contig(ap);
    int64_t n = zap_array_count_of(a);
    double sr = 0.0, si = 0.0;
    for (int64_t i = 0; i < n; i++) {
        double re, im;
        zap_cx_load(a, i, &re, &im);
        sr += re;
        si += im;
    }
    double dn = (double)n;
    return zap_complex_new(sr / dn, si / dn);
}
/* array == array -> array[bool] (#938): element-wise complex equality, true when
 * both lanes match exactly (NumPy complex `==` compares real and imag with no
 * tolerance; a nan lane compares unequal, as IEEE `==` gives). `ne` inverts the
 * result for `!=`. Equal shapes only — the lowering's broadcast check has rejected
 * rank/axis incompatibility, and this refuses an unequal (dim-stretch) shape rather
 * than miscompute, exactly as the complex element-wise arithmetic kernels do. */
void *zap_array_ceq(void *ap, void *bp, int64_t ne) {
    ZapArray *a = (ZapArray *)zap_array_contig(ap);
    ZapArray *b = (ZapArray *)zap_array_contig(bp);
    if (!zap_cx_same_shape(a, b)) {
        const char *msg = "complex array `==` / `!=` requires equal shapes "
                          "(broadcasting is not supported yet)";
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(msg, (int64_t)strlen(msg)));
    }
    int64_t n = zap_array_count_of(a);
    ZapArray *res = zap_cx_alloc_like(a, DTYPE_BOOL);
    uint8_t *out = (uint8_t *)res->data;
    for (int64_t i = 0; i < n; i++) {
        double ar, ai, br, bi;
        zap_cx_load(a, i, &ar, &ai);
        zap_cx_load(b, i, &br, &bi);
        int eq = (ar == br && ai == bi);
        out[i] = (uint8_t)(ne ? !eq : eq);
    }
    return res;
}
/* array == complex-scalar -> array[bool] (#938). A real scalar is boxed to a
 * ZapComplex with a zero imaginary part by the lowering, so one helper covers
 * both; `==` is commutative, so operand order does not matter. */
void *zap_array_ceq_scalar(void *ap, void *zp, int64_t ne) {
    ZapArray *a = (ZapArray *)zap_array_contig(ap);
    const ZapComplex *z = (const ZapComplex *)zp;
    int64_t n = zap_array_count_of(a);
    ZapArray *res = zap_cx_alloc_like(a, DTYPE_BOOL);
    uint8_t *out = (uint8_t *)res->data;
    for (int64_t i = 0; i < n; i++) {
        double ar, ai;
        zap_cx_load(a, i, &ar, &ai);
        int eq = (ar == z->re && ai == z->im);
        out[i] = (uint8_t)(ne ? !eq : eq);
    }
    return res;
}
#include "runtime/fft.inc.c"

/* bool reductions (#507): min/max/prod stay 0/1 (prod = logical "all"); mean is
 * the fraction of True, a float. Elements are normalized 0/1 bytes. */
int64_t zap_array_prod_bool(void *ap) {
    ZapArray *a = (ZapArray *)zap_array_contig(ap);
    const uint8_t *d = (const uint8_t *)a->data + a->off;
    int64_t n = zap_array_count_of(a);
    for (int64_t i = 0; i < n; i++)
        if (!d[i])
            return 0;
    return 1;
}
int64_t zap_array_min_bool(void *ap) {
    ZapArray *a = (ZapArray *)zap_array_contig(ap);
    const uint8_t *d = (const uint8_t *)a->data + a->off;
    int64_t n = zap_array_count_of(a);
    if (n == 0)
        zap_array_empty_reduce();
    for (int64_t i = 0; i < n; i++)
        if (!d[i])
            return 0;
    return 1;
}
int64_t zap_array_max_bool(void *ap) {
    ZapArray *a = (ZapArray *)zap_array_contig(ap);
    const uint8_t *d = (const uint8_t *)a->data + a->off;
    int64_t n = zap_array_count_of(a);
    if (n == 0)
        zap_array_empty_reduce();
    for (int64_t i = 0; i < n; i++)
        if (d[i])
            return 1;
    return 0;
}
double zap_array_mean_bool(void *ap) {
    ZapArray *a = (ZapArray *)zap_array_contig(ap);
    const uint8_t *d = (const uint8_t *)a->data + a->off;
    int64_t n = zap_array_count_of(a);
    int64_t s = 0;
    for (int64_t i = 0; i < n; i++)
        s += d[i] ? 1 : 0;
    return (double)s / (double)n;
}

/* --- axis reductions (#507, D-0170) --------------------------------------
 * `m.sum(axis=k)` and friends reduce one axis of an N-D array, producing a
 * rank-(ndim-1) result (the lowering handles a rank-1 source as a full, scalar
 * reduction, so these run only for ndim >= 2). The contiguous row-major buffer
 * factors around the reduced axis into `outer * axislen * inner`: element
 * (o, k, j) lives at flat index `(o*axislen + k)*inner + j`, and the result
 * element (o, j) at `o*inner + j`. `op` is 0=sum, 1=min, 2=max, 3=prod; mean
 * has its own entry point because its result is always a float. sum/min/max/
 * prod keep the input dtype and accumulate in its own `ctype` (so an integer
 * product wraps per width and unsigned min/max order correctly).
 *
 * Vectorization (#911, D-0177) picks the kernel from the layout, and either way
 * every output cell keeps the SAME per-element accumulation order as the scalar
 * reference, so results are BIT-IDENTICAL for every dtype:
 *  - inner == 1 (reducing the LAST axis): each output cell reduces a contiguous
 *    run, so the unrolled contiguous reducers apply directly.
 *  - inner  > 1: interchange the k (reduced) and j (contiguous) loops, so the
 *    innermost work is a contiguous element-wise accumulate over `inner` lanes
 *    into the output row — which the compiler vectorizes. `in`/`out` are
 *    distinct allocations (a compacted source vs a fresh result), so they are
 *    marked `restrict` to let the compiler assume no aliasing. */
#define ZAP_REDUCE_AXIS(suffix, ctype)                                         \
    static void zap_reduce_axis_##suffix(const ctype *restrict in,             \
                                         ctype *restrict out, int64_t outer,    \
                                         int64_t axislen, int64_t inner,        \
                                         int64_t op) {                          \
        if (inner == 1) {                                                      \
            for (int64_t o = 0; o < outer; o++) {                              \
                const ctype *col = in + o * axislen;                           \
                if (op == 3)                                                   \
                    out[o] = zap_prodc_##suffix(col, axislen);                 \
                else if (op == 0)                                              \
                    out[o] = zap_csum_##suffix(col, axislen);                  \
                else if (op == 1)                                             \
                    out[o] = zap_minc_##suffix(col, axislen);                  \
                else                                                           \
                    out[o] = zap_maxc_##suffix(col, axislen);                  \
            }                                                                  \
            return;                                                            \
        }                                                                      \
        for (int64_t o = 0; o < outer; o++) {                                  \
            ctype *orow = out + o * inner;                                     \
            const ctype *base = in + (o * axislen) * inner;                    \
            if (op == 0) { /* sum */                                           \
                for (int64_t j = 0; j < inner; j++)                            \
                    orow[j] = (ctype)0;                                        \
                for (int64_t k = 0; k < axislen; k++) {                        \
                    const ctype *kr = base + k * inner;                        \
                    for (int64_t j = 0; j < inner; j++)                        \
                        orow[j] += kr[j];                                      \
                }                                                              \
            } else if (op == 3) { /* prod */                                   \
                for (int64_t j = 0; j < inner; j++)                            \
                    orow[j] = (ctype)1;                                        \
                for (int64_t k = 0; k < axislen; k++) {                        \
                    const ctype *kr = base + k * inner;                        \
                    for (int64_t j = 0; j < inner; j++)                        \
                        orow[j] *= kr[j];                                      \
                }                                                              \
            } else if (op == 1) { /* min; axislen >= 1 (guarded) */            \
                for (int64_t j = 0; j < inner; j++)                            \
                    orow[j] = base[j];                                         \
                for (int64_t k = 1; k < axislen; k++) {                        \
                    const ctype *kr = base + k * inner;                        \
                    for (int64_t j = 0; j < inner; j++)                        \
                        if (kr[j] < orow[j])                                   \
                            orow[j] = kr[j];                                   \
                }                                                              \
            } else { /* max; axislen >= 1 (guarded) */                         \
                for (int64_t j = 0; j < inner; j++)                            \
                    orow[j] = base[j];                                         \
                for (int64_t k = 1; k < axislen; k++) {                        \
                    const ctype *kr = base + k * inner;                        \
                    for (int64_t j = 0; j < inner; j++)                        \
                        if (kr[j] > orow[j])                                   \
                            orow[j] = kr[j];                                   \
                }                                                              \
            }                                                                  \
        }                                                                      \
    }                                                                          \
    static void zap_mean_axis_##suffix(const ctype *restrict in,               \
                                       double *restrict out, int64_t outer,     \
                                       int64_t axislen, int64_t inner) {        \
        if (inner == 1) {                                                      \
            for (int64_t o = 0; o < outer; o++)                                \
                out[o] =                                                        \
                    zap_dsum_##suffix(in + o * axislen, axislen) /             \
                    (double)axislen;                                           \
            return;                                                            \
        }                                                                      \
        for (int64_t o = 0; o < outer; o++) {                                  \
            double *orow = out + o * inner;                                    \
            const ctype *base = in + (o * axislen) * inner;                    \
            for (int64_t j = 0; j < inner; j++)                                \
                orow[j] = 0.0;                                                 \
            for (int64_t k = 0; k < axislen; k++) {                            \
                const ctype *kr = base + k * inner;                            \
                for (int64_t j = 0; j < inner; j++)                            \
                    orow[j] += (double)kr[j];                                  \
            }                                                                  \
            for (int64_t j = 0; j < inner; j++)                                \
                orow[j] /= (double)axislen;                                    \
        }                                                                      \
    }

ZAP_REDUCE_AXIS(f64, double)
ZAP_REDUCE_AXIS(f32, float)
ZAP_REDUCE_AXIS(i64, int64_t)
ZAP_REDUCE_AXIS(i32, int32_t)
ZAP_REDUCE_AXIS(i16, int16_t)
ZAP_REDUCE_AXIS(i8, int8_t)
ZAP_REDUCE_AXIS(u8, uint8_t)
ZAP_REDUCE_AXIS(u16, uint16_t)
ZAP_REDUCE_AXIS(u32, uint32_t)
ZAP_REDUCE_AXIS(u64, uint64_t)
ZAP_REDUCE_AXIS(bool, uint8_t)

/* Normalize a (possibly negative) axis and raise a catchable ValueError if it
 * is out of range for `ndim` (#507). Returns the non-negative axis. */
static int64_t zap_array_axis_norm(int64_t axis, int64_t ndim) {
    if (axis < 0)
        axis += ndim;
    if (axis < 0 || axis >= ndim) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_str_new("array axis out of range", 24));
    }
    return axis;
}

/* Allocate the rank-(ndim-1) result of reducing `a` along `axis`, with dims
 * copied from `a` minus the reduced axis. `*outer`/`*axislen`/`*inner` receive
 * the factorization. The result dtype is `out_dtype`. */
static ZapArray *zap_array_reduce_alloc(ZapArray *a, int64_t axis,
                                        int64_t out_dtype, int64_t *outer,
                                        int64_t *axislen, int64_t *inner) {
    int64_t nd = a->ndim;
    int64_t ox = 1, ax = a->dims[axis], in = 1;
    for (int64_t k = 0; k < axis; k++)
        ox *= a->dims[k];
    for (int64_t k = axis + 1; k < nd; k++)
        in *= a->dims[k];
    *outer = ox;
    *axislen = ax;
    *inner = in;
    ZapArray *res = (ZapArray *)zap_array_new_nd(out_dtype, nd - 1, ox * in);
    int64_t ri = 0;
    for (int64_t k = 0; k < nd; k++)
        if (k != axis)
            zap_array_set_dim(res, ri++, a->dims[k]);
    return res;
}

/* Validate a (possibly negative) `axis` against an array's rank, raising a
 * catchable ValueError if out of range (#507). Used by the rank-1 full-reduction
 * path, where the reduction result is a scalar but an out-of-range axis must
 * still fault like the N-D `axis=` forms. */
void zap_array_axis_check(void *ap, int64_t axis) {
    (void)zap_array_axis_norm(axis, ((ZapArray *)ap)->ndim);
}

#include "runtime/array.inc.c"
#include "runtime/str.inc.c"
/* ===========================================================================
 * Coroutines + channels on an M:N work-stealing scheduler
 * (ticket #47, D-0008/D-0013/D-0031/D-0033/D-0034, design/0005-concurrency.md).
 *
 * This replaces the 1:1 pthread-backed coroutine runtime shipped in #25/#46
 * with a user-space scheduler. Language-visible semantics are UNCHANGED; this
 * is purely a runtime swap, and every `zap_*` entry point below keeps the exact
 * signature #25 compiled against, so lowering/codegen are untouched (the one
 * additive codegen change is the spawn trampoline's landing pad, which only
 * affects the uncaught-in-coroutine path).
 *
 * The Go M:P:G structure:
 *   - G  a coroutine: a fixed-size green-thread stack + a saved register
 *        context, allocated on the GC heap.
 *   - M  an OS worker thread, GC-registered, that runs Gs.
 *   - P  a processor context owned by one M, holding a local run queue; idle
 *        Ms steal from other Ps and from a global run queue (load balance with
 *        no central lock on the hot path).
 *
 * Each coroutine stack is a fixed virtual-memory mapping with a protected
 * low guard page. Boehm scans the usable pages of live stacks as roots;
 * Immix visits the saved shadow chain and never scans the machine stack.
 * The g_all[] registry keeps every live coroutine and its saved registers
 * reachable. On POSIX the Boehm SP corrector skips a native-stack scan when
 * the captured SP is on a coroutine stack.
 *
 * Context switch (design/0005 "Interaction with exception unwinding"):
 * ucontext `swapcontext` saves/restores callee-saved regs + SP + IP. ARCH
 * NOTE: ucontext is available and correct on glibc Linux for both x86_64 and
 * aarch64 (both exercised in CI, ticket #204: the `full` and `arm64` jobs). The spawn trampoline is each G's base frame; an
 * uncaught exception is caught there by a landing pad (codegen), so unwinding
 * never crosses into the makecontext bootstrap. A G suspended mid-unwind
 * resumes its unwind correctly because CFI is driven per frame on its own
 * stack.
 *
 * Blocking (design/0005 "Runtime entry points"): channels park the G and free
 * the M on a scheduler-keyed wait queue rather than blocking the OS thread on a
 * condvar. A non-coroutine caller (the main thread) instead blocks on a
 * per-waiter condvar, which parks that OS thread without consuming a worker M.
 *
 * The netpoller (ticket #80) now parks a G blocked on a non-ready fd and frees
 * its M, re-queuing the G on readiness (see the "Netpoller" section below); it
 * reuses the `copark`/`coready` primitive here.
 *
 * Growable and segmented stacks remain deferred. Fixed stacks fail before
 * writing beyond their usable pages.
 * =========================================================================== */

/* ===========================================================================
 * A1 coroutine context-switch seam (ticket #195, platform epic #158 / Area A1;
 * see design/0017-windows-coroutine-context-switch.md).
 *
 * The scheduler never calls ucontext directly: it goes through this thin seam
 * so the one load-bearing POSIX dependency (stack switching) has a single, per-
 * platform implementation.
 *
 *   zap_ctx_t                  an opaque saved execution context, stored inside
 *                              the G (and the M's scheduler context). Scanned as
 *                              heap under Boehm, exactly as the raw ucontext_t
 *                              was, so the GC invariant is unchanged.
 *   zap_ctx_make(c, stk, n, e) initialise *c to start executing e() on the n-byte
 *                              stack buffer `stk` the first time it is swapped to
 *                              (e must never return). Was getcontext+makecontext.
 *   zap_ctx_swap(from, to)     save the current context into *from and resume
 *                              *to. Was swapcontext.
 *
 * POSIX (Linux/macOS, x86_64 & aarch64): implemented as the existing ucontext
 * calls behind the seam — a ZERO-behaviour-change refactor (the seam is the
 * deliverable that unblocks Windows; swapping POSIX to asm for the per-switch
 * sigprocmask win is an optional follow-up, I#195 step 5).
 *
 * Windows (x86_64): IMPLEMENTED (I#195 / A1) as a separate asm translation unit
 * `zap_ctx_win_x64.c` (linked by build_executable's Windows arm). A `zap_ctx_t`
 * is a single saved stack pointer; zap_ctx_swap/zap_ctx_make are the hand-written
 * asm context switch from design/0017-windows-coroutine-context-switch.md — they
 * save the Windows nonvolatile GPRs (incl. RDI/RSI) + XMM6-15 and swap the TIB
 * StackBase/StackLimit/DeallocationStack on every switch. The Windows platform
 * gate at the top of this file still halts the compile before here (A3/A2/A4 are
 * unported), so the declarations below are the forward decls the scheduler calls;
 * the implementation lives in zap_ctx_win_x64.c and is exercised today, ahead of
 * a full Windows runtime, by the standalone harness zap_ctx_win_x64_test.c. */
#if defined(ZAP_PLATFORM_POSIX)
typedef ucontext_t zap_ctx_t;
static void zap_ctx_make(zap_ctx_t *c, void *stack, size_t stack_size,
                         void (*entry)(void)) {
    getcontext(c);
    c->uc_stack.ss_sp = stack;
    c->uc_stack.ss_size = stack_size;
    c->uc_link = NULL; /* bootstrap never returns */
    makecontext(c, entry, 0);
}
static inline void zap_ctx_swap(zap_ctx_t *from, zap_ctx_t *to) {
    swapcontext(from, to);
}
#else /* ZAP_PLATFORM_WINDOWS — A1 (I#195) drop-in point */
typedef struct zap_ctx_t {
    void *sp; /* single saved stack pointer; the register save-area lives on the
               * coroutine's own (runtime-owned, Boehm-scanned) green stack */
} zap_ctx_t;
void zap_ctx_make(zap_ctx_t *c, void *stack, size_t stack_size,
                  void (*entry)(void));
void zap_ctx_swap(zap_ctx_t *from, zap_ctx_t *to);
#endif

/* Fixed green-thread stack size (design/0005: 64-256 KiB fixed, no growth in
 * v1). Overridable via ZAP_STACK_SIZE (KiB) for experimentation. */
#define ZAP_STACK_DEFAULT (128 * 1024)
#define ZAP_STACK_REDZONE 8192 /* headroom for the fatal check and runtime calls */

typedef enum { G_RUNNABLE, G_RUNNING, G_PARKED, G_DEAD } GState;

typedef struct G {
    zap_ctx_t ctx;     /* saved callee-saved regs + SP + IP (scanned as heap);
                        * via the A1 seam (ucontext on POSIX, asm on Windows)  */
    void *stack;       /* low end of the usable, fixed coroutine stack */
    uintptr_t stack_guard; /* low end of its protected mapping */
    size_t stack_size;
    void *fn;          /* trampoline `void *(*)(void *)` from zap_spawn        */
    void *arg;         /* closure passed to the trampoline                     */
    GState state;
    struct G *link;    /* run-queue / free-list link (a G is in one at a time) */
    pthread_mutex_t *parkmu; /* chan mutex the scheduler unlocks after parking */
    int64_t all_idx;   /* index in g_all[] for O(1) removal on death           */
    struct Scope *scope; /* owning `scope:` (ticket #50), or NULL (root/detached)*/
    /* Innermost lexically-active cancellation scope (#1398). `scope` is the
     * SPAWN-ownership scope — fixed for this coroutine's lifetime and used by the
     * deadline report / sever to decide tree membership. `cancel_scope` is the
     * scope whose BODY this coroutine is currently executing: it starts equal to
     * `scope` at spawn and is re-pointed to each nested lexical `scope:` the
     * coroutine enters (`zap_scope_enter`), restored to the enclosing scope at the
     * matching exit. Cancellation points (`zap_time_timer_wait`, `chan_block`,
     * `g_is_cancelled`) select against THIS, so a nested scope's own deadline can
     * wake a wait in its body (and an enclosing deadline still reaches it, since
     * `cancel_scope`'s parent chain runs up through every ancestor). Spawn
     * ownership is unchanged: `zap_spawn_scoped` binds a child to the explicit
     * handle, never to `cancel_scope`. A GC-managed pointer -> listed in
     * `zap_off_gobj`. */
    struct Scope *cancel_scope;
    int in_live;       /* 1 iff this G is counted in g_live (root-scope join)   */
    void *shadow_head; /* precise GC (#48): saved shadow-stack head when this G
                        * is not running on an M. A running G's live head is in
                        * the per-thread zap_shadow_head, flushed here at a
                        * safepoint; the collector walks this per parked G. */
    /* Preemption (ticket #172). `no_preempt` > 0 marks a window where this
     * coroutine must not be async-preempted (inside a runtime critical section
     * that holds a lock / the allocator): the Boehm signal handler only switches
     * when it is 0. It lives in the G (not a thread-local) so it follows the
     * coroutine across M migrations. `preempt_requeue` asks the scheduler to
     * requeue a preempted G on the GLOBAL queue (behind its peers) for fairness
     * rather than back onto the local P's head. */
    int no_preempt;
    int preempt_requeue;
    struct M *locked_m; /* LockOSThread (#172): dedicated M this coroutine is
                         * pinned to, or NULL. While set, the coroutine runs only
                         * on `locked_m` and is excluded from fairness preemption. */
    /* The M that most recently resumed this coroutine (I#869). `switch_to_g` stores
     * it just before swapping the coroutine in, and it is rewritten on every
     * resume, so while the coroutine is running it is the M it is running ON.
     * `g_bootstrap` reads it after the coroutine body returns to find the right
     * scheduler context to swap back into. It exists because the obvious
     * alternative — re-reading the `cur_m` thread-local after the body — is
     * miscompiled when the body parked and migrated: see the contract on `cur_m`.
     * A plain (non-GC) pointer: Ms are runtime-infrastructure memory, not heap. */
    struct M *run_m;
    int lock_depth;     /* LockOSThread nesting count (lock/unlock balance)      */
    /* Diagnostics (I#475 / D-0058). Both are static C-strings (codegen globals or
     * runtime literals), never GC-managed, so they need no tracing and stay valid
     * for the process lifetime. `name` is the spawn target; `park_reason` is what
     * this G last parked on (set at each park site), reported while it is PARKED. */
    const char *name;
    const char *park_reason;
    /* Severed orphan (#825). Set to 1 when a `scope(timeout=...)` deadline
     * detached this still-live coroutine from its scope (it did not drain within
     * the grace window) — it is reparented to nobody (Go `spawn detached`
     * accounting: scope cleared, `in_live` stays 0) and leaked until it finishes
     * on its own. The runtime never force-unwinds or frees a severed coroutine
     * (unsafe mid-FFI / mid-lock — the reason Java deprecated Thread.stop), so a
     * severed orphan's later uncaught exception is DROPPED rather than aborting
     * the process (`zap_g_uncaught`): the whole point of severing is that the
     * caller caught `ScopeTimeout` and the program keeps running. A plain
     * detached coroutine (severed == 0) keeps the Go abort-on-uncaught rule. */
    int severed;
    /* Runtime data-race detector (`--race`, #678, epic #665, D-0114). The
     * coroutine's vector-clock index, assigned lazily the first time the engine
     * sees this G (at `zap_race_on_spawn`); -1 until then and for every G in a
     * non-`--race` run (the field is written once in `galloc`, read only by the
     * engine under `race_mu`). The clock itself lives in the engine's gid-indexed
     * table, not here, so a non-`--race` build never allocates one. */
    int64_t race_gid;
    /* Coroutine-local execution context (#1237, D-PROVISIONAL). Head of an
     * immutable singly-linked list of `ZapCtxNode{var, value, next}` (newest
     * first) holding the `ContextVar` bindings visible to THIS coroutine; NULL
     * when empty. It lives in the G (not a thread-local) so a binding follows
     * the coroutine across park/resume and worker migration, and two interleaved
     * coroutines on one worker never see each other's bindings. `galloc`
     * snapshots the parent's head into a spawned child (Python `copy_context`
     * semantics): the child shares the immutable tail, and its own `set` swaps
     * only its head, so later child/parent mutations never leak across the
     * boundary. A GC-managed pointer -> listed in `zap_off_gobj`. */
    void *coctx;
    /* FFI-11a (#2281): 1 while this coroutine is inside an `extern` C call that
     * `zap_entersyscall` kept GC-synchronous (because a conservatively-scanned
     * arena is open). Latched at enter, cleared at exit, so the enter/exit pair
     * stays balanced even if another coroutine opens/closes a scanned arena during
     * the call. Precise-Immix only; always 0 under Boehm and when unarmed. A plain
     * int, not GC-managed. */
    int ffi_syscall_inhibit;
} G;

/* P-handoff state machine (FFI-0, #540). A P is RUNNING (an M is actively
 * running it), SYSCALL (its owning M is inside a blocking C call and the P is
 * eligible for monitor retake), or IDLE (owned by no M, on the `g_pidle` list).
 * Accessed with `__atomic_*` because the monitor thread CASes it concurrently
 * with the owning M (D-0121 relaxed-atomics discipline). */
enum { P_RUNNING = 0, P_SYSCALL = 1, P_IDLE = 2 };
typedef struct P {
    pthread_mutex_t mu; /* guards this P's local deque                         */
    G *head;            /* LIFO: push/pop at head (locality), steal at tail    */
    G *tail;
    /* FFI-0 (#540). `status` is the single ownership arbiter: a P moves between
     * an M, the syscall-owned state and the idle list only by atomic CAS on this
     * field, so a P is never run by two Ms. `syscall_since` is the CLOCK_MONOTONIC
     * timestamp (ns) stamped by `zap_entersyscall`; the monitor retakes a P that
     * has sat in P_SYSCALL longer than the retake threshold. `pidle_next` links
     * this P on the idle-P list `g_pidle` (guarded by `g_sched_mu`). */
    int status;
    int64_t syscall_since;
    struct P *pidle_next;
} P;

typedef struct M {
    pthread_t thread;
    zap_ctx_t sched_ctx;        /* the scheduler loop's context (native stack) */
    struct GC_stack_base native_sb; /* this M's native stack cold end          */
    G *current;                 /* G running on this M, or NULL in scheduler    */
    P *p;                       /* processor this M is attached to              */
    /* Preemption monitor (ticket #172). `schedtick` is bumped every time this M
     * picks up a coroutine; the monitor flags an M whose tick is unchanged
     * across a monitor interval (same coroutine still running) and sets
     * `preempt`, which the coroutine observes at its next safepoint (precise GC)
     * or via the async signal (Boehm). `dedicated` marks a LockOSThread worker
     * that runs a single pinned coroutine and never steals / is never flagged.
     *
     * Both are genuine cross-thread signals with no mutex ordering either side
     * (#213, D-0121): the owning M writes `schedtick`/clears `preempt`, while a
     * separate monitor thread reads `schedtick` and the SIGURG handler (another
     * thread's async context) sets `preempt`. Plain `volatile` orders nothing
     * across threads, so both are accessed ONLY via `__atomic_*` with RELAXED
     * ordering. Relaxed is provably enough: neither carries a data payload —
     * `schedtick` is a monotone liveness counter (a stale read defers one
     * fairness interval), `preempt` is an advisory "please yield" latch whose
     * GC-root safety is independent of its memory order (D-0117). `preempt` must
     * be atomic (not just volatile) because it is written from an async signal
     * handler; `__atomic` on an aligned int is async-signal-safe and lock-free. */
    uint64_t schedtick;
    int preempt;
    int dedicated;
    int ded_joinable;           /* 1 => counted in g_ded_live (LockOSThread #172);
                                 * 0 => threading-compat pin (#175), awaited via
                                 * g_live for non-daemon threads instead, so a
                                 * daemon thread never blocks program exit.      */
    G *ded_g;                   /* the single pinned coroutine (dedicated M)    */
    pthread_mutex_t ded_mu;     /* guards ded_runnable / ded_stop               */
    pthread_cond_t ded_cv;
    volatile int ded_runnable;  /* the pinned coroutine is ready to run         */
    volatile int ded_stop;      /* tear the dedicated M down                    */
#if defined(ZAP_PLATFORM_WINDOWS)
    /* Preemption on Windows (I#198 wiring of the A3/#197 primitive): the monitor
     * has no SIGURG to deliver, so it HIJACKS this worker (SuspendThread +
     * SetThreadContext) via zap_win_preempt_try. `win_thread` is a real,
     * full-access duplicate of the worker's thread handle (captured in
     * worker_main); `in_hijack` is the per-M in-flight guard the primitive
     * check-and-sets and copreempt clears, so a second hijack can never nest on
     * the green stack (ticket #197 Q5). Windows-only #ifdef: the Linux/macOS M
     * layout is byte-for-byte unchanged. */
    void *win_thread;
    volatile LONG in_hijack;
#endif
    /* ---- P-handoff (FFI-0, #540) ------------------------------------------
     * Worker Ms are now dynamic (Go-style): the fixed `g_ms[0..g_nm)` array is
     * the storage for the initial workers only; every worker M (initial +
     * `newm`-created rescue) is linked through `allm_next` into the registry
     * `g_allm` that the preemption monitor and shutdown iterate. `idle_next`
     * links an M with no P on the idle-M list `g_midle`; it parks on `run_cv`
     * (waited on the shared `g_sched_mu`) until `startm`/`wakep` hands it a P in
     * `nextp`. `oldp` is the P this M owned before `zap_entersyscall`, kept for
     * the fast-reacquire CAS in `zap_exitsyscall`. `in_syscall` is set across a
     * handed-off-eligible blocking call so the monitor's fairness-preemption scan
     * skips this M (its coroutine is not on-CPU). `mon_last` is the monitor's
     * per-M last-seen `schedtick` (replaces the old index-keyed `last[g_nm]`
     * array, which a growing M set has no stable index for). `heap_m` marks an M
     * `newm` allocated on the heap, to be freed when it exits (initial Ms live in
     * `g_ms[]`). All are plain scheduler-infrastructure memory, never GC heap. */
    struct M *allm_next;
    struct M *idle_next;
    P *oldp;
    P *nextp;
    int in_syscall;
    uint64_t mon_last;
    pthread_cond_t run_cv;
    int heap_m;
} M;

/* Per-waiter node on a channel's sender/receiver queue. A coroutine waiter
 * (`g != NULL`) is re-enqueued on the scheduler when woken; a native-thread
 * waiter blocks on its own condvar. The waker fills `val`/`ok`/`closed` under
 * the channel lock *before* waking, so the woken waiter reads its outcome
 * without re-locking. */
struct ThreadTimer;
struct SelState; /* fwd: set on a waiter that belongs to a `select` (D-0031) */
typedef struct Waiter {
    struct Waiter *next;
    G *g;                 /* NULL => native-thread (e.g. main) waiter          */
    pthread_cond_t cv;    /* native waiter only                                */
    volatile int done;    /* native waiter: set by the waker                   */
    uint64_t val;         /* send: value offered; recv: value delivered        */
    int ok;               /* recv: 1 iff a real value was delivered            */
    int closed;           /* set iff the channel closed while this waiter slept */
    /* `select` (D-0031, #1002): when non-NULL this waiter is one case of a
     * `select`; a counterpart matching it must CLAIM the select (CAS its
     * single-fire flag under `sel->mu`) before completing, and skip it if the
     * select already fired on another channel. NULL (the `{0}` default at every
     * plain send/recv site) means an ordinary single-op waiter. */
    struct SelState *sel;
    int sel_case;         /* which select case index this waiter represents */
    struct ThreadTimer *thread_timer; /* timed synchronization waiter only */
} Waiter;

/* ---- scheduler globals ---------------------------------------------------- */
/* The M running this thread; NULL on main.
 *
 * CONTRACT (I#869, D-0160; enforced for every site by I#891): a thread-local's
 * ADDRESS must never be held across a point where the running coroutine can park.
 * A coroutine is resumed on whichever worker thread picks it up, so after any
 * `zap_ctx_swap` / `copark` / `cosched` / call into code that can block, "this
 * thread" is a different OS thread. On aarch64 at -O2 the compiler materialises a
 * thread-local's address (`mrs tpidr_el0` + offset) ONCE per function and keeps it
 * in a callee-saved register, which `swapcontext` restores unchanged on resume: a
 * post-park access then reads/writes the OLD thread's slot. (x86_64 executables
 * address TLS as `%fs:off` on every access, so they do not show it; an x86_64
 * -fPIC build can.) `g_bootstrap` hit it first (I#869), then the no-preempt
 * bookkeeping: `chan_block` parks and afterwards runs the inlined
 * `zap_np_lock/unlock`, which bumped the depth of whatever coroutine was running
 * on the OLD thread (I#891) and left the real one preemptible inside a lock or
 * inside libgc.
 *
 * So the storage is private and EVERY access goes through `zap_cur_m_slot()`: a
 * `noinline` function whose volatile asm keeps both GCC's and LLVM's IPA from
 * inferring it const/pure and merging calls, so the thread pointer is recomputed on
 * each use and can never be cached across a park. `cur_m` is a macro for the
 * dereferenced slot, so reads, writes and `cur_m->field` all read naturally. The
 * coroutine-side way to find its M after resuming is still `g->run_m`
 * (`switch_to_g`). */
static __thread M *zap_cur_m_tls = NULL;
static __attribute__((noinline)) M **zap_cur_m_slot(void) {
    __asm__ __volatile__("" ::: "memory");
    return &zap_cur_m_tls;
}
#define cur_m (*zap_cur_m_slot())

static M *g_ms = NULL;
static P *g_ps = NULL;
static int g_nm = 0;             /* number of Ps (fixed GOMAXPROCS); also the
                                  * count of INITIAL worker Ms in g_ms[]        */

/* ---- P-handoff: dynamic M registry + idle pools (FFI-0, #540) --------------
 * Ps stay a fixed set of `g_nm` processors (g_ps[0..g_nm)); Ms become dynamic.
 * `g_allm` is the registry of every worker M (initial g_ms[] entries + every
 * newm-created rescue M), linked via `M.allm_next` under `g_allm_mu`; the
 * preemption monitor and `zap_rt_join_all` walk it instead of the fixed g_ms[].
 * `g_sched_mu` is ONE mutex guarding BOTH idle lists and every M's `run_cv`:
 * `g_pidle` (idle Ps, owned by no M, linked via `P.pidle_next`) and `g_midle`
 * (Ms with no P, parked waiting for one, linked via `M.idle_next`). Collapsing
 * both lists under one lock makes a worker's "release P + park self" atomic, so
 * `wakep` sees an idle (P,M) pair all-or-nothing and no wakeup is lost.
 * Lock order: g_allm_mu > g_sched_mu > {g_global_mu, p->mu}; NEVER hold
 * g_allm_mu/g_sched_mu across zap_stw_mu/zap_heap_mu (enter/leave_blocking and
 * allocation run with no scheduler lock held). */
static pthread_mutex_t g_allm_mu = PTHREAD_MUTEX_INITIALIZER;
static M *g_allm = NULL;
static pthread_mutex_t g_sched_mu = PTHREAD_MUTEX_INITIALIZER;
static P *g_pidle = NULL;
static int g_npidle = 0;
static M *g_midle = NULL;
static int g_nmidle = 0;
/* ZAP_FFI_HANDOFF=0 disables the monitor retake path (entersyscall still takes
 * the GC-safe bracket) so a stress test can prove handoff is what carries the
 * acute case: >g_nm simultaneous blocking calls HANG with it off, complete with
 * it on. `-1` = not yet read from the environment. */
static int g_ffi_handoff = -1;
/* Retake threshold in ns (ZAP_FFI_RETAKE_US, default 20us); `0` = uninitialized. */
static int64_t g_ffi_retake_ns = 0;

static pthread_mutex_t g_global_mu = PTHREAD_MUTEX_INITIALIZER; /* global runq */
static G *g_global_head = NULL;
static G *g_global_tail = NULL;

/* Legacy exit-latch mutex/cv (#213, D-0121). Since FFI-0 (#540) moved the idle
 * worker park to g_midle/run_cv (release-to-pidle), no worker waits on g_idle_cv
 * any more; the shutdown broadcast here is retained only as a harmless memory
 * fence around the one-shot g_shutdown store, and the real idle wake at shutdown
 * is the per-M run_cv signal in zap_rt_join_all. */
static pthread_mutex_t g_idle_mu = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t g_idle_cv = PTHREAD_COND_INITIALIZER;
/* One-shot exit latch (#213, D-0121). The preemption monitor and every idle
 * worker poll it via `__atomic_*` with RELAXED ordering: it carries no payload
 * (a pure "time to exit" trigger), and real liveness/ordering come from the
 * per-M run_cv wake (FFI-0) and the monitor-thread join on the shutdown side. */
static int g_shutdown = 0;

static pthread_mutex_t g_live_mu = PTHREAD_MUTEX_INITIALIZER; /* live-G count   */
static pthread_cond_t g_live_cv = PTHREAD_COND_INITIALIZER;
static int64_t g_live = 0;       /* runnable+running+parked Gs (root-scope join) */

/* Statically-rooted registry of every live G, so parked Gs stay reachable. */
static pthread_mutex_t g_all_mu = PTHREAD_MUTEX_INITIALIZER;
static G **g_all = NULL;
static int64_t g_all_len = 0;
static int64_t g_all_cap = 0;

/* Size-classed free list of finished Gs (one class: the fixed stack size). */
static pthread_mutex_t g_free_mu = PTHREAD_MUTEX_INITIALIZER;
static G *g_free_head = NULL;

static pthread_once_t zap_stack_config_once = PTHREAD_ONCE_INIT;
static size_t zap_coroutine_stack_size;
static size_t zap_stack_page_size;

static void zap_stack_configure(void) {
#if defined(ZAP_PLATFORM_WINDOWS)
    SYSTEM_INFO info;
    GetSystemInfo(&info);
    zap_stack_page_size = info.dwPageSize;
#else
    long page = sysconf(_SC_PAGESIZE);
    zap_stack_page_size = page > 0 ? (size_t)page : 4096;
#endif
    size_t usable = ZAP_STACK_DEFAULT;
    const char *setting = getenv("ZAP_STACK_SIZE");
    if (setting) {
        long kib = atol(setting);
        if (kib >= 32 && kib <= 8192) {
            usable = (size_t)kib * 1024;
        }
    }
    zap_coroutine_stack_size = (usable + zap_stack_page_size - 1) /
                               zap_stack_page_size * zap_stack_page_size;
}

static void zap_stack_allocate(G *g) {
    zap_np_enter();
    pthread_once(&zap_stack_config_once, zap_stack_configure);
    size_t page = zap_stack_page_size;
    size_t usable = zap_coroutine_stack_size;
    size_t total = usable + page;
    size_t guard = page; /* usable stack sits `guard` bytes above the mapping base */
#if defined(ZAP_PLATFORM_WINDOWS)
    char *base = VirtualAlloc(NULL, total, MEM_RESERVE, PAGE_NOACCESS);
    if (!base || !VirtualAlloc(base + guard, usable, MEM_COMMIT, PAGE_READWRITE)) {
        if (base) VirtualFree(base, 0, MEM_RELEASE);
        base = NULL;
    }
#else
    char *base = mmap(NULL, total, PROT_NONE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    if (base == MAP_FAILED) {
        base = NULL;
    } else if (mprotect(base + guard, usable, PROT_READ | PROT_WRITE) != 0) {
        munmap(base, total);
        base = NULL;
    }
#endif
    if (!base) {
        zap_np_leave();
        const char msg[] = "could not allocate guarded coroutine stack";
        zap_panic_typed(ZAP_EXC_MEMORY_ERROR, zap_str_new(msg, sizeof msg - 1));
        return;
    }
    g->stack = base + guard;
    g->stack_guard = (uintptr_t)base;
    g->stack_size = usable;
    zap_np_leave();
}

static __thread uintptr_t zap_native_stack_floor;
/* Volatile so the worker publishes the incoming limit before switching and
 * every entry check reads the limit for the current OS thread. */
static __thread volatile uintptr_t zap_active_stack_limit = UINTPTR_MAX;

/* These bounds describe the fixed reservation rather than the committed
 * portion of a grow-on-demand native stack. */
static uintptr_t zap_native_stack_bottom(void) {
#if defined(ZAP_PLATFORM_WINDOWS)
    MEMORY_BASIC_INFORMATION info;
    if (VirtualQuery(&info, &info, sizeof(info))) {
        return (uintptr_t)info.AllocationBase;
    }
#elif defined(__APPLE__)
    return (uintptr_t)pthread_get_stackaddr_np(pthread_self()) -
           pthread_get_stacksize_np(pthread_self());
#elif defined(__linux__)
    /* `pthread_getattr_np` is a glibc extension whose header declaration is gated
     * behind `_GNU_SOURCE`, which this runtime deliberately does not define (see
     * the local `struct ucred` / `memmem` notes in net_http.inc.c). The symbol is
     * in libc regardless, so declare it locally rather than enabling `_GNU_SOURCE`
     * for the whole TU. Without a prototype the call is left implicit: clang
     * rejects that as a hard error on the LTO bitcode path, and an assumed `int`
     * return corrupts the result on LP64, yielding a bogus stack floor. */
    extern int pthread_getattr_np(pthread_t, pthread_attr_t *);
    pthread_attr_t attrs;
    if (pthread_getattr_np(pthread_self(), &attrs) == 0) {
        void *base = NULL;
        size_t size;
        (void)pthread_attr_getstack(&attrs, &base, &size);
        pthread_attr_destroy(&attrs);
        return (uintptr_t)base;
    }
#endif
    return 0;
}

static __attribute__((noreturn)) void zap_stack_overflow(void) {
    static const char message[] = "zap fatal: stack overflow\n";
    (void)write(2, message, sizeof message - 1);
    _exit(70);
}

static void zap_init_native_stack_limit(void) {
    uintptr_t floor = zap_native_stack_bottom();
    zap_native_stack_floor = floor;
    zap_active_stack_limit = floor ? floor + ZAP_STACK_REDZONE : 0;
}

static void zap_install_fault_thread(void) {
    if (zap_active_stack_limit == UINTPTR_MAX) {
        zap_init_native_stack_limit();
    }
#if defined(ZAP_PLATFORM_WINDOWS)
    zap_win_fault_thread_init();
#else
    zap_install_fault_stack();
#endif
}

void zap_stack_check(void) {
    /* AddressSanitizer relocates function frames onto a fake stack, so this
     * probe's address bears no relation to the thread's real floor and the
     * headroom comparison would false-positive on the very first call (every
     * instrumented program would abort as a spurious stack overflow). ASan has
     * its own stack-overflow detection, so skip the software probe under it. */
#if defined(ZAP_ASAN)
    return;
#endif
    char probe;
    uintptr_t sp = (uintptr_t)&probe;
    uintptr_t limit = zap_active_stack_limit;
    if (sp >= limit) {
        return;
    }
    if (limit == UINTPTR_MAX) {
        zap_init_native_stack_limit();
        if (sp >= zap_active_stack_limit) {
            return;
        }
    }
    zap_stack_overflow();
}

static void zap_stack_guard_fault(uintptr_t addr) {
    if (addr == 0) {
        zap_stack_overflow();
    }
    M *m = cur_m;
    G *g = m ? m->current : NULL;
    if (g && addr >= g->stack_guard && addr < (uintptr_t)g->stack) {
        zap_stack_overflow();
    }
    /* A native overflow can hit below the reserved boundary or the OS's
     * final guard page. Only classify faults close to that thread's floor. */
    uintptr_t floor = zap_native_stack_floor;
    if (floor && addr >= floor - ZAP_STACK_REDZONE &&
        addr < floor + ZAP_STACK_REDZONE) {
        zap_stack_overflow();
    }
}

/* ---- preemption no-preempt guard (ticket #172) ---------------------------- */
/* Raise/lower the running coroutine's no-preempt depth. The count lives in the G
 * so it follows the coroutine across M migrations; the Boehm async-preemption
 * handler only switches when it is 0. A no-op on a native thread (main) or in
 * the scheduler loop (no current coroutine), which are never async-preempted. */
static __attribute__((noinline)) int *zap_np_slot(void) {
    __asm__ __volatile__("" ::: "memory"); /* never const/pure: not mergeable across a park (I#891) */
    M *m = zap_cur_m_tls;                  /* fresh thread-local read on EVERY call */
    return (m && m->current) ? &m->current->no_preempt : NULL;
}
static void zap_np_enter(void) { zap_np_begin(zap_np_slot()); }
static void zap_np_leave(void) { zap_np_end(zap_np_slot()); }
/* Guarded lock/unlock for the runtime critical sections a long, non-parking
 * compute loop can touch (channel fast paths, sync primitives): holding one of
 * these mutexes across an async preemption could deadlock a switched-in sibling
 * on the same M under Boehm. Pairs with the per-coroutine no-preempt depth; the
 * park primitives clear the depth when a coroutine yields with a lock held. */
static void zap_np_lock(pthread_mutex_t *mu) {
    zap_np_enter();
    pthread_mutex_lock(mu);
}
static void zap_np_unlock(pthread_mutex_t *mu) {
    pthread_mutex_unlock(mu);
    zap_np_leave();
}

/* ---- GC stack scanning across context switches (I#885) -------------------- */
/* Under Boehm a stopped thread is scanned as `[sp, stack_end)`: `sp` is captured
 * by the stop-the-world signal handler at whatever instruction the thread was on,
 * and `stack_end` is the thread's registered stack cold end. An M thread runs on
 * TWO kinds of stack — its native (scheduler) stack, and a coroutine's green stack
 * (an OS mapping) — so while a coroutine runs `sp` is on the green stack and
 * a `stack_end` at the native top would make `[sp, stack_end)` a wild range
 * spanning unrelated mappings (a mark thread faults in the unmapped holes).
 *
 * The scheduler used to follow the switch by moving `stack_end` (`set_bottom`):
 * to the green stack top before the swap, back to the native top after. But `sp`
 * and `stack_end` could not be changed atomically — `stack_end` moved before the
 * swap that moves `sp`, and back only after swapping back — so a stop-the-world
 * landing in either gap (a switch-heavy program is in one a large fraction of the
 * time; the swap itself is a syscall) saw `sp` on one stack and `stack_end` on the
 * other and crashed the collector. (#885; the old comment here argued either
 * value of `stack_end` was "valid" — true only when it is consistent with `sp`.)
 *
 * Now `stack_end` is NEVER moved: it stays the native stack top for the thread's
 * whole life, so the native case is always right and the switch path calls nothing
 * in the collector (which also keeps it lock-free, #223 / D-0117). The running
 * coroutine case is fixed up where it is safe — when the collector pushes the
 * stacks, with the world stopped and every thread's `sp` already captured — by
 * bdwgc's `GC_set_sp_corrector` hook (documented for "a crude integration with
 * certain coroutine implementations"): a thread whose captured `sp` lies inside a
 * coroutine's stack buffer is mapped to an EMPTY range `[native_top, native_top)`.
 * The usable stack mapping is scanned as a conservative root — including the register snapshot / signal frame the stop-the-world
 * handler pushes on it, and the collecting thread's own spilled registers — and
 * the scheduler's native frames, which were not scanned while a G ran before
 * either, hold no GC pointers that are not also reachable from the `G`s. Under
 * gc-immix there is no thread-stack scanning (precise roots), so this is Boehm
 * only. The hook runs with the GC lock held and possibly the world stopped: it
 * only reads `g_all` / `G` / `M` fields and takes no lock and allocates nothing. */
#if defined(ZAP_PLATFORM_POSIX) && !defined(ZAP_GC_IMMIX)
static void zap_sp_corrector(void **sp_ptr, void *pthread_id) {
    (void)pthread_id;
    char *sp = (char *)*sp_ptr;
    /* Lock-free read of the registry: the world is stopped (or this is the
     * collecting thread itself), so no entry is being rewritten; a stopped thread
     * frozen mid-`all_add`/`all_remove` leaves every index below `g_all_len`
     * pointing at a live (or NULL) G. */
    G **all = g_all;
    int64_t n = g_all_len;
    for (int64_t i = 0; i < n; i++) {
        G *g = all[i];
        if (g == NULL) {
            continue;
        }
        char *lo = (char *)g->stack;
        if (sp >= lo && sp < lo + g->stack_size) {
            /* The thread is running this coroutine: report an empty native range.
             * `run_m` is the M that resumed it (switch_to_g), i.e. this thread. */
            M *m = g->run_m;
            if (m != NULL && m->native_sb.mem_base != NULL) {
                *sp_ptr = m->native_sb.mem_base;
            }
            return;
        }
    }
}
#endif

#ifndef ZAP_GC_IMMIX
static GC_push_other_roots_proc zap_scan_previous_roots;

static void GC_CALLBACK zap_scan_live_stacks(void) {
    if (zap_scan_previous_roots) {
        zap_scan_previous_roots();
    }
    /* The collector has stopped the mutators. As in the SP engine above,
     * published g_all entries are stable without taking the scheduler lock. */
    for (int64_t i = 0; i < g_all_len; i++) {
        G *g = g_all[i];
        if (g) {
            GC_push_all_eager(g->stack, (char *)g->stack + g->stack_size);
        }
    }
}

static void *zap_install_stack_scan(void *unused) {
    (void)unused;
    zap_scan_previous_roots = GC_get_push_other_roots();
    GC_set_push_other_roots(zap_scan_live_stacks);
    return NULL;
}
#endif

/* ---- run queues ----------------------------------------------------------- */
static void global_push(G *g) {
    zap_np_lock(&g_global_mu);
    g->link = NULL;
    if (g_global_tail) {
        g_global_tail->link = g;
    } else {
        g_global_head = g;
    }
    g_global_tail = g;
    zap_np_unlock(&g_global_mu);
}
static G *global_pop(void) {
    zap_np_lock(&g_global_mu);
    G *g = g_global_head;
    if (g) {
        g_global_head = g->link;
        if (!g_global_head) {
            g_global_tail = NULL;
        }
        g->link = NULL;
    }
    zap_np_unlock(&g_global_mu);
    return g;
}
static void p_push(P *p, G *g) {
    zap_np_lock(&p->mu);
    g->link = p->head;
    p->head = g;
    if (!p->tail) {
        p->tail = g;
    }
    zap_np_unlock(&p->mu);
}
static G *p_pop(P *p) { /* LIFO from head (owner) */
    zap_np_lock(&p->mu);
    G *g = p->head;
    if (g) {
        p->head = g->link;
        if (!p->head) {
            p->tail = NULL;
        }
        g->link = NULL;
    }
    zap_np_unlock(&p->mu);
    return g;
}
static G *p_steal(P *p) { /* FIFO from tail (thief) */
    zap_np_lock(&p->mu);
    G *g = p->head, *prev = NULL;
    if (g) {
        while (g->link) {
            prev = g;
            g = g->link;
        }
        if (prev) {
            prev->link = NULL;
            p->tail = prev;
        } else {
            p->head = p->tail = NULL;
        }
        g->link = NULL;
    }
    zap_np_unlock(&p->mu);
    return g;
}

/* ---- P-handoff leaf helpers (FFI-0, #540) --------------------------------- */

/* Monotonic nanoseconds for the syscall-retake clock. Windows mingw has
 * CLOCK_MONOTONIC via clock_gettime (already used by the netpoller). */
static int64_t zap_mono_ns(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (int64_t)ts.tv_sec * 1000000000LL + (int64_t)ts.tv_nsec;
}

/* ZAP_FFI_HANDOFF=0 turns the handoff path off (entersyscall still GC-safe). */
static int zap_ffi_handoff_on(void) {
    int v = __atomic_load_n(&g_ffi_handoff, __ATOMIC_RELAXED);
    if (v < 0) {
        const char *e = getenv("ZAP_FFI_HANDOFF");
        v = (e && e[0] == '0' && e[1] == '\0') ? 0 : 1;
        __atomic_store_n(&g_ffi_handoff, v, __ATOMIC_RELAXED);
    }
    return v;
}

/* Retake threshold in ns; ZAP_FFI_RETAKE_US overrides (1us..1s), default 20us. */
static int64_t zap_ffi_retake_ns(void) {
    int64_t v = __atomic_load_n(&g_ffi_retake_ns, __ATOMIC_RELAXED);
    if (v == 0) {
        v = 20000; /* 20 us */
        const char *e = getenv("ZAP_FFI_RETAKE_US");
        if (e && *e) {
            long us = strtol(e, NULL, 10);
            if (us >= 1 && us < 1000000L) {
                v = (int64_t)us * 1000L;
            }
        }
        __atomic_store_n(&g_ffi_retake_ns, v, __ATOMIC_RELAXED);
    }
    return v;
}

/* Idle-P list (g_pidle). A P is pushed here with status P_IDLE when its owning M
 * goes idle (always with an EMPTY deque — release happens only when
 * sched_find_runnable found nothing). Callers hold g_sched_mu. */
static void pidle_put_locked(P *p) {
    __atomic_store_n(&p->status, P_IDLE, __ATOMIC_RELEASE);
    p->pidle_next = g_pidle;
    g_pidle = p;
    g_npidle++;
}
static P *pidle_get_locked(void) {
    P *p = g_pidle;
    if (p) {
        g_pidle = p->pidle_next;
        p->pidle_next = NULL;
        g_npidle--;
    }
    return p;
}
/* Idle-M list (g_midle): Ms with no P parked on their run_cv. Hold g_sched_mu. */
static void mput_locked(M *m) {
    m->idle_next = g_midle;
    g_midle = m;
    g_nmidle++;
}
static M *mget_locked(void) {
    M *m = g_midle;
    if (m) {
        g_midle = m->idle_next;
        m->idle_next = NULL;
        g_nmidle--;
    }
    return m;
}

/* A G just became runnable (via sched_enqueue). If BOTH an idle P and an idle M
 * exist, pair them: the M wakes, adopts the P and runs the scheduler. Because an
 * idle M and its released P were pushed together under g_sched_mu, and an idle
 * P's deque is always empty, this pairing is all-or-nothing — no lost wakeup, so
 * no timed re-poll is needed. When only one side is idle, a running M will drain
 * the work (via steal/global) or the P simply has nothing to run. */
static void wakep(void) {
    zap_np_lock(&g_sched_mu);
    if (g_npidle > 0 && g_nmidle > 0) {
        P *p = pidle_get_locked();
        M *m = mget_locked();
        __atomic_store_n(&p->status, P_RUNNING, __ATOMIC_RELEASE);
        m->nextp = p;
        pthread_cond_signal(&m->run_cv);
    }
    zap_np_unlock(&g_sched_mu);
}

/* Make `g` runnable: route a LockOSThread-pinned coroutine to its dedicated M;
 * a coroutine yielded by preemption to the GLOBAL queue (behind its peers, for
 * fairness); otherwise push to the current M's P (locality) or the global queue,
 * then wake an idle (P,M) pair if one is available. */
static void sched_enqueue(G *g) {
    g->state = G_RUNNABLE;
    /* LockOSThread (#172): a pinned coroutine only ever runs on its dedicated M.
     * Hand it to that M's private slot and wake it, bypassing the shared pool. */
    if (g->locked_m) {
        M *d = g->locked_m;
        zap_np_lock(&d->ded_mu);
        d->ded_runnable = 1;
        pthread_cond_signal(&d->ded_cv);
        zap_np_unlock(&d->ded_mu);
        return;
    }
    if (g->preempt_requeue) {
        /* A preempted coroutine goes to the back of the global queue so its peers
         * (already queued ahead) get the M first — otherwise a local-head requeue
         * would re-pick the same coroutine immediately and defeat preemption. */
        g->preempt_requeue = 0;
        global_push(g);
    } else if (cur_m && cur_m->p) {
        p_push(cur_m->p, g);
    } else {
        global_push(g);
    }
    /* FFI-0 (#540): a G is now runnable — pair an idle P with an idle M if both
     * are waiting (replaces the old broadcast on g_idle_cv; the idle park moved
     * from sched_find_runnable to worker_main's release-to-pidle). */
    wakep();
}

/* One scan for a runnable G on this M's P: local deque (LIFO), then the global
 * runq, then a steal (FIFO) from every other P. Returns the G, or NULL when this
 * scan found nothing. Parking is NOT done here (FFI-0, #540): the caller
 * (`worker_main`) releases its P to the idle-P list and parks on `g_midle`, so an
 * idle P is reacquirable by a returning blocking call and the P-handoff accounting
 * stays honest. The steal loop over `g_ps[0..g_nm)` is unchanged — Ps are still a
 * fixed set. */
static int sched_any_work_locked(const M *self); /* fwd */
static G *sched_find_runnable(M *m) {
    G *g = p_pop(m->p);
    if (g) {
        return g;
    }
    g = global_pop();
    if (g) {
        return g;
    }
    for (int i = 0; i < g_nm; i++) {
        if (&g_ps[i] != m->p) {
            g = p_steal(&g_ps[i]);
            if (g) {
                return g;
            }
        }
    }
    return NULL;
}

/* Is there any runnable G anywhere (global runq or any P's deque)? Used by
 * worker_main to re-check for work after it has decided to park but before it
 * commits, closing the sched_find_runnable->park race. Takes g_global_mu then
 * each p->mu — nested UNDER g_sched_mu (held by the caller), consistent with the
 * lock order g_sched_mu > {g_global_mu, p->mu}. A P parked on g_pidle has an
 * empty deque, so this never keeps a worker spinning on a genuinely-idle P. */
static int sched_any_work_locked(const M *self) {
    (void)self;
    zap_np_lock(&g_global_mu);
    int any = (g_global_head != NULL);
    zap_np_unlock(&g_global_mu);
    if (any) {
        return 1;
    }
    for (int i = 0; i < g_nm; i++) {
        zap_np_lock(&g_ps[i].mu);
        any = (g_ps[i].head != NULL);
        zap_np_unlock(&g_ps[i].mu);
        if (any) {
            return 1;
        }
    }
    return 0;
}

/* Scheduler-side switch into `g`. (The collector's view of this M's stack is not
 * touched here: `stack_end` is fixed and a thread captured on a green stack is
 * corrected at scan time by `zap_sp_corrector`, I#885.) On return the G has
 * either parked (unlock the channel mutex it asked us to release, completing the
 * park/wake handoff) or finished (reclaim it). */
static void gfree(G *g);
static void sched_gdone(void);
static void scope_gdone(struct Scope *sc);
static void sched_enqueue(G *g);
static void switch_to_g(M *m, G *g) {
    m->current = g;
    /* I#869: tell the coroutine which M is resuming it NOW. A coroutine can park
     * on one OS thread and resume on another, so this is rewritten on every
     * switch-in; `g_bootstrap` uses it to swap back into the right scheduler
     * context when the coroutine's body returns (it must not re-read `cur_m`). */
    g->run_m = m;
    g->state = G_RUNNING;
    /* Preemption monitor (#172): a fresh scheduling tick + a clean preempt flag.
     * The monitor samples `schedtick`; an unchanged tick across an interval means
     * the same coroutine monopolized this M and earns a preemption request. */
    __atomic_fetch_add(&m->schedtick, 1, __ATOMIC_RELAXED);
    __atomic_store_n(&m->preempt, 0, __ATOMIC_RELAXED);
#ifdef ZAP_GC_IMMIX
    /* Restore this coroutine's shadow-stack head into the per-thread cell the
     * compiled code mutates; save it back when the G switches out (parks /
     * yields / dies). A running G's head thus lives in zap_shadow_head and is
     * flushed to g->shadow_head at a safepoint or here. */
    zap_shadow_head = g->shadow_head;
#endif
    /* This frame runs on the same M on both sides of the switch. A migrated
     * coroutine sees the limit published by whichever M resumes it. */
    uintptr_t native_limit = zap_active_stack_limit;
    zap_active_stack_limit = (uintptr_t)g->stack + ZAP_STACK_REDZONE;
    zap_ctx_swap(&m->sched_ctx, &g->ctx);
    zap_active_stack_limit = native_limit;
    /* I#889: the coroutine is stopped (it published its state and swapped out), so
     * end the no-preempt window it opened in `g_enter_switch_out`. */
    g->no_preempt = 0;
#ifdef ZAP_GC_IMMIX
    g->shadow_head = zap_shadow_head;
#endif
    m->current = NULL;
    if (g->state == G_PARKED) {
        if (g->parkmu) {
            pthread_mutex_t *mu = g->parkmu;
            g->parkmu = NULL;
            pthread_mutex_unlock(mu);
        }
    } else if (g->state == G_DEAD) {
        /* Capture ownership before gfree clears it, then signal the right join
         * barrier: a scoped G releases its `scope:` (ticket #50); a root G
         * releases the program-exit join; a detached G is joined by nobody.
         *
         * #825: atomically CLAIM the scope's live-count decrement by swapping
         * `g->scope` to NULL. A concurrent `scope_sever_live` (a timed-out
         * deadline severing a non-draining sibling) claims the same way, so
         * whichever runs first owns the single `scope_gdone` and the other sees
         * NULL and skips it — the owned count is never decremented twice. */
        struct Scope *sc =
            __atomic_exchange_n(&g->scope, (struct Scope *)NULL, __ATOMIC_ACQ_REL);
        int in_live = g->in_live;
        gfree(g);
        if (sc) {
            scope_gdone(sc);
        } else if (in_live) {
            sched_gdone();
        }
    } else if (g->state == G_RUNNABLE) {
        /* The G yielded (`cosched`, e.g. at `checkpoint()`): requeue it. */
        sched_enqueue(g);
    }
}

static void *g_entry_fn(G *g); /* fwd */

/* I#889: the publish-state -> swap span is a no-preempt window.
 *
 * A coroutine that is about to switch away tells the scheduler WHY by storing
 * `g->state` (G_DEAD / G_PARKED / G_RUNNABLE) and then calling `zap_ctx_swap`;
 * `switch_to_g` dispatches on that state when the swap returns. If the Boehm
 * async-preemption handler (SIGURG) fires between the store and the actual
 * switch — the swap is a PLT stub, glibc's context save and an `rt_sigprocmask`
 * syscall, so that is microseconds, not instructions — `copreempt` overwrites the
 * state with G_RUNNABLE and switches away; when the scheduler later resumes the
 * coroutine inside the handler it sets G_RUNNING, the handler returns, and the
 * interrupted park/exit sequence performs ITS swap with state == G_RUNNING, which
 * `switch_to_g` has no branch for: an exiting coroutine is never reclaimed
 * (`g_live` never reaches 0 -> hang at join), a parking one never has its
 * `parkmu` unlocked nor is woken.
 *
 * So the span is made non-preemptible: raise the depth BEFORE the state store
 * (the compiler barrier makes the handler, which runs on this very thread, observe
 * the stores in that order), do NOT clear it on the coroutine side, and let
 * `switch_to_g` clear it once the coroutine is stopped. The depth is per-G, so it
 * cannot leak to a sibling. (`copark`/`cosched` used to clear it BEFORE the swap.) */
static inline void g_enter_switch_out(G *g) {
    g->no_preempt = 1;
    __atomic_signal_fence(__ATOMIC_SEQ_CST);
}

/* The makecontext bootstrap: runs on the green stack. Re-reads `cur_m` after
 * the call returns because a G may be resumed on a different M than it started
 * on. Never returns — switches back to whatever M's scheduler is running it. */
static void g_bootstrap(void) {
    M *m = cur_m;
    G *g = m->current;
    g_entry_fn(g);
    /* The body may have parked and been resumed on a DIFFERENT M (OS thread), so
     * `m` from above can be stale. Do NOT re-read `cur_m` here (I#869): it is a
     * `__thread` variable, and on aarch64 at -O2 the compiler computes its address
     * (`mrs tpidr_el0` + offset) once and holds it in a callee-saved register
     * across the whole body; `swapcontext` restores that register unchanged on
     * resume, so the "re-read" would load the OLD thread's slot and swap into a
     * scheduler context another thread is still running on (SIGSEGV / stack
     * smashing). `g->run_m` is the M that resumed this coroutine most recently
     * (set by `switch_to_g`), read from the heap-allocated G, which the compiler
     * cannot cache across the opaque body call. */
    m = g->run_m;
    g_enter_switch_out(g); /* I#889: no preemption between the state store and the swap */
    g->state = G_DEAD;
    zap_ctx_swap(&g->ctx, &m->sched_ctx);
    /* unreachable */
}

static void *g_entry_fn(G *g) {
    void *(*fn)(void *) = (void *(*)(void *))g->fn;
    return fn(g->arg);
}

/* ---- worker thread -------------------------------------------------------- */

/* Park this M on the idle-M list until startm/wakep hands it a P (returned) or
 * shutdown (returns NULL). The caller must be ACTIVE; this brackets the wait
 * with enter/leave_blocking so an idle worker is GC-safe (BLOCKED) and a
 * collection never waits on it. `release`, if non-NULL, is the M's own
 * empty-deque P, pushed to the idle-P list ATOMICALLY with the mput under one
 * g_sched_mu hold — so wakep observes the idle (P, M) pair all-or-nothing and no
 * wakeup is lost. g_sched_mu is never held across zap_stw_mu (enter/leave run
 * outside it), honoring the lock order. */
static P *m_park_for_p(M *m, P *release) {
    zap_enter_blocking();
    zap_np_lock(&g_sched_mu);
    if (release) {
        pidle_put_locked(release);
    }
    mput_locked(m);
    while (!m->nextp && !__atomic_load_n(&g_shutdown, __ATOMIC_RELAXED)) {
        pthread_cond_wait(&m->run_cv, &g_sched_mu);
    }
    P *np = m->nextp;
    m->nextp = NULL;
    zap_np_unlock(&g_sched_mu);
    zap_leave_blocking();
    return np; /* NULL => shutdown */
}

static void *worker_main(void *arg) {
    M *m = (M *)arg;
    cur_m = m;
    zap_install_fault_thread();
#if defined(ZAP_PLATFORM_WINDOWS)
    /* Preemption on Windows (#172 via the A3 hijack): the monitor needs a real,
     * full-access handle to this worker thread to SuspendThread/SetThreadContext
     * it. GetCurrentThread() is a pseudo-handle usable only by this thread, so
     * duplicate it into a real one the monitor can use. */
    {
        HANDLE real = NULL;
        if (DuplicateHandle(GetCurrentProcess(), GetCurrentThread(),
                            GetCurrentProcess(), &real,
                            THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT |
                                THREAD_SET_CONTEXT,
                            FALSE, 0)) {
            m->win_thread = real;
        }
        m->in_hijack = 0;
    }
#else
    /* Ensure the async-preemption signal is deliverable to this worker (#172):
     * unblock SIGURG, which the monitor targets with pthread_kill. */
    {
        sigset_t s;
        sigemptyset(&s);
        sigaddset(&s, SIGURG);
        pthread_sigmask(SIG_UNBLOCK, &s, NULL);
    }
#endif
    /* This thread was created by GC_pthread_create, so it is registered; record
     * its GC handle + native stack bottom for the switch bracketing. */
    struct GC_stack_base sb;
    (void)GC_get_my_stackbottom(&sb);
    m->native_sb = sb;
    /* Precise GC (#48): this worker runs compiled Zap on Gs, so register it as a
     * mutator. It is BLOCKED (GC-safe) while in the scheduler loop and ACTIVE
     * while a G runs on it (the G polls safepoints); zap_safepoint parks it when
     * a collection is due. */
    zap_mutator_register();
    /* FFI-0 (#540): an M arrives owning a P — the initial g_nm workers are bound
     * in zap_sched_init_once, a newm rescue M is handed one at creation. When it
     * finds no runnable G it RELEASES that P to the idle-P list and parks on
     * g_midle (its run_cv) until startm/wakep hands it a P again; a blocked
     * syscall M that could not reacquire its P parks here too. The park is held
     * GC-safe (BLOCKED) so a collection never waits on an idle worker. */
    for (;;) {
        /* FFI-0 (#540): arrived without a P — a blocking coroutine took the
         * exitsyscall slow path (rung c), which handed the coroutine to the
         * global runq (via switch_to_g's tail) and left this M Pless. Become
         * discoverable on g_midle and wait for startm/wakep to hand us a P. No
         * work is stranded: the coroutine is in the global runq, drained by the
         * rescue M now running our old P. */
        if (!m->p) {
            P *np = m_park_for_p(m, NULL);
            if (!np) {
                break; /* shutdown */
            }
            m->p = np;
        }
        zap_enter_blocking(); /* scheduler loop: GC-safe, no un-flushed roots */
        G *g = sched_find_runnable(m);
        if (g) {
            zap_leave_blocking(); /* about to run Zap; wait out any in-flight GC */
            switch_to_g(m, g);
            continue;
        }
        /* No work this scan. Decide whether to park (release P) — all under
         * g_sched_mu, re-checking for work that raced in after the scan. We are
         * BLOCKED here; g_sched_mu is never held across zap_stw_mu (enter/leave
         * run outside it), honoring the lock order. */
        zap_np_lock(&g_sched_mu);
        if (__atomic_load_n(&g_shutdown, __ATOMIC_RELAXED)) {
            zap_np_unlock(&g_sched_mu);
            zap_leave_blocking();
            break;
        }
        if (sched_any_work_locked(m)) {
            zap_np_unlock(&g_sched_mu);
            zap_leave_blocking();
            continue; /* work raced in after the scan; go get it */
        }
        /* Commit to parking: release our (empty-deque) P and ourselves to the
         * idle lists atomically, then wait for a P. */
        P *rel = m->p;
        m->p = NULL;
        pidle_put_locked(rel);
        mput_locked(m);
        while (!m->nextp && !__atomic_load_n(&g_shutdown, __ATOMIC_RELAXED)) {
            pthread_cond_wait(&m->run_cv, &g_sched_mu);
        }
        P *np = m->nextp;
        m->nextp = NULL;
        zap_np_unlock(&g_sched_mu);
        zap_leave_blocking();
        if (np) {
            m->p = np; /* status already P_RUNNING (set by startm/wakep) */
            continue;
        }
        break; /* woken by shutdown with no P */
    }
    /* Mark GC-safe and drop our mutator node before exiting. The M struct itself
     * (and its run_cv) is torn down by zap_rt_join_all AFTER it joins this
     * thread via the g_allm walk — never self-freed here, so the join never
     * walks freed memory. */
    zap_enter_blocking();
    zap_mutator_unregister();
    return NULL;
}

/* ---- P-handoff: startm / newm (FFI-0, #540) ------------------------------- */
/* Ensure some M runs `p` (which the caller has set to P_RUNNING). Wake an idle M
 * from g_midle, else create a fresh worker bound to `p`. `startm` must not hold
 * g_sched_mu across newm/pthread_create (lock order: g_allm_mu > g_sched_mu), so
 * it releases g_sched_mu before falling back to newm. */
static void newm(P *p);
static void startm(P *p) {
    zap_np_lock(&g_sched_mu);
    M *m = mget_locked();
    if (m) {
        m->nextp = p;
        pthread_cond_signal(&m->run_cv);
        zap_np_unlock(&g_sched_mu);
        return;
    }
    zap_np_unlock(&g_sched_mu);
    newm(p);
}

/* Create a new worker M bound to `p` and start its scheduler loop. Linked into
 * the registry g_allm only AFTER pthread_create succeeds (so the monitor /
 * shutdown never observe a half-constructed M), and never while holding
 * g_sched_mu. On failure the P is returned to the idle list so a later startm
 * retries rather than stranding it. */
static void newm(P *p) {
    M *m = (M *)calloc(1, sizeof(M));
    if (!m) {
        zap_np_lock(&g_sched_mu);
        pidle_put_locked(p);
        zap_np_unlock(&g_sched_mu);
        return;
    }
    m->p = p;
    m->heap_m = 1;
    pthread_cond_init(&m->run_cv, NULL);
    if (zap_gc_pthread_create(&m->thread, NULL, worker_main, m) != 0) {
        pthread_cond_destroy(&m->run_cv);
        free(m);
        zap_np_lock(&g_sched_mu);
        pidle_put_locked(p);
        zap_np_unlock(&g_sched_mu);
        return;
    }
    /* Joinable (not detached): zap_rt_join_all joins + frees it via the g_allm
     * walk at shutdown. Link AFTER the create succeeds, with a RELEASE store so
     * the lock-free monitor walk (acquire-loads the head) sees a fully-written
     * node and its `allm_next`. The lock serializes writers only. */
    zap_np_lock(&g_allm_mu);
    m->allm_next = g_allm;
    __atomic_store_n(&g_allm, m, __ATOMIC_RELEASE);
    zap_np_unlock(&g_allm_mu);
}

/* Retake: a P the monitor found stuck in P_SYSCALL past the threshold has been
 * CAS'd P_SYSCALL -> P_IDLE (so this M owns the handoff). If the P has runnable
 * work (its own deque or the global runq), hand it to an idle/new M via startm
 * so the scheduler keeps draining it; otherwise leave it idle on g_pidle, where
 * a returning blocking call (exitsyscall rung b) or wakep reclaims it — its
 * deque, if any, is still drained by stealing. */
static void handoffp(P *p) {
    zap_np_lock(&p->mu);
    int has_local = (p->head != NULL);
    zap_np_unlock(&p->mu);
    int has_global = 0;
    if (!has_local) {
        zap_np_lock(&g_global_mu);
        has_global = (g_global_head != NULL);
        zap_np_unlock(&g_global_mu);
    }
    if (has_local || has_global) {
        __atomic_store_n(&p->status, P_RUNNING, __ATOMIC_RELEASE);
        startm(p);
    } else {
        zap_np_lock(&g_sched_mu);
        pidle_put_locked(p);
        zap_np_unlock(&g_sched_mu);
    }
}

/* ---- G lifecycle ---------------------------------------------------------- */
static void all_add(G *g) {
    zap_np_lock(&g_all_mu);
    if (g_all_len == g_all_cap) {
        int64_t ncap = g_all_cap ? g_all_cap * 2 : 16;
        G **n = (G **)ZAP_INFRA_ALLOC((size_t)ncap * sizeof(G *));
        if (g_all) {
            memcpy(n, g_all, (size_t)g_all_len * sizeof(G *));
        }
        g_all = n;
        g_all_cap = ncap;
    }
    g->all_idx = g_all_len;
    g_all[g_all_len++] = g;
    zap_np_unlock(&g_all_mu);
}
static void all_remove(G *g) {
    zap_np_lock(&g_all_mu);
    int64_t i = g->all_idx;
    if (i >= 0 && i < g_all_len && g_all[i] == g) {
        G *last = g_all[--g_all_len];
        g_all[i] = last;
        last->all_idx = i;
        g_all[g_all_len] = NULL;
    }
    zap_np_unlock(&g_all_mu);
}

/* Runtime data-race detector hooks called from the scheduler / sync primitives
 * (`--race`, #678, epic #665, D-0114). The engine itself is defined in
 * zaprace.inc.c (included near the end of this file); these forward declarations
 * let the earlier `zap_spawn` / `zap_mutex_*` call sites reference it. Each is a
 * no-op until the detector is armed (by `__zap_race_enable` /
 * `__zap_race_register_global` / an access hook — all emitted only under
 * `--race`), so a default build is behaviourally unchanged. `zap_race_on_spawn`
 * records the
 * parent->child happens-before edge; `zap_race_mutex_{acquire,release}` carry
 * the lock acquire/release edges keyed by the mutex pointer. */
void zap_race_on_spawn(G *child);
void zap_race_mutex_acquire(void *mu);
void zap_race_mutex_release(void *mu);
static void race_sync_reset(void *key);
static void race_release_to_waiter(G *to);
static void race_sem_release(void *key, int64_t existing, int64_t n);
static void race_sem_acquire(void *key);
/* Shadow-table relocation hook (slice 4, #684): the precise Immix evacuator
 * (`zap_evac_copy` in zapgc.inc.c, #included BEFORE zaprace.inc.c) calls this for
 * every object it moves so a heap location's shadow follows the object through
 * the copy. A no-op until the detector is armed, and never called by the
 * non-moving Boehm backend. */
void zap_race_on_move(void *old_payload, void *new_payload, int64_t size);
/* Slice-3 (#679) happens-before edges. `chan_xfer` is a rendezvous hand-off
 * (sender `G` -> receiver `G`); `chan_buf_store`/`chan_buf_load` split a buffered
 * hand-off across a ring-buffer slot address; the `wg_*`/`once_*` pairs carry the
 * WaitGroup and Once completion edges keyed by the handle pointer. All inert
 * until the engine is armed, so a non-`--race` build is unchanged. */
void zap_race_chan_xfer(void *from_g, void *to_g);
void zap_race_chan_buf_store(void *slot, void *from_g);
void zap_race_chan_buf_load(void *slot, void *to_g);
void zap_race_wg_release(void *wg);
void zap_race_wg_acquire(void *wg);
void zap_race_once_release(void *once);
void zap_race_once_acquire(void *once);

/* Context head for code running on `main`'s native thread (no coroutine `G`):
 * a single process-wide chain (#1237). Declared here so `galloc` can snapshot it
 * into a coroutine spawned directly from `main`; defined (and GC-rooted) with the
 * other context code below. */
static void *zap_main_coctx;

static G *galloc(void *fn, void *arg) {
    G *g = NULL;
    zap_np_lock(&g_free_mu);
    if (g_free_head) {
        g = g_free_head;
        g_free_head = g->link;
    }
    zap_np_unlock(&g_free_mu);
    if (!g) {
        g = (G *)zap_obj(&zap_desc_gobj);
        zap_stack_allocate(g);
    }
    g->fn = fn;
    g->arg = arg;
    g->state = G_RUNNABLE;
    g->link = NULL;
    g->parkmu = NULL;
    g->run_m = NULL; /* I#869: set by switch_to_g on every resume */
    g->no_preempt = 0; /* I#889: a recycled G must not inherit a stale window */
    g->scope = NULL;
    g->cancel_scope = NULL; /* #1398: no lexical scope entered yet */
    g->in_live = 0;
    g->name = NULL;
    g->park_reason = NULL;
    g->severed = 0; /* #825: not a timed-out orphan until a deadline severs it */
    g->shadow_head = NULL; /* precise GC (#48): a fresh G has an empty chain */
    g->race_gid = -1;      /* unassigned until the race engine first sees it */
    g->ffi_syscall_inhibit = 0; /* FFI-11a (#2281): not in a GC-sync C call yet  */
    /* Coroutine-local context (#1237): a spawned child inherits a SNAPSHOT of
     * the spawning context's current head (Python `copy_context`). Spawned from a
     * coroutine, that is the parent G's head; spawned from `main`'s native thread
     * (no current G), it is the main-thread chain (`zap_main_coctx`) — so a
     * top-level `cv.set` before `spawn` is visible to the child. This mirrors
     * `zap_ctx_head`. Every spawn form (root / scoped / detached) funnels through
     * here, so this is the one place the parent->child context edge is made. The
     * list is immutable, so sharing the head pointer is a safe snapshot — the
     * child's own `set` prepends a new head without mutating the shared tail. */
    g->coctx = (cur_m && cur_m->current) ? cur_m->current->coctx : zap_main_coctx;
    zap_ctx_make(&g->ctx, g->stack, g->stack_size, g_bootstrap);
    all_add(g);
    return g;
}

static void gfree(G *g) {
    all_remove(g);
    g->fn = NULL;
    g->arg = NULL;
    g->scope = NULL; /* drop the scope reference so a reused G starts clean */
    g->cancel_scope = NULL; /* #1398: likewise drop the lexical cancel scope */
    g->in_live = 0;
    g->severed = 0; /* #825: a reused G is not a severed orphan */
    g->coctx = NULL; /* #1237: drop context bindings so a reused G starts clean */
    /* Keep the stack buffer for reuse (size-classed free list, one class). */
    zap_np_lock(&g_free_mu);
    g->link = g_free_head;
    g_free_head = g;
    zap_np_unlock(&g_free_mu);
}

static void sched_gdone(void) {
    zap_np_lock(&g_live_mu);
    if (--g_live == 0) {
        pthread_cond_broadcast(&g_live_cv);
    }
    zap_np_unlock(&g_live_mu);
}

/* ---- scheduler init (lazy, on first spawn) -------------------------------- */
static pthread_once_t g_sched_once = PTHREAD_ONCE_INIT;

/* Container-aware CPU budget (#905, D-0176). Under a Kubernetes CFS CPU quota
 * (`resources.limits.cpu`) the cgroup limits CPU *time*, not *which cores*, so
 * `sysconf(_SC_NPROCESSORS_ONLN)` (and `nproc`, `/proc/cpuinfo`, even the
 * affinity mask) all report the NODE's core count, not the pod's budget — a Zap
 * service in a `cpu: 1000m` pod on a 16-core node would otherwise spin 16 worker
 * Ms for a 1-core budget (and any BLAS hand-off would over-thread the same way).
 * The effective budget is `min(online, affinity, ceil(cfs_quota/period))`.
 * These readers are file-based (no `_GNU_SOURCE` / `sched_getaffinity`, so the
 * portable / no-CPython and Windows builds still compile); a missing or
 * unlimited source returns -1 (ignored in the min). */

/* ceil(quota/period) as a CPU count, or -1 for unlimited / invalid. */
static long zap_cpu_quota_ncpu(long quota, long period) {
    if (quota <= 0 || period <= 0) {
        return -1; /* v1 quota == -1 (and 'max' in v2) map here: unlimited */
    }
    long n = (quota + period - 1) / period;
    return n < 1 ? 1 : n;
}

/* Parse a cgroup v2 `cpu.max` line ("<quota> <period>" or "max [period]") into
 * a CPU count, or -1 if unlimited / unparseable. */
static long zap_parse_cpu_max(const char *s) {
    while (*s == ' ' || *s == '\t') {
        s++;
    }
    if (strncmp(s, "max", 3) == 0) {
        return -1;
    }
    long q = 0, p = 0;
    if (sscanf(s, "%ld %ld", &q, &p) != 2) {
        return -1;
    }
    return zap_cpu_quota_ncpu(q, p);
}

/* First line of `path` into `buf`; 1 on success, 0 if unreadable. */
static int zap_read_first_line(const char *path, char *buf, size_t n) {
    FILE *f = fopen(path, "r");
    if (!f) {
        return 0;
    }
    char *r = fgets(buf, (int)n, f);
    fclose(f);
    return r != NULL;
}

/* The cgroup CPU quota as a CPU count, or -1 if unlimited / unknown. cgroup v2
 * (`cpu.max`) then v1 (`cpu.cfs_quota_us` / `cpu.cfs_period_us`). `ZAP_CPU_MAX`
 * overrides the v2 read (a v2-format string, e.g. "150000 100000" or "max") —
 * a diagnostic / testing seam and an escape hatch for non-standard mounts. */
static long zap_cgroup_ncpu(void) {
    const char *env = getenv("ZAP_CPU_MAX");
    if (env && *env) {
        return zap_parse_cpu_max(env);
    }
#if defined(__linux__)
    char buf[128];
    if (zap_read_first_line("/sys/fs/cgroup/cpu.max", buf, sizeof buf)) {
        return zap_parse_cpu_max(buf); /* cgroup v2 */
    }
    char qb[64], pb[64];
    if (zap_read_first_line("/sys/fs/cgroup/cpu,cpuacct/cpu.cfs_quota_us", qb, sizeof qb) &&
        zap_read_first_line("/sys/fs/cgroup/cpu,cpuacct/cpu.cfs_period_us", pb, sizeof pb)) {
        return zap_cpu_quota_ncpu(atol(qb), atol(pb)); /* cgroup v1 */
    }
#endif
    return -1;
}

/* The CPU affinity count from `/proc/self/status` `Cpus_allowed_list`
 * (a comma-separated list of single CPUs and `a-b` ranges, the cpuset case), or
 * -1 if unavailable. File-based so it needs no `_GNU_SOURCE`. */
static long zap_affinity_ncpu(void) {
#if defined(__linux__)
    FILE *f = fopen("/proc/self/status", "r");
    if (!f) {
        return -1;
    }
    char line[512];
    long count = -1;
    while (fgets(line, sizeof line, f)) {
        if (strncmp(line, "Cpus_allowed_list:", 18) != 0) {
            continue;
        }
        count = 0;
        char *p = line + 18;
        while (*p) {
            while (*p == ' ' || *p == '\t') {
                p++;
            }
            if (*p < '0' || *p > '9') {
                p++;
                continue;
            }
            long a = strtol(p, &p, 10);
            long b = a;
            if (*p == '-') {
                p++;
                b = strtol(p, &p, 10);
            }
            if (b >= a) {
                count += (b - a + 1);
            }
            while (*p && *p != ',') {
                p++;
            }
            if (*p == ',') {
                p++;
            }
        }
        break;
    }
    fclose(f);
    return count;
#else
    return -1;
#endif
}

/* The parallelism knob (ticket #172): env var `MAXPROCS` sets the number of
 * worker Ms (== Ps). Dropped the `ZAP_` prefix and the GOMAXPROCS-analogue
 * naming — it is simply `MAXPROCS`, our term. `zap_runtime_maxprocs()` exposes
 * the effective value to Zap. Default: the online hardware-thread count, clamped
 * DOWN to a cgroup CFS quota / cpuset affinity when present (container-aware,
 * #905 / D-0176) so a Zap service does not over-thread under a k8s CPU limit. */
static int zap_maxprocs(void) {
    const char *e = getenv("MAXPROCS");
    if (e) {
        long n = atol(e);
        if (n >= 1 && n <= 1024) {
            return (int)n;
        }
    }
#if defined(ZAP_PLATFORM_WINDOWS)
    SYSTEM_INFO si;
    GetSystemInfo(&si);
    long eff = (long)si.dwNumberOfProcessors;
#else
    long eff = sysconf(_SC_NPROCESSORS_ONLN);
    if (eff < 1) {
        eff = 1;
    }
    long quota = zap_cgroup_ncpu();
    if (quota >= 1 && quota < eff) {
        eff = quota;
    }
    long aff = zap_affinity_ncpu();
    if (aff >= 1 && aff < eff) {
        eff = aff;
    }
#endif
    if (eff < 1) {
        eff = 1;
    }
    if (eff > 256) {
        eff = 256;
    }
    return (int)eff;
}

/* ===========================================================================
 * Async (signal-based) preemption — Go 1.14 model (ticket #172, D-0008/0005)
 * ---------------------------------------------------------------------------
 * v1 was cooperative: a tight, allocation-free, yield-free CPU loop could
 * monopolize its M, starve peer coroutines, and (under the precise collector)
 * stall a pending stop-the-world GC. Preemption closes that gap WITHOUT a
 * per-iteration codegen poll (the rejected "back-edge polling" option):
 *
 *   - A dedicated MONITOR thread samples each worker M's `schedtick` every
 *     ~10 ms. An M whose tick is unchanged across an interval has run the SAME
 *     coroutine for the whole slice (any park/yield bumps the tick via
 *     switch_to_g); the monitor sets `m->preempt` and sends it SIGURG.
 *   - The SIGURG handler runs ON the target worker thread. How it yields reuses
 *     the collector's own safe-point machinery and so splits by collector:
 *       * PRECISE (gc-immix): the handler only records the request; the yield
 *         happens at the next `zap_safepoint()` (already emitted at function
 *         entry and loop back-edges for the GC — FORK 4a), where the shadow
 *         chain is consistent and parking is provably GC-safe. This is exactly
 *         the "reuse the precise-GC safepoint/stackmap machinery" the design
 *         calls for; a tight compiled loop reaches a safepoint within one
 *         iteration.
 *       * CONSERVATIVE (gc-boehm): there is no cooperative safepoint poll, but
 *         the collector scans every coroutine's saved context + green stack
 *         conservatively, so a coroutine preempted at an arbitrary instruction
 *         is still GC-safe. The handler therefore switches immediately
 *         (`copreempt`), provided the coroutine holds no runtime lock / is not
 *         mid-allocation (`no_preempt == 0`); otherwise it defers and the
 *         monitor retries on the next interval. The `no_preempt` guard covers
 *         the one lock a non-parking compute loop can touch (the allocator) plus
 *         channel/sync fast paths, so a switched-in sibling never deadlocks on a
 *         lock the preempted coroutine still holds.
 *   - A preempted coroutine is requeued on the GLOBAL run queue (`copreempt`),
 *     behind its peers, so it cannot immediately re-grab its M.
 *
 * LockOSThread-pinned coroutines (below) run on a dedicated M and are never
 * flagged (the monitor skips `dedicated` Ms) — they own their thread outright.
 * The subsystem is lazy: the monitor starts with the scheduler (first spawn), so
 * non-concurrent programs pay nothing.
 * =========================================================================== */
#define ZAP_PREEMPT_SLICE_NS 10000000L /* ~10 ms time slice before preemption   */
static pthread_t g_monitor_thread;
static int g_monitor_started = 0;
static void copreempt(void); /* fwd (scheduler yield, defined below)            */

#if defined(ZAP_PLATFORM_WINDOWS)
/* Serializes the monitor's SuspendThread hijack against bdwgc's own
 * stop-the-world SuspendThread (ticket #197 Q5): the monitor holds it across a
 * preempt attempt, and the Boehm STW event bracket (below) holds it PRE..POST, so
 * the two never suspend a worker concurrently. A real mutex, not the racy flag
 * the POSIX path uses — Windows has no signal-mask serialization. */
static pthread_mutex_t g_preempt_stw_mu = PTHREAD_MUTEX_INITIALIZER;
#endif

#ifndef ZAP_GC_IMMIX
/* Boehm stop-the-world guard (ticket #172; ordering hardened for #693/#213,
 * D-0120). Boehm's STW suspends threads with a signal and expects a suspended
 * thread to stay put; an async-preemption switch fired on a thread Boehm is
 * stopping would move it out from under the collector. `GC_set_on_collection_event`
 * brackets STW: the flag is set BEFORE any thread is suspended (PRE_STOP_WORLD) and
 * cleared only after all resume (POST_START_WORLD), so a signal handler that
 * re-reads it stays out of a collection.
 *
 * The flag is accessed ONLY through `__atomic` with seq-cst ordering (never plain
 * `volatile`, which the prior form used). `volatile` orders nothing across threads:
 * on a weak-memory arch (aarch64, #213) the collector's store here and a worker's
 * load in the preempt/prof handler have no happens-before, so the handler could
 * observe a stale 0 after STW had already begun and switch a thread out from under
 * the collector — the memory-ordering half of the #693 TOCTOU. The release store
 * below, paired with the acquire loads in `zap_preempt_handler` / the SIGPROF
 * sampler, closes that half: once PRE_STOP_WORLD returns (before any suspend), a
 * later handler load is guaranteed to see 1. The check->act residual (STW begins
 * AFTER a handler's load but BEFORE its swap finishes) is left as a benign
 * fairness window, not a correctness lock — see the handler for why that residual
 * is GC-root-safe (D-0117 invariant) and why POSIX needs no Windows-style mutex.
 *
 * On Windows the preempt path is a monitor-side thread hijack (no in-thread signal
 * handler to re-read a flag), so the bracket ALSO acquires/releases
 * `g_preempt_stw_mu` — the monitor holds that same mutex across a hijack, which is
 * the real serialization against bdwgc's SuspendThread-based STW (Q5). */
static sig_atomic_t g_boehm_in_stw = 0; /* read/written only via __atomic seq-cst */
static void zap_boehm_gc_event(GC_EventType e) {
    if (e == GC_EVENT_PRE_STOP_WORLD) {
#if defined(ZAP_PLATFORM_WINDOWS)
        pthread_mutex_lock(&g_preempt_stw_mu);
#endif
        __atomic_store_n(&g_boehm_in_stw, 1, __ATOMIC_SEQ_CST);
    } else if (e == GC_EVENT_POST_START_WORLD) {
        __atomic_store_n(&g_boehm_in_stw, 0, __ATOMIC_SEQ_CST);
#if defined(ZAP_PLATFORM_WINDOWS)
        pthread_mutex_unlock(&g_preempt_stw_mu);
#endif
    }
}
#endif
static void cosched(void);   /* fwd (cooperative yield, defined below)          */
void zap_sched_init(int64_t n_threads); /* fwd (defined below)                  */

/* Coalesced safepoint-poll word (#860, D-0155). The inlined back-edge poll (#568,
 * D-0144) used to load THREE separate `volatile int` globals every iteration —
 * `zap_gc_wanted`, `zap_collecting` (both in zapgc.inc.c) and `zap_preempt_any`
 * (here) — OR them, and branch to the out-of-line `zap_safepoint` slow path when
 * any was set. On `loop_sum`'s 30M-iteration tight loop that is 90M loads of
 * globals that are almost always zero (#857 register-promotes the loop locals, so
 * these three poll loads became the visible remaining per-iteration cost). They
 * are now three BIT LANES of ONE `volatile uint32_t`, so the poll is a single
 * `load volatile i32` + `icmp ne 0` + branch (see `Cg::gc_safepoint`).
 *
 * Placement, frequency, volatile semantics (so #857's `-O2` still cannot hoist
 * the load out of the loop) and the opaque `zap_safepoint` slow path are ALL
 * unchanged — only the flag ENCODING changed. A coalesced-word false positive
 * (any lane set) is the same harmless extra slow-path visit as before: the slow
 * path re-checks the precise per-M preempt latch and the GC handshake.
 *
 * The three lanes have three INDEPENDENT writers — the allocator sets GC_WANTED
 * (zapgc.inc.c), the collector sets/clears COLLECTING and clears GC_WANTED, and
 * the fairness monitor republishes PREEMPT every ~10 ms tick — so a writer must
 * not clobber another writer's lane. Set/clear are therefore ATOMIC bit RMW
 * (`__atomic_fetch_or`/`__atomic_fetch_and`), never a plain store that would
 * load-modify-store the whole word. RELAXED ordering suffices: these are advisory
 * flags whose slow path re-checks the precise state under `zap_stw_mu`, exactly
 * as the old separate flags did (`m->preempt` is itself a RELAXED latch, #213 /
 * D-0121). Reads are a RELAXED atomic load of the whole word masked to the lane —
 * a single aligned 32-bit load, the same cost as the old per-flag read.
 *
 * Exported (external linkage) so codegen's inline poll loads the symbol as an
 * ordinary external `i32`, like the old flags. Defined on BOTH builds because the
 * monitor (shared) publishes the PREEMPT lane; under Boehm the GC lanes are
 * unused and compiled code never reads the word (Boehm preempts via a direct
 * signal switch). */
volatile uint32_t zap_safepoint_flags = 0;
#define ZAP_SP_GC_WANTED 0x1u  /* a collection is due (set by alloc)        */
#define ZAP_SP_COLLECTING 0x2u /* a collection is in progress               */
#define ZAP_SP_PREEMPT 0x4u    /* some M has a pending fairness preemption   */

/* Lane accessors over `zap_safepoint_flags`. `zap_sp_test(mask)` is true when ANY
 * bit of `mask` is set, so a combined check like the old `zap_gc_wanted ||
 * zap_collecting` is one masked load: `zap_sp_test(ZAP_SP_GC_WANTED |
 * ZAP_SP_COLLECTING)`. Set/clear are atomic RMW so a concurrent writer of another
 * lane is never lost. */
static inline int zap_sp_test(uint32_t mask) {
    return (__atomic_load_n(&zap_safepoint_flags, __ATOMIC_RELAXED) & mask) != 0;
}
static inline void zap_sp_set(uint32_t lane) {
    __atomic_fetch_or(&zap_safepoint_flags, lane, __ATOMIC_RELAXED);
}
static inline void zap_sp_clear(uint32_t lane) {
    __atomic_fetch_and(&zap_safepoint_flags, ~lane, __ATOMIC_RELAXED);
}

#if defined(ZAP_PLATFORM_POSIX)
/* SIGURG handler: the preemption point. Installed process-wide; only acts on a
 * worker thread that is currently running a (non-pinned) coroutine. */
/* I#891 / I#223 defense in depth: is the interrupted instruction inside THIS
 * program's own text (the Zap-generated code and the runtime, which are linked into
 * the executable)? If not, the signal landed inside libgc, libc, the dynamic loader
 * or the vdso — code that may hold the allocator lock or other thread-affine state
 * (the collector's thread-local free lists, mutexes whose owner is the OS thread),
 * and switching the coroutine away THERE lets the next coroutine on this thread
 * corrupt or deadlock on it. A 32-core aarch64 re-run measured the effect: no
 * preemption unless the PC is in the executable's text took a ~1.5% failure rate to
 * 0/4500. The no-preempt windows (zap_np_*) are the precise guard; this is the
 * catch-all for libc/libgc code reached on paths nobody wrapped. A declined
 * preemption keeps `m->preempt` latched and the monitor re-signals, so fairness only
 * waits for the next tick. Linux x86_64/aarch64 only; elsewhere it always allows. */
#ifndef ZAP_GC_IMMIX /* only the Boehm async-preemption branch consults it */
#if defined(__linux__) && (defined(__x86_64__) || defined(__aarch64__))
/* WEAK: when the runtime is built as a shared object (the REPL `dlopen`s it, and
 * `-fPIC` builds exist) the linker does not provide `__executable_start`, and a strong
 * reference would make the load fail ("undefined symbol"). Missing bounds mean we
 * cannot tell "program text" from "library text", so preemption is simply allowed
 * (the no-preempt windows remain the precise guard). */
extern char __executable_start __attribute__((weak));
extern char etext __attribute__((weak));
static int zap_pc_in_program_text(void *uc) {
    if (&__executable_start == NULL || &etext == NULL) {
        return 1;
    }
    ucontext_t *u = (ucontext_t *)uc;
#if defined(__x86_64__)
    uintptr_t pc = (uintptr_t)u->uc_mcontext.gregs[16]; /* REG_RIP (needs _GNU_SOURCE by name) */
#else
    uintptr_t pc = (uintptr_t)u->uc_mcontext.pc;
#endif
    return pc >= (uintptr_t)&__executable_start && pc < (uintptr_t)&etext;
}
#else
static int zap_pc_in_program_text(void *uc) {
    (void)uc;
    return 1;
}
#endif
#endif /* !ZAP_GC_IMMIX */

static void zap_preempt_handler(int sig, siginfo_t *info, void *uc) {
    (void)sig;
    (void)info;
    M *m = cur_m;
    if (!m || !m->current) {
        return; /* main/scheduler/idle thread: nothing to preempt */
    }
    if (m->current->locked_m) {
        return; /* a pinned coroutine owns its M — never fairness-preempt it */
    }
    /* observed at the next safepoint (precise GC); relaxed atomic — advisory
     * latch, no payload, and async-signal-safe (#213, D-0121) */
    __atomic_store_n(&m->preempt, 1, __ATOMIC_RELAXED);
#ifndef ZAP_GC_IMMIX
    /* Conservative GC: switch at the interrupted point directly — but ONLY when
     * we actually interrupted the coroutine running on its green stack. The
     * signal can also land while this worker is on its NATIVE stack inside the
     * scheduler (switch_to_g has set m->current but not yet swapped the context
     * in, or is just back from a swap): switching there would clobber the
     * coroutine's saved context. Detect by testing the interrupted stack pointer
     * against the green-stack range. Also require no runtime lock / allocation to
     * be held (no_preempt); otherwise defer and let the monitor re-signal.
     *
     * The STW guard (`g_boehm_in_stw`) is read LAST — after the cheap SP/no_preempt
     * checks — via a seq-cst acquire load, so the check->act window (the span
     * between seeing "no STW" and committing to the swap) is the few instructions
     * before `copreempt`, and the read is correctly ordered against the release
     * store in `zap_boehm_gc_event` (so a weak-memory arch cannot see a stale 0
     * after STW began — #693/#213, D-0120). If STW nonetheless begins inside that
     * residual window, the swap is still GC-root-safe: the registers live at the
     * suspend are captured by bdwgc's STW register snapshot, and the coroutine's
     * green stack is scanned conservatively through g_all regardless of which
     * stack bottom the collector read (the same invariant that makes the lock-free switch-path
     * bottom update safe, D-0117). The flag is thus a fairness belt-and-suspenders,
     * not a correctness lock. POSIX deliberately does NOT mirror Windows'
     * `g_preempt_stw_mu` here: `pthread_mutex_lock` is not async-signal-safe, and a
     * lock held across a stack swap that resumes on a different coroutine could
     * never be released on this flow. */
    {
        G *g = m->current;
        char probe;
        char *sp = &probe;
        char *lo = (char *)g->stack;
        char *hi = lo + g->stack_size;
        if ((uintptr_t)sp >= (uintptr_t)lo + ZAP_STACK_REDZONE && sp < hi && g->no_preempt == 0 && zap_pc_in_program_text(uc) &&
            !__atomic_load_n(&g_boehm_in_stw, __ATOMIC_SEQ_CST)) {
            __atomic_store_n(&m->preempt, 0, __ATOMIC_RELAXED);
            copreempt();
        }
    }
#endif
}
#endif /* ZAP_PLATFORM_POSIX */

/* The monitor loop: a plain OS thread (it never touches the GC heap, holds no
 * lock a collection needs, and blocks SIGURG on itself). Started with
 * GC_pthread_create so bdwgc accounts for it. */
static void *zap_monitor_main(void *arg) {
    (void)arg;
    zap_install_fault_thread();
#if defined(ZAP_PLATFORM_POSIX)
    sigset_t block;
    sigemptyset(&block);
    sigaddset(&block, SIGURG);
    pthread_sigmask(SIG_BLOCK, &block, NULL);
#endif
#if !defined(ZAP_PLATFORM_WINDOWS)
    /* `ZAP_PREEMPT_SLICE_US` shortens the preemption slice (default ~10 ms) so a
     * test can make the async-preemption signal land thousands of times more
     * often and exercise the park/exit/collect windows reliably (I#888, I#889).
     * A tuning/testing knob; unset or out of range (20 us .. 1 s) keeps the default. */
    long slice_ns = ZAP_PREEMPT_SLICE_NS;
    {
        const char *e = getenv("ZAP_PREEMPT_SLICE_US");
        if (e && *e) {
            long us = strtol(e, NULL, 10);
            if (us >= 20 && us < 1000000L) {
                slice_ns = us * 1000L;
            }
        }
    }
#endif
    for (;;) {
#if defined(ZAP_PLATFORM_WINDOWS)
        Sleep((DWORD)(ZAP_PREEMPT_SLICE_NS / 1000000L));
#else
        struct timespec ts;
        ts.tv_sec = 0;
        ts.tv_nsec = slice_ns;
        nanosleep(&ts, NULL);
#endif
        if (__atomic_load_n(&g_shutdown, __ATOMIC_RELAXED)) {
            break;
        }
        /* FFI-0 (#540) retake pass: reclaim any P stuck in P_SYSCALL past the
         * threshold (its owning M is inside a blocking C call) and hand it to an
         * idle/new M so the scheduler keeps running. Ps are a fixed set, so this
         * scans g_ps[0..g_nm). The CAS P_SYSCALL -> P_IDLE is the sole arbiter: if
         * it fails, zap_exitsyscall already reclaimed the P (fast rung a). Skipped
         * entirely when handoff is disabled (ZAP_FFI_HANDOFF=0). */
        if (zap_ffi_handoff_on()) {
            int64_t now = zap_mono_ns();
            int64_t thresh = zap_ffi_retake_ns();
            for (int i = 0; i < g_nm; i++) {
                P *p = &g_ps[i];
                if (__atomic_load_n(&p->status, __ATOMIC_ACQUIRE) != P_SYSCALL) {
                    continue;
                }
                int64_t since = __atomic_load_n(&p->syscall_since, __ATOMIC_RELAXED);
                if (now - since < thresh) {
                    continue;
                }
                int expected = P_SYSCALL;
                if (__atomic_compare_exchange_n(&p->status, &expected, P_IDLE,
                                                0, __ATOMIC_ACQ_REL,
                                                __ATOMIC_RELAXED)) {
                    handoffp(p);
                }
            }
        }
        /* OR of every M's preempt latch this tick, published to the PREEMPT lane of
         * `zap_safepoint_flags` after the scan so compiled code's inline poll sees a
         * pending preemption and clears it once all are consumed (#568, D-0144;
         * coalesced lane, #860, D-0155).
         *
         * FFI-0 (#540): worker Ms are now dynamic, so walk the registry g_allm
         * instead of the fixed g_ms[0..g_nm). The walk is lock-free: g_allm is
         * append-only during normal running (newm prepends with a RELEASE store;
         * nodes are freed only by zap_rt_join_all, which runs AFTER it joins this
         * monitor thread), so an ACQUIRE load of the head reaches a stable chain
         * and never walks freed memory. A syscalling M (in_syscall) is skipped:
         * its coroutine is not on-CPU, so fairness preemption does not apply (and
         * a spurious SIGURG could EINTR the blocking call). */
        int preempt_any = 0;
        for (M *m = __atomic_load_n(&g_allm, __ATOMIC_ACQUIRE); m;
             m = m->allm_next) {
            if (__atomic_load_n(&m->in_syscall, __ATOMIC_RELAXED)) {
                m->mon_last = __atomic_load_n(&m->schedtick, __ATOMIC_RELAXED);
                continue;
            }
            /* Read without a lock: `current` is only tested for non-NULL (the
             * handler re-checks on the worker thread), and `schedtick` is read
             * via a RELAXED atomic — a well-defined cross-thread load with no
             * ordering dependence, correct on weak-memory arches too (#213,
             * D-0121), not the prior plain `volatile` that relied on the access
             * happening to be atomic on the supported arch. */
            uint64_t tick = __atomic_load_n(&m->schedtick, __ATOMIC_RELAXED);
            if (m->current && tick == m->mon_last) {
                __atomic_store_n(&m->preempt, 1, __ATOMIC_RELAXED);
#if defined(ZAP_PLATFORM_WINDOWS)
                /* No SIGURG: hijack the worker directly. Snapshot the green-stack
                 * range of the coroutine we believe is running; zap_win_preempt_try
                 * re-validates RSP ∈ [lo,hi) and no_preempt AFTER suspending, so a
                 * stale read (the coroutine parked between here and the suspend) is
                 * declined, not mis-hijacked. Hold the STW mutex so this never races
                 * bdwgc's own SuspendThread (Q5). Skip pinned coroutines. */
                G *g = m->current;
                if (g && !g->locked_m && m->win_thread) {
                    uintptr_t lo = (uintptr_t)g->stack + ZAP_STACK_REDZONE;
                    uintptr_t hi = (uintptr_t)g->stack + g->stack_size;
                    pthread_mutex_lock(&g_preempt_stw_mu);
                    zap_win_preempt_try(m->win_thread, lo, hi, &g->no_preempt,
                                        &m->in_hijack);
                    pthread_mutex_unlock(&g_preempt_stw_mu);
                }
#elif defined(ZAP_GC_IMMIX)
                pthread_kill(m->thread, SIGURG);
#else
                /* gc-boehm (#710, D-0128): never deliver the async-preempt
                 * signal while a bdwgc stop-the-world is in progress. The monitor
                 * runs on its own thread; a SIGURG landing on a worker that the
                 * collector is mid-suspending races bdwgc's STW suspend/ack
                 * handshake (observed hang: `main` spinning in GC_generic_malloc_many
                 * with every worker parked in bdwgc's suspend handler), and the
                 * handler's copreempt stack-swap can move a mutator out from under
                 * the collector during mark (the MPSC queue-node use-after-free:
                 * `unwrap on an Optional.None value`). The in-handler guard added
                 * for #693/#213 (D-0120) re-reads `g_boehm_in_stw` before copreempt,
                 * but the monitor itself did not, so it kept firing INTO a running
                 * collection — this gate closes that at the source. immix has no
                 * signal-based STW, so its branch above is unchanged. Causation was
                 * proven on a 32-vCPU x86 box: neutering this signal ran the coro
                 * stress 800+ iters clean vs. hang/crash at ~iter 100 with it on
                 * (MAXPROCS=64, GC_FREE_SPACE_DIVISOR=3). */
                if (!__atomic_load_n(&g_boehm_in_stw, __ATOMIC_SEQ_CST)) {
                    pthread_kill(m->thread, SIGURG);
                }
#endif
            }
            m->mon_last = tick;
            preempt_any |= __atomic_load_n(&m->preempt, __ATOMIC_RELAXED);
        }
        /* Publish the PREEMPT lane (#568, #860). The monitor is the sole writer of
         * THIS lane, but the GC lanes of the shared word are written concurrently
         * by the allocator and collector, so the lane is updated via an atomic RMW
         * (not a whole-word store that would clobber a concurrent GC-lane write). A
         * just-flagged M (set above in this same scan) is included, and the lane
         * drops to 0 only on a tick where every latch reads 0 — i.e. nothing is
         * genuinely pending. */
        if (preempt_any) {
            zap_sp_set(ZAP_SP_PREEMPT);
        } else {
            zap_sp_clear(ZAP_SP_PREEMPT);
        }
    }
    return NULL;
}

/* Install the preemption primitive once. POSIX: the SIGURG handler (no SA_ONSTACK
 * — the handler must run on the coroutine's own green stack so a copreempt switch
 * saves/restores it with the coroutine's context). Windows: point the A3 hijack
 * trampoline at copreempt (the monitor does the suspend/redirect). Idempotent. */
static void zap_preempt_install(void) {
#if defined(ZAP_PLATFORM_WINDOWS)
    zap_win_preempt_target = copreempt;
#else
    struct sigaction sa;
    memset(&sa, 0, sizeof sa);
    sa.sa_sigaction = zap_preempt_handler;
    sa.sa_flags = SA_SIGINFO | SA_RESTART;
    sigemptyset(&sa.sa_mask);
    sigaction(SIGURG, &sa, NULL);
#endif
}

/* =====================  LockOSThread (ticket #172)  ========================
 * `runtime.lock_os_thread()` pins the calling coroutine to a dedicated OS
 * thread (its own M) until the matching `runtime.unlock_os_thread()`: no other
 * coroutine runs on that thread, and the coroutine always resumes on it (across
 * channel parks too). It is the Go `runtime.LockOSThread` analogue — for C
 * libraries that keep thread-local state and for long jobs that want off the
 * shared pool — and the substrate the later threading-compat library reuses.
 *
 * Mechanism: a dedicated M runs a single pinned coroutine via a private slot
 * (`ded_g`/`ded_runnable`), bypassing the work-stealing pool; `sched_enqueue`
 * routes a pinned coroutine back to it. The dedicated M is excluded from
 * fairness preemption (not in `g_ms[]`, and `locked_m != NULL` short-circuits
 * `copreempt`), still polls GC safepoints, and tears down when the coroutine
 * unlocks or finishes. `lock_depth` makes nested lock/unlock balance. */
static pthread_mutex_t g_ded_mu = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t g_ded_cv = PTHREAD_COND_INITIALIZER;
static int64_t g_ded_live = 0; /* dedicated Ms not yet torn down (join barrier) */

static void *dedicated_worker_main(void *arg) {
    M *m = (M *)arg;
    cur_m = m;
    zap_install_fault_thread();
    struct GC_stack_base sb;
    (void)GC_get_my_stackbottom(&sb);
    m->native_sb = sb;
    zap_mutator_register();
#if defined(ZAP_PLATFORM_POSIX)
    /* A pinned coroutine is not fairness-preempted, so keep SIGURG blocked on
     * the dedicated thread (it still participates in GC via safepoints). */
    sigset_t block;
    sigemptyset(&block);
    sigaddset(&block, SIGURG);
    pthread_sigmask(SIG_BLOCK, &block, NULL);
#endif
    for (;;) {
        zap_enter_blocking(); /* idle: GC-safe, no un-flushed roots */
        zap_np_lock(&m->ded_mu);
        while (!m->ded_runnable && !m->ded_stop) {
            pthread_cond_wait(&m->ded_cv, &m->ded_mu);
        }
        int stop = m->ded_stop && !m->ded_runnable;
        m->ded_runnable = 0;
        zap_np_unlock(&m->ded_mu);
        if (stop) {
            zap_leave_blocking();
            break;
        }
        zap_leave_blocking();
        G *g = m->ded_g;
        switch_to_g(m, g);
        /* switch_to_g handled the outcome: a park/yield re-routed the coroutine
         * back to us (locked) or to the shared pool (unlocked); death reclaimed
         * it. We own this thread only while the coroutine is still pinned here. */
        if (g->state == G_DEAD || g->locked_m != m) {
            break;
        }
    }
    /* Mark GC-safe before leaving so a collection in flight never waits on this
     * now-exiting thread, then drop our mutator node (precise GC). */
    zap_enter_blocking();
    zap_mutator_unregister();
    if (m->ded_joinable) {
        zap_np_lock(&g_ded_mu);
        if (--g_ded_live == 0) {
            pthread_cond_broadcast(&g_ded_cv);
        }
        zap_np_unlock(&g_ded_mu);
    }
    free(m);
    return NULL;
}

/* Pin the calling coroutine to a fresh dedicated M. `joinable` selects the
 * program-exit barrier: 1 (LockOSThread, #172) counts the dedicated M in
 * `g_ded_live` so `zap_rt_join_all` waits for it; 0 (threading-compat, #175)
 * leaves it out of `g_ded_live` — non-daemon threads are instead awaited via
 * `g_live` (registered synchronously in `Thread.start`), and daemon threads are
 * awaited by nothing, so neither blocks exit through this M. */
static void dedicated_pin(int joinable) {
    M *m = cur_m;
    if (!m || !m->current) {
        return; /* not on a coroutine (e.g. main): no-op, like Go on g0 */
    }
    G *g = m->current;
    if (g->locked_m) {
        g->lock_depth++;
        return; /* already pinned: nest */
    }
    M *d = (M *)calloc(1, sizeof(M));
    if (!d) {
        return;
    }
    d->dedicated = 1;
    d->ded_joinable = joinable;
    d->p = NULL; /* no work-stealing P: only ever runs this one coroutine */
    pthread_mutex_init(&d->ded_mu, NULL);
    pthread_cond_init(&d->ded_cv, NULL);
    d->ded_g = g;
    if (joinable) {
        zap_np_lock(&g_ded_mu);
        g_ded_live++;
        zap_np_unlock(&g_ded_mu);
    }
    if (zap_gc_pthread_create(&d->thread, NULL, dedicated_worker_main, d) != 0) {
        if (joinable) {
            zap_np_lock(&g_ded_mu);
            g_ded_live--;
            zap_np_unlock(&g_ded_mu);
        }
        free(d);
        return;
    }
    zap_gc_pthread_detach(d->thread); /* self-cleaning; joined via the chosen barrier */
    g->lock_depth = 1;
    g->locked_m = d;
    /* Yield: switch_to_g on the current worker will route us (locked_m set) to
     * the dedicated M, where we resume. From here on this coroutine runs only
     * on `d`. */
    cosched();
}

/* `runtime.lock_os_thread()` — pin the calling coroutine to a dedicated M. */
void zap_runtime_lock_os_thread(void) { dedicated_pin(1); }

/* `threading._pin()` (#175) — pin a threading-compat Thread's coroutine to a
 * dedicated OS thread that is NOT counted in the LockOSThread join barrier.
 * Unpinned by the shared `zap_runtime_unlock_os_thread`. */
void zap_threading_pin(void) { dedicated_pin(0); }

/* `runtime.unlock_os_thread()` — release the pin (balances nested locks). */
void zap_runtime_unlock_os_thread(void) {
    M *m = cur_m;
    if (!m || !m->current) {
        return;
    }
    G *g = m->current;
    if (!g->locked_m || g->lock_depth == 0) {
        return; /* not pinned: no-op */
    }
    if (--g->lock_depth > 0) {
        return; /* still nested */
    }
    M *d = g->locked_m;
    g->locked_m = NULL;
    /* Yield: switch_to_g on the dedicated M sees locked_m == NULL, routes us to
     * the shared pool, then (coroutine no longer pinned here) tears `d` down. */
    cosched();
    (void)d;
}

/* ===========================================================================
 * FFI-0 P-handoff primitive (#540) — zap_entersyscall / zap_exitsyscall
 * ===========================================================================
 * Bracket a synchronous blocking C call made on a coroutine's green stack. They
 * layer on the GC-safe zap_enter_blocking / zap_leave_blocking bracket (so the
 * blocked OS thread is a safe point for the collector) and additionally mark the
 * M's P eligible for monitor retake, so the scheduler keeps running other
 * coroutines on another M while this one blocks in the kernel.
 *
 * These run ON the coroutine's green stack, ON the M executing it; the M's
 * scheduler context stays frozen inside switch_to_g for the whole call. A
 * LockOSThread-pinned coroutine (g->locked_m) and a run with handoff disabled
 * (ZAP_FFI_HANDOFF=0) take ONLY the GC-safe bracket — no P is handed off (the
 * pinned coroutine must resume on its own M).
 *
 * Scope note (FFI-0): this is the scheduler primitive and is reached in this PR
 * only via the runtime._syscall_sleep_ns test hook; the existing
 * zap_enter_blocking callers (os_fs/net_http/time) are NOT upgraded here, and
 * wiring it to real extern C calls is FFI-3. It guarantees only that the
 * scheduler stays live and the blocked thread is GC-safe — it does NOT make a
 * Zap pointer handed to C safe across a moving collection (FFI-3/FFI-4 pinning).
 */
void zap_entersyscall(void) {
#if defined(ZAP_GC_IMMIX)
    /* FFI-11a (#2281): while a conservatively-scanned arena is open, DON'T become
     * GC-safe for an `extern` C call — stay fully ACTIVE so a collection requested
     * by another coroutine waits for this C call to return and the coroutine to
     * reach a safepoint, at which point the arena is QUIESCENT and the STW
     * conservative scan is race-free. The decision is LATCHED here and read in
     * zap_exitsyscall, so the pair stays balanced even if `zap_ffi_scan_active`
     * changes mid-call. Byte-identical when unarmed (the global is 0: one relaxed
     * load, predicted not-taken). Boehm needs none of this — its STW already scans
     * C stacks/registers. */
    {
        M *mi = cur_m;
        if (__atomic_load_n(&zap_ffi_scan_active, __ATOMIC_RELAXED) > 0 && mi && mi->current) {
            /* The latch lives on the COROUTINE (`G.ffi_syscall_inhibit`), which is
             * migration-invariant — we stay ACTIVE so the coroutine does not hand
             * off its P and cannot migrate during the call anyway, but the G field
             * is the correct carrier regardless (I#891: a raw `__thread` would be
             * unsound). A thread with no current coroutine is not inside a
             * `with arena` C call, so it holds no scanned-arena pointer and simply
             * takes the normal GC-safe boundary below. */
            mi->current->ffi_syscall_inhibit = 1;
            return; /* stay ACTIVE; no GC-safe transition, no P hand-off */
        }
    }
#endif
    /* Read the COROUTINE identity first: `g` is migration-invariant (it is this
     * coroutine whichever M runs it), whereas `cur_m`/`m->p` are M-specific. On
     * gc-boehm an async preemption (copreempt) could migrate us between reads, so
     * we pin with no_preempt BEFORE touching anything M-specific, then re-read the
     * M fresh. immix never copreempts. */
    M *m0 = cur_m;
    if (!m0 || !m0->current) {
        zap_enter_blocking(); /* not on a coroutine (e.g. main): GC-safe only */
        return;
    }
    G *g = m0->current;
    /* No async preemption across this reattach-critical section: a boehm
     * copreempt would otherwise migrate the coroutine off this M (its PC is in
     * program text and SP in the green stack), stranding the cached `m`/`m->p`
     * writes below on the wrong M (the I#869 stale-TLS class). Cleared before the
     * C call runs; the call itself is safe (its PC is in libc, and in_syscall
     * makes the monitor skip this M). */
    g->no_preempt = 1;
    M *m = cur_m; /* fresh now that no_preempt pins us to this M */
    P *p = m->p;
    if (g->locked_m || !p || !zap_ffi_handoff_on()) {
        /* Pinned (resume-on-own-M), no P, or handoff off: GC-safe bracket only.
         * exitsyscall detects this path by m->oldp staying NULL. */
        g->no_preempt = 0;
        zap_enter_blocking();
        return;
    }
    m->oldp = p;
    __atomic_store_n(&m->in_syscall, 1, __ATOMIC_RELAXED);
    __atomic_store_n(&p->syscall_since, zap_mono_ns(), __ATOMIC_RELAXED);
    /* Become GC-safe BEFORE publishing the P as retakeable: once the monitor can
     * hand our P to a rescue M, that M may trigger a collection, and
     * zap_collect_now waits for every ACTIVE mutator — so this M must already be
     * BLOCKED or the collector would wait forever on a thread about to block in
     * the kernel. zap_enter_blocking also flushes our shadow head into g (g is in
     * g_all), so the coroutine's roots stay visible while it is blocked. */
    zap_enter_blocking();
    /* Only this M reads its own m->p (audited for NULL-tolerance elsewhere), so
     * clearing it here races nobody; the status RELEASE store is the publish that
     * the monitor's ACQUIRE load of p->status synchronizes with. */
    m->p = NULL;
    __atomic_store_n(&p->status, P_SYSCALL, __ATOMIC_RELEASE);
    g->no_preempt = 0;
}

void zap_exitsyscall(void) {
    M *m = cur_m;
#if defined(ZAP_GC_IMMIX)
    /* FFI-11a (#2281): undo a GC-synchronous C call latched in zap_entersyscall.
     * Read the LATCH (never re-read `zap_ffi_scan_active`, which may have changed),
     * so enter/exit stay balanced: we did nothing on entry, so we undo nothing. */
    if (m && m->current && m->current->ffi_syscall_inhibit) {
        m->current->ffi_syscall_inhibit = 0;
        return;
    }
#endif
    if (!m || !m->current) {
        zap_leave_blocking();
        return;
    }
    G *g = m->current;
    P *p = m->oldp;
    if (g->locked_m || !p || !zap_ffi_handoff_on()) {
        /* Mirror of entersyscall's GC-safe-only path (p == NULL when handoff was
         * skipped). */
        zap_leave_blocking();
        return;
    }
    /* No async preemption across the reacquire (same stale-TLS reason as
     * entersyscall): a boehm copreempt here would migrate the coroutine off this
     * M mid-reattach and corrupt the `m->p` writes below. Held through rung (c)'s
     * g_enter_switch_out (which re-asserts it) and cleared by switch_to_g after
     * the swap; rungs (a)/(b) clear it before returning to Zap. in_syscall is
     * cleared only after no_preempt is set, so a monitor tick in between cannot
     * copreempt. */
    g->no_preempt = 1;
    __atomic_store_n(&m->in_syscall, 0, __ATOMIC_RELAXED);
    /* (a) Fast reacquire: the monitor has not retaken our P. The CAS is the sole
     * ownership arbiter — if it fails, handoffp already claimed the P. */
    int expected = P_SYSCALL;
    if (__atomic_compare_exchange_n(&p->status, &expected, P_RUNNING, 0,
                                    __ATOMIC_ACQ_REL, __ATOMIC_RELAXED)) {
        m->p = p;
        m->oldp = NULL;
        g->no_preempt = 0;
        zap_leave_blocking(); /* wait out any in-flight GC before resuming Zap */
        return;               /* continue the coroutine on this same M */
    }
    /* Our P was retaken. (b) Reacquire any idle P from g_pidle. */
    m->oldp = NULL;
    zap_np_lock(&g_sched_mu);
    P *idle = pidle_get_locked();
    if (idle) {
        __atomic_store_n(&idle->status, P_RUNNING, __ATOMIC_RELEASE);
    }
    zap_np_unlock(&g_sched_mu);
    if (idle) {
        m->p = idle;
        g->no_preempt = 0;
        zap_leave_blocking();
        return;
    }
    /* (c) No P available: hand the coroutine to the scheduler and park this M.
     * Go ACTIVE, then swap back to this M's frozen scheduler context exactly like
     * a cooperative yield (cosched). switch_to_g's tail sees G_RUNNABLE and
     * enqueues g — to the GLOBAL runq, since m->p == NULL — then wakep, and
     * returns to worker_main, which (m->p == NULL) parks the M for a new P. The
     * coroutine resumes later on whatever M next runs it; the stale-TLS contract
     * (I#869/I#891) applies, so NOTHING below the swap may read the cached `m`.
     * The enqueue happens only AFTER the swap completes (the coroutine is off its
     * green stack), so no other M can run it concurrently. no_preempt stays 1
     * (set above) across the swap and is cleared by switch_to_g on resume. */
    zap_leave_blocking();
    g_enter_switch_out(g); /* I#889: non-preemptible across the state store->swap */
    g->state = G_RUNNABLE;
    zap_ctx_swap(&g->ctx, &m->sched_ctx);
    /* Resumed on a (possibly different) M; switch_to_g restored everything. */
}

/* FFI-0 (#540) test hook: a simulated synchronous blocking C call, used by the
 * stress goldens to exercise P-handoff without a real extern C call (that is
 * FFI-3). Brackets a nanosleep in the handoff primitive. Underscore-internal,
 * exposed as runtime._syscall_sleep_ns(ns); the sole caller of the primitive in
 * this PR. */
void zap_runtime_syscall_sleep_ns(int64_t ns) {
    zap_entersyscall();
    if (ns > 0) {
#if defined(ZAP_PLATFORM_WINDOWS)
        Sleep((DWORD)(ns / 1000000LL));
#else
        struct timespec ts;
        ts.tv_sec = (time_t)(ns / 1000000000LL);
        ts.tv_nsec = (long)(ns % 1000000000LL);
        nanosleep(&ts, NULL);
#endif
    }
    zap_exitsyscall();
}

/* ===========================================================================
 * C FFI pin / root tables + buffer accessors (FFI-3, #543)
 * ===========================================================================
 * The GC side of the C-call contract (docs/design/c-ffi.md §2.2). A Zap heap
 * buffer whose address escapes into C must not MOVE under the precise moving
 * collector (Rule 1 — PIN), and a Zap pointer C retains across a safepoint must
 * not be COLLECTED (Rule 2 — ROOT). Both are satisfied by the same primitive:
 * marking the object IN PLACE (`zap_gc_mark`) before any evacuation keeps it
 * live AND fixed (an already-marked object is never relocated, gc.inc.c §#120).
 *
 * `zap_ffi_pin`/`zap_ffi_root` record payloads in two tables that
 * `zap_ffi_mark_all` — registered as a GC root-fn, so it runs in the pin-pass
 * FIRST phase of `zap_mark_roots`, before evacuation — marks in place every
 * cycle. Backend split: under precise Immix the root-fn does the pinning; under
 * Boehm (non-moving, conservative) the tables are static data the collector
 * already scans, so nothing moves and nothing is prematurely freed — `zap_gc_mark`
 * is a no-op there and `zap_ffi_mark_all` is never called. The pin table is a
 * small fixed array (nested pins of one short-lived buffer; overflow raises
 * MemoryError). The ROOT table is dynamically grown and generation-tagged
 * (FFI-4, #544): retained handles may be numerous and long-lived, and a stale or
 * double `unroot` must be a safe no-op (see `zap_ffi_root`).
 *
 * Thread-safety: pin/unpin/root/unroot run on an ACTIVE mutator and take
 * `zap_ffi_mu`; none contains a safepoint, so no mutator is ever stopped holding
 * it, and the collector (STW) reads the tables with every mutator already
 * stopped. The lock is a leaf — a mutator takes only it; the root-fn takes it
 * while the collector already holds `zap_heap_mu`/`zap_groots_mu`, and nothing
 * takes those after `zap_ffi_mu`, so there is no cycle. The root table grows via
 * `realloc` under `zap_ffi_mu`; because the STW root-fn takes the same lock, a
 * grow can never race a scan. There is no truly concurrent collection today
 * (Immix is stop-the-world), so "release under concurrent collect" reduces to
 * this lock-ordering + STW argument plus the generation tag. */
#define ZAP_FFI_MAX 1024
static pthread_mutex_t zap_ffi_mu = PTHREAD_MUTEX_INITIALIZER;
static void *zap_ffi_pin_obj[ZAP_FFI_MAX];
static int64_t zap_ffi_pin_ref[ZAP_FFI_MAX]; /* refcount: nested pins of one buffer */
static int64_t zap_ffi_pin_n = 0;            /* count of occupied pin slots         */

/* Rooted-handle table (Rule 2), FFI-4 (#544): releasable, dynamically grown, and
 * generation-tagged. A handle id packs (slot index + 1) in the high 32 bits and
 * the slot's generation in the low 32 bits, so id >= 1 always. `zap_ffi_unroot`
 * clears a slot only when the id's generation still matches the slot's, then
 * bumps the generation — so that exact id can never match again. This closes the
 * reused-slot UAF: after a slot is released and handed to a new `root`, the old
 * id's generation no longer matches, so a stale/double unroot is a no-op and the
 * new occupant is never freed by mistake. (The generation is a uint32_t; it would
 * take 2^32 releases of ONE slot to wrap, after which a stale id could in theory
 * alias — astronomically unlikely and noted here rather than guarded.) */
typedef struct {
    void *obj;    /* the rooted payload; NULL = free slot                        */
    uint32_t gen; /* bumped on each release; low 32 bits of every id for this slot */
} ZapFfiRoot;
static ZapFfiRoot *zap_ffi_roots = NULL;
static int64_t zap_ffi_roots_cap = 0;     /* allocated slots                      */
static int64_t zap_ffi_roots_hi = 0;      /* 1 + highest index ever allocated     */
static int64_t *zap_ffi_root_free = NULL; /* freelist of released slot indices    */
static int64_t zap_ffi_root_free_n = 0;
static int64_t zap_ffi_root_free_cap = 0;
#define ZAP_FFI_ID(idx, gen) ((((int64_t)(idx) + 1) << 32) | (int64_t)(uint32_t)(gen))
#define ZAP_FFI_ID_IDX(id) (((id) >> 32) - 1)
#define ZAP_FFI_ID_GEN(id) ((uint32_t)((id) & 0xFFFFFFFFLL))

/* Pin `payload` for the duration of a `with pin` region (Rule 1). Idempotent and
 * refcounted so nested/overlapping pins of one buffer stack. Returns `payload`
 * as the unpin handle. A NULL payload is a no-op. */
void *zap_ffi_pin(void *payload) {
    if (!payload) {
        return payload;
    }
    pthread_mutex_lock(&zap_ffi_mu);
    for (int64_t i = 0; i < zap_ffi_pin_n; i++) {
        if (zap_ffi_pin_obj[i] == payload) {
            zap_ffi_pin_ref[i]++;
            pthread_mutex_unlock(&zap_ffi_mu);
            return payload;
        }
    }
    if (zap_ffi_pin_n >= ZAP_FFI_MAX) {
        pthread_mutex_unlock(&zap_ffi_mu);
        zap_panic_typed(ZAP_EXC_MEMORY_ERROR,
                        zap_str_new("FFI pin table overflow (>1024 concurrent pins)", 47));
        return payload;
    }
    zap_ffi_pin_obj[zap_ffi_pin_n] = payload;
    zap_ffi_pin_ref[zap_ffi_pin_n] = 1;
    zap_ffi_pin_n++;
    pthread_mutex_unlock(&zap_ffi_mu);
    return payload;
}

/* Release one pin of `payload` (Rule 1 end-of-region). Drops it from the table
 * when the refcount reaches zero, so the moving collector may evacuate it again. */
void zap_ffi_unpin(void *payload) {
    if (!payload) {
        return;
    }
    pthread_mutex_lock(&zap_ffi_mu);
    for (int64_t i = 0; i < zap_ffi_pin_n; i++) {
        if (zap_ffi_pin_obj[i] == payload) {
            if (--zap_ffi_pin_ref[i] <= 0) {
                zap_ffi_pin_n--;
                zap_ffi_pin_obj[i] = zap_ffi_pin_obj[zap_ffi_pin_n];
                zap_ffi_pin_ref[i] = zap_ffi_pin_ref[zap_ffi_pin_n];
                zap_ffi_pin_obj[zap_ffi_pin_n] = NULL;
            }
            break;
        }
    }
    pthread_mutex_unlock(&zap_ffi_mu);
}

/* Root `payload` so it stays live AND pinned while C retains it across a
 * safepoint (Rules 1+2 — the handle pattern). Returns a nonzero handle id for
 * `zap_ffi_unroot`; a NULL payload returns 0. */
int64_t zap_ffi_root(void *payload) {
    if (!payload) {
        return 0;
    }
    pthread_mutex_lock(&zap_ffi_mu);
    int64_t idx;
    if (zap_ffi_root_free_n > 0) {
        /* reuse a released slot (its generation was bumped on release) */
        idx = zap_ffi_root_free[--zap_ffi_root_free_n];
    } else {
        if (zap_ffi_roots_hi == zap_ffi_roots_cap) {
            int64_t ncap = zap_ffi_roots_cap ? zap_ffi_roots_cap * 2 : 64;
            ZapFfiRoot *n =
                (ZapFfiRoot *)realloc(zap_ffi_roots, (size_t)ncap * sizeof(ZapFfiRoot));
            if (!n) {
                pthread_mutex_unlock(&zap_ffi_mu);
                zap_panic_typed(ZAP_EXC_MEMORY_ERROR,
                                zap_str_new("FFI root table growth failed", 28));
                return 0;
            }
            for (int64_t i = zap_ffi_roots_cap; i < ncap; i++) {
                n[i].obj = NULL;
                n[i].gen = 0;
            }
            zap_ffi_roots = n;
            zap_ffi_roots_cap = ncap;
        }
        idx = zap_ffi_roots_hi++;
    }
    zap_ffi_roots[idx].obj = payload;
    int64_t id = ZAP_FFI_ID(idx, zap_ffi_roots[idx].gen);
    pthread_mutex_unlock(&zap_ffi_mu);
    return id;
}

/* Release a rooted handle; the object becomes collectable again (if otherwise
 * unreachable). A generation mismatch (a stale id whose slot was reused, or a
 * second release of the same id) is a safe no-op — the live occupant is never
 * cleared. Out-of-range ids are no-ops. */
void zap_ffi_unroot(int64_t id) {
    if (id < 1) {
        return;
    }
    int64_t idx = ZAP_FFI_ID_IDX(id);
    uint32_t gen = ZAP_FFI_ID_GEN(id);
    pthread_mutex_lock(&zap_ffi_mu);
    if (idx >= 0 && idx < zap_ffi_roots_hi && zap_ffi_roots[idx].obj != NULL &&
        zap_ffi_roots[idx].gen == gen) {
        zap_ffi_roots[idx].obj = NULL;
        zap_ffi_roots[idx].gen++; /* invalidate this id forever */
        if (zap_ffi_root_free_n == zap_ffi_root_free_cap) {
            int64_t ncap = zap_ffi_root_free_cap ? zap_ffi_root_free_cap * 2 : 64;
            int64_t *n = (int64_t *)realloc(zap_ffi_root_free, (size_t)ncap * sizeof(int64_t));
            if (n) {
                zap_ffi_root_free = n;
                zap_ffi_root_free_cap = ncap;
            }
        }
        if (zap_ffi_root_free_n < zap_ffi_root_free_cap) {
            zap_ffi_root_free[zap_ffi_root_free_n++] = idx;
        }
        /* If the freelist realloc failed the slot is simply not re-listed for
         * reuse — a bounded leak of one index, never a correctness problem. */
    }
    pthread_mutex_unlock(&zap_ffi_mu);
}

/* GC pin-pass root callback (ticket #120): mark every pinned and rooted payload
 * IN PLACE before any evacuation, so each is kept live (Rule 2) and never
 * relocated (Rule 1) while C holds its raw address. Registered via
 * `zap_gc_add_root_fn`, so it runs in the pin-pass-first phase of
 * `zap_mark_roots`. Under Boehm `zap_gc_mark` is a no-op and this is never
 * invoked (the static tables are conservatively scanned instead). */
void zap_ffi_mark_all(void) {
    pthread_mutex_lock(&zap_ffi_mu);
    for (int64_t i = 0; i < zap_ffi_pin_n; i++) {
        if (zap_ffi_pin_obj[i]) {
            zap_gc_mark(zap_ffi_pin_obj[i]);
        }
    }
    for (int64_t i = 0; i < zap_ffi_roots_hi; i++) {
        if (zap_ffi_roots[i].obj) {
            zap_gc_mark(zap_ffi_roots[i].obj);
        }
    }
    pthread_mutex_unlock(&zap_ffi_mu);
}

/* `p.ptr` / `p.len` of a `with pin(buf) as p:` handle: the inline data base and
 * byte length of a `{ int64_t len; char data[]; }` buffer (the `bytes`/`str`
 * layout, ZapStr). The object is pinned, so this raw address is stable for the
 * region; passing a non-`{len;data[]}` object is prevented by sema (ZAP5146). */
void *zap_ffi_buf_ptr(void *obj) {
    return obj ? (void *)((char *)obj + sizeof(int64_t)) : NULL;
}
int64_t zap_ffi_buf_len(void *obj) {
    return obj ? *(int64_t *)obj : 0;
}

/* `with pin(array[T]) as p:` — numeric-`array` (ptr, len) marshalling (#2237,
 * epic #539; docs/design/c-ffi.md §4 Arrays/slices, §5). Unlike `bytes`/`str`
 * (inline `{len; data[]}`) and `bytearray` (a `{len,cap,data}` header), a
 * `ZapArray` is `{dtype, ndim, dims[], strides[], data, off}` whose element
 * buffer `data` is a SEPARATE pointer-free atomic leaf. The borrow pins `data`
 * IN PLACE (never copies), so a C library may read AND write the element buffer
 * and the mutation is visible on the Zap array after the region (the BLAS
 * scal/axpy contract, design decision D). `p.ptr` is the element base typed by
 * the user's `extern` decl (`cptr[float64]`, …; v1 carries it opaquely as
 * `cptr[cvoid]`, the element C type being authoritative from the decl, #542) and
 * `p.len` is the ELEMENT COUNT (product of all dims, row-major flattened), not a
 * byte length — matching how numeric C APIs take counts.
 *
 * CONTIGUITY (design decision A): the borrow is only sound for a C-contiguous
 * buffer. `strides == NULL` is exactly "C-contiguous row-major" (every
 * constructed array, and a plain slice *window* `xs[2:8]` which keeps unit stride
 * with a non-zero `off`); a non-NULL `strides` marks a stepped/reversed/transposed
 * view whose elements are not densely laid out. Handing such a view to C would
 * either need a silent compacting copy (which would break write-back and hide
 * cost) or exposing strides (deferred), so a strided array is REJECTED with a
 * catchable `ValueError`. The check is at runtime because contiguity is a runtime
 * property (a view arises dynamically) and the array element type is not known to
 * sema (#24). The strides read and the pin happen in ONE call with no safepoint
 * between, so the captured buffer cannot go stale; the lowering emits this as a
 * throwing call (invoke) so the raise unwinds an enclosing `with pin` / `try`
 * (nothing is pinned yet when it raises). An empty / NULL-data array pins nothing
 * and yields a NULL `p.ptr` with length 0. */
void *zap_ffi_pin_array(void *ap) {
    if (!ap) {
        return NULL;
    }
    const ZapArray *a = (const ZapArray *)ap;
    if (a->strides) {
        static const char msg[] =
            "array is not C-contiguous; copy it with `array(a)` or pin a "
            "contiguous slice before handing it to C";
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(msg, (int64_t)(sizeof(msg) - 1)));
        return NULL; /* unreached: zap_panic_typed does not return */
    }
    return zap_ffi_pin(a->data); /* NULL data -> no-op, returns NULL */
}
/* `p.ptr` for a pinned numeric array: the first element's address = the pinned
 * buffer base `data` advanced by `off` elements (a contiguous slice window shares
 * its parent's buffer BASE and carries its start as `off`). `data` is pinned, so
 * this raw address is stable for the region. */
void *zap_ffi_array_ptr(void *ap) {
    if (!ap) {
        return NULL;
    }
    const ZapArray *a = (const ZapArray *)ap;
    if (!a->data) {
        return NULL;
    }
    return (char *)a->data + (size_t)a->off * zap_array_elem_size(a->dtype);
}
/* `p.len` for a pinned numeric array: the total ELEMENT count (product of every
 * dim, row-major), so a contiguous N-D array flattens to `p.len` elements. */
int64_t zap_ffi_array_count(void *ap) {
    return ap ? zap_array_count_of((const ZapArray *)ap) : 0;
}

/* `zap_ffi_pin_bytearray` / `zap_ffi_bytearray_len` (the `with pin(bytearray)`
 * accessors) are defined after `#include "runtime/bytearray.inc.c"` below, where
 * the `ZapByteArray` struct is in scope. */

/* ---- FFI-4 (#544): atomic leaf, cstr marshalling, finalizer wrapper -------- *
 * These build the user-facing memory/lifetime surface (`ffi.*`, §5) on the
 * FFI-3 primitives above. All allocate the `{int64 len; char data[]}` ZapStr
 * layout via `zap_str_alloc` so `zap_ffi_buf_ptr`/`_len` apply uniformly and the
 * object is a pointer-free (atomic) leaf the marker never scans for pointers. */

/* `with leaf(n) as b:` — a zeroed, pointer-free leaf buffer of `n` bytes handed
 * to C (e.g. a read target). Atomic, so the marker never follows a pointer-shaped
 * word written into it (no false retention); the `with leaf` head pins it for the
 * region (`zap_ffi_pin`) so its address is stable across the C call. */
void *zap_ffi_leaf_alloc(int64_t n) {
    if (n < 0) {
        n = 0;
    }
    ZapStr *b = zap_str_alloc(n);
    memset(b->data, 0, (size_t)n);
    return b;
}

/* `ffi.to_cstr(s)` — marshal a Zap `str`/`bytes` to a NUL-terminated C string.
 * Zap strings are NOT NUL-terminated and may be non-ASCII, so this COPIES the
 * payload into a fresh atomic leaf with a trailing NUL (a borrow would let C read
 * past `len`). An embedded NUL would make C see a truncated string, so it is
 * rejected with `ValueError` (the os-path NUL-truncation bug class). The buffer's
 * reported length is the string length, excluding the NUL; the backing allocation
 * reserves `len + 1` bytes so `ptr[len] == '\0'` is in bounds. The result is
 * pinned for the C call by the caller (`with pin(...)`). */
void *zap_ffi_to_cstr(void *strobj) {
    if (!strobj) {
        const char *m = "ffi.to_cstr(): cannot marshal a null buffer";
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(m, (int64_t)strlen(m)));
        return NULL;
    }
    int64_t len = *(int64_t *)strobj;
    const char *src = (const char *)strobj + sizeof(int64_t);
    for (int64_t i = 0; i < len; i++) {
        if (src[i] == '\0') {
            const char *m = "ffi.to_cstr(): embedded NUL byte \xe2\x80\x94 not a valid C string";
            zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(m, (int64_t)strlen(m)));
            return NULL;
        }
    }
    ZapStr *b = zap_str_alloc(len + 1);
    memcpy(b->data, src, (size_t)len);
    b->data[len] = '\0';
    b->len = len; /* report the string length; the NUL lives at data[len] */
    return b;
}

/* `ffi.from_cstr(p)` — copy a C `const char*` (NUL-terminated, C-owned) into a
 * fresh GC `str`. Zap takes an independent copy; the C buffer's lifetime is C's
 * concern. A NULL pointer raises `ValueError` (distinct from an empty string, so
 * a NULL sentinel is never silently read as ""). */
void *zap_ffi_from_cstr(void *p) {
    if (!p) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_str_new("ffi.from_cstr(): NULL C pointer", 31));
        return NULL;
    }
    size_t n = strlen((const char *)p);
    return zap_str_new((const char *)p, (int64_t)n);
}

/* Trampoline + state for `ffi.on_finalize(obj, free_fn, raw)`: register the
 * shipped I#92 finalizer so `free_fn(raw)` runs exactly once when `obj` becomes
 * unreachable (§5 "C → Zap (C owns)": RAII-via-GC). `free_fn` is the address of a
 * zero-GC-allocation `extern "c"` function taking the wrapped `cptr[T]`
 * (`PQfinish`/`fclose`); it runs post-sweep in ordinary mutator context, where a
 * plain C free is safe (exactly as `Py_DECREF` runs for the ZapPy wrapper). */
typedef struct {
    void (*fn)(void *);
    void *raw;
} ZapFfiFinState;
static void zap_ffi_user_finalize_cb(void *obj, void *cd) {
    (void)obj;
    ZapFfiFinState *st = (ZapFfiFinState *)cd;
    if (st) {
        if (st->fn) {
            st->fn(st->raw);
        }
        free(st);
    }
}
void zap_ffi_on_finalize(void *obj, void *free_fn, void *raw) {
    if (!obj || !free_fn) {
        return;
    }
    ZapFfiFinState *st = (ZapFfiFinState *)malloc(sizeof(ZapFfiFinState));
    if (!st) {
        zap_panic_typed(ZAP_EXC_MEMORY_ERROR,
                        zap_str_new("ffi.on_finalize(): out of memory", 32));
        return;
    }
    st->fn = (void (*)(void *))free_fn;
    st->raw = raw;
    zap_gc_register_finalizer(obj, zap_ffi_user_finalize_cb, st);
}

/* Auto-unroot safety net for `ffi.root(obj) -> Handle` (FFI-4): the `Handle`
 * object carries the handle id and, if it is itself collected without an explicit
 * `.release()`, this finalizer unroots the id so a dropped handle leaks nothing.
 * `.release()` bumps the slot generation, so a later auto-unroot of the old id is
 * a harmless no-op (see `zap_ffi_unroot`). The id travels as the finalizer's
 * client_data (an integer), so nothing reads the Zap struct's fields from C. */
static void zap_ffi_handle_unroot_cb(void *obj, void *cd) {
    (void)obj;
    zap_ffi_unroot((int64_t)(intptr_t)cd);
}
void zap_ffi_handle_arm(void *handle_obj, int64_t id) {
    if (!handle_obj || id < 1) {
        return;
    }
    zap_gc_register_finalizer(handle_obj, zap_ffi_handle_unroot_cb, (void *)(intptr_t)id);
}

/* ===========================================================================
 * FFI-6 (#546) — callbacks C->Zap (docs/design/c-ffi.md §6).
 *
 * A C library invokes a Zap `def` through the bare code address of a synthesized
 * `<f>$cfn` trampoline (crates/ir/src/lower/fnvalues.rs). That trampoline is the
 * FFI-3 Zap->C boundary run IN REVERSE: before the callback body touches any Zap
 * object it must re-enter the GC world (`zap_ffi_cb_enter`), and on the way back
 * to C it must mark itself GC-safe (`zap_ffi_cb_leave`). The hard case is a
 * thread C spawned ITSELF (not via GC_pthread_create): the collector has never
 * seen it, so it must be registered as a mutator up front and unregistered when
 * the C thread exits — otherwise a collection would either miss its roots (Immix)
 * / not scan its stack (Boehm), or later walk a dead thread's node.
 *
 * v1 simplifications (documented in the ADR + SPEC as explicit limitations):
 *  (i)  NO forced P reacquire — a callback runs as a bare registered mutator
 *       (allocation uses the per-thread bump buffer, not a scheduler P), exactly
 *       like the main thread; a callback that needs to schedule heavy work is a
 *       follow-up.
 *  (ii) an uncaught Zap exception in a callback ABORTS (`zap_ffi_cb_abort`) — it
 *       cannot unwind across the C frame (the FFI-6b error-sentinel path is later).
 * =========================================================================== */

/* Did WE (the callback path) register the CALLING thread as a GC mutator? Set
 * only for a brand-new C-spawned thread, so the thread-exit destructor
 * unregisters exactly the threads we created and never a real M / the main
 * thread. Thread-local, so it is per callback thread. */
static __thread int zap_cb_we_registered = 0;
static pthread_key_t zap_cb_key;
static pthread_once_t zap_cb_key_once = PTHREAD_ONCE_INIT;

/* pthread TSD destructor: runs when a C-spawned callback thread exits. Flush and
 * unregister the mutator node (Immix) / unregister from Boehm, so a later
 * collection never scans a dead or unregistered thread. Only ever armed for a
 * thread we registered ourselves. */
static void zap_cb_thread_exit(void *v) {
    (void)v;
    if (!zap_cb_we_registered) {
        return;
    }
    zap_cb_we_registered = 0;
#ifdef ZAP_GC_IMMIX
    /* Mark GC-safe (flush roots, BLOCKED) then unlink our node. The unregister
     * waits out any in-flight collection, so it never races a mark pass. */
    zap_enter_blocking();
    zap_mutator_unregister();
#else
    GC_unregister_my_thread();
#endif
}

static void zap_cb_key_make(void) {
    pthread_key_create(&zap_cb_key, zap_cb_thread_exit);
}

/* Reverse boundary IN: make the calling thread a live GC mutator that the
 * collector knows about, BEFORE the callback body touches any Zap object. */
void zap_ffi_cb_enter(void) {
#ifdef ZAP_GC_IMMIX
    if (!zap_mutator_registered()) {
        /* A thread the collector has never seen (C spawned it). Register it as a
         * mutator and arm the thread-exit destructor. */
        zap_mutator_register();
        if (!zap_cb_we_registered) {
            zap_cb_we_registered = 1;
            pthread_once(&zap_cb_key_once, zap_cb_key_make);
            pthread_setspecific(zap_cb_key, (void *)(intptr_t)1);
        }
    }
    /* Become ACTIVE before running Zap (waits out any in-flight collection). On a
     * synchronous same-thread callback the thread was left BLOCKED by
     * `zap_entersyscall`; this flips it back ACTIVE. Idempotent across nested
     * callbacks on one thread. */
    zap_leave_blocking();
#else
    /* Boehm: a thread not created via GC_pthread_create is unknown to the
     * conservative collector, so GC_malloc from it is unsafe and its stack is
     * unscanned. Register it (once) so the signal-based stop-the-world includes
     * it and scans its stack. A GC_DUPLICATE (a real M / GC_pthread_create
     * thread) leaves `zap_cb_we_registered` 0, so we never unregister it. */
    if (!zap_cb_we_registered) {
        struct GC_stack_base sb;
        if (GC_get_stack_base(&sb) == GC_SUCCESS &&
            GC_register_my_thread(&sb) == GC_SUCCESS) {
            zap_cb_we_registered = 1;
            pthread_once(&zap_cb_key_once, zap_cb_key_make);
            pthread_setspecific(zap_cb_key, (void *)(intptr_t)1);
        }
    }
#endif
}

/* Reverse boundary OUT: the callback body is done and control returns to C
 * (where no safepoint is polled), so flush this thread's roots and mark it
 * GC-safe. The thread stays REGISTERED — a repeat callback reuses it; a foreign
 * thread is torn down only at thread exit (`zap_cb_thread_exit`). */
void zap_ffi_cb_leave(void) {
#ifdef ZAP_GC_IMMIX
    zap_enter_blocking();
#else
    (void)0; /* Boehm: nothing to do on the way out; the thread stays registered. */
#endif
}

/* An uncaught Zap exception reached a C callback boundary (v1): it cannot unwind
 * into the C caller's frame, so terminate with a diagnostic. Never returns —
 * emitted at the trampoline's landing pad, which then marks the block
 * unreachable. (Mapping this to a C error-return sentinel is the FFI-6b
 * follow-up.) */
void zap_ffi_cb_abort(void) {
    fprintf(stderr,
            "fatal: an uncaught Zap exception propagated out of a C callback (FFI-6); "
            "a `cfn` callback must not raise in v1 — catch it inside the callback\n");
    fflush(stderr);
    abort();
}

/* Recover the rooted Zap object a C callback received through its userdata
 * (`ffi.from_handle`): the token is the generation-tagged handle id `ffi.root`
 * produced (an `int64` — ABI-compatible with a C `void*` userdata on LP64, which
 * is how it crosses the boundary). Validate the generation tag against the root
 * table and return the (pinned-in-place, so stable) object pointer; a stale,
 * released, reused-slot, or otherwise invalid id raises a catchable `ValueError`
 * rather than returning a different object (the slot-reuse "type-confused read"
 * the generation tag exists to prevent). Read-only w.r.t. the root table. */
void *zap_ffi_deref(int64_t id) {
    if (id >= 1) {
        int64_t idx = ZAP_FFI_ID_IDX(id);
        uint32_t gen = ZAP_FFI_ID_GEN(id);
        pthread_mutex_lock(&zap_ffi_mu);
        if (idx >= 0 && idx < zap_ffi_roots_hi && zap_ffi_roots[idx].obj != NULL &&
            zap_ffi_roots[idx].gen == gen) {
            void *obj = zap_ffi_roots[idx].obj;
            pthread_mutex_unlock(&zap_ffi_mu);
            return obj;
        }
        pthread_mutex_unlock(&zap_ffi_mu);
    }
    zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                    zap_str_new("ffi.from_handle: stale or released FFI handle", 45));
    return NULL; /* unreachable (zap_panic_typed unwinds) */
}

/* ===========================================================================
 * FFI-8 (#548) — per-library allocator hooks (docs/design/c-ffi.md §9 option 1,
 * the DEFAULT allocator strategy).
 *
 * Many C libraries let the caller supply malloc/free/realloc (OpenSSL
 * CRYPTO_set_mem_functions, SQLite SQLITE_CONFIG_MALLOC, zlib zalloc/zfree, …).
 * These functions route that one library's allocations to an ACCOUNTED, system-
 * `malloc`-backed passthrough: a single per-registration choke point that tracks
 * live/total bytes + allocation count and enforces an optional soft byte limit.
 *
 * WHY PASSTHROUGH, NOT THE GC (the load-bearing soundness call, §9 / Appendix A):
 * an allocator hook is called BY the C library — at high frequency, possibly
 * before `zap_gc_init`, possibly while the library holds its own allocator lock,
 * possibly on an async/signal path, and on arbitrary C threads. Routing such a
 * hook into the precise moving collector would (a) enter `zap_gc_alloc_atomic`
 * in exactly those forbidden contexts (Appendix A hazards 5/6: early/async malloc
 * needs async-signal-safety GC_malloc lacks; a collection fired mid-C-call under
 * a non-GC lock risks deadlock), (b) hand C an 8-byte-aligned ZapStr payload when
 * C's contract needs max_align_t, and (c) require pinning every allocation
 * through the fixed 1024-slot O(n) pin table, which cannot absorb a real library's
 * churn. A system-`malloc` passthrough touches NEITHER the collector NOR the
 * scheduler, so it is exactly as early/async/reentrancy-safe as the `malloc` the
 * library would otherwise have called — zero new hazard — and scales trivially.
 * The GC-tracked / segregated-arena target is FFI-11 (#551, NOT built); see §9.
 *
 * HEADER PREFIX. Every allocation reserves a 16-byte (= alignof(max_align_t) on
 * the x86-64 + aarch64 targets) header storing the requested size. `malloc`
 * returns a max_align_t-aligned base, so `base + 16` is still 16-aligned — the C
 * contract is met — and the stored size lets `free`/`realloc` keep exact live-byte
 * accounting and lets a library's `xSize` hook report the request (SQLite).
 *
 * THREADING. The counters are plain `int64_t` touched only through `__atomic_*`
 * RELAXED (matching the runtime's convention, e.g. `g_ffi_handoff`): hooks run on
 * arbitrary C threads and this path never takes the GC/scheduler lock. The soft
 * limit is best-effort (a check-then-add race may overshoot by a bounded amount);
 * it is a guard rail, not a transactional reservation.
 *
 * LIFETIME. A context is process-lifetime: it is chained into a static list at
 * creation and never individually freed — a C library may invoke its registered
 * hooks (which dereference the context for accounting) until shutdown, so freeing
 * it while the library still holds the `opaque`/`pAppData` token would be a UAF.
 * The static list keeps every context reachable, so a leak checker (ASan) does
 * not report it. The default context is a static object (tier-1, `ffi.c_*`).
 * =========================================================================== */

#define ZAP_FFI_ALLOC_HDR 16 /* == alignof(max_align_t) on x86-64 / aarch64 */

typedef struct ZapFfiAlloc {
    int64_t live;  /* bytes currently outstanding (request sizes, not incl. header) */
    int64_t total; /* cumulative bytes ever successfully requested                  */
    int64_t count; /* cumulative successful allocations                             */
    int64_t limit; /* soft cap in bytes on `live`; 0 = unlimited                    */
    struct ZapFfiAlloc *next; /* process-lifetime registry chain (ASan-reachable)   */
} ZapFfiAlloc;

static pthread_mutex_t zap_ffi_alloc_mu = PTHREAD_MUTEX_INITIALIZER;
static ZapFfiAlloc *zap_ffi_alloc_list = NULL;
static ZapFfiAlloc zap_ffi_alloc_default; /* tier-1 default context (zero-initialised) */

static inline ZapFfiAlloc *zap_ffi_alloc_ctx(void *ctx) {
    return ctx ? (ZapFfiAlloc *)ctx : &zap_ffi_alloc_default;
}

/* `ffi.allocator()` — create a fresh accounting context. Returns an opaque token
 * the `-sys` wrapper hands the library through its own `opaque`/`pAppData` channel;
 * a library with no opaque channel uses the default context (`ctx == NULL`). */
void *zap_ffi_allocator_new(void) {
    ZapFfiAlloc *c = (ZapFfiAlloc *)calloc(1, sizeof(*c));
    if (!c) {
        zap_panic_typed(ZAP_EXC_MEMORY_ERROR,
                        zap_str_new("ffi.allocator(): out of memory", 30));
        return NULL; /* unreachable */
    }
    pthread_mutex_lock(&zap_ffi_alloc_mu);
    c->next = zap_ffi_alloc_list;
    zap_ffi_alloc_list = c;
    pthread_mutex_unlock(&zap_ffi_alloc_mu);
    return c;
}

/* The accounted target allocator the `-sys` adapter / canonical shims forward to.
 * Returns a 16-aligned pointer or NULL (the library's documented OOM path — never
 * raises, so nothing unwinds across the C boundary). */
void *zap_ffi_alloc(void *ctx, size_t n) {
    ZapFfiAlloc *c = zap_ffi_alloc_ctx(ctx);
    if (n > (size_t)SIZE_MAX - ZAP_FFI_ALLOC_HDR) {
        return NULL; /* size + header overflows */
    }
    int64_t lim = __atomic_load_n(&c->limit, __ATOMIC_RELAXED);
    if (lim > 0) {
        /* `live` never exceeds `lim`, so `lim - live` is in [0, lim] and cannot
         * overflow; a pathologically huge `n` casts negative and simply fails the
         * test, then malloc(n + header) returns NULL (OOM) on its own. */
        int64_t live = __atomic_load_n(&c->live, __ATOMIC_RELAXED);
        if ((int64_t)n > lim - live) {
            return NULL; /* best-effort soft cap */
        }
    }
    unsigned char *base = (unsigned char *)malloc(n + ZAP_FFI_ALLOC_HDR);
    if (!base) {
        return NULL;
    }
    *(size_t *)base = n;
    __atomic_fetch_add(&c->live, (int64_t)n, __ATOMIC_RELAXED);
    __atomic_fetch_add(&c->total, (int64_t)n, __ATOMIC_RELAXED);
    __atomic_fetch_add(&c->count, 1, __ATOMIC_RELAXED);
    return base + ZAP_FFI_ALLOC_HDR;
}

/* free(NULL) is a no-op (C contract). */
void zap_ffi_free(void *ctx, void *p) {
    if (!p) {
        return;
    }
    ZapFfiAlloc *c = zap_ffi_alloc_ctx(ctx);
    unsigned char *base = (unsigned char *)p - ZAP_FFI_ALLOC_HDR;
    size_t n = *(size_t *)base;
    __atomic_fetch_sub(&c->live, (int64_t)n, __ATOMIC_RELAXED);
    free(base);
}

/* realloc preserving contents AND 16-alignment via the platform allocator.
 * realloc(NULL, n) == alloc; realloc(p, 0) frees and returns NULL; on failure the
 * old block is left valid (C realloc contract) and NULL is returned. */
void *zap_ffi_realloc(void *ctx, void *p, size_t n) {
    if (!p) {
        return zap_ffi_alloc(ctx, n);
    }
    if (n == 0) {
        zap_ffi_free(ctx, p);
        return NULL;
    }
    ZapFfiAlloc *c = zap_ffi_alloc_ctx(ctx);
    unsigned char *base = (unsigned char *)p - ZAP_FFI_ALLOC_HDR;
    size_t old = *(size_t *)base;
    if (n > (size_t)SIZE_MAX - ZAP_FFI_ALLOC_HDR) {
        return NULL;
    }
    int64_t lim = __atomic_load_n(&c->limit, __ATOMIC_RELAXED);
    if (lim > 0 && n > old) {
        int64_t live = __atomic_load_n(&c->live, __ATOMIC_RELAXED);
        if ((int64_t)(n - old) > lim - live) {
            return NULL; /* soft cap on net growth; old block untouched */
        }
    }
    unsigned char *nb = (unsigned char *)realloc(base, n + ZAP_FFI_ALLOC_HDR);
    if (!nb) {
        return NULL; /* old block still valid */
    }
    *(size_t *)nb = n;
    __atomic_fetch_add(&c->live, (int64_t)n - (int64_t)old, __ATOMIC_RELAXED);
    if (n > old) {
        __atomic_fetch_add(&c->total, (int64_t)(n - old), __ATOMIC_RELAXED);
    }
    return nb + ZAP_FFI_ALLOC_HDR;
}

/* calloc: overflow-checked count*size, zeroed, accounted (zlib `zalloc` shape). */
void *zap_ffi_calloc(void *ctx, size_t count, size_t size) {
    if (count != 0 && size > (size_t)SIZE_MAX / count) {
        return NULL; /* count*size overflows */
    }
    size_t n = count * size;
    void *p = zap_ffi_alloc(ctx, n);
    if (p) {
        memset(p, 0, n);
    }
    return p;
}

/* The requested size of a live allocation (SQLite `xSize`); 0 for NULL. */
size_t zap_ffi_usable(void *p) {
    if (!p) {
        return 0;
    }
    return *(size_t *)((unsigned char *)p - ZAP_FFI_ALLOC_HDR);
}

/* Accounting readers + the soft-limit setter (the `Allocator` methods). */
int64_t zap_ffi_alloc_live(void *ctx) {
    return __atomic_load_n(&zap_ffi_alloc_ctx(ctx)->live, __ATOMIC_RELAXED);
}
int64_t zap_ffi_alloc_bytes(void *ctx) {
    return __atomic_load_n(&zap_ffi_alloc_ctx(ctx)->total, __ATOMIC_RELAXED);
}
int64_t zap_ffi_alloc_count(void *ctx) {
    return __atomic_load_n(&zap_ffi_alloc_ctx(ctx)->count, __ATOMIC_RELAXED);
}
void zap_ffi_alloc_set_limit(void *ctx, int64_t n) {
    __atomic_store_n(&zap_ffi_alloc_ctx(ctx)->limit, n < 0 ? 0 : n, __ATOMIC_RELAXED);
}

/* Tier-1 canonical-shape shims over the DEFAULT context (`ctx == NULL`): their
 * bare C-ABI signatures let a `-sys` author declare them as `extern "c"` and pass
 * them by name to a plain-shape hook API (FFI-6 extern-name->cfn coercion). A
 * library whose hook signature differs (int sizes, an opaque arg, debug file/line)
 * instead uses a thin vendored C adapter (FFI-7 `link: source`) forwarding to
 * `zap_ffi_alloc`/`_free`/`_realloc`/`_calloc` above. */
void *zap_ffi_c_malloc(size_t n) {
    return zap_ffi_alloc(NULL, n);
}
void zap_ffi_c_free(void *p) {
    zap_ffi_free(NULL, p);
}
void *zap_ffi_c_realloc(void *p, size_t n) {
    return zap_ffi_realloc(NULL, p, n);
}
void *zap_ffi_c_calloc(size_t count, size_t size) {
    return zap_ffi_calloc(NULL, count, size);
}

/* ---- FFI-11 (#551) — EXPERIMENTAL arena-backed C allocator ---------------- *
 * docs/design/c-ffi.md §9 option 3 + Appendix A. This realizes FFI-8's one
 * explicitly-deferred target ("route C allocations into a GC-tracked region"):
 * `a.c_allocator()` on a `with arena(...) as a:` handle returns a `CArena` whose
 * `.opaque()` token a TRUSTED LEAF library's allocator-registration API receives,
 * so the library's malloc/free/realloc land in the arena's NON-MOVING, bulk-freed
 * region (the #553/D-0158 region pool under Immix; GC_MALLOC_ATOMIC under Boehm)
 * rather than system `malloc` or the moving heap.
 *
 * Soundness — the collector model is UNTOUCHED (no precise-Immix change). The
 * backing `zap_arena_alloc_atomic` region is already non-moving (the evacuator
 * skips `b->arena`), already 16-aligned (ZAP_HEADER_BYTES == 16 == max_align_t),
 * and LEAF/OPAQUE: the marker never scans it. The hard C-side contract (documented
 * loudly in c-ffi.md §9/§A and enforced in spirit by the `CArena` @scoped escape
 * check) is therefore: **C must NOT store the sole surviving reference to a live
 * Zap object in arena memory** — to retain a Zap object across a safepoint C uses
 * the FFI-4 handle table (`ffi.root`), not this allocator. The fully-general
 * "conservatively scan the C arena for Zap pointers" form (Appendix A) WOULD touch
 * the precise collector and is a deferred follow-up (#539), NOT built here.
 *
 * Eligibility (the gate): sound ONLY for a library allocating synchronously, on
 * the calling coroutine's own thread, inside the `with arena` block. A library
 * allocating on a background C thread, from an async/signal path, or before GC
 * init is ineligible and must use the FFI-8 system-`malloc` passthrough instead
 * (hazards A.5/A.6 are gated OUT by eligibility, not solved).
 *
 * Semantics: `free` is a NO-OP (the whole region is bulk-freed at block exit);
 * `realloc`-grow copies into a fresh arena block (the old one is abandoned and
 * reclaimed at close); `calloc` leans on the arena's zero-fill. Every allocation
 * carries the same 16-byte size header the FFI-8 passthrough uses, so `realloc`
 * and accounting are identical on both collectors (the Immix arena header is not
 * relied on). A NULL return is the arena's cap/heap-OOM path — the library's own
 * OOM path; nothing ever raises across the C boundary here (the arena-OOM raise
 * is on the Zap-side `a.alloc`/`a.new` path, #553, not on these hooks). */
typedef struct ZapFfiArena {
    void *arena;        /* the ZapArena* handle these allocations draw from    */
    int64_t reserved;   /* cumulative bytes drawn (free is a no-op; grows only) */
    int64_t count;      /* cumulative successful allocations                   */
} ZapFfiArena;

/* `a.c_allocator()` — a fresh arena-backed allocator context. The control block
 * is itself allocated IN the arena (a leaf buffer), so it is bulk-freed with the
 * region at block exit — no separate lifetime, no finalizer, no leak. Returns the
 * context as the opaque token, or NULL on arena cap/heap OOM (the lowering's
 * arena-OOM guard then raises on the Zap side). */
void *zap_ffi_arena_allocator_new(void *arena) {
    ZapFfiArena *c = (ZapFfiArena *)zap_arena_alloc_atomic(arena, (int64_t)sizeof(ZapFfiArena));
    if (!c) {
        return NULL; /* arena cap / heap OOM -> caller raises MemoryError */
    }
    /* zap_arena_alloc_atomic zeroes the payload: arena == NULL temporarily, so set
     * it; reserved/count start at 0. */
    c->arena = arena;
    /* FFI-11a (#2281): if the conservative-scan opt-in is armed, enable scanning
     * for this arena BEFORE the library allocates into it, so every C allocation
     * (and any Zap pointer the library stores in it) is scanned — on Immix via the
     * pin-pass arena scan, on Boehm via its scanned (GC_MALLOC) allocator. A no-op
     * (leaf/opaque, byte-identical) when unarmed. */
    if (zap_ffi_arena_scan_armed) {
        zap_arena_set_scan(arena);
    }
    return c;
}

/* Allocate `n` bytes from the arena with a 16-byte size header. The arena buffer
 * is 16-aligned, so `base + ZAP_FFI_ALLOC_HDR` is 16-aligned too. NULL on cap/OOM
 * (the library's OOM path — never raises). */
void *zap_ffi_arena_alloc(void *ctx, size_t n) {
    ZapFfiArena *c = (ZapFfiArena *)ctx;
    if (!c) {
        return NULL;
    }
    if (n > (size_t)SIZE_MAX - ZAP_FFI_ALLOC_HDR) {
        return NULL; /* size + header overflows */
    }
    unsigned char *base =
        (unsigned char *)zap_arena_alloc_atomic(c->arena, (int64_t)(n + ZAP_FFI_ALLOC_HDR));
    if (!base) {
        return NULL; /* arena cap / heap OOM */
    }
    *(size_t *)base = n;
    __atomic_fetch_add(&c->reserved, (int64_t)n, __ATOMIC_RELAXED);
    __atomic_fetch_add(&c->count, 1, __ATOMIC_RELAXED);
    return base + ZAP_FFI_ALLOC_HDR;
}

/* free is a NO-OP: the whole arena region is bulk-freed at the `with arena` block
 * exit. We deliberately do not decrement `reserved` (it reflects cumulative
 * reservation within the scope, which is what the arena `cap` bounds). */
void zap_ffi_arena_free(void *ctx, void *p) {
    (void)ctx;
    (void)p;
}

/* realloc over the arena. realloc(NULL, n) == alloc; realloc(p, 0) returns NULL
 * (the block is abandoned, freed at close). A shrink/same-size rewrites the header
 * in place; a grow allocates a fresh arena block and copies the old contents (the
 * old block is abandoned, reclaimed at close). On OOM returns NULL leaving `p`
 * valid (C realloc contract). */
void *zap_ffi_arena_realloc(void *ctx, void *p, size_t n) {
    if (!p) {
        return zap_ffi_arena_alloc(ctx, n);
    }
    if (n == 0) {
        return NULL;
    }
    unsigned char *base = (unsigned char *)p - ZAP_FFI_ALLOC_HDR;
    size_t old = *(size_t *)base;
    if (n <= old) {
        *(size_t *)base = n; /* shrink in place */
        return p;
    }
    void *np = zap_ffi_arena_alloc(ctx, n);
    if (!np) {
        return NULL; /* old block still valid */
    }
    memcpy(np, p, old);
    return np;
}

/* calloc: overflow-checked count*size; the arena buffer is already zeroed. */
void *zap_ffi_arena_calloc(void *ctx, size_t count, size_t size) {
    if (count != 0 && size > (size_t)SIZE_MAX / count) {
        return NULL; /* count*size overflows */
    }
    return zap_ffi_arena_alloc(ctx, count * size);
}

/* The requested size of a live allocation (for a library's own `xSize` hook,
 * e.g. SQLite's `sqlite3_mem_methods.xSize`); 0 for NULL. Reads the 16-byte
 * header this allocator writes, so it is independent of the collector. */
size_t zap_ffi_arena_usable(void *p) {
    if (!p) {
        return 0;
    }
    return *(size_t *)((unsigned char *)p - ZAP_FFI_ALLOC_HDR);
}

/* Accounting readers (the `CArena` methods). NULL ctx reads 0. */
int64_t zap_ffi_arena_alloc_reserved(void *ctx) {
    ZapFfiArena *c = (ZapFfiArena *)ctx;
    return c ? __atomic_load_n(&c->reserved, __ATOMIC_RELAXED) : 0;
}
int64_t zap_ffi_arena_alloc_count(void *ctx) {
    ZapFfiArena *c = (ZapFfiArena *)ctx;
    return c ? __atomic_load_n(&c->count, __ATOMIC_RELAXED) : 0;
}

/* ---- FFI-3 (#543) test shims + self-tests --------------------------------- *
 * Deterministic C symbols the e2e goldens call via `extern "c"` (call/return and
 * the move-stress sum of a pinned buffer) and two runtime self-tests the goldens
 * call as plain `runtime.*` builtins (NOT through the extern bracket, since they
 * drive a collection and so must run ACTIVE). They prove the GC contract without
 * the FFI-7 link driver. Test-only, underscore-namespaced. */
int64_t zap_ffitest_add(int64_t a, int64_t b) {
    return a + b;
}
/* Sum `n` bytes at `p` — reads a caller-pinned buffer; the move-stress golden
 * forces GC around the call and asserts the bytes are intact (not moved/freed). */
int64_t zap_ffitest_sum_bytes(const void *p, int64_t n) {
    const unsigned char *b = (const unsigned char *)p;
    int64_t s = 0;
    for (int64_t i = 0; i < n; i++) {
        s += (int64_t)b[i];
    }
    return s;
}
/* #544: `strlen` of a NUL-terminated C string — the `ffi_mem` golden marshals a
 * Zap str to a cstr (`ffi.to_cstr` + `with pin`) and asserts C sees the byte length. */
int64_t zap_ffitest_strlen(const char *s) {
    return s ? (int64_t)strlen(s) : -1;
}

/* #546 (FFI-6): C-callback test shims. The golden hands a Zap `def` to these as a
 * `cfn[(int64) -> int64]` (a bare C-ABI code address = the `<f>$cfn` trampoline),
 * and they invoke it like a real C library would. `zap_cbtest_call1` calls it on
 * the CURRENT thread (the synchronous same-M case). `zap_cbtest_spawn_call1`
 * creates a thread with RAW `pthread_create` — NOT `GC_pthread_create` — so the
 * callback fires on a thread the collector has NEVER seen: the reverse-boundary
 * crux. The callback's `zap_ffi_cb_enter` must register that thread as a GC
 * mutator before it touches the heap, and the thread-exit destructor must
 * unregister it on join, or a later collection would hang/corrupt. Test-only,
 * underscore-namespaced; declared by the golden's own `extern "c"` block. */
int64_t zap_cbtest_call1(int64_t (*cb)(int64_t), int64_t x) {
    return cb(x);
}
typedef struct {
    int64_t (*cb)(int64_t);
    int64_t x;
    int64_t out;
} zap_cbtest_ctx;
static void *zap_cbtest_thread_main(void *p) {
    zap_cbtest_ctx *c = (zap_cbtest_ctx *)p;
    c->out = c->cb(c->x);
    return NULL;
}
int64_t zap_cbtest_spawn_call1(int64_t (*cb)(int64_t), int64_t x) {
    zap_cbtest_ctx c;
    c.cb = cb;
    c.x = x;
    c.out = 0;
    pthread_t t;
    /* RAW create (foreign thread) via the guarded wrapper — see
     * `zap_raw_pthread_create`. */
    if (zap_raw_pthread_create(&t, NULL, zap_cbtest_thread_main, &c) != 0) {
        return -1;
    }
    pthread_join(t, NULL);
    return c.out;
}

/* #2237: numeric-`array` (ptr, len) marshalling shims. The `ffi_array` golden
 * borrows a contiguous `array[T]` via `with pin(xs) as p:` and calls these with
 * `p.ptr` (the typed element base) + `p.len` (the element count). `sum_*` READ
 * the buffer (proving C sees the right element-typed values); `scal_f64` WRITES
 * through it in place (proving the borrow is the array's own buffer, not a copy —
 * the mutation is visible on the Zap array after the region). `complex_checksum`
 * (#2247) reads the buffer as a real C99 `double _Complex *` and weights each
 * element's real and imaginary lanes DIFFERENTLY, so the returned value matches
 * the Zap-side expectation only if the in-array `(re, im)` f64-pair layout is
 * byte-identical to `double _Complex` — a byte-identity proof of the complex128
 * ABI match on the supported targets. Test-only, underscore-namespaced; declared
 * by the golden's own `extern "c"` block. */
double zap_ffitest_sum_f64(const void *p, int64_t n) {
    const double *d = (const double *)p;
    double s = 0.0;
    for (int64_t i = 0; i < n; i++) {
        s += d[i];
    }
    return s;
}
float zap_ffitest_sum_f32(const void *p, int64_t n) {
    const float *d = (const float *)p;
    float s = 0.0f;
    for (int64_t i = 0; i < n; i++) {
        s += d[i];
    }
    return s;
}
int64_t zap_ffitest_sum_i64(const void *p, int64_t n) {
    const int64_t *d = (const int64_t *)p;
    int64_t s = 0;
    for (int64_t i = 0; i < n; i++) {
        s += d[i];
    }
    return s;
}
int64_t zap_ffitest_sum_i32(const void *p, int64_t n) {
    const int32_t *d = (const int32_t *)p;
    int64_t s = 0;
    for (int64_t i = 0; i < n; i++) {
        s += (int64_t)d[i];
    }
    return s;
}
int64_t zap_ffitest_sum_i16(const void *p, int64_t n) {
    const int16_t *d = (const int16_t *)p;
    int64_t s = 0;
    for (int64_t i = 0; i < n; i++) {
        s += (int64_t)d[i];
    }
    return s;
}
int64_t zap_ffitest_sum_i8(const void *p, int64_t n) {
    const int8_t *d = (const int8_t *)p;
    int64_t s = 0;
    for (int64_t i = 0; i < n; i++) {
        s += (int64_t)d[i];
    }
    return s;
}
int64_t zap_ffitest_sum_u64(const void *p, int64_t n) {
    const uint64_t *d = (const uint64_t *)p;
    int64_t s = 0;
    for (int64_t i = 0; i < n; i++) {
        s += (int64_t)d[i];
    }
    return s;
}
int64_t zap_ffitest_sum_u32(const void *p, int64_t n) {
    const uint32_t *d = (const uint32_t *)p;
    int64_t s = 0;
    for (int64_t i = 0; i < n; i++) {
        s += (int64_t)d[i];
    }
    return s;
}
int64_t zap_ffitest_sum_u16(const void *p, int64_t n) {
    const uint16_t *d = (const uint16_t *)p;
    int64_t s = 0;
    for (int64_t i = 0; i < n; i++) {
        s += (int64_t)d[i];
    }
    return s;
}
int64_t zap_ffitest_sum_u8(const void *p, int64_t n) {
    const uint8_t *d = (const uint8_t *)p;
    int64_t s = 0;
    for (int64_t i = 0; i < n; i++) {
        s += (int64_t)d[i];
    }
    return s;
}
/* In-place `x[i] *= k` over `n` doubles — proves write-back through a borrowed
 * (not copied) buffer (BLAS `dscal`). Returns `n` (a valued function, so the
 * golden need not declare a void-returning extern). */
int64_t zap_ffitest_scal_f64(void *p, int64_t n, double k) {
    double *d = (double *)p;
    for (int64_t i = 0; i < n; i++) {
        d[i] *= k;
    }
    return n;
}
/* #2247: read a borrowed `array[complex128]` buffer as a real C99 `double
 * _Complex *` and fold a checksum that weights each element's REAL lane by
 * `(i + 1)` and its IMAGINARY lane by `100 * (i + 1)`. The distinct per-lane,
 * per-index weights make the result a byte-identity probe: it equals the Zap-side
 * expectation only if Zap's in-array `(re, im)` f64-pair element is laid out
 * exactly like `double _Complex` (contiguous real-then-imag, 16 bytes, C99
 * §6.2.5p13). A swapped/padded/mis-strided layout would skew the sum. */
double zap_ffitest_complex_checksum(const void *p, int64_t n) {
    const double _Complex *z = (const double _Complex *)p;
    double acc = 0.0;
    for (int64_t i = 0; i < n; i++) {
        acc += creal(z[i]) * (double)(i + 1);
        acc += cimag(z[i]) * (double)(100 * (i + 1));
    }
    return acc;
}

/* #2224: nested `@repr(c)` inline-layout probe. These mirror, in C, the Zap
 * structs the `repr_c_nested` golden declares — an `Inner { int64 x; int32 y }`
 * embedded by value in an `Outer { Inner inner; int64 z }`. The shims report the
 * C compiler's `sizeof` / `offsetof` for that aggregate on the build target, so
 * the golden pins the C-ABI layout the Zap inline-embedding codegen must match
 * (LLVM's default non-packed layout == the C ABI on x86-64 SysV / aarch64 AAPCS).
 * There is no v1 way to hand a Zap-constructed `@repr(c)` value's address to C
 * (`pin` is buffer-only, ZAP5146; a `cptr[T]` only arrives FROM C), so true
 * byte-identical cross-ABI arg/return equality is asserted with by-value passing
 * in #2225; here the Zap side proves inline field access end-to-end and C pins
 * the expected offsets. Test-only, underscore-namespaced. */
typedef struct {
    int64_t x;
    int32_t y;
} ZapFfitestInner;
typedef struct {
    ZapFfitestInner inner;
    int64_t z;
} ZapFfitestOuter;
int64_t zap_ffitest_nested_sizeof(void) {
    return (int64_t)sizeof(ZapFfitestOuter);
}
int64_t zap_ffitest_nested_offset_inner(void) {
    return (int64_t)offsetof(ZapFfitestOuter, inner);
}
int64_t zap_ffitest_nested_offset_inner_y(void) {
    return (int64_t)(offsetof(ZapFfitestOuter, inner) + offsetof(ZapFfitestInner, y));
}
int64_t zap_ffitest_nested_offset_z(void) {
    return (int64_t)offsetof(ZapFfitestOuter, z);
}

/* #2225: by-value `@repr(c)` C-ABI passing. These take an aggregate BY VALUE and
 * (some) return one BY VALUE, so the golden exercises the platform classifier
 * end-to-end against a real C reference: an all-integer pair (two INTEGER
 * eightbytes / a GPR pair), a two-double vector (two SSE eightbytes / an HFA), a
 * mixed int+float 8-byte struct (one mixed eightbyte → INTEGER / a GPR), and a
 * 24-byte aggregate (SysV MEMORY `byval` + `sret`; AAPCS by hidden reference).
 * Arithmetic is integer so the expected output is exact under both collectors and
 * both arches. Test-only, underscore-namespaced. */
typedef struct {
    int64_t a;
    int64_t b;
} ZapAbiPair;
int64_t zap_ffitest_pair_sum(ZapAbiPair p) {
    return p.a + p.b;
}
ZapAbiPair zap_ffitest_pair_make(int64_t a, int64_t b) {
    ZapAbiPair p = {a, b};
    return p;
}
typedef struct {
    double x;
    double y;
} ZapAbiDvec;
int64_t zap_ffitest_dvec_code(ZapAbiDvec v) {
    return (int64_t)v.x * 1000 + (int64_t)v.y;
}
typedef struct {
    int32_t i;
    float f;
} ZapAbiMix;
int64_t zap_ffitest_mix_tag(ZapAbiMix m) {
    return (int64_t)m.i * 100 + (int64_t)m.f;
}
typedef struct {
    int64_t a;
    int64_t b;
    int64_t c;
} ZapAbiBig;
int64_t zap_ffitest_big_sum(ZapAbiBig b) {
    return b.a + b.b + b.c;
}
ZapAbiBig zap_ffitest_big_make(int64_t a, int64_t b, int64_t c) {
    ZapAbiBig s = {a, b, c};
    return s;
}

/* Handle self-test (Rules 1+2): root a fresh GC string, drop the only Zap ref,
 * force a collection, and confirm the rooted object survived and stayed readable
 * (pinned in place, so its raw address is still valid); then unroot and collect
 * again. Returns 1 on success, else 0. Deterministic under both collectors. */
int64_t zap_ffi_root_selftest(void) {
    void *obj = zap_str_new("ZROK", 4);
    int64_t id = zap_ffi_root(obj);
    obj = NULL; /* drop the C-local ref so only the root keeps it alive (immix) */
    zap_gc_collect();
    void *held = NULL;
    pthread_mutex_lock(&zap_ffi_mu);
    int64_t sidx = ZAP_FFI_ID_IDX(id);
    if (sidx >= 0 && sidx < zap_ffi_roots_hi && zap_ffi_roots[sidx].gen == ZAP_FFI_ID_GEN(id)) {
        held = zap_ffi_roots[sidx].obj;
    }
    pthread_mutex_unlock(&zap_ffi_mu);
    int ok = 0;
    if (held) {
        ZapStr *s = (ZapStr *)held;
        ok = (s->len == 4 && s->data[0] == 'Z' && s->data[1] == 'R' && s->data[2] == 'O' &&
              s->data[3] == 'K');
    }
    zap_ffi_unroot(id);
    zap_gc_collect();
    return ok ? 1 : 0;
}

/* Finalizer-based C-resource release self-test (§5 Conn→PQfinish): register a
 * finalizer (the shipped ticket-#92 mechanism) on a fresh GC wrapper, drop it,
 * and force collections — the finalizer must run exactly once. Returns the run
 * count (expected 1). Deterministic under precise Immix (prompt collection of the
 * unreachable wrapper); under Boehm's conservative scan collection is not
 * guaranteed prompt, so the golden runs this under gc-immix. */
static int64_t zap_ffi_fin_count = 0;
static void zap_ffi_fin_cb(void *obj, void *cd) {
    (void)obj;
    (void)cd;
    zap_ffi_fin_count++;
}
int64_t zap_ffi_finalizer_selftest(void) {
    zap_ffi_fin_count = 0;
    void *obj = zap_str_new("ZFIN", 4);
    zap_gc_register_finalizer(obj, zap_ffi_fin_cb, NULL);
    obj = NULL; /* unreachable: the finalizer fires on the next collection */
    zap_gc_collect(); /* queues + runs the finalizer once */
    zap_gc_collect(); /* one-shot: must not run again */
    return zap_ffi_fin_count;
}

/* Generation-tag / ABA self-test (FFI-4 #544): a released handle id must never
 * free a later occupant of the reused slot, and a double-release must be a no-op.
 * Sequence: root A, release it (slot freed, generation bumped); root B into the
 * same reused slot; then UNROOT THE STALE id of A again — B must stay rooted.
 * Also unroot a never-issued id. Returns 1 iff B survived a collection after all
 * the stale/double unroots. Deterministic under both collectors. */
int64_t zap_ffi_aba_selftest(void) {
    void *a = zap_str_new("AAAA", 4);
    int64_t ida = zap_ffi_root(a);
    a = NULL;
    zap_ffi_unroot(ida); /* release A: slot freed, gen bumped */
    zap_ffi_unroot(ida); /* double release: no-op (obj NULL + gen mismatch)    */
    void *b = zap_str_new("BBBB", 4);
    int64_t idb = zap_ffi_root(b); /* reuses A's slot, new generation          */
    b = NULL;
    zap_ffi_unroot(ida);            /* stale id of A: must NOT release B         */
    zap_ffi_unroot(((int64_t)1 << 40) | 7); /* never-issued id: no-op           */
    zap_gc_collect();               /* B must survive — still rooted via idb     */
    void *held = NULL;
    pthread_mutex_lock(&zap_ffi_mu);
    int64_t bidx = ZAP_FFI_ID_IDX(idb);
    if (bidx >= 0 && bidx < zap_ffi_roots_hi &&
        zap_ffi_roots[bidx].gen == ZAP_FFI_ID_GEN(idb)) {
        held = zap_ffi_roots[bidx].obj;
    }
    pthread_mutex_unlock(&zap_ffi_mu);
    int ok = 0;
    if (held) {
        ZapStr *s = (ZapStr *)held;
        ok = (s->len == 4 && s->data[0] == 'B' && s->data[3] == 'B');
    }
    zap_ffi_unroot(idb); /* clean up: release B */
    zap_gc_collect();
    return ok ? 1 : 0;
}

/* Atomic-leaf non-scan self-test (FFI-4 #544, §5 "Atomic buffers"): a leaf buffer
 * handed to C holds NO Zap pointers and must be allocated so the marker never
 * scans it — otherwise a pointer-shaped word C writes into it would falsely
 * retain the pointee. Plant the address of a finalizer-registered VICTIM in a
 * leaf, pin the leaf, drop the only real reference to the victim, and collect:
 * the victim must be reclaimed (its finalizer fires) because the atomic leaf is
 * never followed. If the leaf were scanned, the planted word would mark the
 * victim and the finalizer would NOT fire. Returns 1 iff the victim was collected
 * (finalizer ran exactly once). Immix-only (deterministic prompt collection). */
static int64_t zap_ffi_leaf_fin_count = 0;
static void zap_ffi_leaf_fin_cb(void *obj, void *cd) {
    (void)obj;
    (void)cd;
    zap_ffi_leaf_fin_count++;
}
int64_t zap_ffi_leaf_selftest(void) {
    zap_ffi_leaf_fin_count = 0;
    void *leaf = zap_ffi_leaf_alloc(64);
    void *pinh = zap_ffi_pin(leaf); /* keep the leaf itself live + pinned       */
    void *victim = zap_str_new("LEAF", 4);
    zap_gc_register_finalizer(victim, zap_ffi_leaf_fin_cb, NULL);
    char *data = (char *)zap_ffi_buf_ptr(leaf);
    memcpy(data, &victim, sizeof(void *)); /* a pointer-shaped word in the leaf  */
    victim = NULL;                         /* drop the only real reference       */
    zap_gc_collect(); /* victim must be collected: the atomic leaf is not scanned */
    int ok = (zap_ffi_leaf_fin_count == 1) ? 1 : 0;
    zap_ffi_unpin(pinh);
    zap_gc_collect();
    return ok;
}

/* cstr marshalling round-trip self-test (FFI-4 #544, §4/§5): a non-ASCII Zap str
 * marshals to a NUL-terminated C string (`zap_ffi_to_cstr`), C `strlen` sees the
 * byte length, and `zap_ffi_from_cstr` copies it back byte-identically; an empty
 * string marshals to a valid zero-length C string. (The embedded-NUL ValueError
 * is exercised by the `ffi_cstr` golden, which can catch the raise.) Returns 1 on
 * success. Deterministic under both collectors. */
int64_t zap_ffi_cstr_selftest(void) {
    /* "h\xc3\xa9llo" — 'é' is the two UTF-8 bytes C3 A9, so the byte length is 6. */
    void *s = zap_str_new("h\xc3\xa9llo", 6);
    void *cs = zap_ffi_to_cstr(s);
    const char *p = (const char *)zap_ffi_buf_ptr(cs);
    if (zap_ffi_buf_len(cs) != 6 || strlen(p) != 6) {
        return 0;
    }
    ZapStr *back = (ZapStr *)zap_ffi_from_cstr((void *)p);
    int ok = (back->len == 6 && memcmp(back->data, "h\xc3\xa9llo", 6) == 0) ? 1 : 0;
    void *e = zap_ffi_to_cstr(zap_str_new("", 0));
    const char *ep = (const char *)zap_ffi_buf_ptr(e);
    if (zap_ffi_buf_len(e) != 0 || strlen(ep) != 0) {
        ok = 0;
    }
    return ok;
}

/* Numeric-`array` pin self-test (#2237, §4/§5): borrow a contiguous `array[f64]`
 * element buffer (`zap_ffi_pin_array`), mutate it through the borrowed pointer as
 * a C library would, and force a collection — the precise Immix evacuator would
 * relocate an unpinned buffer, so its data base staying at the SAME address and
 * holding the written values proves the borrow is pinned in place (not copied)
 * AND that a C write is visible on the Zap array afterwards. The array HEADER is
 * rooted so this C-local `a` stays valid across the collection (the `with` region
 * keeps the binding live the same way); `zap_ffi_array_count` is the element
 * count. Returns 1 on success. Immix-only: Boehm is non-moving, so address
 * stability is trivially true there and the move invariant is vacuous. */
int64_t zap_ffi_array_pin_selftest(void) {
    void *ap = zap_array_new(DTYPE_F64, 4);
    ZapArray *a = (ZapArray *)ap;
    double *init = (double *)a->data;
    for (int i = 0; i < 4; i++) {
        init[i] = (double)(i + 1); /* [1, 2, 3, 4] */
    }
    int64_t hroot = zap_ffi_root(ap);  /* keep the header live + fixed across GC  */
    void *pin = zap_ffi_pin_array(ap); /* pin the element buffer in place         */
    void *before = a->data;
    int64_t count = zap_ffi_array_count(ap);
    double *dptr = (double *)zap_ffi_array_ptr(ap);
    for (int64_t i = 0; i < count; i++) {
        dptr[i] *= 10.0; /* write through the borrowed pointer: [10, 20, 30, 40] */
    }
    zap_gc_collect(); /* precise Immix would relocate an unpinned buffer here     */
    int ok = (a->data == before) && (count == 4);
    if (ok) {
        const double *chk = (const double *)zap_ffi_array_ptr(ap);
        ok = (chk[0] == 10.0 && chk[1] == 20.0 && chk[2] == 30.0 && chk[3] == 40.0) ? 1 : 0;
    }
    zap_ffi_unpin(pin);
    zap_ffi_unroot(hroot);
    zap_gc_collect();
    return ok ? 1 : 0;
}

/* `ffi.on_finalize` self-test (FFI-4 #544, §5 "C → Zap (C owns)"): register a C
 * free function as a wrapper's finalizer via the shipped `zap_ffi_on_finalize`
 * path and confirm it runs exactly once, with the correct `raw` argument, when
 * the wrapper is collected. The "C free" is a counting shim that records the raw
 * pointer it was handed. Returns 1 iff it ran once with the expected raw value.
 * Immix-only (deterministic prompt collection). */
static int64_t zap_ffi_onfin_count = 0;
static void *zap_ffi_onfin_seen_raw = NULL;
static void zap_ffi_onfin_free_shim(void *raw) {
    zap_ffi_onfin_count++;
    zap_ffi_onfin_seen_raw = raw;
}
int64_t zap_ffi_onfinalize_selftest(void) {
    zap_ffi_onfin_count = 0;
    zap_ffi_onfin_seen_raw = NULL;
    void *wrapper = zap_str_new("WRAP", 4);
    void *raw = (void *)(intptr_t)0xBEEF; /* a stand-in C resource handle        */
    zap_ffi_on_finalize(wrapper, (void *)zap_ffi_onfin_free_shim, raw);
    wrapper = NULL;
    zap_gc_collect(); /* queues + runs the finalizer once                        */
    zap_gc_collect(); /* one-shot: must not run again                            */
    return (zap_ffi_onfin_count == 1 && zap_ffi_onfin_seen_raw == raw) ? 1 : 0;
}

/* ===========================================================================
 * C FFI errno / return-code -> typed exception (FFI-5, #545)
 * ===========================================================================
 * docs/design/c-ffi.md §8. The safe-wrapper layer (`ffi.checked` /
 * `ffi.checked_code`, opt-in) translates a C failure signal into a Zap typed
 * exception. THE CRUX (§8): `errno` is thread-local libc state the C call sets,
 * and `zap_exitsyscall` (the FFI-0 boundary exit) CLOBBERS it — it waits out an
 * in-flight GC (`zap_leave_blocking` runs collector libc) and may context-swap
 * into the scheduler. So the generated CHECKED lowering reads errno with
 * `zap_errno_read()` in the instruction gap BETWEEN the raw C call and
 * `exitsyscall`, capturing it into an SSA value `exitsyscall` can no longer
 * touch. These helpers RAISE from the already-captured value, AFTER exitsyscall,
 * on an ACTIVE mutator (allocating the message needs a live P). The raw/unchecked
 * `extern` call (FFI-3) is untouched — it never reads errno and never raises.
 *
 * The errno->exception mapping mirrors os_fs's `zap_sys_fail_errno` EXACTLY
 * (ENOENT -> FileNotFoundError, every other errno -> OSError; message
 * "<op>: <strerror>"), reusing the shipped exception hierarchy — #545 adds NO new
 * exception type (a dedicated `FFIError` subtype is maintainer-gated, tracked as a
 * follow-up). os_fs's helper is `static` and its include comes LATER in this TU,
 * so the mapping is replicated here over the public `zap_panic_typed`. */
#include <errno.h>
#include <string.h>

/* Read thread-local errno. An opaque external call in the checked lowering: its
 * body calls no libc that sets errno, and LLVM may not sink it past the adjacent
 * opaque `zap_exitsyscall`, so the capture point is stable. */
int32_t zap_errno_read(void) { return (int32_t)errno; }

/* Raise the errno-family exception for a failed checked C call. `op_str` is the C
 * function name (a `ZapStr*`); `err` is the errno the lowering captured in the
 * gap before exitsyscall. Never returns (unwinds via the LLVM personality,
 * exactly like os_fs). */
void zap_ffi_raise_errno(void *op_str, int32_t err) {
    ZapStr *s = (ZapStr *)op_str;
    int64_t type_id = (err == ENOENT) ? ZAP_EXC_FILE_NOT_FOUND_ERROR : ZAP_EXC_OS_ERROR;
    char buf[512];
    int n = snprintf(buf, sizeof buf, "%.*s: %s", s ? (int)s->len : 3,
                     s ? s->data : "ffi", strerror((int)err));
    if (n < 0) {
        n = 0;
    }
    if (n >= (int)sizeof buf) {
        n = (int)sizeof buf - 1;
    }
    zap_panic_typed(type_id, zap_str_new(buf, (int64_t)n));
}

/* Raise the returned-error-code exception for a failed `ffi.checked_code` call.
 * v1 reuses OSError (no new `FFIError` type — maintainer-gated follow-up). `rc` is
 * the failing code the C function returned. Never returns. */
void zap_ffi_raise_code(void *op_str, int64_t rc) {
    ZapStr *s = (ZapStr *)op_str;
    char buf[512];
    int n = snprintf(buf, sizeof buf, "%.*s: error code %lld", s ? (int)s->len : 3,
                     s ? s->data : "ffi", (long long)rc);
    if (n < 0) {
        n = 0;
    }
    if (n >= (int)sizeof buf) {
        n = (int)sizeof buf - 1;
    }
    zap_panic_typed(ZAP_EXC_OS_ERROR, zap_str_new(buf, (int64_t)n));
}

/* Raise the returned-error-code exception for a failed `ffi.checked_code(...,
 * strerror=fn)` call (FFI-5 follow-up / #2241). Like `zap_ffi_raise_code`, but
 * the message carries the LIBRARY'S OWN domain text — `dom` is the `const char*`
 * the user's `strerror=` mapper (e.g. `gai_strerror`, `sqlite3_errstr`) returned
 * for `rc`, decoded here on the cold failure path AFTER exitsyscall. Still
 * reuses OSError (no new `FFIError` type — maintainer-gated). A NULL `dom` falls
 * back to the bare `error code <rc>` form. Never returns. */
void zap_ffi_raise_code_str(void *op_str, int64_t rc, const char *dom) {
    ZapStr *s = (ZapStr *)op_str;
    char buf[512];
    int n;
    if (dom != NULL) {
        n = snprintf(buf, sizeof buf, "%.*s: %s", s ? (int)s->len : 3,
                     s ? s->data : "ffi", dom);
    } else {
        n = snprintf(buf, sizeof buf, "%.*s: error code %lld", s ? (int)s->len : 3,
                     s ? s->data : "ffi", (long long)rc);
    }
    if (n < 0) {
        n = 0;
    }
    if (n >= (int)sizeof buf) {
        n = (int)sizeof buf - 1;
    }
    zap_panic_typed(ZAP_EXC_OS_ERROR, zap_str_new(buf, (int64_t)n));
}

/* FFI-5 (#545) self-test: a CAPTURED errno value must survive the clobber that
 * `zap_exitsyscall` can inflict AFTER the capture point. Reproduces the exact
 * checked-lowering sequence on the mutator thread — entersyscall; <C sets errno>;
 * `zap_errno_read`; exitsyscall — then deterministically clobbers thread-local
 * errno to a garbage sentinel (modelling exitsyscall's worst case), and confirms
 * the captured value is unaffected. Pairs with the host ZIR golden (which proves
 * the generated code positions the read BEFORE exitsyscall) for the full
 * no-clobber guarantee. Deterministic under both collectors. Returns 1 iff the
 * captured value equals the errno the "C call" set. */
int64_t zap_ffi_errno_capture_selftest(void) {
    errno = 0;
    zap_entersyscall();
    errno = ENOENT; /* model the C call setting errno */
    int32_t saved = zap_errno_read(); /* capture in the gap, before exitsyscall */
    zap_exitsyscall();                /* heavy: in the real world clobbers errno */
    errno = 0x5BAD;                   /* worst-case post-capture clobber */
    return (saved == ENOENT) ? 1 : 0; /* the captured value, immune to the clobber */
}

/* FFI-5 (#545) test shims: one C function per documented failure convention, for
 * the `ffi.checked` / `ffi.checked_code` goldens (declared to Zap via an
 * `extern "c":` block in the golden). */
/* return == -1 + errno (the POSIX convention). `e` is the errno to set on
 * failure; `e == 0` SUCCEEDS, returning a valid value while still setting errno —
 * so the golden proves errno is NOT consulted on the success path. */
int32_t zap_ffitest_errno_call(int32_t e) {
    if (e == 0) {
        errno = EINVAL; /* set but must be ignored (success) */
        return 7;
    }
    errno = e;
    return -1;
}
/* return == NULL + errno. Success returns a stable non-NULL pointer (a string
 * literal address — never freed, no GC entanglement). */
void *zap_ffitest_null_call(int32_t e) {
    if (e == 0) {
        errno = EINVAL;
        return (void *)"ok";
    }
    errno = e;
    return NULL;
}
/* a RETURNED error code (no errno): `rc` is returned verbatim, for checked_code. */
int32_t zap_ffitest_code_call(int32_t rc) { return rc; }
/* a domain `strerror`-style mapper (FFI-5 follow-up / #2241): maps a returned
 * error code to a STATIC domain string (never freed, no GC entanglement), for
 * the `ffi.checked_code(..., strerror=...)` golden. Deterministic and
 * collector-independent. Models `gai_strerror`/`sqlite3_errstr`. */
const char *zap_ffitest_strerror(int32_t code) {
    switch (code) {
    case 5:
        return "simulated domain failure";
    case 7:
        return "another domain failure";
    default:
        return "unknown domain error";
    }
}
/* an `errcheck`-shaped shim (FFI-5 follow-up / #2241): returns `v` verbatim and
 * sets errno to `e` (so the `ffi.checked(..., errcheck=...)` golden can prove the
 * gap-captured errno is used for the message even when a custom predicate — not
 * the -1 sentinel — decides failure). */
int32_t zap_ffitest_pred_call(int32_t v, int32_t e) {
    errno = e;
    return v;
}
/* an OUT-PARAM shim (FFI-5 follow-up / #2244): writes `status` into the caller's
 * `*out` (an `int*` out-parameter) and returns a fixed DATA value (100) as its
 * return — so the `ffi.checked_out(..., code=out, ok=0)` golden proves the raw
 * return flows on success while the status/error code is read back from caller
 * memory (which `zap_exitsyscall` never clobbers). Deterministic and
 * collector-independent. Models e.g. `posix_spawn`-style `int*` status APIs. */
int32_t zap_ffitest_outparam_call(int32_t status, int32_t *out) {
    if (out != NULL) {
        *out = status;
    }
    return 100;
}

/* The effective MAXPROCS (worker-M count). Exposed as `runtime.maxprocs()`. */
int64_t zap_runtime_maxprocs(void) {
    zap_sched_init(0); /* materialize the default if nothing spawned yet */
    return (int64_t)g_nm;
}

static void zap_sched_init_once(void) {
#ifndef ZAP_GC_IMMIX
    GC_call_with_alloc_lock(zap_install_stack_scan, NULL);
#endif
#if defined(ZAP_PLATFORM_POSIX) && !defined(ZAP_GC_IMMIX)
    /* I#885: before any worker can run a coroutine. See `zap_sp_corrector`. */
    GC_set_sp_corrector(zap_sp_corrector);
#endif
    g_nm = zap_maxprocs();
    g_ps = (P *)ZAP_INFRA_ALLOC((size_t)g_nm * sizeof(P));
    g_ms = (M *)ZAP_INFRA_ALLOC((size_t)g_nm * sizeof(M));
    for (int i = 0; i < g_nm; i++) {
        pthread_mutex_init(&g_ps[i].mu, NULL);
        g_ps[i].head = g_ps[i].tail = NULL;
        /* FFI-0 (#540): each P starts RUNNING, bound to initial worker i. */
        g_ps[i].status = P_RUNNING;
        g_ps[i].syscall_since = 0;
        g_ps[i].pidle_next = NULL;
        memset(&g_ms[i], 0, sizeof(M));
        g_ms[i].p = &g_ps[i];
        /* FFI-0 (#540): per-M idle-park condvar (waited on the shared g_sched_mu),
         * and link every initial M into the registry g_allm the monitor and
         * shutdown walk. mon_last/in_syscall/nextp/oldp are zeroed by memset;
         * heap_m stays 0 (these Ms live in g_ms[], never freed individually). */
        pthread_cond_init(&g_ms[i].run_cv, NULL);
        g_ms[i].allm_next = g_allm;
        g_allm = &g_ms[i];
    }
    /* Install the async-preemption handler BEFORE the workers start, so they
     * inherit it; SIGURG stays unblocked on workers (default), the monitor and
     * non-worker threads block it (ticket #172). */
    zap_preempt_install();
#ifndef ZAP_GC_IMMIX
    /* Bracket Boehm stop-the-world so the handler never switches a thread the
     * collector is suspending (see zap_boehm_gc_event). */
    GC_set_on_collection_event(zap_boehm_gc_event);
#endif
    for (int i = 0; i < g_nm; i++) {
        int rc = zap_gc_pthread_create(&g_ms[i].thread, NULL, worker_main, &g_ms[i]);
        if (rc != 0) {
            fprintf(stderr, "zap: failed to start scheduler thread (%d)\n", rc);
            abort();
        }
    }
    /* The preemption monitor: samples schedticks and signals monopolizing Ms. */
    if (zap_gc_pthread_create(&g_monitor_thread, NULL, zap_monitor_main, NULL) == 0) {
        g_monitor_started = 1;
    }
    /* ZAP_PROFILE=cpu: start the CPU profiler now that the worker Ms it samples
     * exist (ticket #78). A no-op unless the env requested it. */
    zap_profile_env_maybe_start();
}

/* `zap_sched_init(n_threads)` — the design's named entry point. A value <= 0
 * means "use the default" (ZAP_MAXPROCS / hardware threads). The scheduler is
 * started at most once; an explicit n only takes effect if it is the first call
 * (before any spawn), honoring the env override otherwise. */
void zap_sched_init(int64_t n_threads) {
    if (n_threads > 0 && !g_ms) {
        /* Seed the env-less default so zap_maxprocs picks this up. */
        static char buf[32];
        if (!getenv("MAXPROCS")) {
            snprintf(buf, sizeof(buf), "%lld", (long long)n_threads);
            zap_setenv_compat("MAXPROCS", buf, 0);
        }
    }
    pthread_once(&g_sched_once, zap_sched_init_once);
}

/* ---- spawn + root-scope join ---------------------------------------------- */
/* `zap_spawn(trampoline, closure)` keeps #25's signature. The trampoline is the
 * codegen-synthesized `void *(*)(void *)` that unpacks the eagerly-evaluated
 * argument closure and calls the target; here it becomes a new G enqueued on the
 * scheduler (G alloc + enqueue, design/0005 "Runtime entry points"). */
void zap_spawn(void *fn_, void *arg) {
    zap_sched_init(0);
    zap_np_lock(&g_live_mu);
    g_live++;
    zap_np_unlock(&g_live_mu);
    G *g = galloc(fn_, arg);
    g->in_live = 1; /* joined by the implicit root scope at program exit */
    zap_race_on_spawn(g); /* --race: parent->child happens-before edge (#678) */
    sched_enqueue(g);
}

/* `spawn detached <call>` (ticket #50, D-0044): a coroutine owned by nothing —
 * never awaited, and not counted in the program-exit join, so a still-running
 * detached coroutine is terminated when `main` returns (Go goroutine
 * semantics). */
void zap_spawn_detached(void *fn_, void *arg) {
    zap_sched_init(0);
    G *g = galloc(fn_, arg);
    /* in_live stays 0 and scope stays NULL: no join barrier owns it. */
    zap_race_on_spawn(g); /* --race: parent->child happens-before edge (#678) */
    sched_enqueue(g);
}

/* The implicit root scope's join at program exit (emitted at `main`'s return):
 * block until every spawned G (and its descendants) has finished, then stop the
 * worker Ms. A no-op if nothing ever spawned (scheduler never started). */
static void threading_timers_shutdown(void);
static void netpoll_shutdown(void);   /* fwd (netpoller section, below) */
static void zap_signal_shutdown(void); /* fwd (signals section, #77, below) */
void zap_rt_join_all(void) {
    if (!g_ms) {
        threading_timers_shutdown();
        /* Main may have used signals or the netpoller without spawning. */
        zap_signal_shutdown();
        netpoll_shutdown();
        return;
    }
    /* Precise GC (#48): the main thread blocks here until every spawned G
     * finishes. Mark it GC-safe so collections triggered by the workers proceed
     * without waiting for the (idle) main thread. */
    zap_enter_blocking();
    zap_np_lock(&g_live_mu);
    while (g_live > 0) {
        pthread_cond_wait(&g_live_cv, &g_live_mu);
    }
    zap_np_unlock(&g_live_mu);
    zap_leave_blocking();
    /* Every coroutine has finished: stop the CPU profiler and flush its folded
     * output (ticket #78). Done here, before the workers are joined, so a
     * whole-run `ZAP_PROFILE=cpu` profile is written on normal program exit. No
     * coroutine is on-CPU any more, so the monitor has nothing left to sample. */
    zap_profile_stop();
    /* Every pinned coroutine has finished (g_live hit 0 above), so every
     * dedicated LockOSThread M is tearing down; wait for them before stopping
     * the shared pool (ticket #172). */
    zap_np_lock(&g_ded_mu);
    while (g_ded_live > 0) {
        pthread_cond_wait(&g_ded_cv, &g_ded_mu);
    }
    zap_np_unlock(&g_ded_mu);
    zap_np_lock(&g_idle_mu);
    __atomic_store_n(&g_shutdown, 1, __ATOMIC_RELAXED);
    pthread_cond_broadcast(&g_idle_cv);
    zap_np_unlock(&g_idle_mu);
    /* FFI-0 (#540): wake every M parked idle-no-P on g_midle so it observes the
     * shutdown flag and exits. The store above is published before we take
     * g_sched_mu, and a parked M rechecks g_shutdown in its wait predicate under
     * g_sched_mu, so there is no lost wakeup (a worker mid-decision either sees
     * the flag and skips the park, or is already in pthread_cond_wait and gets
     * this signal). No coroutine remains (g_live == 0), so no M is mid-syscall. */
    zap_np_lock(&g_sched_mu);
    for (M *m = g_midle; m; m = m->idle_next) {
        pthread_cond_signal(&m->run_cv);
    }
    zap_np_unlock(&g_sched_mu);
    threading_timers_shutdown();
    /* Stop the preemption monitor (it polls g_shutdown every slice) BEFORE we
     * free any g_allm node — the monitor walks g_allm lock-free. */
    if (g_monitor_started) {
        zap_gc_pthread_join(g_monitor_thread, NULL);
        g_monitor_started = 0;
    }
    /* FFI-0 (#540): join EVERY worker M via the registry (initial g_ms[] entries
     * + newm rescue Ms), not just g_ms[0..g_nm). The monitor is already joined
     * and no newm can run now, so g_allm is stable. Free heap-allocated rescue
     * Ms (and destroy their run_cv) after joining; initial Ms live in g_ms[]. */
    {
        M *m = g_allm;
        while (m) {
            M *next = m->allm_next;
            zap_gc_pthread_join(m->thread, NULL);
            if (m->heap_m) {
                pthread_cond_destroy(&m->run_cv);
                free(m);
            }
            m = next;
        }
        g_allm = NULL;
    }
    /* All worker Ms are joined, so no SIGPROF handler can still be running: free
     * the per-M profiler ring buffers (ticket #78). */
    zap_profile_teardown();
    /* Stop the signal thread and netpoller after the scheduler workers exit. */
    zap_signal_shutdown();
    netpoll_shutdown();
}

/* ---- structured concurrency: scope / detached / ExceptionGroup ------------ *
 * (ticket #50, D-0044/D-0045, design/0005-concurrency.md "Structured
 * concurrency"). A `scope:` block owns every coroutine spawned in it and is the
 * join point at its dedent:
 *   - normal exit  -> `zap_scope_exit`: await all owned coroutines; if any
 *     failed, re-raise — a single exception, or an aggregate `ExceptionGroup`
 *     carrying all of them when several failed concurrently (D-0045).
 *   - failure / early exit -> `zap_scope_exit_cancel`: request cancellation,
 *     await the owned coroutines, and let the parent's in-flight exception win
 *     (its children's are discarded).
 *
 * Cancellation is cooperative (design/0005 "Cancellation is cooperative"): a
 * cancelled scope arms its coroutines, and the cancel takes effect at the next
 * cancellation point reached — a channel send/receive or an explicit
 * `checkpoint()` — where the runtime raises `Cancelled`. `Cancelled` rides the
 * ordinary unwinder (so `finally`/`with` cleanups run) and is *not* recorded as
 * a scope failure. Deadline, signal, failure, and early-exit cancellation
 * share one channel-aware wake path. Nested scope joins park their G. */

typedef struct Scope {
    pthread_mutex_t mu;
    pthread_cond_t cv;      /* broadcast when `live` reaches 0 (join barrier)   */
    int64_t live;          /* owned coroutines not yet finished                */
    int cancelled;         /* cancellation requested (armed cooperatively)     */
    int timed_out;
    struct Scope *parent;  /* immutable ancestry; parent awaits this scope's G */
    Waiter *joiners;
    int on_error;          /* 0 = Cancel (default), 1 = Wait (D-0044)          */
    void **excs;           /* collected typed exceptions from owned coroutines */
    int64_t nexc;
    int64_t exc_cap;
    /* Deadline reporting (I#475). Captured by the deadline at the moment it
     * fires — i.e. the complete set of coroutines still outstanding — and read
     * back when `ScopeTimeout` is built. `timeout_msg` is a malloc'd C buffer
     * (not GC-managed), freed when the exception is built. */
    int64_t deadline_ms;
    char *timeout_msg;
    int64_t timeout_msg_len;
} Scope;

/* The shared `Cancelled` sentinel (a BaseException-ish marker, design/0005): a
 * single cached ZapStr whose pointer identity marks a cooperative cancel, so a
 * cancelled sibling is told apart from a genuine failure by identity, not text.
 * Held in a GC-scanned static, so it stays live. */
static void *g_cancelled = NULL;
static pthread_mutex_t g_cancelled_mu = PTHREAD_MUTEX_INITIALIZER;
static void *cancelled_exc(void) {
    zap_np_lock(&g_cancelled_mu);
    if (!g_cancelled) {
        g_cancelled = zap_exception_new(ZAP_EXC_CANCELLED, zap_str_new("Cancelled", 9));
    }
    zap_np_unlock(&g_cancelled_mu);
    return g_cancelled;
}

/* Yield the current coroutine back to the scheduler (a cooperative scheduling
 * point). A no-op on a native thread (e.g. `main`), which does not run on an M.
 * The scheduler requeues a G left in G_RUNNABLE (see `switch_to_g`). */
static void cosched(void) {
    M *m = cur_m;
    if (!m || !m->current) {
        return;
    }
    G *g = m->current;
    char probe;
    if ((uintptr_t)&probe < (uintptr_t)g->stack + ZAP_STACK_REDZONE) {
        zap_stack_overflow();
    }
    /* A yield is a safe point: any no-preempt window the caller opened ends here
     * (it holds no lock at a cooperative yield) — but the depth is cleared by
     * `switch_to_g` AFTER the swap, not here, so the state-store -> swap span
     * stays non-preemptible (I#889, see `g_enter_switch_out`). */
    g_enter_switch_out(g);
    g->state = G_RUNNABLE;
    zap_ctx_swap(&g->ctx, &m->sched_ctx);
}

/* Preemptive yield (ticket #172): like `cosched`, but asks the scheduler to
 * requeue this coroutine on the GLOBAL queue (behind its peers) so a long
 * CPU-bound coroutine cannot re-grab its M immediately. Invoked from a safepoint
 * (precise GC) or the async-preemption signal handler (Boehm). */
static void copreempt(void) {
    M *m = cur_m;
    if (!m || !m->current) {
        return;
    }
    G *g = m->current;
    /* A LockOSThread-pinned coroutine owns its M outright — never preempt it for
     * fairness (it is not sharing the thread with anyone). */
    if (g->locked_m) {
        return;
    }
    /* No stack-redzone probe here (unlike cosched): a preemptive yield grows no
     * user stack — it only switches away — and this can run in signal context
     * (Boehm), where zap_panic would be unsafe. A genuinely near-full stack is
     * still caught at the next cooperative cosched/copark in normal context. */
    g_enter_switch_out(g); /* I#889; cleared by switch_to_g after the swap */
    g->state = G_RUNNABLE;
    g->preempt_requeue = 1;
#if defined(ZAP_PLATFORM_WINDOWS)
    /* The coroutine has now yielded (we are about to swap away): clear the per-M
     * in-flight guard so the monitor may hijack this M again on a later slice —
     * the exact analogue of the Unix handler returning and unblocking SIGURG
     * (ticket #197 Q5). The swap below happens immediately, so the window before
     * it in which the ~10 ms monitor could re-fire is effectively nil. */
    InterlockedExchange(&m->in_hijack, 0);
#endif
    zap_ctx_swap(&g->ctx, &m->sched_ctx);
}

/* Is the current coroutine's owning scope cancelled? (0 on a native thread or an
 * unowned coroutine.) */
static int g_is_cancelled(void) {
    M *m = cur_m;
    G *g = m ? m->current : NULL;
    /* #1398: walk from the innermost lexical scope this coroutine is executing in,
     * not its spawn scope, so a cancellation point in a nested `scope:` body
     * observes that scope's own cancel (and every enclosing scope's, via the
     * parent chain). `cancel_scope` equals `scope` for a coroutine that has
     * entered no nested scope, so the common case is unchanged. */
    if (!g || !g->cancel_scope) {
        return 0;
    }
    for (Scope *sc = g->cancel_scope; sc; sc = sc->parent) {
        zap_np_lock(&sc->mu);
        int cancelled = sc->cancelled;
        zap_np_unlock(&sc->mu);
        if (cancelled) return 1;
    }
    return 0;
}

/* A cancellation point: raise `Cancelled` if the current coroutine was armed. */
static void zap_check_cancel(void) {
    if (g_is_cancelled()) {
        zap_raise(cancelled_exc());
    }
}

/* `checkpoint()` (D-0044): an explicit cancellation point for long CPU-bound
 * loops. Observes a pending cancel, then yields so siblings make progress. */
void zap_checkpoint(void) {
    zap_check_cancel();
    cosched();
}

/* An owned coroutine finished: drop it from its scope's live count and wake the
 * join barrier when the last one leaves. */
static void coready(Waiter *w);
static void copark(pthread_mutex_t *mu, Waiter *w);
static void scope_gdone(Scope *sc) {
    zap_np_lock(&sc->mu);
    if (--sc->live == 0) {
        pthread_cond_broadcast(&sc->cv);
        while (sc->joiners) {
            Waiter *w = sc->joiners; sc->joiners = w->next;
            coready(w);
        }
    }
    zap_np_unlock(&sc->mu);
}

/* `zap_scope_enter(on_error)` opens a scope (ticket #50). The handle is returned
 * to the generated code, which keeps it live on its (conservatively scanned)
 * frame and hands it to each owned `spawn` and to the matching exit call. */
void *zap_scope_enter(int64_t on_error) {
    Scope *sc = (Scope *)zap_obj(&zap_desc_scope);
    pthread_mutex_init(&sc->mu, NULL);
    pthread_cond_init(&sc->cv, NULL);
    sc->live = 0;
    sc->cancelled = 0;
    sc->timed_out = 0;
    sc->joiners = NULL;
    sc->parent = cur_m && cur_m->current ? cur_m->current->scope : NULL;
    sc->on_error = on_error == 1 ? 1 : 0;
    sc->excs = NULL;
    sc->nexc = 0;
    sc->exc_cap = 0;
    sc->deadline_ms = 0;
    sc->timeout_msg = NULL;
    sc->timeout_msg_len = 0;
    /* #1398: the entering coroutine now executes THIS scope's body, so a
     * cancellation point in the body (sleep / channel wait / checkpoint) must
     * select against `sc`. The matching exit restores `cancel_scope` to the
     * enclosing scope via `sc->parent` (finalized by `zap_scope_set_parent`).
     * Spawn ownership (`g->scope`) is deliberately left untouched. A scope opened
     * on `main`'s native thread has no G and needs no tracking (its sleeps fall
     * back to blocking, with no cancellation point). */
    G *g = cur_m ? cur_m->current : NULL;
    if (g) {
        g->cancel_scope = sc;
    }
    return sc;
}

/* Lexically nested scopes on main also belong to their enclosing scope. */
void zap_scope_set_parent(void *scope_, void *parent_) {
    ((Scope *)scope_)->parent = (Scope *)parent_;
}
static void scope_request_cancel(Scope *sc); /* shared channel-aware cancel */
static void *scope_timeout_exc(Scope *sc);    /* build ScopeTimeout w/ pending set */
/* Release the captured pending-set buffer when a deadline fired but `ScopeTimeout`
 * is NOT what surfaces (a child failure outranks it), so the malloc'd report does
 * not leak. */
static void scope_discard_timeout_msg(Scope *sc) {
    zap_np_lock(&sc->mu);
    char *buf = sc->timeout_msg;
    sc->timeout_msg = NULL;
    sc->timeout_msg_len = 0;
    zap_np_unlock(&sc->mu);
    free(buf);
}

/* `spawn <call>` inside a `scope:` (ticket #50): a coroutine owned by `scope`,
 * awaited at the scope's dedent rather than at program exit. `name` is a static
 * C-string identifying the spawn target, carried for `ScopeTimeout` reports and
 * the coroutine dump (I#475 / D-0058). */
void zap_spawn_scoped(void *fn_, void *arg, void *scope_, const char *name) {
    zap_sched_init(0);
    Scope *sc = (Scope *)scope_;
    zap_np_lock(&sc->mu);
    sc->live++;
    zap_np_unlock(&sc->mu);
    G *g = galloc(fn_, arg);
    g->scope = sc; /* in_live stays 0: the scope, not the root join, owns it */
    g->cancel_scope = sc; /* #1398: the child starts executing inside its spawn scope */
    g->name = name;
    zap_race_on_spawn(g); /* --race: parent->child happens-before edge (#678) */
    sched_enqueue(g);
}

/* ===========================================================================
 * Coroutine-local execution context (#1237, D-PROVISIONAL) — Zap's analogue of
 * Python `contextvars`. A `ContextVar[T]` object's IDENTITY (its pointer) is the
 * lookup key. The per-coroutine bindings live as an immutable cons-list hung off
 * the running coroutine's `G->coctx` (see the field comment on `struct G`), so a
 * binding survives park/resume and worker migration, interleaved coroutines on
 * one worker stay isolated, and a spawned child inherits a snapshot (galloc).
 *
 * Value representation: each node carries BOTH a traced reference slot
 * (`value_ref`, for a reference-typed `ContextVar`) and an untraced word slot
 * (`value_word`, for an `int64`-typed one). A node's `var->elem_ptr` says which
 * is live. The node's precise GC descriptor traces {var, value_ref, next} only,
 * so a scalar word is never mis-scanned as a pointer and a reference value is
 * always kept alive and forwarded — the D-0078 §4.4 invariant, without boxing.
 * ======================================================================== */

/* `zap_main_coctx` (the main-thread context head) is declared above `galloc`
 * so a spawn from `main` can snapshot it; it is registered as a precise-GC root
 * in `zap_gc_register_statics` so its nodes are traced (under Boehm the static
 * data segment is scanned conservatively anyway). */

typedef struct ZapCtxVar {
    void *name;         /* ZapStr* — the variable's name (diagnostics)          */
    void *default_ref;  /* reference default (elem_ptr), or NULL                */
    int64_t default_word; /* int64 default (!elem_ptr); untraced                */
    uint8_t has_default;/* 1 iff get() returns the default when unbound         */
    uint8_t elem_ptr;   /* 1 iff values are references (get/set_ptr), else word */
    uint8_t thread_local_key; /* private key reserved for threading.local */
} ZapCtxVar;

typedef struct ZapCtxNode {
    struct ZapCtxVar *var;    /* the key this node binds                        */
    void *value_ref;          /* reference value (elem_ptr), or NULL            */
    struct ZapCtxNode *next;  /* older bindings (immutable tail)                */
    int64_t value_word;       /* int64 value (!elem_ptr); untraced              */
} ZapCtxNode;

typedef struct ZapCtxToken {
    struct ZapCtxNode *prev_head; /* G->coctx just before the matching set()    */
    struct ZapCtxVar *var;        /* the var set() bound (diagnostics only)     */
} ZapCtxToken;

static void *thread_local_get(ZapCtxVar *var);
static void thread_local_set(ZapCtxVar *var, void *ref);

/* Allocate a ContextVar key object. `_ptr` stores a reference default, `_i64` a
 * word default; `has_default` says whether the default is meaningful. */
void *zap_ctxvar_new_ptr(void *name, void *dflt, int64_t has_default) {
    ZapCtxVar *v = (ZapCtxVar *)zap_obj(&zap_desc_ctxvar);
    v->name = name;
    v->default_ref = dflt;
    v->default_word = 0;
    v->has_default = has_default ? 1 : 0;
    v->elem_ptr = 1;
    v->thread_local_key = 0;
    return v;
}

void *zap_ctxvar_new_i64(void *name, int64_t dflt, int64_t has_default) {
    ZapCtxVar *v = (ZapCtxVar *)zap_obj(&zap_desc_ctxvar);
    v->name = name;
    v->default_ref = NULL;
    v->default_word = dflt;
    v->has_default = has_default ? 1 : 0;
    v->elem_ptr = 0;
    v->thread_local_key = 0;
    return v;
}

/* The running coroutine's context head, or NULL off a coroutine (on `main`'s
 * native thread before/without spawning). A plain non-coroutine `main` has no G,
 * so it keeps one implicit process-wide chain here. */
static void *zap_ctx_head(void) {
    G *g = cur_m ? cur_m->current : NULL;
    return g ? g->coctx : zap_main_coctx;
}

static void zap_ctx_set_head(void *head) {
    G *g = cur_m ? cur_m->current : NULL;
    if (g) {
        g->coctx = head;
    } else {
        zap_main_coctx = head;
    }
}

/* Find the newest live binding of `var` for the current coroutine, or NULL. */
static ZapCtxNode *zap_ctxvar_find(ZapCtxVar *var) {
    for (ZapCtxNode *n = (ZapCtxNode *)zap_ctx_head(); n; n = n->next) {
        if (n->var == var) {
            return n;
        }
    }
    return NULL;
}

__attribute__((noreturn)) static void zap_ctxvar_unbound(ZapCtxVar *var) {
    /* LookupError (the Python base of KeyError/IndexError), catchable. The name
     * is carried on the var for a future richer message; v1 keeps a fixed string
     * to stay independent of the ZapStr header layout. */
    (void)var;
    static const char m[] = "ContextVar has no value and no default";
    zap_panic_typed(ZAP_EXC_LOOKUP_ERROR, zap_str_new(m, (int64_t)sizeof(m) - 1));
}

void *zap_ctxvar_get_ptr(void *var_) {
    ZapCtxVar *var = (ZapCtxVar *)var_;
    if (var->thread_local_key) {
        void *value = thread_local_get(var);
        if (value) {
            return value;
        }
        zap_ctxvar_unbound(var);
    }
    ZapCtxNode *n = zap_ctxvar_find(var);
    if (n) {
        return n->value_ref;
    }
    if (var->has_default) {
        return var->default_ref;
    }
    zap_ctxvar_unbound(var);
}

int64_t zap_ctxvar_get_i64(void *var_) {
    ZapCtxVar *var = (ZapCtxVar *)var_;
    ZapCtxNode *n = zap_ctxvar_find(var);
    if (n) {
        return n->value_word;
    }
    if (var->has_default) {
        return var->default_word;
    }
    zap_ctxvar_unbound(var);
}

/* Bind `var` for the current coroutine, returning a token that restores the
 * previous context when passed to reset(). The new node PREPENDS to the current
 * head; the immutable tail is shared, so reset() is an O(1) head restore and two
 * interleaved coroutines (distinct heads) never observe each other's set. */
static void *zap_ctxvar_set_common(ZapCtxVar *var, void *ref, int64_t word) {
    void *prev = zap_ctx_head();
    ZapCtxNode *node = (ZapCtxNode *)zap_obj(&zap_desc_ctxnode);
    node->var = var;
    node->value_ref = ref;
    node->value_word = word;
    node->next = (ZapCtxNode *)prev;
    zap_ctx_set_head(node);
    ZapCtxToken *tok = (ZapCtxToken *)zap_obj(&zap_desc_ctxtoken);
    tok->prev_head = (ZapCtxNode *)prev;
    tok->var = var;
    return tok;
}

void *zap_ctxvar_set_ptr(void *var_, void *val) {
    ZapCtxVar *var = (ZapCtxVar *)var_;
    if (var->thread_local_key) {
        thread_local_set(var, val);
        return NULL;
    }
    return zap_ctxvar_set_common(var, val, 0);
}

void *zap_ctxvar_set_i64(void *var_, int64_t val) {
    return zap_ctxvar_set_common((ZapCtxVar *)var_, NULL, val);
}

/* Restore the context to the state captured by `token` (the head just before the
 * matching set()). Strictly-nested set/reset — the recommended usage and all the
 * otel current-span pattern needs — restores exactly as Python does; a dropped
 * node is reclaimed by the collector. */
void zap_ctxvar_reset(void *token_) {
    ZapCtxToken *tok = (ZapCtxToken *)token_;
    if (!tok) {
        return;
    }
    zap_ctx_set_head(tok->prev_head);
}

/* Block until every coroutine owned by `sc` has finished. Called from `main`
 * (a native thread) for a top-level scope; a scope reached from inside a
 * coroutine parks its G so a single worker can run the owned children. */
static void scope_join(Scope *sc) {
    if (cur_m && cur_m->current) {
        cur_m->current->park_reason = "nested scope"; /* I#475 diagnostics */
        zap_np_lock(&sc->mu);
        while (sc->live > 0) {
            Waiter w = {0};
            w.next = sc->joiners; sc->joiners = &w;
            copark(&sc->mu, &w);
            zap_np_lock(&sc->mu);
        }
        zap_np_unlock(&sc->mu);
    } else {
        zap_enter_blocking();
        zap_np_lock(&sc->mu);
        while (sc->live > 0) pthread_cond_wait(&sc->cv, &sc->mu);
        zap_np_unlock(&sc->mu);
        zap_leave_blocking();
    }
}

/* Order the collected failures deterministically (by message bytes) so an
 * `ExceptionGroup` built from concurrent failures has a stable rendering. */
static int exc_cmp(const void *a, const void *b) {
    const ZapStr *x = (const ZapStr *)zap_exception_message(*(void *const *)a);
    const ZapStr *y = (const ZapStr *)zap_exception_message(*(void *const *)b);
    int64_t n = x->len < y->len ? x->len : y->len;
    int c = n > 0 ? memcmp(x->data, y->data, (size_t)n) : 0;
    if (c != 0) {
        return c;
    }
    return x->len < y->len ? -1 : (x->len > y->len ? 1 : 0);
}

/* Build the aggregate `ExceptionGroup` message for `n (>= 2)` concurrent
 * failures (D-0045); the caller wraps it in the typed exception. */
static void *make_exception_group(void **excs, int64_t n) {
    void **sorted = (void **)zap_ptrbuf((int64_t)n * (int64_t)sizeof(void *));
    memcpy(sorted, excs, (size_t)n * sizeof(void *));
    qsort(sorted, (size_t)n, sizeof(void *), exc_cmp);
    char header[64];
    int hlen = snprintf(header, sizeof(header),
                        "ExceptionGroup (%lld sub-exceptions):", (long long)n);
    int64_t total = hlen;
    for (int64_t i = 0; i < n; i++) {
        ZapStr *msg = (ZapStr *)zap_exception_message(sorted[i]);
        total += 5 + (msg ? msg->len : 0); /* "\n  - " + message */
    }
    char *buf = (char *)zap_buf((size_t)total);
    int64_t off = 0;
    memcpy(buf + off, header, (size_t)hlen);
    off += hlen;
    for (int64_t i = 0; i < n; i++) {
        memcpy(buf + off, "\n  - ", 5);
        off += 5;
        ZapStr *msg = (ZapStr *)zap_exception_message(sorted[i]);
        if (msg && msg->len > 0) {
            memcpy(buf + off, msg->data, (size_t)msg->len);
            off += msg->len;
        }
    }
    return zap_str_new(buf, off);
}

/* ---- ExceptionGroup split / inspect for `except*` (#605, D-0129) ----------- *
 * An ExceptionGroup carries its real sub-exception objects in `children` (a
 * ZapList of exception pointers). `except*` peels matching sub-exceptions out of
 * a mutable working set into typed sub-groups, re-raising the remainder;
 * `eg.exceptions` iterates the sub-exception messages. Children are kept in a
 * stable (sorted-by-message) order so the rendered message, `.exceptions`, and
 * the goldens are deterministic regardless of coroutine scheduling. */

/* Build an ExceptionGroup carrying `list_` (a ZapList of exception objects). The
 * children are sorted in place to match `make_exception_group`'s rendering. */
void *zap_eg_new(void *list_) {
    ZapList *l = (ZapList *)list_;
    if (l->len > 1) {
        qsort(l->data, (size_t)l->len, sizeof(int64_t), exc_cmp);
    }
    void *msg = make_exception_group((void **)l->data, l->len);
    ZapException *e = (ZapException *)zap_exception_new(ZAP_EXC_EXCEPTION_GROUP, msg);
    e->children = l;
    l->elem_ptr = 1; /* precise GC: the children words are exception pointers */
    return e;
}

/* Build an ExceptionGroup from a C array of `n` exception objects (the scope
 * join path, D-0045): copy them into a ZapList, then wrap as a carrying group. */
static void *build_exception_group(void **excs, int64_t n) {
    ZapList *l = (ZapList *)zap_list_new();
    for (int64_t i = 0; i < n; i++) {
        zap_list_push_ptr(l, excs[i]);
    }
    return zap_eg_new(l);
}

/* The working "remaining" set for `except*`: a fresh ZapList of the still-
 * unhandled sub-exceptions. A group contributes a shallow copy of its children
 * (so the original group is never mutated); a bare exception contributes itself
 * as a one-element list, so a single failure matches `except* E` (D-0129). */
void *zap_eg_remaining(void *exc) {
    ZapList *out = (ZapList *)zap_list_new();
    ZapException *e = (ZapException *)exc;
    if (e && e->magic == ZAP_EXCEPTION_MAGIC && e->type_id == ZAP_EXC_EXCEPTION_GROUP
        && e->children) {
        ZapList *ch = (ZapList *)e->children;
        for (int64_t i = 0; i < ch->len; i++) {
            zap_list_push_ptr(out, (void *)(intptr_t)ch->data[i]);
        }
    } else {
        zap_list_push_ptr(out, exc);
    }
    return out;
}

/* Peel every remaining sub-exception matching `type_id` into a fresh sub-group,
 * removing them from `remaining_` (compacted in place). Returns the sub-group
 * (always an ExceptionGroup, even for a single match), or NULL when nothing
 * matched — then the clause's handler is skipped (#605, D-0129). */
void *zap_eg_split(void *remaining_, int64_t type_id) {
    ZapList *rem = (ZapList *)remaining_;
    ZapList *matched = (ZapList *)zap_list_new();
    int64_t w = 0;
    for (int64_t r = 0; r < rem->len; r++) {
        void *child = (void *)(intptr_t)rem->data[r];
        if (zap_exception_is_a(child, type_id)) {
            zap_list_push_ptr(matched, child);
        } else {
            rem->data[w++] = rem->data[r];
        }
    }
    rem->len = w;
    if (matched->len == 0) {
        return NULL;
    }
    return zap_eg_new(matched);
}

/* After all `except*` clauses: decide what the unmatched remainder re-raises.
 * Nothing left -> NULL (no re-raise); one survivor -> that exception bare (so a
 * plain enclosing `except E` catches it, keeping Zap's bare-for-single rule);
 * two or more -> a fresh ExceptionGroup of the remainder (#605, D-0129). */
void *zap_eg_finalize_remainder(void *remaining_) {
    ZapList *rem = (ZapList *)remaining_;
    if (rem->len == 0) {
        return NULL;
    }
    if (rem->len == 1) {
        return (void *)(intptr_t)rem->data[0];
    }
    return zap_eg_new(rem);
}

/* `eg.exceptions` (#605): the sub-exception message strings of an exception, as
 * a `list[str]` for manual inspection / iteration. A group yields one entry per
 * child in its stable order; a bare exception yields a one-element list of its
 * own message, so inspection is uniform whether or not a group was caught. */
void *zap_exception_exceptions(void *exc) {
    ZapList *out = (ZapList *)zap_list_new();
    ZapException *e = (ZapException *)exc;
    if (e && e->magic == ZAP_EXCEPTION_MAGIC && e->type_id == ZAP_EXC_EXCEPTION_GROUP
        && e->children) {
        ZapList *ch = (ZapList *)e->children;
        for (int64_t i = 0; i < ch->len; i++) {
            void *child = (void *)(intptr_t)ch->data[i];
            zap_list_push_ptr(out, zap_exception_message(child));
        }
    } else {
        zap_list_push_ptr(out, zap_exception_message(exc));
    }
    return out;
}

/* Normal-exit join (D-0044 rule 2/3): await the owned coroutines, then re-raise
 * their failure — the single exception, or an `ExceptionGroup` when several
 * failed concurrently (D-0045). No failure => returns normally. */
void zap_scope_disarm(void *scope_); /* fwd (signals section, #77) */
/* #1398: leaving a lexical scope restores the coroutine's active cancellation
 * scope to the enclosing one (`sc->parent`, the scope we were in when we entered
 * `sc`; finalized by `zap_scope_set_parent`). Done at every scope exit — normal
 * join, early-exit cancel, and the landing-pad variant — BEFORE the join/raise,
 * so any `finally`/`with` cleanup that runs on this coroutine while unwinding
 * selects against the enclosing scope, not the one being left. A no-op off a
 * coroutine (main's native thread). */
static void scope_pop_cancel(Scope *sc) {
    G *g = cur_m ? cur_m->current : NULL;
    if (g) {
        g->cancel_scope = sc->parent;
    }
}
void zap_scope_exit(void *scope_) {
    Scope *sc = (Scope *)scope_;
    scope_pop_cancel(sc);
    scope_join(sc);
    /* The scope's lifetime ends here; drop any `cancel_on` subscription (ticket
     * #77) AFTER the join, so a signal can still cancel during the join. A no-op
     * for a scope with no cancel_on. */
    zap_scope_disarm(sc);
    if (sc->nexc == 0) {
        /* A recorded child failure would outrank the deadline; with none, the
         * scope's own deadline surfaces as `ScopeTimeout` to the caller (I#475).
         * Otherwise an enclosing scope may have cancelled us -> `Cancelled`. */
        if (sc->timed_out) zap_raise(scope_timeout_exc(sc));
        zap_check_cancel();
        return;
    }
    if (sc->timed_out) scope_discard_timeout_msg(sc); /* child failure outranks it */
    if (sc->nexc == 1) {
        zap_raise(sc->excs[0]);
    }
    zap_raise(build_exception_group(sc->excs, sc->nexc));
}

/* Early-exit/failure join (D-0044 rule 4): the parent block is leaving with its
 * own in-flight exception, so cancel the owned coroutines, await them, and
 * return — the generated landing pad then re-raises the parent's exception. Any
 * failures the children recorded are discarded (the parent's exception wins). */
void zap_scope_exit_cancel(void *scope_) {
    Scope *sc = (Scope *)scope_;
    scope_pop_cancel(sc); /* #1398: restore the enclosing cancel scope */
    scope_request_cancel(sc);
    scope_join(sc);
    zap_scope_disarm(sc); /* drop any cancel_on subscription (ticket #77) */
}

/* The exception landing-pad variant: cancel + await children exactly like
 * `zap_scope_exit_cancel`, then decide which exception the caller sees and return
 * it for the generated pad to re-raise (I#475). Precedence (reporting only):
 *   1. a recorded child failure outranks a block-level `ScopeTimeout`/`Cancelled`
 *      (so a failing child is never masked by the cancel it triggered);
 *   2. otherwise, if THIS scope's own deadline fired, the in-flight `Cancelled`
 *      the body received is replaced by `ScopeTimeout` (the caller is outside the
 *      scope and should learn it timed out, not that it was cancelled);
 *   3. otherwise the body's own exception wins — a genuine error, or a `Cancelled`
 *      injected by an *enclosing* scope, which must propagate upward unchanged. */
void *zap_scope_exit_cancel_exc(void *scope_, void *pending) {
    Scope *sc = (Scope *)scope_;
    scope_pop_cancel(sc); /* #1398: restore the enclosing cancel scope */
    scope_request_cancel(sc);
    scope_join(sc);
    zap_scope_disarm(sc);
    int pending_is_cancel = zap_exception_is_a(pending, ZAP_EXC_CANCELLED);
    if (pending_is_cancel && sc->nexc > 0) {
        if (sc->timed_out) scope_discard_timeout_msg(sc); /* child failure outranks */
        if (sc->nexc == 1) return sc->excs[0];
        return build_exception_group(sc->excs, sc->nexc);
    }
    if (pending_is_cancel && sc->timed_out) {
        return scope_timeout_exc(sc);
    }
    if (sc->timed_out) scope_discard_timeout_msg(sc); /* body's own exception wins */
    return pending;
}

/* An uncaught exception reached a coroutine's base frame (ticket #50, replacing
 * the blanket `zap_uncaught` the spawn thunk used before). Decide by ownership:
 *   - owned by a `scope:` -> record the failure (unless it is the cooperative
 *     `Cancelled` sentinel, which is expected and dropped) and, under
 *     OnError.Cancel, arm the scope so siblings unwind too; then return so the
 *     coroutine ends — the scope re-raises at its dedent.
 *   - root/detached -> abort the program with the message (exit 1), exactly the
 *     bare-`spawn` behavior from #25 (design/0005 "Uncaught exceptions"). */
void zap_g_uncaught(void *exc) {
    M *m = cur_m;
    G *g = m ? m->current : NULL;
    /* #825: a severed orphan (a non-draining child detached by a `scope(timeout=)`
     * deadline) is joined by nobody and its result is discarded. Dropping its
     * uncaught exception — above all the `Cancelled` it may still observe, or any
     * genuine error — is deliberate: re-aborting the process here is exactly the
     * whole-process kill this fix removes (the caller already caught `ScopeTimeout`
     * and the program is meant to keep running). A plain `spawn detached`
     * coroutine (severed == 0) keeps the Go abort-on-uncaught rule below. */
    if (g && g->severed) {
        zap_eh_end_catch();
        return;
    }
    if (g && g->scope) {
        Scope *sc = g->scope;
        if (exc == (void *)cancelled_exc()) {
            zap_eh_end_catch();
            return; /* a cooperatively-cancelled sibling: not a failure */
        }
        zap_np_lock(&sc->mu);
        if (sc->nexc == sc->exc_cap) {
            int64_t ncap = sc->exc_cap ? sc->exc_cap * 2 : 4;
            void **nx = (void **)zap_ptrbuf((int64_t)ncap * (int64_t)sizeof(void *));
            if (sc->excs) {
                memcpy(nx, sc->excs, (size_t)sc->nexc * sizeof(void *));
            }
            sc->excs = nx;
            sc->exc_cap = ncap;
        }
        sc->excs[sc->nexc++] = exc;
        int cancel_siblings = sc->on_error == 0;
        zap_np_unlock(&sc->mu);
        if (cancel_siblings) scope_request_cancel(sc);
        zap_eh_end_catch();
        return;
    }
    zap_uncaught(exc); /* root/detached: abort (never returns) */
}

/* ---- channels ------------------------------------------------------------- */
/* Rewritten onto the scheduler's park/wake (design/0005: "a blocked coroutine
 * parks its G and frees its M"). The channel lock is a plain pthread mutex held
 * only for the brief critical section; blocking happens via `chan_block`, not a
 * condvar wait on that mutex. Unbuffered rendezvous + buffered + close/comma-ok
 * semantics are identical to #25. */
typedef struct {
    pthread_mutex_t mu;
    uint64_t *buf; /* ring buffer (buffered); NULL when unbuffered */
    int64_t cap;   /* 0 => unbuffered rendezvous */
    int64_t count;
    int64_t head;
    int64_t tail;
    int closed;
    Waiter *sendq_head, *sendq_tail; /* senders waiting (val = offered value) */
    Waiter *recvq_head, *recvq_tail; /* receivers waiting (to be filled)      */
    uint8_t elem_ptr; /* buffered element words are GC pointers */
} ZapChan;

/* deque element kinds (#983): the ring stores element words; a `PTR` deque holds
 * GC pointers (traced precisely by the ZAP_TD_DEQUE arm), a `F64` deque holds
 * reinterpreted doubles (non-pointer words), an `I64` deque plain integers. The
 * struct is declared here — before the precise-collector include — so the tracer
 * can see its layout; the functions and descriptor are defined further below. */
enum { DEQUE_ELEM_I64 = 0, DEQUE_ELEM_PTR = 1, DEQUE_ELEM_F64 = 2 };
typedef struct {
    int64_t *data;   /* `cap` element words, ring-indexed; NULL until first grow */
    int64_t cap;     /* allocated slots (fixed = maxlen when bounded)            */
    int64_t head;    /* ring index of the leftmost element                      */
    int64_t len;     /* live element count                                      */
    int64_t maxlen;  /* bound, or -1 when unbounded                             */
    int64_t kind;    /* DEQUE_ELEM_I64 | DEQUE_ELEM_PTR | DEQUE_ELEM_F64         */
} ZapDeque;

static void q_push(Waiter **head, Waiter **tail, Waiter *w) {
    w->next = NULL;
    if (*tail) {
        (*tail)->next = w;
    } else {
        *head = w;
    }
    *tail = w;
}
static Waiter *q_pop(Waiter **head, Waiter **tail) {
    Waiter *w = *head;
    if (w) {
        *head = w->next;
        if (!*head) {
            *tail = NULL;
        }
        w->next = NULL;
    }
    return w;
}

/* Wake a waiter the current thread has just resolved (its outcome is already
 * written). Called holding the channel lock. */
static void coready(Waiter *w) {
    if (w->g) {
        sched_enqueue(w->g);
    } else {
        w->done = 1;
        pthread_cond_signal(&w->cv);
    }
}

/* Park the current execution context on a scheduler-keyed wait queue guarded by
 * `mu` (held on entry). The waiter `w` is already enqueued on the relevant queue
 * by the caller. Releases `mu` while blocked and guarantees it is released on
 * return; the waiter's outcome has been written by the waker before `coready`.
 * A coroutine parks its G and frees its M (the scheduler unlocks `mu` once the G
 * is fully switched out, which closes the park/wake race); a non-coroutine
 * (main) thread blocks on the waiter's own condvar without consuming a worker M.
 *
 * This is the one shared park primitive the whole runtime blocks on — channels
 * (`chan_block`), scope joins, and the netpoller (ticket #80) all reuse it, so a
 * blocked coroutine is always parked rather than tying up an M. */
static void copark_impl(pthread_mutex_t *mu, Waiter *w, void (*overflow)(Waiter *)) {
    M *m = cur_m;
    if (m && m->current) {
        G *g = m->current;
        /* Leave headroom for the context-switch path. */
        char probe;
        if ((uintptr_t)&probe < (uintptr_t)g->stack + ZAP_STACK_REDZONE) {
            if (overflow) {
                overflow(w);
            } else {
                pthread_mutex_unlock(mu);
            }
            zap_stack_overflow();
        }
        g_enter_switch_out(g); /* I#889: non-preemptible from here to the swap */
        w->g = g;
        g->state = G_PARKED;
        g->parkmu = mu; /* scheduler unlocks once we are fully parked */
        /* Parking ends this coroutine's current runtime critical section: the
         * scheduler releases `mu` on our behalf, and clears the no-preempt depth
         * (ticket #172) itself once the swap has returned (`switch_to_g`) rather
         * than carry it past the switch — clearing it HERE would reopen the
         * state-store -> swap window (I#889). */
        zap_ctx_swap(&g->ctx, &m->sched_ctx);
        /* Resumed (possibly on a different M); `mu` already released. */
    } else {
        w->g = NULL;
        pthread_cond_init(&w->cv, NULL);
        w->done = 0;
        /* Precise GC (#48): a native (main) thread blocked here is GC-safe —
         * its roots were flushed when it entered the blocking region, so a
         * collection need not wait for it. */
        zap_enter_blocking();
        while (!w->done) {
            pthread_cond_wait(&w->cv, mu);
        }
        pthread_mutex_unlock(mu);
        zap_leave_blocking();
    }
}

static void copark(pthread_mutex_t *mu, Waiter *w) {
    copark_impl(mu, w, NULL);
}

/* Live channel waits, including cancellation references, stay rooted until the
 * last reference leaves. Lock order is channel -> registry. A canceller takes
 * a reference under the registry lock, drops it, then acquires the channel. */
typedef struct ScopeWait {
    struct ScopeWait *next;
    Scope *scope;
    ZapChan *channel;
    Waiter *waiter;
    int refs;
} ScopeWait;
static pthread_mutex_t g_scope_wait_mu = PTHREAD_MUTEX_INITIALIZER;
static ScopeWait *g_scope_waits;

static void scope_wait_release(ScopeWait *node) {
    if (--node->refs == 0) {
        ScopeWait **link = &g_scope_waits;
        while (*link && *link != node) link = &(*link)->next;
        if (*link) *link = node->next;
        /* GC owns the unlinked buffer. */
    }
}
static int scope_q_remove(Waiter **head, Waiter **tail, Waiter *target) {
    Waiter *previous = NULL;
    for (Waiter *w = *head; w; previous = w, w = w->next) {
        if (w != target) continue;
        if (previous) previous->next = w->next; else *head = w->next;
        if (*tail == w) *tail = previous;
        w->next = NULL;
        return 1;
    }
    return 0;
}
static int scope_contains(Scope *ancestor, Scope *scope) {
    for (; scope; scope = scope->parent) if (scope == ancestor) return 1;
    return 0;
}
static void scope_cancel_io(Scope *sc);
static void scope_cancel_sync(Scope *sc);
static void sel_claim_cancel(Waiter *w); /* #1414: wake a parked select on cancel */

static void scope_request_cancel(Scope *sc) {
    zap_np_lock(&sc->mu);
    sc->cancelled = 1;
    pthread_cond_broadcast(&sc->cv);
    zap_np_unlock(&sc->mu);
    scope_cancel_io(sc);
    scope_cancel_sync(sc);
    zap_np_lock(&g_scope_wait_mu);
    size_t count = 0;
    for (ScopeWait *n = g_scope_waits; n; n = n->next)
        if (n->waiter && scope_contains(sc, n->scope)) count++;
    ScopeWait **nodes = count ? malloc(count * sizeof(*nodes)) : NULL;
    if (count && !nodes) abort();
    size_t i = 0;
    for (ScopeWait *n = g_scope_waits; n; n = n->next) {
        if (n->waiter && scope_contains(sc, n->scope)) { n->refs++; nodes[i++] = n; }
    }
    zap_np_unlock(&g_scope_wait_mu);
    for (i = 0; i < count; i++) {
        ScopeWait *n = nodes[i];
        ZapChan *c = n->channel;
        zap_np_lock(&c->mu);
        zap_np_lock(&g_scope_wait_mu);
        Waiter *w = n->waiter;
        if (w && (scope_q_remove(&c->sendq_head, &c->sendq_tail, w) ||
                  scope_q_remove(&c->recvq_head, &c->recvq_tail, w))) {
            if (w->sel) {
                /* #1414: a parked `select` case — claim-and-wake the whole select
                 * (defined with the other sel helpers, after `SelState`). */
                sel_claim_cancel(w);
            } else {
                w->ok = 0;
                coready(w);
            }
        }
        scope_wait_release(n);
        zap_np_unlock(&g_scope_wait_mu);
        zap_np_unlock(&c->mu);
    }
    free(nodes);
}

static void chan_block(ZapChan *c, Waiter *w) {
    G *g = cur_m ? cur_m->current : NULL;
    if (g) g->park_reason = "channel"; /* I#475 diagnostics */
    ScopeWait *node = NULL;
    if (g && g->cancel_scope) {
        /* #1398: register against the innermost lexical scope so a nested
         * `scope:` deadline cancels a channel wait in its body (and an enclosing
         * deadline still reaches it through the parent chain). */
        node = (ScopeWait *)zap_ptrbuf(sizeof(ScopeWait));
        node->scope = g->cancel_scope; node->channel = c; node->waiter = w; node->refs = 1;
        zap_np_lock(&g_scope_wait_mu);
        node->next = g_scope_waits; g_scope_waits = node;
        int cancelled = g_is_cancelled();
        if (cancelled) {
            scope_q_remove(&c->sendq_head, &c->sendq_tail, w);
            scope_q_remove(&c->recvq_head, &c->recvq_tail, w);
            node->waiter = NULL; scope_wait_release(node);
            zap_np_unlock(&g_scope_wait_mu);
            zap_np_unlock(&c->mu);
            zap_raise(cancelled_exc());
            return;
        }
        zap_np_unlock(&g_scope_wait_mu);
    }
    copark(&c->mu, w);
    if (node) {
        zap_np_lock(&c->mu);
        zap_np_lock(&g_scope_wait_mu);
        node->waiter = NULL; scope_wait_release(node);
        zap_np_unlock(&g_scope_wait_mu);
        zap_np_unlock(&c->mu);
    }
    zap_check_cancel();
}
#ifdef ZAP_GC_IMMIX
static void zap_scope_wait_mark_roots(void) {
    zap_np_lock(&g_scope_wait_mu);
    for (ScopeWait *n = g_scope_waits; n; n = n->next) {
        zap_gc_mark(n); zap_gc_mark(n->channel); zap_gc_mark(n->scope);
    }
    zap_np_unlock(&g_scope_wait_mu);
}
#endif

void *zap_chan_new(int64_t cap) {
    ZapChan *c = (ZapChan *)zap_obj(&zap_desc_chan);
    pthread_mutex_init(&c->mu, NULL);
    c->cap = cap > 0 ? cap : 0;
    c->buf = c->cap > 0
                 ? (uint64_t *)zap_ptrbuf((int64_t)c->cap * (int64_t)sizeof(uint64_t))
                 : NULL;
    c->count = c->head = c->tail = 0;
    c->closed = 0;
    c->sendq_head = c->sendq_tail = NULL;
    c->recvq_head = c->recvq_tail = NULL;
    return c;
}

/* --- `select` (D-0031, #1002): one coroutine waiting on several channel ops.
 *
 * A `select` enqueues one per-case waiter (`w->sel == sel`, `w->sel_case == i`)
 * on each case's channel queue and parks ONCE on `sel->pw` via `copark(&sel->mu,
 * sel->pw)`. A counterpart on any one channel that pops such a waiter must CLAIM
 * the select first: lock `sel->mu`, and if `sel->fired` is already set the
 * waiter is a dead case from a select that completed on another channel — skip
 * it and keep popping; otherwise set `fired`, record the chosen case + outcome,
 * and wake `sel->pw`. Because `sel->mu` is the park mutex, the scheduler only
 * releases it after the selecting G has fully switched out, so a counterpart
 * cannot wake the select before it is parked (the same handoff invariant plain
 * channel ops get from `copark`). Lock order is always channel-mu then sel-mu. */
typedef struct SelState {
    pthread_mutex_t mu;
    int fired;        /* 0 until a case completes; claimed (0->1) under `mu` */
    int chosen;       /* the completed case index */
    uint64_t rval;    /* receive case: the delivered word */
    int rok;          /* receive: real value (1) vs closed (0); send: 1 = sent */
    int send_closed;  /* a send case fired because the channel was closed */
    Waiter *pw;       /* the parking waiter (copark vehicle; carries the G) */
} SelState;

/* #1414: a scope cancel / deadline reached a parked `select` through one of its
 * per-case `ScopeWait` nodes (registered in `zap_select`, like `chan_block`).
 * Claim the select the same single-fire way a channel counterpart does — lock
 * `sel->mu`, and if no case has fired yet, mark it fired with `chosen == -1` (no
 * case value: woken by cancellation) and wake the one parking waiter. A select
 * already claimed elsewhere — a real case fired, or another of its cases was
 * cancelled first — is simply dropped, so `sel->pw` is woken at most once. The
 * caller (`scope_request_cancel`) holds the case's channel lock and
 * `g_scope_wait_mu`; adding `sel->mu` innermost keeps the channel -> sel lock
 * order the counterpart paths use, with no cycle through `g_scope_wait_mu`. The
 * post-park `zap_check_cancel()` in `zap_select` then raises (D-0094 labelling is
 * applied unchanged at the owning scope's exit). */
static void sel_claim_cancel(Waiter *w) {
    SelState *sel = w->sel;
    pthread_mutex_lock(&sel->mu);
    if (!sel->fired) {
        sel->fired = 1;
        sel->chosen = -1;
        coready(sel->pw);
    }
    pthread_mutex_unlock(&sel->mu);
}

/* Deliver value word `v` to a receiver waiter `r` popped from a recvq. Returns
 * 1 if `r` was woken (the send is complete), 0 if `r` was a dead `select` case
 * (claimed elsewhere) and the caller should discard it and keep popping. */
static int deliver_to_receiver(Waiter *r, uint64_t v, void *from) {
    if (r->sel) {
        SelState *sel = r->sel;
        pthread_mutex_lock(&sel->mu);
        if (sel->fired) {
            pthread_mutex_unlock(&sel->mu);
            return 0;
        }
        sel->fired = 1;
        sel->chosen = r->sel_case;
        sel->rval = v;
        sel->rok = 1;
        zap_race_chan_xfer(from, sel->pw->g);
        coready(sel->pw);
        pthread_mutex_unlock(&sel->mu);
        return 1;
    }
    r->val = v;
    r->ok = 1;
    zap_race_chan_xfer(from, r->g);
    coready(r);
    return 1;
}

/* Take sender waiter `s`'s offered value into `*out` and wake it. Returns 1 if
 * taken (recv complete), 0 if `s` was a dead `select` case (discard, keep
 * popping). `to` is the receiving G for the --race rendezvous edge. */
static int take_from_sender(Waiter *s, uint64_t *out, void *to) {
    if (s->sel) {
        SelState *sel = s->sel;
        pthread_mutex_lock(&sel->mu);
        if (sel->fired) {
            pthread_mutex_unlock(&sel->mu);
            return 0;
        }
        sel->fired = 1;
        sel->chosen = s->sel_case;
        sel->rok = 1; /* the send completed */
        *out = s->val;
        zap_race_chan_xfer(sel->pw->g, to);
        coready(sel->pw);
        pthread_mutex_unlock(&sel->mu);
        return 1;
    }
    *out = s->val;
    s->ok = 1;
    zap_race_chan_xfer(s->g, to);
    coready(s);
    return 1;
}

/* After a receiver drains one buffered slot, move a parked sender's value into
 * the freed slot and wake it (skipping dead `select` send-cases). Call with the
 * channel locked and a slot just freed (`count < cap`). Shared by the buffered
 * receive path and the `select` buffered-receive commit. */
static void chan_buf_refill_from_sender(ZapChan *c) {
    Waiter *s;
    while ((s = q_pop(&c->sendq_head, &c->sendq_tail)) != NULL) {
        SelState *sel = s->sel;
        if (sel) {
            pthread_mutex_lock(&sel->mu);
            if (sel->fired) {
                pthread_mutex_unlock(&sel->mu);
                continue;
            }
            sel->fired = 1;
            sel->chosen = s->sel_case;
            sel->rok = 1;
        }
        int64_t tail_i = c->tail;
        c->buf[tail_i] = s->val;
        c->tail = (c->tail + 1) % c->cap;
        c->count++;
        /* --race: the refilled slot now carries the parked sender's value;
         * stamp it with THAT sender's clock for its eventual receiver. */
        zap_race_chan_buf_store(&c->buf[tail_i], sel ? sel->pw->g : s->g);
        if (sel) {
            coready(sel->pw);
            pthread_mutex_unlock(&sel->mu);
        } else {
            s->ok = 1;
            coready(s);
        }
        return;
    }
}

static void chan_send_word(ZapChan *c, uint64_t v) {
    /* A channel op is a cancellation point (design/0005): if this coroutine's
     * scope was cancelled, raise `Cancelled` rather than proceeding/blocking. */
    zap_check_cancel();
    zap_np_lock(&c->mu);
    if (c->closed) {
        zap_np_unlock(&c->mu);
        zap_panic(zap_str_new("send on closed channel", 22));
        return;
    }
    /* A waiting receiver takes the value directly (rendezvous / fast path). The
     * --race hand-off edge (this sender happens-before the receiver, published
     * before the wake so it is in place before the receiver resumes on another
     * M, #679) lives in `deliver_to_receiver`, which also skips any dead
     * `select` receive-case already claimed on another channel (D-0031). */
    if (c->count == 0) {
        Waiter *r;
        while ((r = q_pop(&c->recvq_head, &c->recvq_tail)) != NULL) {
            if (deliver_to_receiver(r, v, cur_m ? cur_m->current : NULL)) {
                zap_np_unlock(&c->mu);
                return;
            }
        }
    }
    if (c->cap > 0 && c->count < c->cap) {
        int64_t slot_i = c->tail;
        c->buf[slot_i] = v;
        c->tail = (c->tail + 1) % c->cap;
        c->count++;
        /* --race: buffered produce — stamp the slot with this sender's clock;
         * the receiver that later drains the slot acquires it (#679). */
        zap_race_chan_buf_store(&c->buf[slot_i], cur_m ? cur_m->current : NULL);
        zap_np_unlock(&c->mu);
        return;
    }
    /* Would block: unbuffered with no receiver, or buffer full. Park as a
     * sender; the matching receiver delivers/buffers our value and wakes us. */
    Waiter w = {0};
    w.val = v;
    w.ok = 0;
    w.closed = 0;
    q_push(&c->sendq_head, &c->sendq_tail, &w);
    chan_block(c, &w); /* channel lock released inside */
    if (w.closed) {
        zap_panic(zap_str_new("send on closed channel", 22));
    }
}

static uint64_t chan_recv_word(ZapChan *c, int *ok) {
    zap_check_cancel(); /* channel op is a cancellation point (design/0005) */
    zap_np_lock(&c->mu);
    /* Buffered value available: take it, then let a waiting sender refill. */
    if (c->count > 0) {
        int64_t head_i = c->head;
        uint64_t v = c->buf[head_i];
        c->head = (c->head + 1) % c->cap;
        c->count--;
        /* --race: buffered consume — acquire the clock the producer stamped on
         * this slot, ordering this receiver after that send (#679). */
        zap_race_chan_buf_load(&c->buf[head_i], cur_m ? cur_m->current : NULL);
        chan_buf_refill_from_sender(c);
        zap_np_unlock(&c->mu);
        if (ok) {
            *ok = 1;
        }
        return v;
    }
    /* A waiting sender hands its value over directly (rendezvous); skip dead
     * `select` send-cases. The --race hand-off edge (sender happens-before this
     * receiver, #679) lives in `take_from_sender`. */
    {
        Waiter *s;
        while ((s = q_pop(&c->sendq_head, &c->sendq_tail)) != NULL) {
            uint64_t v;
            if (take_from_sender(s, &v, cur_m ? cur_m->current : NULL)) {
                zap_np_unlock(&c->mu);
                if (ok) {
                    *ok = 1;
                }
                return v;
            }
        }
    }
    if (c->closed) {
        zap_np_unlock(&c->mu);
        if (ok) {
            *ok = 0;
        }
        return 0;
    }
    /* Would block: park as a receiver; a sender (or close) wakes us. */
    Waiter w = {0};
    w.val = 0;
    w.ok = 0;
    w.closed = 0;
    q_push(&c->recvq_head, &c->recvq_tail, &w);
    chan_block(c, &w); /* channel lock released inside */
    if (ok) {
        *ok = w.ok;
    }
    return w.ok ? w.val : 0;
}

void zap_chan_send_i64(void *ch, int64_t v) {
    chan_send_word((ZapChan *)ch, (uint64_t)v);
}
void zap_chan_send_ptr(void *ch, void *v) {
    ((ZapChan *)ch)->elem_ptr = 1;
    chan_send_word((ZapChan *)ch, (uint64_t)(uintptr_t)v);
}
int64_t zap_chan_recv_i64(void *ch) {
    int ok;
    return (int64_t)chan_recv_word((ZapChan *)ch, &ok);
}
void *zap_chan_recv_ptr(void *ch) {
    ((ZapChan *)ch)->elem_ptr = 1;
    int ok;
    return (void *)(uintptr_t)chan_recv_word((ZapChan *)ch, &ok);
}
/* `channel[float64]` (#800): the element travels as a reinterpreted `double`
 * word. It is not a GC pointer, so `elem_ptr` stays 0 and the collector never
 * follows a buffered/in-flight float element. */
void zap_chan_send_f64(void *ch, double v) {
    chan_send_word((ZapChan *)ch, (uint64_t)zap_f64_bits(v));
}
double zap_chan_recv_f64(void *ch) {
    int ok;
    return zap_f64_from_bits((int64_t)chan_recv_word((ZapChan *)ch, &ok));
}

void zap_chan_close(void *ch) {
    ZapChan *c = (ZapChan *)ch;
    zap_np_lock(&c->mu);
    c->closed = 1;
    /* Waiting senders fail (send on closed); waiting receivers drain to the
     * closed zero-value with ok == 0. A `select` case is claimed first (and a
     * dead one — already fired elsewhere — is simply dropped, D-0031). */
    Waiter *w;
    while ((w = q_pop(&c->sendq_head, &c->sendq_tail)) != NULL) {
        if (w->sel) {
            SelState *sel = w->sel;
            pthread_mutex_lock(&sel->mu);
            if (!sel->fired) {
                sel->fired = 1;
                sel->chosen = w->sel_case;
                sel->send_closed = 1; /* send case on a closed channel: raises */
                coready(sel->pw);
            }
            pthread_mutex_unlock(&sel->mu);
            continue;
        }
        w->closed = 1;
        w->ok = 0;
        coready(w);
    }
    while ((w = q_pop(&c->recvq_head, &c->recvq_tail)) != NULL) {
        if (w->sel) {
            SelState *sel = w->sel;
            pthread_mutex_lock(&sel->mu);
            if (!sel->fired) {
                sel->fired = 1;
                sel->chosen = w->sel_case;
                sel->rval = 0;
                sel->rok = 0; /* closed receive: comma-ok false */
                coready(sel->pw);
            }
            pthread_mutex_unlock(&sel->mu);
            continue;
        }
        w->ok = 0;
        w->val = 0;
        coready(w);
    }
    zap_np_unlock(&c->mu);
}

/* === `select` statement runtime (D-0031, #1002) ===========================
 *
 * `zap_select` waits on several channel operations and proceeds with the first
 * that is ready, choosing uniformly at random among several ready cases
 * (fairness, like Go). A `default` case (`has_default`) makes it non-blocking.
 *
 * The cases are passed as direct, per-call-site-fixed variadic arguments — n
 * triples `(void* ch, int64_t dir, uint64_t sendval)`, `dir` bit0 = send,
 * bit1 = element-is-pointer — so a pointer send value stays rooted by the
 * COMPILED caller across the park, exactly as a plain `zap_chan_send_ptr(v)`
 * argument does. For the chosen case, `*outval`/`*outok` carry a receive's
 * delivered word + comma-ok flag (loaded straight-line by the caller, with no
 * intervening park). Returns the chosen case index, or -1 for `default`. */
typedef struct {
    ZapChan *ch;
    int is_send;
    uint64_t sendval;
} ZapSelCase;

/* Cheap xorshift PRNG for case fairness (scheduling, not security). The state
 * is a caller-owned stack local — never a `static`/`__thread`, which a migrating
 * coroutine could carry to the wrong OS thread (I#891). */
static uint64_t sel_rng_next(uint64_t *state) {
    uint64_t s = *state;
    s ^= s << 13;
    s ^= s >> 7;
    s ^= s << 17;
    *state = s;
    return s;
}

/* Try to commit a receive on `c` (channel locked). Returns 1 and sets
 * *rval/*rok on success; 0 if not ready. Mirrors `chan_recv_word`'s ready
 * paths (skipping dead select senders). */
static int sel_try_recv(ZapChan *c, uint64_t *rval, int *rok, void *to) {
    if (c->count > 0) {
        int64_t h = c->head;
        uint64_t v = c->buf[h];
        c->head = (c->head + 1) % c->cap;
        c->count--;
        zap_race_chan_buf_load(&c->buf[h], to);
        chan_buf_refill_from_sender(c);
        *rval = v;
        *rok = 1;
        return 1;
    }
    Waiter *s;
    while ((s = q_pop(&c->sendq_head, &c->sendq_tail)) != NULL) {
        uint64_t v;
        if (take_from_sender(s, &v, to)) {
            *rval = v;
            *rok = 1;
            return 1;
        }
    }
    if (c->closed) {
        *rval = 0;
        *rok = 0;
        return 1;
    }
    return 0;
}

/* Try to commit a send of `v` on `c` (channel locked). Returns 1 on success,
 * -1 if the channel is closed (the caller raises), 0 if not ready. */
static int sel_try_send(ZapChan *c, uint64_t v, void *from) {
    if (c->closed) {
        return -1;
    }
    Waiter *r;
    while ((r = q_pop(&c->recvq_head, &c->recvq_tail)) != NULL) {
        if (deliver_to_receiver(r, v, from)) {
            return 1;
        }
    }
    if (c->cap > 0 && c->count < c->cap) {
        int64_t t = c->tail;
        c->buf[t] = v;
        c->tail = (c->tail + 1) % c->cap;
        c->count++;
        zap_race_chan_buf_store(&c->buf[t], from);
        return 1;
    }
    return 0;
}

int64_t zap_select(uint64_t *outval, int64_t *outok, int64_t n, int64_t has_default, ...) {
    zap_check_cancel(); /* a select is a cancellation point (design/0005) */
    int64_t cap = n > 0 ? n : 1;
    ZapSelCase cases[cap];
    va_list ap;
    va_start(ap, has_default);
    for (int64_t i = 0; i < n; i++) {
        cases[i].ch = (ZapChan *)va_arg(ap, void *);
        int64_t dir = va_arg(ap, int64_t);
        cases[i].is_send = (int)(dir & 1);
        cases[i].sendval = (uint64_t)va_arg(ap, uint64_t);
        if ((dir >> 1) & 1) {
            /* A pointer-element channel: ensure the collector traces buffered
             * elements (the typed `_ptr` entry points set this; `zap_select`
             * is untyped, so the caller flags it in `dir`). */
            cases[i].ch->elem_ptr = 1;
        }
    }
    va_end(ap);

    void *from = cur_m ? (void *)cur_m->current : NULL;

    /* Distinct channels, address-sorted: a stable lock order (no deadlock when
     * two selects share channels). Insertion sort — `n` is small. */
    ZapChan *locks[cap];
    int nl = 0;
    for (int64_t i = 0; i < n; i++) {
        ZapChan *c = cases[i].ch;
        int seen = 0;
        for (int j = 0; j < nl; j++) {
            if (locks[j] == c) {
                seen = 1;
                break;
            }
        }
        if (!seen) {
            locks[nl++] = c;
        }
    }
    for (int a = 1; a < nl; a++) {
        ZapChan *k = locks[a];
        int b = a - 1;
        while (b >= 0 && (uintptr_t)locks[b] > (uintptr_t)k) {
            locks[b + 1] = locks[b];
            b--;
        }
        locks[b + 1] = k;
    }
    for (int j = 0; j < nl; j++) {
        zap_np_lock(&locks[j]->mu);
    }

    /* Pass 1: scan the cases in a shuffled order and take the first ready one
     * (uniform fairness among ready cases). */
    int order[cap];
    for (int64_t i = 0; i < n; i++) {
        order[i] = (int)i;
    }
    /* Seed the shuffle from stack + coroutine identity — varied per call, no
     * static state to migrate across OS threads (I#891). */
    uint64_t rng = ((uint64_t)(uintptr_t)order ^ ((uint64_t)(uintptr_t)from * 0x9e3779b97f4a7c15ull)) | 1;
    for (int64_t i = n; i > 1;) {
        i--;
        int j = (int)(sel_rng_next(&rng) % (uint64_t)(i + 1));
        int t = order[i];
        order[i] = order[j];
        order[j] = t;
    }

    int chosen = -1, send_closed = 0, rok = 0;
    uint64_t rval = 0;
    for (int64_t k = 0; k < n; k++) {
        int i = order[k];
        ZapSelCase *sc = &cases[i];
        if (sc->is_send) {
            int r = sel_try_send(sc->ch, sc->sendval, from);
            if (r == 1) {
                chosen = i;
                rok = 1;
                break;
            }
            if (r == -1) {
                chosen = i;
                send_closed = 1;
                break;
            }
        } else if (sel_try_recv(sc->ch, &rval, &rok, from)) {
            chosen = i;
            break;
        }
    }

    if (chosen >= 0) {
        for (int j = nl - 1; j >= 0; j--) {
            zap_np_unlock(&locks[j]->mu);
        }
        if (send_closed) {
            zap_panic(zap_str_new("send on closed channel", 22));
        }
        if (outval) {
            *outval = rval;
        }
        if (outok) {
            *outok = rok;
        }
        return chosen;
    }
    if (has_default) {
        for (int j = nl - 1; j >= 0; j--) {
            zap_np_unlock(&locks[j]->mu);
        }
        return -1;
    }

    /* Pass 2: no case ready and no default — enqueue one waiter per case and
     * park once. `sel.mu` is the park mutex: a counterpart that pops one of our
     * waiters must take `sel.mu` to claim the select, and the scheduler releases
     * `sel.mu` only after we have fully switched out, so we cannot be woken
     * before we are parked (the `copark` handoff invariant, now across many
     * channels). */
    SelState sel;
    pthread_mutex_init(&sel.mu, NULL);
    sel.fired = 0;
    sel.chosen = -1;
    sel.rval = 0;
    sel.rok = 0;
    sel.send_closed = 0;
    Waiter pw = {0};
    sel.pw = &pw;
    Waiter wcases[cap];
    for (int64_t i = 0; i < n; i++) {
        Waiter *w = &wcases[i];
        *w = (Waiter){0};
        w->sel = &sel;
        w->sel_case = (int)i;
        w->val = cases[i].sendval;
        if (cases[i].is_send) {
            q_push(&cases[i].ch->sendq_head, &cases[i].ch->sendq_tail, w);
        } else {
            q_push(&cases[i].ch->recvq_head, &cases[i].ch->recvq_tail, w);
        }
    }

    /* #1414: register each case against the coroutine's innermost lexical scope
     * (`cancel_scope`, #1398) so a scope deadline or cancel wakes the parked
     * `select`, exactly as `chan_block` wires up a bare channel wait. Without this
     * a parked `select` was the one cancellation point unreachable by a cancel: it
     * woke only when a real case fired, or after the grace-window sever (#825), so
     * its `finally`/`with` cleanup never ran on cancellation. One `ScopeWait` per
     * case drives the same channel-queue removal a bare wait gets; the canceller
     * claims the single select once (`sel_claim_cancel`). Nodes are allocated and
     * linked while every channel lock is still held (as `chan_block` links under
     * its channel lock), so a concurrent canceller — which takes the channel lock
     * first — sees a consistent waiter+node state. */
    G *selg = cur_m ? cur_m->current : NULL;
    if (selg) {
        selg->park_reason = "select"; /* I#475 diagnostics */
    }
    ScopeWait *swnodes[cap];
    int nsw = 0;
    if (selg && selg->cancel_scope) {
        for (int64_t i = 0; i < n; i++) {
            ScopeWait *node = (ScopeWait *)zap_ptrbuf(sizeof(ScopeWait));
            node->scope = selg->cancel_scope;
            node->channel = cases[i].ch;
            node->waiter = &wcases[i];
            node->refs = 1;
            swnodes[nsw++] = node;
        }
        zap_np_lock(&g_scope_wait_mu);
        int pre_cancelled = g_is_cancelled();
        if (!pre_cancelled) {
            for (int s = 0; s < nsw; s++) {
                swnodes[s]->next = g_scope_waits;
                g_scope_waits = swnodes[s];
            }
        }
        zap_np_unlock(&g_scope_wait_mu);
        if (pre_cancelled) {
            /* Cancelled between the entry check and the park: unlink every waiter
             * (we still hold all channel locks) and raise without parking. The
             * nodes above were never published, so GC simply reclaims them. */
            for (int64_t i = 0; i < n; i++) {
                ZapChan *c = cases[i].ch;
                scope_q_remove(&c->sendq_head, &c->sendq_tail, &wcases[i]);
                scope_q_remove(&c->recvq_head, &c->recvq_tail, &wcases[i]);
            }
            for (int j = nl - 1; j >= 0; j--) {
                zap_np_unlock(&locks[j]->mu);
            }
            pthread_mutex_destroy(&sel.mu);
            zap_raise(cancelled_exc());
            return -1; /* unreachable: zap_raise unwinds */
        }
    }

    pthread_mutex_lock(&sel.mu);
    for (int j = nl - 1; j >= 0; j--) {
        zap_np_unlock(&locks[j]->mu);
    }
    copark(&sel.mu, &pw); /* releases sel.mu once fully parked */

    /* Resumed: one case fired (sel.chosen/.rval/.rok/.send_closed are set).
     * Unlink our remaining waiters from every other channel. A concurrent
     * counterpart that pops a stale waiter sees `sel.fired` and discards it, so
     * a double-removal here is harmless. */
    for (int64_t i = 0; i < n; i++) {
        ZapChan *c = cases[i].ch;
        zap_np_lock(&c->mu);
        if ((int)i != sel.chosen) {
            scope_q_remove(&c->sendq_head, &c->sendq_tail, &wcases[i]);
            scope_q_remove(&c->recvq_head, &c->recvq_tail, &wcases[i]);
        }
        if (nsw) {
            /* #1414: detach and release this case's ScopeWait node under the same
             * channel + registry locks `scope_request_cancel` reads it under, so a
             * concurrent canceller never acts on a waiter whose stack frame is
             * about to leave. The chosen case's node is released here too (its
             * waiter was already popped by the counterpart). */
            zap_np_lock(&g_scope_wait_mu);
            swnodes[i]->waiter = NULL;
            scope_wait_release(swnodes[i]);
            zap_np_unlock(&g_scope_wait_mu);
        }
        zap_np_unlock(&c->mu);
    }
    /* The claimer that woke us ran `coready(sel->pw)` while STILL holding
     * `sel.mu` and unlocks it only afterwards (see `deliver_to_receiver` /
     * `take_from_sender` / `chan_buf_refill_from_sender`). `sel.mu` lives on THIS
     * stack frame, which is reclaimed and reused the instant `zap_select`
     * returns — so destroying or reusing it before that trailing
     * `pthread_mutex_unlock(&sel->mu)` lets the claimer, running on another M,
     * scribble pthread-mutex bytes over the reused frame. That has been observed
     * as a corrupted allocation size in a subsequent spawn (x86) and, on
     * aarch64, as a reused-mutex `__kind` that glibc reads as
     * PTHREAD_PRIO_PROTECT, tripping the `__pthread_tpp_change_priority`
     * assertion and aborting the process. Re-acquiring `sel.mu` here blocks
     * until that claimer has released it (the non-chosen cleanup above already
     * flushed any late claimer by taking each channel lock), so the mutex is
     * truly private before we destroy it and return. */
    pthread_mutex_lock(&sel.mu);
    pthread_mutex_unlock(&sel.mu);
    pthread_mutex_destroy(&sel.mu);
    zap_check_cancel(); /* a cancel may have woken/severed us while parked */
    if (sel.send_closed) {
        zap_panic(zap_str_new("send on closed channel", 22));
    }
    if (outval) {
        *outval = sel.rval;
    }
    if (outok) {
        *outok = sel.rok;
    }
    return sel.chosen;
}

/* ===========================================================================
 * Netpoller — non-blocking I/O readiness for the M:N scheduler
 * (ticket #80, D-0008, design/0005-concurrency.md "Blocking syscalls").
 *
 * A coroutine that would block waiting for a file descriptor to become readable
 * or writable registers the fd here and PARKS its G (freeing its M to run other
 * coroutines) instead of blocking the OS thread in a read/write syscall. A
 * dedicated poller OS thread waits on the readiness mechanism (epoll on Linux)
 * and, when an fd is ready, re-queues the parked G on the scheduler. This is the
 * Go netpoller analogue and the deferral called out in #47's PR.
 *
 * It reuses the scheduler's ONE park/wake primitive (`copark` / `coready`),
 * exactly as channels do — a parked reader frees its M; a native (main) thread
 * caller blocks on its waiter's condvar without consuming a worker M. No
 * parallel blocking mechanism is introduced.
 *
 * GC (both collectors): a `PollDesc` is plain `malloc` infra memory, never a GC
 * object, so it needs no tracing; the G it references while parked is kept alive
 * independently by the statically-rooted `g_all[]` registry (and under Immix is
 * traced via its shadow chain), just like a channel-parked G. The poller thread
 * allocates no GC memory and touches only non-traced scheduler fields (run-queue
 * links / state) under their mutexes, so it is safe without being a registered
 * mutator; under Boehm it is started with `GC_pthread_create` so the collector
 * still knows the thread.
 *
 * Design choices (flagged for review per the ticket):
 *   - EDGE-TRIGGERED (EPOLLET), Go-style: the fd is registered once for both
 *     read and write interest; a readiness edge that arrives before any G parks
 *     is LATCHED per direction so the next `wait` returns immediately. Callers
 *     must drain to EAGAIN (the standard ET contract; documented in RUNTIME-ABI).
 *   - Deadlines are absolute CLOCK_MONOTONIC nanoseconds (0 = none); the poller
 *     wakes an expired waiter with ZAP_POLL_TIMEOUT. A full timer heap is a v1
 *     follow-up — today the poller scans the (small) live-desc registry.
 *
 * PORTABILITY: epoll is the Linux/dev-container backend and the only one wired
 * for v1/CI. The readiness mechanism sits behind the thin `np_backend_*` seam
 * below so a kqueue backend (macOS/BSD) can slot in later without touching the
 * scheduler-facing logic — a deliberate portability follow-up, NOT built here.
 *
 * Internal C ABI (no language surface yet; sockets/http are #79, signals #77):
 *   void   *zap_netpoll_open(int fd)                 register fd, returns desc
 *   int64_t zap_netpoll_wait(desc, mode, deadline_ns) park until ready/deadline
 *   void    zap_netpoll_wake(desc, mode)             force-wake parked waiter(s)
 *   void    zap_netpoll_close(desc)                  deregister + free
 * `mode` is ZAP_POLL_READ / ZAP_POLL_WRITE; `wait` returns ZAP_POLL_OK /
 * _TIMEOUT / _CLOSED. `zap_netpoll_wake` is the hook the signal self-pipe (#77)
 * and a future cancellation-of-parked-G path build on.
 * ========================================================================== */

enum { ZAP_POLL_READ = 1, ZAP_POLL_WRITE = 2 };
enum { ZAP_POLL_OK = 0, ZAP_POLL_TIMEOUT = 1, ZAP_POLL_CLOSED = 2, ZAP_POLL_CANCELLED = 3 };

typedef struct PollDesc {
    int fd;
    int closing;                 /* zap_netpoll_close has been called           */
    pthread_mutex_t mu;          /* guards the waiter slots / latches / deadlines */
    Waiter *rg;                  /* parked reader waiter, or NULL                */
    Waiter *wg;                  /* parked writer waiter, or NULL                */
    /* Borrowed owning scopes: live parked Gs root them. Cleared BEFORE waking,
     * under mu, so cancellation never retains a waiter or a recycled pd. */
    Scope *r_scope;
    Scope *w_scope;
    int64_t io_deadline_ns; /* persistent absolute deadline for both directions */
    int r_ready;                 /* readiness edge latched with no reader parked  */
    int w_ready;
    int64_t r_deadline;          /* CLOCK_MONOTONIC ns, or 0 = none              */
    int64_t w_deadline;
    struct PollDesc *all_prev;   /* live-desc registry (deadline scan)           */
    struct PollDesc *all_next;
    struct PollDesc *free_link;  /* free list when idle                          */
#if defined(ZAP_PLATFORM_WINDOWS)
    /* IOCP backend (I#196 / A2): the socket handle (the ABI's int64_t fd carries a
     * Windows SOCKET, which the `int fd` above cannot hold — Q3) and the opaque
     * zap_np_iocp.c descriptor. Windows-only, #ifdef-guarded so the Linux struct
     * layout is byte-for-byte unchanged. */
    uint64_t sock;
    void *afd;
#endif
} PollDesc;

/* Registry + free list + lifecycle lock. Lock order is ALWAYS g_np_mu then a
 * PollDesc's own mu; no path takes them the other way round. */
static pthread_mutex_t g_np_mu = PTHREAD_MUTEX_INITIALIZER;
static PollDesc *g_np_all = NULL;   /* doubly-linked list of live descriptors   */
static PollDesc *g_np_free = NULL;  /* recycled descriptors                      */

/* Deadline min-heap (#1410): O(1) nearest-deadline for `epoll_wait`'s timeout and
 * O(log n) expiry, replacing the former O(n) scans of `g_np_all` in
 * `np_compute_timeout` / `np_expire_deadlines`. Each armed read/write deadline
 * pushes one entry `{deadline, pd, is_read}`.
 *
 * ADDITIVE, not a replacement: `g_np_all` still backs scope-cancellation wakeups
 * (`scope_cancel_io`) and GC root marking (`zap_netpoll_mark_roots`), which must
 * enumerate every live descriptor. So a readiness wake or a scope cancel does NOT
 * remove the pd's heap entry; the entry is reclaimed LAZILY when the poller pops
 * it and finds the slot no longer armed with that exact deadline (deadline-
 * equality validation under `pd->mu`). PollDescs are pooled and never `free`d (an
 * idle one goes on `g_np_free`), so a heap entry's `pd` stays dereferenceable even
 * after recycle; a recycled pd is re-armed with a fresh deadline, so a stale entry
 * fails the equality check and is discarded. An equal deadline that is already due
 * can only belong to a waiter whose own deadline has likewise passed, so waking it
 * is correct even across a recycle.
 *
 * Lock order: the arm path holds `pd->mu` and then briefly takes `g_np_heap_mu` to
 * push; the poller pops under `g_np_heap_mu`, RELEASES it, then takes `pd->mu` to
 * validate and wake — so `g_np_heap_mu` and any `pd->mu` are never held together
 * on the poller side, and no cycle forms with the `g_np_mu -> pd->mu` registry
 * order. A heap entry holds only an infra pointer and integers (no GC pointers),
 * so the heap itself needs no GC tracing; borrowed `Scope*`s are still pinned via
 * `g_np_all` in `zap_netpoll_mark_roots`. */
typedef struct NpTimer {
    int64_t deadline;  /* absolute CLOCK_MONOTONIC ns */
    PollDesc *pd;
    int is_read;       /* 1 = read slot (rg / r_deadline), 0 = write slot */
} NpTimer;
static pthread_mutex_t g_np_heap_mu = PTHREAD_MUTEX_INITIALIZER;
static NpTimer *g_np_heap = NULL;
static size_t g_np_heap_len = 0;
static size_t g_np_heap_cap = 0;

static pthread_once_t g_np_once = PTHREAD_ONCE_INIT;
static volatile int g_np_started = 0;
/* Poller-thread exit latch (#213, D-0121). The shutdown thread sets it then
 * kicks the poller off its wait and joins; the poller reads it after each wait.
 * Accessed via RELAXED `__atomic_*` (not plain `volatile`) for a well-defined
 * cross-thread load. Relaxed is enough: no payload travels with it, and
 * liveness comes from the kick plus the poller's bounded re-poll, not from this
 * flag's ordering. */
static int g_np_shutdown = 0;
static pthread_t g_np_thread;

static int64_t np_now_ns(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (int64_t)ts.tv_sec * 1000000000LL + (int64_t)ts.tv_nsec;
}

/* ---- backend seam (epoll today; kqueue is the portability follow-up) ------ */
#if defined(__linux__)
#define ZAP_NETPOLL_EPOLL 1
#include <sys/epoll.h>
#include <sys/eventfd.h>
#include <fcntl.h>
#include <errno.h>

static int g_np_epfd = -1;   /* epoll instance                                  */
static int g_np_wakefd = -1; /* eventfd to interrupt epoll_wait (kick/shutdown) */
static char g_np_wake_tag;   /* sentinel: epoll_event.data.ptr for the wake fd  */

static int np_backend_open(void) {
    g_np_epfd = epoll_create1(EPOLL_CLOEXEC);
    if (g_np_epfd < 0) {
        return -1;
    }
    g_np_wakefd = eventfd(0, EFD_CLOEXEC | EFD_NONBLOCK);
    if (g_np_wakefd < 0) {
        close(g_np_epfd);
        g_np_epfd = -1;
        return -1;
    }
    struct epoll_event ev;
    memset(&ev, 0, sizeof ev);
    ev.events = EPOLLIN; /* level-triggered wake fd: always drained below       */
    ev.data.ptr = &g_np_wake_tag;
    if (epoll_ctl(g_np_epfd, EPOLL_CTL_ADD, g_np_wakefd, &ev) < 0) {
        return -1;
    }
    return 0;
}

static int np_backend_add(PollDesc *pd) {
    struct epoll_event ev;
    memset(&ev, 0, sizeof ev);
    /* One registration serves both directions; edge-triggered (see header). */
    ev.events = EPOLLIN | EPOLLOUT | EPOLLRDHUP | EPOLLET;
    ev.data.ptr = pd;
    return epoll_ctl(g_np_epfd, EPOLL_CTL_ADD, pd->fd, &ev);
}

static void np_backend_del(PollDesc *pd) {
    epoll_ctl(g_np_epfd, EPOLL_CTL_DEL, pd->fd, NULL);
}

static void np_backend_kick(void) {
    uint64_t one = 1;
    ssize_t r = write(g_np_wakefd, &one, sizeof one);
    (void)r; /* a full counter (EAGAIN) still wakes epoll_wait */
}
#elif defined(ZAP_PLATFORM_WINDOWS)
#define ZAP_NETPOLL_IOCP 1
#include "zap_np_iocp.h"

/* IOCP backend (I#196 / A2; design/0020). The readiness-oriented seam is bridged
 * to IOCP's completion model by zap_np_iocp.c's AFD-poll layer, WITHOUT widening
 * the seam or touching the epoll arm. `np_backend_add` registers the socket (and
 * the owning PollDesc as the completion userkey); arming is lazy and gated in the
 * Windows np_poller_main (Q1), so there is no edge-triggered "register once"
 * EPOLLET analogue to do here. `np_backend_kick` posts a sentinel completion. */
static int np_backend_open(void) { return zap_iocp_global_open(); }

static int np_backend_add(PollDesc *pd) {
    pd->afd = zap_iocp_register(pd->sock, pd);
    if (!pd->afd) {
        fprintf(stderr, "zap: netpoller could not register socket (IOCP/AFD err %d)\n",
                zap_iocp_last_error());
        return -1;
    }
    return 0;
}

static void np_backend_del(PollDesc *pd) {
    if (pd->afd) {
        zap_iocp_unregister(pd->afd);
        pd->afd = NULL;
    }
}

static void np_backend_kick(void) { zap_iocp_kick(); }
#else
/* No readiness backend on this platform (kqueue follow-up): the netpoller
 * degrades to "unsupported" — zap_netpoll_open returns NULL. */
static int g_np_epfd = -1;
static int np_backend_open(void) { return -1; }
static int np_backend_add(PollDesc *pd) { (void)pd; return -1; }
static void np_backend_del(PollDesc *pd) { (void)pd; }
static void np_backend_kick(void) {}
#endif

/* ---- generic poller (backend-agnostic) ------------------------------------ */
/* Deliver readiness/timeout/closed to one direction of `pd` (pd->mu held). A
 * parked waiter is popped, given its outcome, and re-queued (`coready`); a bare
 * readiness edge with no waiter is LATCHED so the next `wait` consumes it. */
static void np_wake_dir_locked(PollDesc *pd, int is_read, int status) {
    Waiter **slot = is_read ? &pd->rg : &pd->wg;
    int *ready = is_read ? &pd->r_ready : &pd->w_ready;
    int64_t *dl = is_read ? &pd->r_deadline : &pd->w_deadline;
    if (*slot) {
        Waiter *w = *slot;
        *slot = NULL;
        if (is_read) pd->r_scope = NULL; else pd->w_scope = NULL;
        *dl = 0;
        w->val = (uint64_t)status;
        coready(w); /* enqueue the parked G, or signal a native waiter's condvar */
    } else if (status == ZAP_POLL_OK) {
        *ready = 1; /* edge arrived before anyone parked: latch it (edge-triggered) */
    }
}

static void np_all_remove_locked(PollDesc *pd) { /* caller holds g_np_mu */
    if (pd->all_prev) {
        pd->all_prev->all_next = pd->all_next;
    } else {
        g_np_all = pd->all_next;
    }
    if (pd->all_next) {
        pd->all_next->all_prev = pd->all_prev;
    }
    pd->all_prev = pd->all_next = NULL;
}

/* --- deadline min-heap (#1410) -------------------------------------------- */
static void np_heap_swap(size_t a, size_t b) {
    NpTimer t = g_np_heap[a];
    g_np_heap[a] = g_np_heap[b];
    g_np_heap[b] = t;
}
/* Record an armed deadline. The caller holds the owning `pd->mu` (so the slot is
 * armed atomically with the push, and a concurrent poller pop cannot observe the
 * entry before the slot it validates against); this takes only `g_np_heap_mu`. */
static void np_heap_push(int64_t deadline, PollDesc *pd, int is_read) {
    zap_np_lock(&g_np_heap_mu);
    if (g_np_heap_len == g_np_heap_cap) {
        size_t ncap = g_np_heap_cap ? g_np_heap_cap * 2 : 16;
        NpTimer *n = (NpTimer *)realloc(g_np_heap, ncap * sizeof(NpTimer));
        if (!n) abort(); /* infra allocation: match the runtime's malloc-fail policy */
        g_np_heap = n;
        g_np_heap_cap = ncap;
    }
    size_t i = g_np_heap_len++;
    g_np_heap[i].deadline = deadline;
    g_np_heap[i].pd = pd;
    g_np_heap[i].is_read = is_read;
    while (i > 0) {
        size_t parent = (i - 1) / 2;
        if (g_np_heap[i].deadline < g_np_heap[parent].deadline) {
            np_heap_swap(i, parent);
            i = parent;
        } else {
            break;
        }
    }
    zap_np_unlock(&g_np_heap_mu);
}
/* Remove and return the root (earliest deadline). Caller holds `g_np_heap_mu` and
 * has checked `g_np_heap_len > 0`. */
static NpTimer np_heap_pop_locked(void) {
    NpTimer root = g_np_heap[0];
    g_np_heap[0] = g_np_heap[--g_np_heap_len];
    size_t i = 0;
    for (;;) {
        size_t l = 2 * i + 1, r = 2 * i + 2, m = i;
        if (l < g_np_heap_len && g_np_heap[l].deadline < g_np_heap[m].deadline) m = l;
        if (r < g_np_heap_len && g_np_heap[r].deadline < g_np_heap[m].deadline) m = r;
        if (m == i) break;
        np_heap_swap(i, m);
        i = m;
    }
    return root;
}

/* epoll_wait timeout (ms) = time until the nearest pending deadline, -1 if none.
 * Capped at 1h so a far-future deadline still re-polls periodically. The heap root
 * may be a STALE entry (an earlier deadline whose waiter was already woken); that
 * only yields a smaller timeout, i.e. an extra harmless poll wake after which
 * `np_expire_deadlines` validates and discards the stale root. */
static int np_compute_timeout(void) {
    zap_np_lock(&g_np_heap_mu);
    int have = g_np_heap_len > 0;
    int64_t best = have ? g_np_heap[0].deadline : 0;
    zap_np_unlock(&g_np_heap_mu);
    if (!have) {
        return -1;
    }
    int64_t now = np_now_ns();
    if (best <= now) {
        return 0;
    }
    int64_t ms = 1 + (best - now - 1) / 1000000;
    if (ms > 3600000) {
        ms = 3600000;
    }
    return (int)ms;
}

/* Wake every waiter whose deadline has passed (called after each poll wait). Pop
 * due roots from the heap; for each, validate under `pd->mu` that the slot is
 * still parked with that exact deadline before waking — a mismatch means the entry
 * is stale (the waiter was already woken by readiness or a scope cancel, or the pd
 * was recycled and re-armed) and is simply discarded (lazy deletion). */
static void np_expire_deadlines(void) {
    int64_t now = np_now_ns();
    for (;;) {
        zap_np_lock(&g_np_heap_mu);
        if (g_np_heap_len == 0 || g_np_heap[0].deadline > now) {
            zap_np_unlock(&g_np_heap_mu);
            break;
        }
        NpTimer e = np_heap_pop_locked();
        zap_np_unlock(&g_np_heap_mu);
        zap_np_lock(&e.pd->mu);
        if (e.is_read) {
            if (e.pd->rg && e.pd->r_deadline == e.deadline) {
                Waiter *w = e.pd->rg;
                e.pd->rg = NULL;
                e.pd->r_scope = NULL;
                e.pd->r_deadline = 0;
                w->val = ZAP_POLL_TIMEOUT;
                coready(w);
            }
        } else {
            if (e.pd->wg && e.pd->w_deadline == e.deadline) {
                Waiter *w = e.pd->wg;
                e.pd->wg = NULL;
                e.pd->w_scope = NULL;
                e.pd->w_deadline = 0;
                w->val = ZAP_POLL_TIMEOUT;
                coready(w);
            }
        }
        zap_np_unlock(&e.pd->mu);
    }
}

#if defined(ZAP_NETPOLL_EPOLL)
static void *np_poller_main(void *arg) {
    (void)arg;
    zap_install_fault_thread();
    struct epoll_event evs[64];
    for (;;) {
        int timeout = np_compute_timeout();
        int n = epoll_wait(g_np_epfd, evs, 64, timeout);
        if (__atomic_load_n(&g_np_shutdown, __ATOMIC_RELAXED)) {
            break;
        }
        if (n < 0) {
            if (errno == EINTR) {
                continue;
            }
            break; /* unexpected epoll failure: stop polling */
        }
        for (int i = 0; i < n; i++) {
            void *p = evs[i].data.ptr;
            if (p == &g_np_wake_tag) {
                uint64_t buf;
                ssize_t r = read(g_np_wakefd, &buf, sizeof buf);
                (void)r; /* just a kick; drain and recompute the timeout */
                continue;
            }
            PollDesc *pd = (PollDesc *)p;
            uint32_t e = evs[i].events;
            zap_np_lock(&pd->mu);
            /* An error/hangup counts as readiness for BOTH directions so the
             * parked G wakes and observes the condition via its next syscall. */
            if (e & (EPOLLIN | EPOLLERR | EPOLLHUP | EPOLLRDHUP)) {
                np_wake_dir_locked(pd, 1, ZAP_POLL_OK);
            }
            if (e & (EPOLLOUT | EPOLLERR | EPOLLHUP)) {
                np_wake_dir_locked(pd, 0, ZAP_POLL_OK);
            }
            zap_np_unlock(&pd->mu);
        }
        np_expire_deadlines();
    }
    return NULL;
}
#endif

#if defined(ZAP_NETPOLL_IOCP)
/* Ensure each live descriptor has a one-shot AFD poll in flight for every
 * direction that still wants readiness, GATED so a latched-but-undrained socket
 * is not re-polled (I#196 Q1): arm READ while a reader is parked (pd->rg) or no
 * read edge is latched (!pd->r_ready), and symmetrically for WRITE. A direction
 * already armed is left alone (zap_iocp_arm is a no-op then); a latched edge with
 * no waiter leaves that direction unarmed, so it cannot busy-spin. Runs each
 * poller iteration (same cadence/cost as np_compute_timeout's registry scan). */
static void np_iocp_arm_needed(void) {
    zap_np_lock(&g_np_mu);
    for (PollDesc *pd = g_np_all; pd; pd = pd->all_next) {
        if (!pd->afd) {
            continue;
        }
        zap_np_lock(&pd->mu);
        int want_read = (pd->rg != NULL) || (pd->r_ready == 0);
        int want_write = (pd->wg != NULL) || (pd->w_ready == 0);
        if (want_read) {
            zap_iocp_arm(pd->afd, ZAP_IOCP_READ);
        }
        if (want_write) {
            zap_iocp_arm(pd->afd, ZAP_IOCP_WRITE);
        }
        zap_np_unlock(&pd->mu);
    }
    zap_np_unlock(&g_np_mu);
}

static void *np_poller_main(void *arg) {
    (void)arg;
    zap_install_fault_thread();
    zap_iocp_ready readies[64];
    for (;;) {
        np_iocp_arm_needed();
        int timeout = np_compute_timeout();
        int n = zap_iocp_wait(readies, 64, timeout);
        if (__atomic_load_n(&g_np_shutdown, __ATOMIC_RELAXED)) {
            break;
        }
        if (n < 0) {
            break; /* unexpected IOCP failure: stop polling */
        }
        for (int i = 0; i < n; i++) {
            PollDesc *pd = (PollDesc *)readies[i].userkey;
            zap_np_lock(&pd->mu);
            /* An error/hangup (closed) counts as readiness for BOTH directions so
             * the parked G wakes and observes the condition via its next socket
             * call — the IOCP analogue of the epoll EPOLLERR/EPOLLHUP handling. */
            if (readies[i].readable) {
                np_wake_dir_locked(pd, 1, ZAP_POLL_OK);
            }
            if (readies[i].writable) {
                np_wake_dir_locked(pd, 0, ZAP_POLL_OK);
            }
            zap_np_unlock(&pd->mu);
        }
        np_expire_deadlines();
    }
    return NULL;
}
#endif

/* ---- lazy start / shutdown ------------------------------------------------ */
static void np_start_once(void) {
#if defined(ZAP_NETPOLL_EPOLL)
    if (np_backend_open() != 0) {
        fprintf(stderr, "zap: netpoller init failed (epoll)\n");
        return; /* g_np_started stays 0 => zap_netpoll_open reports unsupported */
    }
    int rc = zap_gc_pthread_create(&g_np_thread, NULL, np_poller_main, NULL);
    if (rc != 0) {
        fprintf(stderr, "zap: netpoller thread start failed (%d)\n", rc);
        return;
    }
    g_np_started = 1;
#elif defined(ZAP_NETPOLL_IOCP)
    if (np_backend_open() != 0) {
        fprintf(stderr, "zap: netpoller init failed (IOCP err %d)\n", zap_iocp_last_error());
        return; /* g_np_started stays 0 => zap_netpoll_open reports unsupported */
    }
    int rc = zap_gc_pthread_create(&g_np_thread, NULL, np_poller_main, NULL);
    if (rc != 0) {
        fprintf(stderr, "zap: netpoller thread start failed (%d)\n", rc);
        return;
    }
    g_np_started = 1;
#endif
}

static int np_ensure(void) {
    pthread_once(&g_np_once, np_start_once);
    return g_np_started ? 0 : -1;
}

/* Stop the poller thread. Called from zap_rt_join_all at program exit, after
 * every spawned G has finished (so nothing is parked on an fd). No-op if the
 * poller never started. */
static void netpoll_shutdown(void) {
    if (!g_np_started) {
        return;
    }
    __atomic_store_n(&g_np_shutdown, 1, __ATOMIC_RELAXED);
    np_backend_kick();
    zap_gc_pthread_join(g_np_thread, NULL);
    g_np_started = 0;
#if defined(ZAP_NETPOLL_IOCP)
    /* The poller thread has joined, so no completion can still reference the port
     * or the AFD helper handle — release them. */
    zap_iocp_global_close();
#endif
}

/* ---- descriptor lifecycle ------------------------------------------------- */
static PollDesc *np_pd_alloc(int fd) {
    zap_np_lock(&g_np_mu);
    PollDesc *pd = g_np_free;
    if (pd) {
        g_np_free = pd->free_link;
    }
    zap_np_unlock(&g_np_mu);
    if (!pd) {
        pd = (PollDesc *)malloc(sizeof(PollDesc));
        if (!pd) {
            return NULL;
        }
        pthread_mutex_init(&pd->mu, NULL);
    }
    /* Reset under pd->mu (#1410): a recycled pd may still be referenced by a STALE
     * deadline-heap entry, so the poller's `np_expire_deadlines` can be reading
     * `rg`/`r_deadline` (etc.) under pd->mu concurrently with this reset. The pd is
     * already off `g_np_all` (removed before being freed) and off `g_np_free`
     * (popped above), so nothing else touches it here. Serializing closes the
     * read/write race the former g_np_mu-guarded linear scan avoided implicitly. */
    zap_np_lock(&pd->mu);
    pd->fd = fd;
    pd->closing = 0;
    pd->rg = pd->wg = NULL;
    pd->r_scope = pd->w_scope = NULL;
    pd->io_deadline_ns = 0;
    pd->r_ready = pd->w_ready = 0;
    pd->r_deadline = pd->w_deadline = 0;
    pd->all_prev = pd->all_next = pd->free_link = NULL;
#if defined(ZAP_PLATFORM_WINDOWS)
    pd->sock = 0;
    pd->afd = NULL;
#endif
    zap_np_unlock(&pd->mu);
    return pd;
}

/* Link a waiter into the scope-cancellation and deadline registry. Windows
 * process operations use the same waiter without registering an AFD socket. */
static void np_link_pd(PollDesc *pd) {
    zap_np_lock(&g_np_mu);
    pd->all_next = g_np_all;
    if (g_np_all) {
        g_np_all->all_prev = pd;
    }
    g_np_all = pd;
    zap_np_unlock(&g_np_mu);
}

#if defined(ZAP_NETPOLL_IOCP)
static PollDesc *np_open_completion(void) {
    if (np_ensure() != 0) {
        return NULL;
    }
    PollDesc *pd = np_pd_alloc(-1);
    if (pd) {
        np_link_pd(pd);
    }
    return pd;
}
#endif

/* ---- public internal ABI -------------------------------------------------- */
/* Register `fd` for readiness polling; returns an opaque descriptor, or NULL if
 * the netpoller is unavailable (non-Linux v1) or registration failed. The caller
 * owns `fd` and should have set it non-blocking. */
void *zap_netpoll_open(int64_t fd) {
    if (np_ensure() != 0) {
        return NULL;
    }
    PollDesc *pd = np_pd_alloc((int)fd);
    if (!pd) {
        return NULL;
    }
#if defined(ZAP_PLATFORM_WINDOWS)
    /* The ABI's int64_t fd carries a Windows SOCKET (pointer-width), which the
     * `int fd` field above truncates; the IOCP backend uses the full handle (Q3). */
    pd->sock = (uint64_t)fd;
#endif
    np_link_pd(pd);
    if (np_backend_add(pd) != 0) {
        zap_np_lock(&g_np_mu);
        np_all_remove_locked(pd);
        pd->free_link = g_np_free;
        g_np_free = pd;
        zap_np_unlock(&g_np_mu);
        return NULL;
    }
    return pd;
}

/* Park the current G (or native thread) until `fd` is ready for `mode`
 * (ZAP_POLL_READ / ZAP_POLL_WRITE), its `deadline_ns` (absolute CLOCK_MONOTONIC;
 * 0 = none) passes, or it is closed. Returns ZAP_POLL_OK / _TIMEOUT / _CLOSED.
 * A parked G frees its M (netpoller's whole point). */
int64_t zap_netpoll_wait(void *pd_, int64_t mode, int64_t deadline_ns) {
    PollDesc *pd = (PollDesc *)pd_;
    int is_read = (mode == ZAP_POLL_READ);
    zap_np_lock(&pd->mu);
    if (g_is_cancelled()) {
        zap_np_unlock(&pd->mu);
        return ZAP_POLL_CANCELLED;
    }
    if (pd->closing) {
        zap_np_unlock(&pd->mu);
        return ZAP_POLL_CLOSED;
    }
    if (pd->io_deadline_ns && (!deadline_ns || pd->io_deadline_ns < deadline_ns))
        deadline_ns = pd->io_deadline_ns;
    if (deadline_ns && deadline_ns <= np_now_ns()) {
        zap_np_unlock(&pd->mu);
        return ZAP_POLL_TIMEOUT;
    }
    int *ready = is_read ? &pd->r_ready : &pd->w_ready;
    if (*ready) {
        *ready = 0;
        zap_np_unlock(&pd->mu);
        return ZAP_POLL_OK;
    }
    Waiter w = {0};
    w.val = ZAP_POLL_OK;
    G *g = cur_m ? cur_m->current : NULL;
    if (g) g->park_reason = "io";
    if (is_read) {
        pd->rg = &w;
        /* #1398: bind the I/O waiter to the innermost lexical scope, not the
         * spawn scope, so a nested `scope(timeout=)` around a blocking read (e.g.
         * an exporter's socket wait) is cancelled by that scope's deadline. */
        pd->r_scope = g ? g->cancel_scope : NULL;
        pd->r_deadline = deadline_ns;
    } else {
        pd->wg = &w;
        pd->w_scope = g ? g->cancel_scope : NULL; /* #1398: see the read slot above */
        pd->w_deadline = deadline_ns;
    }
    if (deadline_ns) {
        np_heap_push(deadline_ns, pd, is_read); /* #1410: deadline-ordered expiry */
    }
    /* Registration and the cancellation check share pd->mu with the canceller.
     * A cancel before registration is observed above; one after it wakes w. */
    if (deadline_ns) np_backend_kick();
    copark(&pd->mu, &w);
    /* Never touch pd after wake: close may already have recycled it. The caller
     * receives a status and releases malloc/OpenSSL scratch BEFORE raising. */
    return g_is_cancelled() ? ZAP_POLL_CANCELLED : (int64_t)w.val;
}

/* Force-wake the waiter parked on `pd` for `mode` with ZAP_POLL_OK; if none is
 * parked, LATCH readiness so the next `zap_netpoll_wait` for that direction
 * returns immediately (same edge-latch np_wake_dir_locked uses). The latch is
 * what makes this race-free: a caller (e.g. the #77 signal-thread shutdown)
 * that wakes while the waiter is momentarily between waits — not yet re-parked —
 * must not have its wake silently dropped, or the waiter blocks forever. The
 * hook the signal self-pipe (#77) and a future cancellation-of-parked-G path
 * use to interrupt a netpoller wait. */
void zap_netpoll_wake(void *pd_, int64_t mode) {
    PollDesc *pd = (PollDesc *)pd_;
    zap_np_lock(&pd->mu);
    if (mode & ZAP_POLL_READ) {
        if (pd->rg) {
            Waiter *w = pd->rg;
            pd->rg = NULL;
            pd->r_scope = NULL;
            pd->r_deadline = 0;
            w->val = ZAP_POLL_OK;
            coready(w);
        } else {
            pd->r_ready = 1; /* latch: the next read wait returns at once */
        }
    }
    if (mode & ZAP_POLL_WRITE) {
        if (pd->wg) {
            Waiter *w = pd->wg;
            pd->wg = NULL;
            pd->w_scope = NULL;
            pd->w_deadline = 0;
            w->val = ZAP_POLL_OK;
            coready(w);
        } else {
            pd->w_ready = 1; /* latch: the next write wait returns at once */
        }
    }
    zap_np_unlock(&pd->mu);
}

/* Deregister `fd` and release the descriptor. Any waiter still parked is woken
 * with ZAP_POLL_CLOSED. The caller still owns (and should close) the fd itself. */
void zap_netpoll_close(void *pd_) {
    PollDesc *pd = (PollDesc *)pd_;
    zap_np_lock(&g_np_mu);
    zap_np_lock(&pd->mu);
    pd->closing = 1;
    np_backend_del(pd);
    if (pd->rg) {
        Waiter *w = pd->rg;
        pd->rg = NULL;
        pd->r_scope = NULL;
        w->val = ZAP_POLL_CLOSED;
        coready(w);
    }
    if (pd->wg) {
        Waiter *w = pd->wg;
        pd->wg = NULL;
        pd->w_scope = NULL;
        w->val = ZAP_POLL_CLOSED;
        coready(w);
    }
    np_all_remove_locked(pd);
    zap_np_unlock(&pd->mu);
    pd->free_link = g_np_free; /* recycle; a woken waiter never touches pd again */
    g_np_free = pd;
    zap_np_unlock(&g_np_mu);
}

/* Cancel only the waiters owned by this scope tree. Registry -> descriptor
 * order matches close and deadline scanning; no channel lock is held here. */
static void scope_cancel_io(Scope *sc) {
    zap_np_lock(&g_np_mu);
    for (PollDesc *pd = g_np_all; pd; pd = pd->all_next) {
        zap_np_lock(&pd->mu);
        if (pd->rg && pd->r_scope && scope_contains(sc, pd->r_scope)) {
            Waiter *w = pd->rg;
            pd->rg = NULL; pd->r_scope = NULL; pd->r_deadline = 0;
            w->val = ZAP_POLL_CANCELLED;
            coready(w);
        }
        if (pd->wg && pd->w_scope && scope_contains(sc, pd->w_scope)) {
            Waiter *w = pd->wg;
            pd->wg = NULL; pd->w_scope = NULL; pd->w_deadline = 0;
            w->val = ZAP_POLL_CANCELLED;
            coready(w);
        }
        zap_np_unlock(&pd->mu);
    }
    zap_np_unlock(&g_np_mu);
}

#ifdef ZAP_GC_IMMIX
/* Borrowed scope addresses in malloc PollDescs must be pinned, not merely kept
 * alive through the owning G's relocating slot. */
static void zap_netpoll_mark_roots(void) {
    zap_np_lock(&g_np_mu);
    for (PollDesc *pd = g_np_all; pd; pd = pd->all_next) {
        zap_np_lock(&pd->mu);
        if (pd->r_scope) zap_gc_mark(pd->r_scope);
        if (pd->w_scope) zap_gc_mark(pd->w_scope);
        zap_np_unlock(&pd->mu);
    }
    zap_np_unlock(&g_np_mu);
}
#endif

/* Fd-less coroutine timer park (#1360). Park the current coroutine until an
 * absolute CLOCK_MONOTONIC `deadline_ns`, FREEING its worker M so siblings run
 * (the Go model; generalizes #1357's cancellable sleep to every coroutine sleep,
 * scope or not, without an fd — so thousands of concurrent sleepers cannot
 * exhaust file descriptors the way an fd-per-sleep park would).
 *
 * Mechanism: a `PollDesc` with NO fd. Its deadline is recorded in the poller's
 * deadline min-heap (#1410) so `np_compute_timeout` / `np_expire_deadlines` wake
 * it at the deadline in O(log n); it is also linked into the live registry
 * (`g_np_all`) so `scope_cancel_io` wakes it when its owning scope is cancelled
 * and `zap_netpoll_mark_roots` pins its borrowed scope under Immix — but it is
 * NEVER handed to `np_backend_add`, so no epoll/IOCP registration and no fd.
 * Returns ZAP_POLL_TIMEOUT (deadline passed), ZAP_POLL_CANCELLED (scope cancelled),
 * or ZAP_POLL_CLOSED (no poller available — the caller then blocks). The read
 * slot/`r_deadline` are the timer's; the write slot is unused.
 *
 * Both pollers that run the shared deadline machinery park here: Linux (epoll)
 * and Windows (IOCP) — the IOCP loop also folds the min-heap's nearest deadline
 * into its `GetQueuedCompletionStatusEx` timeout and runs `np_expire_deadlines`
 * each iteration, and its `np_backend_kick` is `PostQueuedCompletionStatus`, so a
 * fd-less timer rides it identically (#1422). On a platform with no
 * deadline-scanning poller (the `#else` stub) it returns CLOSED and the caller
 * keeps the blocking fallback. */
static int64_t zap_time_timer_wait(int64_t deadline_ns) {
#if defined(ZAP_NETPOLL_EPOLL) || defined(ZAP_NETPOLL_IOCP)
    if (np_ensure() != 0) {
        return ZAP_POLL_CLOSED; /* poller unavailable: caller falls back to block */
    }
    PollDesc *pd = np_pd_alloc(-1); /* fd = -1: never registered with the backend */
    if (!pd) {
        return ZAP_POLL_CLOSED;
    }
    /* Link into the live registry (scope cancel + GC roots; the deadline itself
     * is tracked in the min-heap, pushed under pd->mu below). */
    zap_np_lock(&g_np_mu);
    pd->all_prev = NULL;
    pd->all_next = g_np_all;
    if (g_np_all) {
        g_np_all->all_prev = pd;
    }
    g_np_all = pd;
    zap_np_unlock(&g_np_mu);

    int64_t st;
    Waiter w = {0};
    zap_np_lock(&pd->mu);
    if (g_is_cancelled()) {
        st = ZAP_POLL_CANCELLED;
        zap_np_unlock(&pd->mu);
    } else if (deadline_ns <= np_now_ns()) {
        st = ZAP_POLL_TIMEOUT; /* deadline already past */
        zap_np_unlock(&pd->mu);
    } else {
        w.val = ZAP_POLL_TIMEOUT;
        G *g = cur_m ? cur_m->current : NULL;
        if (g) g->park_reason = "sleep";
        pd->rg = &w;
        /* #1398: bind the sleep waiter to the innermost lexical scope the
         * coroutine is executing in (`cancel_scope`), not its spawn scope, so a
         * nested `scope(timeout=)` deadline can select and wake this wait. An
         * enclosing deadline still wakes it: `scope_cancel_io` matches any waiter
         * whose recorded scope is the cancelled scope or a descendant, and
         * `cancel_scope` is a descendant of every enclosing scope. */
        pd->r_scope = g ? g->cancel_scope : NULL;
        pd->r_deadline = deadline_ns;
        np_heap_push(deadline_ns, pd, 1); /* #1410: deadline-ordered expiry */
        /* A cancel before registration is observed above; one after it wakes w
         * via scope_cancel_io. Kick the poller so it folds our deadline into its
         * next wait timeout (epoll_wait on Linux, GetQueuedCompletionStatusEx on
         * Windows). */
        np_backend_kick();
        copark(&pd->mu, &w); /* releases pd->mu once fully parked */
        st = g_is_cancelled() ? ZAP_POLL_CANCELLED : (int64_t)w.val;
    }
    /* Unlink + recycle. No `np_backend_del`: the timer was never added to the
     * backend. After a park wake the waker already cleared rg/r_scope/r_deadline,
     * so a concurrent poller scan skips this pd; the unlink is still serialized
     * under g_np_mu. */
    zap_np_lock(&g_np_mu);
    zap_np_lock(&pd->mu);
    np_all_remove_locked(pd);
    zap_np_unlock(&pd->mu);
    pd->free_link = g_np_free;
    g_np_free = pd;
    zap_np_unlock(&g_np_mu);
    return st;
#else
    (void)deadline_ns;
    return ZAP_POLL_CLOSED; /* no deadline-scanning poller on this platform */
#endif
}

/* Saturating conversion used by all relative read budgets, not just new APIs. */
static int64_t zap_deadline_after_ms(int64_t ms) {
    if (ms <= 0) return 0;
    int64_t now = np_now_ns();
    return ms > (INT64_MAX - now) / 1000000LL ? INT64_MAX : now + ms * 1000000LL;
}

/* Cancellation/deadline check for nonblocking fast paths. Does not raise: the
 * owning native operation must first free its scratch/partial connection. */
static int zap_io_status(void *pd_, int64_t deadline_ns) {
    if (g_is_cancelled()) return -3;
    if (pd_) {
        PollDesc *pd = (PollDesc *)pd_;
        zap_np_lock(&pd->mu);
        int64_t configured = pd->io_deadline_ns;
        zap_np_unlock(&pd->mu);
        if (configured && (!deadline_ns || configured < deadline_ns)) deadline_ns = configured;
    }
    return deadline_ns && np_now_ns() >= deadline_ns ? -2 : 0;
}

/* ---- integration self-test (ticket #80) ----------------------------------- *
 * The netpoller has no language-level I/O surface yet (sockets/http are #79,
 * signals #77), so this drives it end-to-end from C and backs the
 * `__netpoll_selftest()` golden (run under both collectors). It forces a SINGLE
 * worker M (`zap_sched_init(1)`) so the "a parked G frees its M" property is
 * load-bearing: a reader coroutine blocks on a not-yet-ready pipe and MUST park
 * (freeing the one M) or the writer coroutine could never be scheduled and the
 * program would deadlock. Returns the number of sub-checks that passed
 * (ZAP_NP_SELFTEST_CHECKS on full success); prints to stderr on any failure. */
#define ZAP_NP_SELFTEST_CHECKS 2

#if defined(ZAP_NETPOLL_EPOLL)
static int g_np_t_rfd;        /* read end polled by the reader coroutine        */
static int g_np_t_wfd;        /* write end the writer coroutine writes to       */
static void *g_np_t_pd;       /* its PollDesc                                   */
static void *g_np_t_done;     /* buffered channel the two coroutines signal on  */
static volatile int g_np_t_byte;   /* byte the reader received                  */
static volatile int g_np_t_status; /* reader's zap_netpoll_wait outcome         */

static void np_set_nonblock(int fd) {
    int fl = fcntl(fd, F_GETFL, 0);
    if (fl >= 0) {
        fcntl(fd, F_SETFL, fl | O_NONBLOCK);
    }
}

/* Reader coroutine: parks on the pipe until readable, then drains one byte. */
static void *np_selftest_reader(void *arg) {
    (void)arg;
    g_np_t_status = (int)zap_netpoll_wait(g_np_t_pd, ZAP_POLL_READ, 0);
    unsigned char b = 0;
    if (g_np_t_status == ZAP_POLL_OK) {
        ssize_t r = read(g_np_t_rfd, &b, 1);
        g_np_t_byte = (r == 1) ? (int)b : -1;
    } else {
        g_np_t_byte = -1;
    }
    zap_chan_send_i64(g_np_t_done, 1);
    return NULL;
}

/* Writer coroutine: writes the sentinel byte to wake the parked reader. Runs on
 * the freed M while the reader is parked (single-M => this is the proof). */
static void *np_selftest_writer(void *arg) {
    (void)arg;
    unsigned char b = 0x5A; /* 'Z' == 90 */
    ssize_t r = write(g_np_t_wfd, &b, 1);
    (void)r;
    zap_chan_send_i64(g_np_t_done, 1);
    return NULL;
}

int64_t zap_netpoll_selftest(void) {
    int passed = 0;

    /* Single worker M so a blocked-but-parked reader is the only way the writer
     * ever runs (see header). Safe if the scheduler is already up (no-op then). */
    zap_sched_init(1);

    /* --- check 1: park on a not-yet-ready fd, wake on readiness --- */
    int fds[2];
    if (pipe(fds) == 0) {
        g_np_t_rfd = fds[0];
        g_np_t_wfd = fds[1];
        np_set_nonblock(fds[0]);
        np_set_nonblock(fds[1]);
        g_np_t_pd = zap_netpoll_open(fds[0]);
        if (g_np_t_pd) {
            g_np_t_byte = 0;
            g_np_t_status = -1;
            g_np_t_done = zap_chan_new(2); /* buffered: senders never block */
            /* The done channel is reachable only via this static C slot, which
             * is not conservatively scanned under the precise collector: root it
             * so a collection mid-test cannot reclaim it (no-op under Boehm). */
            zap_gc_add_root(&g_np_t_done);
            zap_spawn(np_selftest_reader, NULL);
            zap_spawn(np_selftest_writer, NULL);
            /* Native wait for both coroutines (parks main on the channel). */
            (void)zap_chan_recv_i64(g_np_t_done);
            (void)zap_chan_recv_i64(g_np_t_done);
            if (g_np_t_status == ZAP_POLL_OK && g_np_t_byte == 90) {
                passed++;
            } else {
                fprintf(stderr,
                        "netpoll selftest: readiness check failed "
                        "(status=%d byte=%d)\n",
                        g_np_t_status, g_np_t_byte);
            }
            zap_netpoll_close(g_np_t_pd);
        } else {
            fprintf(stderr, "netpoll selftest: zap_netpoll_open failed\n");
        }
        close(fds[0]);
        close(fds[1]);
    } else {
        fprintf(stderr, "netpoll selftest: pipe() failed\n");
    }

    /* --- check 2: a deadline expires when the fd never becomes ready --- */
    int fds2[2];
    if (pipe(fds2) == 0) {
        np_set_nonblock(fds2[0]);
        np_set_nonblock(fds2[1]);
        void *pd2 = zap_netpoll_open(fds2[0]);
        if (pd2) {
            int64_t st = zap_netpoll_wait(pd2, ZAP_POLL_READ,
                                          np_now_ns() + 30000000LL /* 30 ms */);
            if (st == ZAP_POLL_TIMEOUT) {
                passed++;
            } else {
                fprintf(stderr, "netpoll selftest: deadline check failed (st=%lld)\n",
                        (long long)st);
            }
            zap_netpoll_close(pd2);
        } else {
            fprintf(stderr, "netpoll selftest: zap_netpoll_open(2) failed\n");
        }
        close(fds2[0]);
        close(fds2[1]);
    }

    return passed;
}
#else
int64_t zap_netpoll_selftest(void) { return ZAP_NP_SELFTEST_CHECKS; }
#endif

/* ===========================================================================
 * Signals, runtime diagnostics & fault reporting (ticket #77, D-0058)
 * ---------------------------------------------------------------------------
 * First-class Unix signals built on the concurrency runtime. An
 * async-signal-safe handler writes the native signal number to a self-pipe.
 * The dedicated signal thread polls the pipe and dispatches in normal context:
 *   - fan-out to every `signal.notify()` subscriber channel (cap-1 buffered,
 *     coalescing — a dropped edge, not a queue);
 *   - arm any `scope(cancel_on=...)` whose signal fired (cooperative cancel of
 *     the scope tree, plus an optional `grace` hard-exit deadline);
 *   - run the built-in DEFAULT diagnostic handler for a signal that has no user
 *     subscriber (SIGQUIT -> stacks + runtime dump; SIGUSR1 -> GC + mem stats).
 *
 * The capability ships in every binary and wires up LAZILY: nothing starts until
 * the generated `main` prologue calls `zap_signal_init()` (which installs the
 * default handlers, ON by default — opt out at build with -DZAP_NO_DEFAULT_SIGNALS)
 * or the program first subscribes (`signal.notify`, `@on_signal`,
 * `scope(cancel_on=...)`). `notify` TAKES OVER a signal's disposition (the OS
 * default is suppressed; there is NO auto-exit — the program decides when to exit
 * after cleanup). Catchable signals only; SIGKILL/SIGSTOP cannot be caught.
 *
 * DEVIATION (flagged for review): D-0058 describes the reader as a separate
 * "dispatcher coroutine". Here the dedicated signal thread is itself the reader/
 * dispatcher — it polls the self-pipe and delivers
 * in normal context, and fan-out is a non-blocking, non-allocating channel offer
 * that is scheduler-safe from a native (non-M) thread. A distinct dispatcher
 * coroutine would force the M:N worker pool onto EVERY binary (default handlers
 * are on by default), breaking the deliberate scheduler-laziness invariant that
 * keeps non-concurrent programs zero-cost (#47). `@on_signal` delivery DOES run
 * on a real coroutine (a detached receiver loop over the notify channel).
 *
 * FAULT signals (SIGSEGV/SIGFPE/SIGBUS/SIGILL) are NOT delivered via `notify`: a
 * crash handler (on a sigaltstack, so a stack overflow is still reportable)
 * prints the faulting signal/address, the offending coroutine, and a native
 * backtrace, then re-raises the default disposition so the process dies with the
 * right status (and a core, if enabled).
 * =========================================================================== */
#include <signal.h>
#include <fcntl.h>
#include <errno.h>
#if defined(__GLIBC__)
#include <execinfo.h> /* backtrace() for the fault crash report                 */
#define ZAP_HAVE_BACKTRACE 1
#endif

#include <limits.h>
#include "runtime/signal_platform.inc.c"
#if defined(ZAP_PLATFORM_POSIX)
#include <poll.h>
#include <sys/time.h>
#endif
/* Fixed alternate-stack size: SIGSTKSZ is not a compile-time constant on recent
 * glibc, so size the crash-handler stack explicitly (well above MINSIGSTKSZ). */
#define ZAP_ALTSTACK_SIZE (64 * 1024)

/* A `signal.notify()` subscriber: a cap-1 coalescing channel. Nodes are GC
 * objects (precise desc {next, chan}) kept reachable by a registered root
 * marker under Immix and by conservative scan of the static array under Boehm. */
typedef struct SigSub {
    struct SigSub *next; /* MUST be first two slots -> see zap_off_sigsub        */
    void *chan;          /* ZapChan* (cap 1); delivered the signal number (i64)  */
} SigSub;

/* A `scope(cancel_on=...)` subscription: arm `scope` when the signal fires.
 * Plain malloc (not GC): the owning `scope:` frame keeps the Scope rooted for
 * the whole lifetime of this subscription (enter..disarm), and the node holds a
 * refcount so a pending grace timer never dereferences freed memory. */
typedef struct ScopeSigSub {
    struct ScopeSigSub *next;
    Scope *scope;
    int64_t grace_ms;
    int64_t timeout_ms;
    int completed; /* scope left its block (disarmed) before any hard-exit       */
    int refcnt;    /* 1 (list) + 1 per outstanding grace timer                   */
} ScopeSigSub;

static pthread_mutex_t g_sig_mu = PTHREAD_MUTEX_INITIALIZER;
static SigSub *g_sig_subs[ZAP_NSIG];        /* notify() subscribers, per signo   */
static ScopeSigSub *g_scope_deadlines;
static ScopeSigSub *g_scope_subs[ZAP_NSIG]; /* cancel_on subscriptions, per signo */
static int g_sig_default[ZAP_NSIG];         /* 1 => run the built-in default      */
static int g_sig_installed[ZAP_NSIG];       /* OS handler installed for this sig  */
/* Explicit dispositions are compiled code pointers or one of the two sentinel
 * values. Each signal opens at most one detached receiver, on demand. Its
 * channel carries the code pointer selected when the edge was dispatched. */
static char g_sig_ignore;
static void *g_sig_handlers[ZAP_NSIG];
static ZapChan *g_sig_handler_channels[ZAP_NSIG];
static int64_t g_sig_handler_numbers[ZAP_NSIG];
#if defined(ZAP_PLATFORM_POSIX)
static struct sigaction g_sig_previous[ZAP_NSIG];
#endif

static int g_sig_pipe[2] = {-1, -1}; /* [0]=reader, [1]=handler/wake writer */
static pthread_t g_sig_thread;
static volatile int g_sig_active = 0;    /* subsystem started                    */
/* Exit latch for the reader. The wake byte makes poll return when the pipe is
 * empty. If the pipe is full, the reader checks the latch between batches. */
static int g_sig_shutdown = 0;
static pthread_once_t g_sig_once = PTHREAD_ONCE_INIT;
/* Async-handler run count, polled by zap_raise_signal for FIFO test sync (#213,
 * D-0121). Bumped inside a real async signal handler and read on another thread,
 * so it is accessed via RELAXED `__atomic_*` — a monotone counter with no
 * payload; `__atomic` on an aligned sig_atomic_t stays async-signal-safe and
 * lock-free. Not plain `volatile`, which would give the cross-thread poll no
 * well-defined load on weak-memory arches. */
static sig_atomic_t g_sig_delivered = 0;

/* Drain barrier for deterministic tests (__signal_drain): a sentinel byte (0,
 * never a real signal number) travels the self-pipe behind any pending edges;
 * the signal thread bumps g_sig_sync_seq when it processes one, FIFO order
 * guaranteeing every earlier edge was already dispatched. */
#define ZAP_SIG_SYNC_BYTE 0
/* Keep the shutdown wake distinct so it cannot complete a drain barrier. */
#define ZAP_SIG_SHUTDOWN_BYTE UINT8_MAX
static pthread_mutex_t g_sig_sync_mu = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t g_sig_sync_cv = PTHREAD_COND_INITIALIZER;
static int64_t g_sig_sync_seq = 0;
static int64_t g_sig_sync_sent = 0;

/* Human-readable signal name for diagnostics (no allocation; async-safe-ish). */
static const char *sig_name(int s) {
    switch (s) {
    case SIGHUP: return "SIGHUP";
    case SIGINT: return "SIGINT";
    case SIGQUIT: return "SIGQUIT";
    case SIGILL: return "SIGILL";
    case SIGABRT: return "SIGABRT";
    case SIGBUS: return "SIGBUS";
    case SIGFPE: return "SIGFPE";
    case SIGUSR1: return "SIGUSR1";
    case SIGSEGV: return "SIGSEGV";
    case SIGUSR2: return "SIGUSR2";
    case SIGPIPE: return "SIGPIPE";
    case SIGALRM: return "SIGALRM";
    case SIGTERM: return "SIGTERM";
    case SIGCHLD: return "SIGCHLD";
    case SIGCONT: return "SIGCONT";
    case SIGTSTP: return "SIGTSTP";
    case SIGWINCH: return "SIGWINCH";
    default: return "SIG?";
    }
}

/* ---- non-blocking, coalescing channel offer (delivery primitive) ---------- *
 * Hand `v` to a waiting receiver or buffer it; if neither is possible (buffer
 * full, or unbuffered with no receiver) DROP it — signals are edges, not a
 * queue (D-0058 "coalesces; drops on overflow"). Never blocks. Returns 1 if the
 * value was delivered/buffered, 0 if dropped. Mirrors chan_send_word's fast
 * paths without the parking tail. */
static int chan_offer_word(ZapChan *c, uint64_t v) {
    zap_np_lock(&c->mu);
    if (c->closed) {
        zap_np_unlock(&c->mu);
        return 0;
    }
    if (c->count == 0) {
        Waiter *r;
        while ((r = q_pop(&c->recvq_head, &c->recvq_tail)) != NULL) {
            if (deliver_to_receiver(r, v, NULL)) {
                zap_np_unlock(&c->mu);
                return 1;
            }
        }
    }
    if (c->cap > 0 && c->count < c->cap) {
        c->buf[c->tail] = v;
        c->tail = (c->tail + 1) % c->cap;
        c->count++;
        zap_np_unlock(&c->mu);
        return 1;
    }
    zap_np_unlock(&c->mu);
    return 0; /* coalesce: drop this edge */
}

/* ---- diagnostics: coroutine / scheduler dump (SIGQUIT default, runtime.*) -- */
static const char *gstate_name(GState s) {
    switch (s) {
    case G_RUNNABLE: return "runnable";
    case G_RUNNING: return "running";
    case G_PARKED: return "parked";
    case G_DEAD: return "dead";
    default: return "?";
    }
}

/* Count live coroutines (runnable+running+parked). Reads the static g_all[]
 * registry under its lock; safe from any thread. */
int64_t zap_runtime_num_coroutines(void) {
    zap_np_lock(&g_all_mu);
    int64_t n = g_all_len;
    zap_np_unlock(&g_all_mu);
    return n;
}

/* Dump every live coroutine + a scheduler summary to `f`. v1 reports per-G
 * identity/state/ownership and the scheduler/GC shape; full per-G symbolicated
 * stack traces (unwinding each green stack) are a follow-up (noted in the PR). */
static void zap_coroutine_dump_to(FILE *f) {
    int64_t ng, maxprocs, live;
    zap_np_lock(&g_live_mu);
    live = g_live;
    zap_np_unlock(&g_live_mu);
    maxprocs = (int64_t)g_nm;
    fprintf(f, "=== zap runtime dump ===\n");
    fprintf(f, "MAXPROCS(M=P): %lld  root-live coroutines: %lld\n",
            (long long)maxprocs, (long long)live);
    int64_t heap = 0, lb = 0;
    zap_gc_stats(&heap, &lb);
    fprintf(f, "GC: cycles=%lld heap=%lld bytes live=%lld bytes\n",
            (long long)zap_gc_count(), (long long)heap, (long long)lb);
    zap_np_lock(&g_all_mu);
    ng = g_all_len;
    fprintf(f, "coroutines: %lld\n", (long long)ng);
    for (int64_t i = 0; i < g_all_len; i++) {
        G *g = g_all[i];
        if (!g) {
            continue;
        }
        const char *own = g->severed ? "severed (leaked)"
                          : g->scope  ? "scoped"
                          : g->in_live ? "root"
                                       : "detached";
        const char *nm = g->name ? g->name : "<anonymous>";
        if (g->state == G_PARKED && g->park_reason) {
            fprintf(f, "  coroutine %lld %s [%s on %s, %s]\n", (long long)i, nm,
                    gstate_name(g->state), g->park_reason, own);
        } else {
            fprintf(f, "  coroutine %lld %s [%s, %s]\n", (long long)i, nm,
                    gstate_name(g->state), own);
        }
    }
    zap_np_unlock(&g_all_mu);
    fprintf(f, "========================\n");
    fflush(f);
}

void zap_runtime_coroutine_dump(void) { zap_coroutine_dump_to(stderr); }

/* ---- default diagnostic handlers ------------------------------------------ */
static void zap_sig_run_default(int signo) {
    if (signo == ZAP_SIG_USR1) {
        zap_gc_collect();
        int64_t heap = 0, live = 0;
        zap_gc_stats(&heap, &live);
        fprintf(stderr,
                "=== zap SIGUSR1: forced GC ===\n"
                "heap=%lld bytes  live=%lld bytes  gc-cycles=%lld  coroutines=%lld\n",
                (long long)heap, (long long)live, (long long)zap_gc_count(),
                (long long)zap_runtime_num_coroutines());
        fflush(stderr);
    } else if (signo == ZAP_SIG_QUIT) {
        zap_coroutine_dump_to(stderr);
    } else if (signo == ZAP_SIG_USR2) {
        /* D-0058: SIGUSR2 toggles the CPU profiler. Runs on the dedicated signal
         * thread in normal context, so start/stop may allocate, open the output
         * file, start the monitor thread, and symbolicate at stop. */
        zap_profile_toggle();
    }
}

/* ---- dispatch (runs on the dedicated signal thread, normal context) ------- */
static void zap_grace_arm(ScopeSigSub *ss); /* fwd */
static int zap_sig_dispatch(int signo) {
    if (signo <= 0 || signo >= ZAP_NSIG) {
        return 0;
    }
    zap_np_lock(&g_sig_mu);
    /* Any user handler for this signal — a `notify` subscriber OR a
     * `scope(cancel_on=...)` subscription — takes over its disposition and
     * suppresses the built-in default (D-0058 "a user notify/@on_signal for that
     * signal wins"). */
    void *handler = g_sig_handlers[signo];
    int had_sub = handler || (g_sig_subs[signo] != NULL) || (g_scope_subs[signo] != NULL);
    for (SigSub *s = g_sig_subs[signo]; s; s = s->next) {
        chan_offer_word((ZapChan *)s->chan, (uint64_t)(int64_t)signo);
    }
    /* Arm every scope watching this signal; start a grace timer once per scope. */
    for (ScopeSigSub *ss = g_scope_subs[signo]; ss; ss = ss->next) {
        if (ss->completed) {
            continue;
        }
        Scope *sc = ss->scope;
        scope_request_cancel(sc);
        if (ss->grace_ms > 0) {
            zap_grace_arm(ss);
        }
    }
    if (handler && handler != &g_sig_ignore) {
        chan_offer_word(g_sig_handler_channels[signo], (uint64_t)(uintptr_t)handler);
    }
    int run_default = (!had_sub) && g_sig_default[signo];
    zap_np_unlock(&g_sig_mu);
    /* scope_request_cancel also dequeues and wakes cancelled channel waiters. */
    if (run_default) {
        zap_sig_run_default(signo);
    }
    return had_sub || run_default;
}

/* ---- the dedicated signal thread (POSIX) ---------------------------------- *
 * POSIX polls a self-pipe on a dedicated thread. Windows console events call
 * `zap_sig_dispatch` on the OS control-handler thread (design/0019 §5). */
#if defined(ZAP_PLATFORM_POSIX)
/* async-signal-safe: only writes the signo byte to the self-pipe (write(2) is
 * async-signal-safe; a full non-blocking pipe simply coalesces the edge). */
static void zap_sig_handler(int signo) {
    int saved = errno;
    unsigned char b = (unsigned char)signo;
    ssize_t r = write(g_sig_pipe[1], &b, 1);
    (void)r;
    /* async-signal-safe relaxed atomic bump (sig_atomic_t): test sync counter */
    __atomic_fetch_add(&g_sig_delivered, 1, __ATOMIC_RELAXED);
    errno = saved;
}

static void *zap_sig_thread_main(void *arg) {
    (void)arg;
    zap_install_fault_thread();
    /* Accept process signals even when the parent masked them on the
     * thread that started the interpreter. Subscriber changes never modify
     * the caller's mask. */
    sigset_t empty;
    sigemptyset(&empty);
    pthread_sigmask(SIG_SETMASK, &empty, NULL);
    zap_mutator_register();
    unsigned char buf[64];
    struct pollfd watch = {.fd = g_sig_pipe[0], .events = POLLIN};
    while (!__atomic_load_n(&g_sig_shutdown, __ATOMIC_RELAXED)) {
        zap_enter_blocking();
        int ready;
        do {
            ready = poll(&watch, 1, -1);
        } while (ready < 0 && errno == EINTR &&
                 !__atomic_load_n(&g_sig_shutdown, __ATOMIC_RELAXED));
        zap_leave_blocking();
        if (ready <= 0) {
            break;
        }
        /* Recheck between batches so a continuous flood cannot delay exit. */
        while (!__atomic_load_n(&g_sig_shutdown, __ATOMIC_RELAXED)) {
            ssize_t n = read(g_sig_pipe[0], buf, sizeof buf);
            if (n <= 0) {
                break;
            }
            for (ssize_t i = 0; i < n; i++) {
                if (buf[i] == ZAP_SIG_SHUTDOWN_BYTE) {
                    goto stopped;
                }
                if (buf[i] == ZAP_SIG_SYNC_BYTE) {
                    /* Drain barrier: every earlier edge in this FIFO has now been
                     * dispatched, so release any waiter in zap_signal_drain. */
                    zap_np_lock(&g_sig_sync_mu);
                    g_sig_sync_seq++;
                    pthread_cond_broadcast(&g_sig_sync_cv);
                    zap_np_unlock(&g_sig_sync_mu);
                } else {
                    zap_sig_dispatch(zap_sig_from_native(buf[i]));
                }
            }
        }
    }
stopped:
    zap_mutator_unregister();
    return NULL;
}
#endif /* ZAP_PLATFORM_POSIX (self-pipe signal transport) */

/* ---- fault (crash) handler ------------------------------------------------ */
#if defined(ZAP_PLATFORM_POSIX)
static void zap_fault_handler(int signo, siginfo_t *info, void *uctx) {
    (void)uctx;
    char msg[256];
    void *addr = info ? info->si_addr : NULL;
    if (addr && info->si_code > 0 && (signo == SIGSEGV || signo == SIGBUS)) {
        zap_stack_guard_fault((uintptr_t)addr);
    }
    M *m = cur_m;
    G *g = m ? m->current : NULL;
    int n = snprintf(msg, sizeof msg,
                     "\n=== zap fatal: %s (signal %d) ===\n"
                     "faulting address: %p\n"
                     "offending coroutine: ",
                     sig_name(signo), signo, addr);
    if (n > 0) {
        ssize_t w = write(STDERR_FILENO, msg, (size_t)n);
        (void)w;
    }
    if (g) {
        int m2 = snprintf(msg, sizeof msg, "coroutine %lld [%s]\n",
                          (long long)g->all_idx, gstate_name(g->state));
        if (m2 > 0) {
            ssize_t w = write(STDERR_FILENO, msg, (size_t)m2);
            (void)w;
        }
    } else {
        const char *mt = "main/native thread\n";
        ssize_t w = write(STDERR_FILENO, mt, strlen(mt));
        (void)w;
    }
#ifdef ZAP_HAVE_BACKTRACE
    {
        const char *hdr = "backtrace:\n";
        ssize_t w = write(STDERR_FILENO, hdr, strlen(hdr));
        (void)w;
        void *frames[64];
        int nf = backtrace(frames, 64);
        backtrace_symbols_fd(frames, nf, STDERR_FILENO); /* async-signal-safe */
    }
#endif
    /* Restore the default disposition and re-raise so the process dies with the
     * correct status (and dumps core if enabled). */
    signal(signo, SIG_DFL);
    raise(signo);
}

/* Per-thread signal alternate stack, so a stack-overflow fault on any runtime
 * thread is handled on fresh memory rather than the exhausted stack. */
static __thread char g_sig_altstack[ZAP_ALTSTACK_SIZE];
static void zap_install_fault_stack(void) {
#if defined(ZAP_ASAN)
    /* AddressSanitizer installs and reclaims its own per-thread alternate signal
     * stack. Installing ours over it makes ASan's thread teardown
     * (UnsetAlternateSignalStack) munmap our buffer instead of its own mapping
     * and abort ("unable to unmmap"). Our SA_ONSTACK fault handler is happy to
     * run on ASan's altstack, so leave it in place under ASan. */
    return;
#endif
    stack_t ss;
    ss.ss_sp = g_sig_altstack;
    ss.ss_size = sizeof g_sig_altstack;
    ss.ss_flags = 0;
    sigaltstack(&ss, NULL);
}

static void zap_install_fault_handlers(void) {
    zap_install_fault_thread();
    struct sigaction sa;
    memset(&sa, 0, sizeof sa);
    sa.sa_sigaction = zap_fault_handler;
    sa.sa_flags = SA_SIGINFO | SA_ONSTACK;
    sigemptyset(&sa.sa_mask);
    sigaction(SIGSEGV, &sa, NULL);
    sigaction(SIGFPE, &sa, NULL);
    sigaction(SIGBUS, &sa, NULL);
    sigaction(SIGILL, &sa, NULL);
}
#else  /* ZAP_PLATFORM_WINDOWS: faults via the A3 last-chance filter */
/* Mirror the POSIX fault handler's middle line ("offending coroutine: ...") into
 * `buf`; zap_win_fault_filter (zap_win_a3.c) prints the type/address header and
 * the dbghelp backtrace around it. A hardware fault (SEH exception) is reported
 * by SetUnhandledExceptionFilter, which then lets the OS default run — the
 * analogue of the POSIX handler's "restore SIG_DFL and re-raise". */
static void zap_win_fault_describe_cb(char *buf, size_t n) {
    M *m = cur_m;
    G *g = m ? m->current : NULL;
    if (g) {
        snprintf(buf, n, "coroutine %lld [%s]\n", (long long)g->all_idx,
                 gstate_name(g->state));
    } else {
        snprintf(buf, n, "main/native thread\n");
    }
}
static void zap_install_fault_handlers(void) {
    zap_install_fault_thread();
    zap_win_fault_describe = zap_win_fault_describe_cb;
    zap_win_stack_fault = zap_stack_guard_fault;
    zap_win_install_fault_filter();
}
#endif /* ZAP_PLATFORM_POSIX fault handler */

/* Install our async-safe handler. Only the dedicated thread runs the
 * dispatcher. No subscriber changes a thread's signal mask: a mask could
 * outlive the subscription on that thread or one created while subscribed.
 * The caller holds g_sig_mu. */
static void zap_sig_install(int signo) {
    if (signo <= 0 || signo >= ZAP_NSIG || g_sig_installed[signo]) {
        return;
    }
#if defined(ZAP_PLATFORM_WINDOWS)
    g_sig_installed[signo] = 1;
#else
    struct sigaction sa;
    memset(&sa, 0, sizeof sa);
    sa.sa_handler = zap_sig_handler;
    sa.sa_flags = SA_RESTART;
    sigemptyset(&sa.sa_mask);
    if (sigaction(zap_sig_native(signo), &sa, &g_sig_previous[signo]) == 0) {
        g_sig_installed[signo] = 1;
    }
#endif
}

/* Drop our OS handler once there is no consumer. A built-in default keeps
 * the transport installed and is selected again by the dispatcher. */
static void zap_sig_release_unused(int signo) {
    if (!g_sig_installed[signo] || g_sig_subs[signo] || g_scope_subs[signo] ||
        g_sig_default[signo] || g_sig_handlers[signo]) {
        return;
    }
#if defined(ZAP_PLATFORM_POSIX)
    if (sigaction(zap_sig_native(signo), &g_sig_previous[signo], NULL) != 0) {
        return;
    }
#endif
    g_sig_installed[signo] = 0;
}

/* ---- lazy start / shutdown ------------------------------------------------ */
#if defined(ZAP_PLATFORM_WINDOWS)
/* The console control handler runs on an OS-spawned thread (A3/#197): route a
 * mapped console event straight into the shared dispatch core. Returns 1 iff a
 * user subscription (notify / cancel_on) exists for the signal, so A3 suppresses
 * the OS default (process termination); otherwise the default (terminate) runs. */
static int zap_win_console_deliver_cb(int signo) {
    return zap_sig_dispatch(signo);
}

static void zap_sig_start_once(void) {
    /* No self-pipe/netpoller/reader-thread on Windows: install the last-chance
     * fault filter and the console control handler, wiring the latter to the
     * dispatch core. Signal delivery is synchronous on the handler's own thread. */
    zap_install_fault_handlers();
    zap_win_console_deliver = zap_win_console_deliver_cb;
    if (zap_win_console_install() != 0) {
        fprintf(stderr, "zap: SetConsoleCtrlHandler failed\n");
        return;
    }
    g_sig_active = 1;
}
#else
static void zap_sig_start_once(void) {
    if (pipe(g_sig_pipe) != 0) {
        fprintf(stderr, "zap: signal self-pipe creation failed\n");
        return;
    }
    /* Non-blocking + close-on-exec on both ends (the handler's write must never
     * block; the read end is drained edge-triggered). */
    for (int i = 0; i < 2; i++) {
        int fl = fcntl(g_sig_pipe[i], F_GETFL, 0);
        fcntl(g_sig_pipe[i], F_SETFL, fl | O_NONBLOCK);
        int fd = fcntl(g_sig_pipe[i], F_GETFD, 0);
        fcntl(g_sig_pipe[i], F_SETFD, fd | FD_CLOEXEC);
    }
    zap_install_fault_handlers();
    int rc = zap_gc_pthread_create(&g_sig_thread, NULL, zap_sig_thread_main, NULL);
    if (rc != 0) {
        fprintf(stderr, "zap: signal thread start failed (%d)\n", rc);
        return;
    }
    g_sig_active = 1;
}
#endif /* ZAP_PLATFORM_WINDOWS signal start */

static int zap_signal_ensure(void) {
    pthread_once(&g_sig_once, zap_sig_start_once);
    return g_sig_active ? 0 : -1;
}

/* Wake and join the dedicated signal reader at program exit. */
static void zap_signal_shutdown(void) {
    if (!g_sig_active) {
        return;
    }
#if defined(ZAP_PLATFORM_WINDOWS)
    /* No reader thread or self-pipe to tear down on Windows: just remove the
     * console control handler. Dispatch is synchronous on the handler's thread. */
    __atomic_store_n(&g_sig_shutdown, 1, __ATOMIC_RELAXED);
    zap_win_console_uninstall();
    zap_win_console_deliver = NULL;
    g_sig_active = 0;
    return;
#else
    __atomic_store_n(&g_sig_shutdown, 1, __ATOMIC_RELAXED);
    /* If the nonblocking pipe is full, it is already readable. */
    unsigned char wake = ZAP_SIG_SHUTDOWN_BYTE;
    ssize_t written;
    do {
        written = write(g_sig_pipe[1], &wake, sizeof wake);
    } while (written < 0 && errno == EINTR);
    zap_gc_pthread_join(g_sig_thread, NULL);
    zap_np_lock(&g_sig_mu);
    for (int s = 1; s < ZAP_NSIG; ++s) {
        if (g_sig_installed[s]) {
            sigaction(zap_sig_native(s), &g_sig_previous[s], NULL);
        }
    }
    zap_np_unlock(&g_sig_mu);
    if (g_sig_pipe[0] >= 0) {
        close(g_sig_pipe[0]);
    }
    if (g_sig_pipe[1] >= 0) {
        close(g_sig_pipe[1]);
    }
    g_sig_active = 0;
#endif /* ZAP_PLATFORM_WINDOWS signal shutdown */
}

/* ---- public ABI: program-prologue init (default handlers) ----------------- */
/* Emitted at the top of `main` by the lowerer. Starts the subsystem and installs
 * the built-in default handlers, unless the runtime is built -DZAP_NO_DEFAULT_SIGNALS
 * (opt-out, D-0058). A user `notify`/`@on_signal` for one of these signals later
 * wins (fan-out suppresses the default — see zap_sig_dispatch). */
void zap_io_process_init(void); /* os_fs.inc.c: SIGPIPE ignore + exit flush (#1801) */

void zap_signal_init(void) {
    /* #1801 / #1800: the I/O policy (SIGPIPE ignored so a broken pipe raises
     * BrokenPipeError; stdout/stderr/io.writer flushed at exit) is not a
     * diagnostic default, so -DZAP_NO_DEFAULT_SIGNALS does not turn it off. */
    zap_io_process_init();
#ifndef ZAP_NO_DEFAULT_SIGNALS
    if (zap_signal_ensure() != 0) {
        return;
    }
    zap_np_lock(&g_sig_mu);
    g_sig_default[ZAP_SIG_QUIT] = 1;
    zap_sig_install(ZAP_SIG_QUIT);
    g_sig_default[ZAP_SIG_USR1] = 1;
    zap_sig_install(ZAP_SIG_USR1);
    /* SIGUSR2 -> toggle the CPU profiler (ticket #78, D-0058). Like the SIGQUIT/
     * SIGUSR1 defaults, a user `notify`/`@on_signal` for SIGUSR2 overrides it. */
    g_sig_default[ZAP_SIG_USR2] = 1;
    zap_sig_install(ZAP_SIG_USR2);
    zap_np_unlock(&g_sig_mu);
    /* Parse ZAP_PROFILE / ZAP_PROFILE_HZ / ZAP_PROFILE_OUT now (main top); the
     * auto-start itself is deferred to zap_sched_init, once the worker Ms that a
     * CPU profile samples actually exist. */
    zap_profile_env_init();
#endif
}

/* ---- public ABI: signal.notify(signo) -> channel[Signal] ------------------ */
static int zap_sig_subscription_valid(int64_t signo) {
    return signo > 0 && signo < ZAP_NSIG && zap_sig_catchable((int)signo);
}

static void zap_sig_bad_subscription(void) {
    const char *msg = "signal is reserved, uncatchable, or unavailable";
    zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(msg, (int64_t)strlen(msg)));
}

void *zap_signal_notify(int64_t signo) {
    if (!zap_sig_subscription_valid(signo) || zap_signal_ensure() != 0) {
        zap_sig_bad_subscription();
        return NULL;
    }
    void *ch = zap_chan_new(1); /* cap-1 buffered + coalescing (D-0058) */
    int64_t channel_root = zap_ffi_root(ch);
    SigSub *s = (SigSub *)zap_obj(&zap_desc_sigsub);
    s->chan = ch;
    zap_np_lock(&g_sig_mu);
    s->next = g_sig_subs[signo];
    g_sig_subs[signo] = s;
    zap_sig_install((int)signo); /* notify takes over disposition */
    zap_np_unlock(&g_sig_mu);
    zap_ffi_unroot(channel_root);
    return ch;
}

/* ---- public ABI: @on_signal(signo) handler registration ------------------- */
typedef void (*zap_sig_cb)(int64_t);
typedef struct {
    void *ch;
    zap_sig_cb fn;
} SigCbArg;

/* This native receiver keeps its argument across parks, so the collector must
 * trace the channel and leave the argument's address fixed. */
static const int32_t zap_off_sigcb[] = {offsetof(SigCbArg, ch)};
static const ZapTypeDesc zap_desc_sigcb = {
    sizeof(SigCbArg), ZAP_TD_PRECISE, 1, zap_off_sigcb, 0, "SigCbArg"
};

/* A detached coroutine that invokes the decorated handler on each delivery. It
 * parks on the notify channel (real G, green stack), so the handler runs in full
 * Zap context — never on the signal thread. */
static void *zap_sig_cb_loop(void *arg) {
    SigCbArg *a = (SigCbArg *)arg;
    for (;;) {
        int64_t signo = zap_chan_recv_i64(a->ch);
        a->fn(signo);
    }
    return NULL;
}

void zap_signal_on(int64_t signo, void *fn) {
    void *ch = zap_signal_notify(signo);
    SigCbArg *a = (SigCbArg *)zap_obj(&zap_desc_sigcb);
    a->ch = ch;
    a->fn = (zap_sig_cb)fn;
    /* The spawned G takes ownership of this root after its own allocations. */
    int64_t arg_root = zap_ffi_root(a);
    zap_spawn_detached(zap_sig_cb_loop, a);
    zap_ffi_unroot(arg_root);
}

int64_t zap_signal_stop(void *ch) {
    zap_np_lock(&g_sig_mu);
    for (int s = 1; s < ZAP_NSIG; s++) {
        for (SigSub **link = &g_sig_subs[s]; *link; link = &(*link)->next) {
            if ((*link)->chan == ch) {
                *link = (*link)->next;
                zap_sig_release_unused(s);
                zap_np_unlock(&g_sig_mu);
                return 1;
            }
        }
    }
    zap_np_unlock(&g_sig_mu);
    return 0;
}

void *zap_signal_disposition(int64_t ignore) {
    return ignore ? &g_sig_ignore : NULL;
}

int64_t zap_signal_number(int64_t signo) {
    if (signo <= 0 || signo >= ZAP_NSIG || !zap_sig_description((int)signo)) {
        const char *msg = "invalid Signal number";
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(msg, (int64_t)strlen(msg)));
    }
    return signo;
}

void *zap_signal_description(int64_t signo) {
    int s = (int)zap_signal_number(signo);
    const char *description = zap_sig_description(s);
    return zap_str_new(description, (int64_t)strlen(description));
}

void *zap_signal_valid(void) {
    void *signals = zap_set_new();
    int64_t root = zap_ffi_root(signals);
    for (int s = 1; s < ZAP_NSIG; ++s) {
        if (zap_sig_available(s)) zap_set_add_i64(signals, s);
    }
    zap_ffi_unroot(root);
    return signals;
}

void zap_signal_send(int64_t signo) {
    if (signo <= 0 || signo >= ZAP_NSIG || !zap_sig_available((int)signo) ||
        signo == 23 || signo == 27) {
        zap_sig_bad_subscription();
        return;
    }
    int native = zap_sig_native((int)signo);
#if defined(ZAP_PLATFORM_WINDOWS)
    if (zap_sig_dispatch((int)signo)) return;
    if (signo == ZAP_SIG_QUIT) {
        exit(128 + ZAP_SIG_QUIT);
    }
    if (!native) {
        /* Virtual diagnostic events only have meaning under Zap's runtime. */
        return;
    }
    int status = raise(native);
#else
    int status = kill(getpid(), native);
#endif
    if (status != 0) {
        const char *msg = "signal.raise_signal could not send the signal";
        zap_panic_typed(ZAP_EXC_OS_ERROR, zap_str_new(msg, (int64_t)strlen(msg)));
    }
}

static void zap_sig_timer_error(const char *msg) {
    zap_panic_typed(ZAP_EXC_ITIMER_ERROR, zap_str_new(msg, (int64_t)strlen(msg)));
}

int64_t zap_signal_alarm(int64_t seconds) {
    if (seconds < 0 || (uint64_t)seconds > UINT_MAX) {
        zap_sig_timer_error("signal.alarm requires nonnegative seconds in the native unsigned range");
        return 0;
    }
#if defined(ZAP_PLATFORM_POSIX)
    return (int64_t)alarm((unsigned int)seconds);
#else
    zap_sig_timer_error("signal.alarm is unavailable on this target");
    return 0;
#endif
}

#if defined(ZAP_PLATFORM_POSIX)
static int zap_sig_timer_type(int64_t which) {
    switch (which) {
    case 0: return ITIMER_REAL;
    case 1: return ITIMER_VIRTUAL;
    default: return -1; /* ITIMER_PROF belongs to the runtime profiler. */
    }
}

static void *zap_sig_timer_result(const struct itimerval *value) {
    double *result = zap_buf(2 * sizeof(double));
    result[0] = (double)value->it_value.tv_sec + value->it_value.tv_usec / 1e6;
    result[1] = (double)value->it_interval.tv_sec + value->it_interval.tv_usec / 1e6;
    return result;
}
#endif

void *zap_signal_getitimer(int64_t which) {
#if defined(ZAP_PLATFORM_POSIX)
    int timer = zap_sig_timer_type(which);
    struct itimerval current;
    if (timer >= 0 && getitimer(timer, &current) == 0) {
        return zap_sig_timer_result(&current);
    }
    zap_sig_timer_error("signal.getitimer failed or the interval timer is reserved");
#else
    (void)which;
    zap_sig_timer_error("signal.getitimer is unavailable on this target");
#endif
    return NULL;
}

void *zap_signal_setitimer(int64_t which, double delay, double interval) {
#if defined(ZAP_PLATFORM_POSIX)
    int timer = zap_sig_timer_type(which);
    struct itimerval new_value, old_value;
    if (timer >= 0 &&
        zap_sig_make_timeval(delay, &new_value.it_value) &&
        zap_sig_make_timeval(interval, &new_value.it_interval) &&
        setitimer(timer, &new_value, &old_value) == 0) {
        return zap_sig_timer_result(&old_value);
    }
    zap_sig_timer_error("signal.setitimer failed, received an invalid duration, or the interval timer is reserved");
#else
    (void)which;
    (void)delay;
    (void)interval;
    zap_sig_timer_error("signal.setitimer is unavailable on this target");
#endif
    return NULL;
}

double zap_signal_timer_part(const void *timer, int64_t index) {
    return ((const double *)timer)[index];
}

int64_t zap_signal_scope_mask(void *value) {
    const ZapList *signals = value;
    uint64_t mask = 0;
    for (int64_t i = 0; i < signals->len; ++i) {
        int64_t s = signals->data[i];
        if (!zap_sig_subscription_valid(s)) {
            zap_sig_bad_subscription();
            return 0;
        }
        mask |= UINT64_C(1) << (s - 1);
    }
    return (int64_t)mask;
}

void *zap_signal_get(int64_t signo) {
    if (!zap_sig_subscription_valid(signo)) {
        zap_sig_bad_subscription();
        return NULL;
    }
    zap_np_lock(&g_sig_mu);
    void *handler = g_sig_handlers[signo];
    zap_np_unlock(&g_sig_mu);
    return handler;
}

static void *zap_sig_action_loop(void *arg) {
    int64_t signo = *(const int64_t *)arg;
    for (;;) {
        uintptr_t code = (uintptr_t)zap_chan_recv_i64(g_sig_handler_channels[signo]);
        ((zap_sig_cb)code)(signo);
    }
    return NULL;
}

void *zap_signal_set(int64_t signo, void *handler) {
    if (!zap_sig_subscription_valid(signo) ||
        zap_signal_ensure() != 0) {
        zap_sig_bad_subscription();
        return NULL;
    }
    zap_np_lock(&g_sig_mu);
    int needs_channel = handler && handler != &g_sig_ignore && !g_sig_handler_channels[signo];
    zap_np_unlock(&g_sig_mu);
    ZapChan *channel = needs_channel ? zap_chan_new(1) : NULL;
    zap_np_lock(&g_sig_mu);
    int start = channel && !g_sig_handler_channels[signo];
    if (start) {
        g_sig_handler_channels[signo] = channel;
        g_sig_handler_numbers[signo] = signo;
    }
    void *previous = g_sig_handlers[signo];
    g_sig_handlers[signo] = handler;
    if (handler) {
        zap_sig_install((int)signo);
    } else {
        zap_sig_release_unused((int)signo);
    }
    zap_np_unlock(&g_sig_mu);
    if (start) {
        zap_spawn_detached(zap_sig_action_loop, &g_sig_handler_numbers[signo]);
    }
    return previous;
}

/* ---- public ABI: scope(cancel_on=mask, grace=ms) -------------------------- */
/* Grace HARD-EXIT timer (#825: SIGNAL-driven shutdown ONLY). Reserved for
 * `scope(cancel_on=[SIG...], grace=G)` via `zap_sig_dispatch`, where the process
 * is terminating anyway in response to a shutdown signal — forcing exit is the
 * legitimate backstop there. A per-scope `scope(timeout=...)` deadline must NOT
 * reach this path: it severs the non-draining child and keeps the process alive
 * (`zap_scope_sever_timer` below), so one faulty endpoint never takes the server
 * down. A plain (non-GC) detached thread referencing only the malloc'd,
 * refcounted ScopeSigSub (never the GC Scope), so it is immune to the Scope being
 * collected after the block exits. If the scope has not left its block
 * (completed) when the grace period elapses, force process exit. */
static void *zap_grace_timer(void *arg) {
    ScopeSigSub *ss = (ScopeSigSub *)arg;
    int64_t ms = ss->grace_ms;
    struct timespec ts;
    ts.tv_sec = ms / 1000;
    ts.tv_nsec = (ms % 1000) * 1000000L;
    nanosleep(&ts, NULL);
    zap_np_lock(&g_sig_mu);
    int done = ss->completed;
    if (--ss->refcnt == 0) {
        free(ss);
    }
    zap_np_unlock(&g_sig_mu);
    if (!done) {
        fprintf(stderr,
                "zap: graceful-shutdown grace period (%lldms) elapsed; forcing exit\n",
                (long long)ms);
        fflush(stderr);
        _exit(1);
    }
    return NULL;
}

/* Caller holds g_sig_mu. Start one grace timer for this subscription. */
static void zap_grace_arm(ScopeSigSub *ss) {
    ss->refcnt++;
    pthread_t t;
    if (zap_gc_pthread_create(&t, NULL, zap_grace_timer, ss) != 0) {
        ss->refcnt--; /* could not arm: drop the extra ref */
        return;
    }
    zap_gc_pthread_detach(t);
}

/* #825: SEVER every coroutine still live in `sc`'s tree that did not drain within
 * the deadline's (grace) window. Severing detaches the coroutine to Go `spawn
 * detached` accounting — it is CLAIMED away from its owning scope (so that scope's
 * join can complete and raise `ScopeTimeout`), marked a leaked orphan
 * (`g->severed`), and left to finish on its own. It is NEVER force-unwound or
 * freed (unsafe mid-FFI / mid-lock — the reason Java deprecated Thread.stop) and
 * NEVER `_exit`s the process. `g->scope` is claimed with an atomic CAS (owner ->
 * NULL): the coroutine's own death path claims the same way, so whichever runs
 * first owns the single owned-count decrement and the other is skipped. Each
 * severed orphan is surfaced to stderr as a leak diagnostic (observability). */
static void scope_sever_live(Scope *sc, int64_t deadline_ms) {
    struct sev_row {
        Scope *owner;
        const char *name;
        const char *park;
    };
    struct sev_row *rows = NULL;
    size_t nrows = 0, cap = 0;
    zap_np_lock(&g_all_mu);
    for (int64_t i = 0; i < g_all_len; i++) {
        G *g = g_all[i];
        if (!g || g->state == G_DEAD) {
            continue;
        }
        Scope *owner = __atomic_load_n(&g->scope, __ATOMIC_ACQUIRE);
        if (!owner || !scope_contains(sc, owner)) {
            continue;
        }
        /* Mark the orphan before clearing its scope, so a severed coroutine that
         * later reaches `zap_g_uncaught` (with scope already NULL) is recognized
         * and its exception dropped rather than aborting the process. */
        g->severed = 1;
        Scope *expected = owner;
        if (!__atomic_compare_exchange_n(&g->scope, &expected, (Scope *)NULL,
                                         /*weak=*/0, __ATOMIC_ACQ_REL,
                                         __ATOMIC_ACQUIRE)) {
            /* The coroutine finished first and its death path already claimed the
             * scope (and decremented the owned count); leave it to that path. */
            continue;
        }
        if (nrows == cap) {
            cap = cap ? cap * 2 : 8;
            rows = (struct sev_row *)realloc(rows, cap * sizeof(*rows));
            if (!rows) {
                abort();
            }
        }
        rows[nrows].owner = owner;
        rows[nrows].name = g->name ? g->name : "<anonymous>";
        rows[nrows].park = (g->state == G_PARKED && g->park_reason)
                               ? g->park_reason
                               : gstate_name(g->state);
        nrows++;
    }
    zap_np_unlock(&g_all_mu);
    /* Release each severed child's owned-count reference and surface the leak.
     * Done outside g_all_mu so waking a parked joiner cannot invert a lock
     * order; the deadline-thread lock order (g_sig_mu -> ... -> sc->mu) holds. */
    for (size_t i = 0; i < nrows; i++) {
        fprintf(stderr,
                "zap: scope timed out after %lld ms; severed non-draining "
                "coroutine '%s' [%s] (leaked; process continues)\n",
                (long long)deadline_ms, rows[i].name, rows[i].park);
        scope_gdone(rows[i].owner);
    }
    if (nrows > 0) {
        fflush(stderr);
    }
    free(rows);
}

/* #825: the per-scope `scope(timeout=T[, grace=G])` drain-then-sever backstop —
 * the TIMEOUT counterpart of the signal `zap_grace_timer`, but it NEVER `_exit`s.
 * After the grace window (G ms; G == 0 for a bare `scope(timeout=T)` => the
 * maintainer-ruled implicit grace=0, i.e. sever immediately), if the scope has not
 * left its block, sever whatever is still running so the join completes and
 * `ScopeTimeout` reaches the caller. Like the grace timer it is a plain detached
 * thread holding only the refcounted ScopeSigSub; it touches the GC Scope only
 * while `completed` is still 0 (checked under g_sig_mu), during which the scope's
 * own frame keeps it rooted. Holding g_sig_mu across the sever keeps the block
 * from disarming (and the Scope from being collected) mid-walk. */
static void *zap_scope_sever_timer(void *arg) {
    ScopeSigSub *ss = (ScopeSigSub *)arg;
    /* Register as a GC mutator: `scope_sever_live` reads and rewrites fields of
     * live GC objects (the Scope and each owned G), so under Immix evacuation the
     * collector must not move them out from under this thread. Same discipline as
     * `zap_scope_deadline_main`. The sever itself performs no GC allocation. */
    zap_mutator_register();
    int64_t ms = ss->grace_ms;
    if (ms > 0) {
        struct timespec ts;
        ts.tv_sec = ms / 1000;
        ts.tv_nsec = (ms % 1000) * 1000000L;
        struct timespec rem;
        zap_enter_blocking(); /* GC-safe while sleeping out the grace window */
        while (nanosleep(&ts, &rem) != 0 && errno == EINTR) {
            ts = rem;
        }
        zap_leave_blocking();
    }
    zap_np_lock(&g_sig_mu);
    if (!ss->completed) {
        scope_sever_live(ss->scope, ss->timeout_ms);
    }
    if (--ss->refcnt == 0) {
        free(ss);
    }
    zap_np_unlock(&g_sig_mu);
    zap_mutator_unregister();
    return NULL;
}

/* Caller holds g_sig_mu. Arm the timeout sever backstop for this deadline. */
static void zap_scope_sever_arm(ScopeSigSub *ss) {
    ss->refcnt++;
    pthread_t t;
    if (zap_gc_pthread_create(&t, NULL, zap_scope_sever_timer, ss) != 0) {
        ss->refcnt--; /* could not arm: drop the extra ref */
        return;
    }
    zap_gc_pthread_detach(t);
}

/* Build the `ScopeTimeout` the timed-out scope raises to its caller (I#475). The
 * message carries the deadline and the COMPLETE set of coroutines still
 * outstanding at the deadline, captured by `scope_fire_timeout` before any were
 * cancelled — so a caught timeout never implies the unreported ones succeeded.
 * The rendered buffer is malloc'd (not GC-managed); copy it into a GC string and
 * release it here, since the exception is built exactly once per timed-out scope. */
static void *scope_timeout_exc(Scope *sc) {
    /* Detach the rendered buffer under the lock, then build the GC string outside
     * it — no GC allocation is performed while holding `sc->mu`. */
    zap_np_lock(&sc->mu);
    char *buf = sc->timeout_msg;
    int64_t buflen = sc->timeout_msg_len;
    int64_t deadline = sc->deadline_ms;
    sc->timeout_msg = NULL;
    sc->timeout_msg_len = 0;
    zap_np_unlock(&sc->mu);
    void *msg;
    if (buf) {
        msg = zap_str_new(buf, buflen);
        free(buf);
    } else {
        char tmp[64];
        int n = snprintf(tmp, sizeof(tmp), "scope timed out after %lld ms",
                         (long long)deadline);
        msg = zap_str_new(tmp, n < 0 ? 0 : n);
    }
    return zap_exception_new(ZAP_EXC_SCOPE_TIMEOUT, msg);
}

/* A deadline (or an immediate `timeout=0`) fired on `sc`. Snapshot every
 * coroutine still outstanding in `sc`'s tree — the complete set by construction,
 * since the snapshot runs BEFORE cancellation drains them — render the report,
 * record it on the scope, then cancel the tree through the shared channel-aware
 * path. The scope's exit reads the report back to build `ScopeTimeout`. Only the
 * name + last park reason are reported; both are static C-strings already carried
 * on the G, so no allocation happens under `g_all_mu`. */
static void scope_fire_timeout(Scope *sc, int64_t deadline_ms) {
    struct pend_row { const char *name; const char *park; } *rows = NULL;
    size_t nrows = 0, cap = 0;
    zap_np_lock(&g_all_mu);
    for (int64_t i = 0; i < g_all_len; i++) {
        G *g = g_all[i];
        if (!g || g->state == G_DEAD || !scope_contains(sc, g->scope)) {
            continue;
        }
        if (nrows == cap) {
            cap = cap ? cap * 2 : 8;
            rows = (struct pend_row *)realloc(rows, cap * sizeof(*rows));
            if (!rows) abort();
        }
        rows[nrows].name = g->name ? g->name : "<anonymous>";
        rows[nrows].park = (g->state == G_PARKED && g->park_reason)
                               ? g->park_reason
                               : gstate_name(g->state);
        nrows++;
    }
    zap_np_unlock(&g_all_mu);

    size_t len = 0, mcap = 256;
    char *msg = (char *)malloc(mcap);
    if (!msg) abort();
#define SCOPE_TIMEOUT_APPEND(...)                                              \
    do {                                                                       \
        for (;;) {                                                             \
            int need = snprintf(msg + len, mcap - len, __VA_ARGS__);           \
            if (need < 0) abort();                                             \
            if ((size_t)need < mcap - len) {                                   \
                len += (size_t)need;                                           \
                break;                                                         \
            }                                                                  \
            mcap = (len + (size_t)need + 1) * 2;                               \
            msg = (char *)realloc(msg, mcap);                                  \
            if (!msg) abort();                                                 \
        }                                                                      \
    } while (0)
    SCOPE_TIMEOUT_APPEND("scope timed out after %lld ms with %zu coroutine(s) still running",
                         (long long)deadline_ms, nrows);
    if (nrows == 0) {
        SCOPE_TIMEOUT_APPEND(".");
    } else {
        SCOPE_TIMEOUT_APPEND(":");
        for (size_t i = 0; i < nrows; i++) {
            SCOPE_TIMEOUT_APPEND("\n  - %s [parked on %s]", rows[i].name, rows[i].park);
        }
    }
#undef SCOPE_TIMEOUT_APPEND
    free(rows);

    zap_np_lock(&sc->mu);
    sc->timed_out = 1;
    sc->deadline_ms = deadline_ms;
    if (sc->timeout_msg) {
        free(sc->timeout_msg); /* defensive: a scope never fires twice (disarm) */
    }
    sc->timeout_msg = msg;
    sc->timeout_msg_len = (int64_t)len;
    zap_np_unlock(&sc->mu);
    scope_request_cancel(sc);
}

static void *zap_scope_deadline_main(void *arg) {
    ScopeSigSub *ss = (ScopeSigSub *)arg;
    zap_mutator_register();
    struct timespec remaining = { ss->timeout_ms / 1000, (ss->timeout_ms % 1000) * 1000000L };
    zap_enter_blocking();
    while (nanosleep(&remaining, &remaining) != 0 && errno == EINTR) {}
    zap_leave_blocking();
    zap_np_lock(&g_sig_mu);
    if (!ss->completed) {
        scope_fire_timeout(ss->scope, ss->timeout_ms);
        /* #825: a per-scope timeout NEVER hard-exits. Arm the drain-then-sever
         * backstop (grace=0 => sever immediately) instead of the signal-shutdown
         * `_exit` grace timer, so a non-draining child is severed-and-leaked and
         * the scope raises `ScopeTimeout` to its caller with the process alive. */
        zap_scope_sever_arm(ss);
    }
    if (--ss->refcnt == 0) free(ss);
    zap_np_unlock(&g_sig_mu);
    zap_mutator_unregister();
    return NULL;
}

/* `scope(timeout=<ms>[, grace=<ms>])` (I#475, D-0094): arm a relative deadline in
 * integer milliseconds. `timeout=0` cancels immediately; a negative duration is a
 * `ValueError`. At expiry the tree is cancelled (running `finally`/`with`) and the
 * scope then raises `ScopeTimeout` to its caller. Orthogonal to `on_error` and
 * `cancel_on`. A child that does not drain within `grace` ms (grace=0 for a bare
 * `scope(timeout=T)`: the implicit-grace=0 ruling, #825) is SEVERED-and-leaked,
 * never force-exited and never hung — `grace` only widens the cooperative drain
 * window before the sever. Hard process exit (`_exit`) is reserved for
 * signal-driven shutdown (`scope(cancel_on=...)`). */
void zap_scope_timeout(void *scope_, int64_t duration_ms, int64_t grace_ms) {
    if (duration_ms < 0) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_str_new("scope timeout must be a nonnegative number of milliseconds", 58));
    }
    ScopeSigSub *ss = (ScopeSigSub *)calloc(1, sizeof(*ss));
    if (!ss) abort();
    ss->scope = (Scope *)scope_; ss->timeout_ms = duration_ms;
    ss->grace_ms = grace_ms; ss->refcnt = 2;
    zap_np_lock(&g_sig_mu);
    ss->next = g_scope_deadlines; g_scope_deadlines = ss;
    if (ss->timeout_ms == 0) {
        scope_fire_timeout(ss->scope, 0);
        zap_scope_sever_arm(ss); /* #825: sever-and-leak, never `_exit` */
        ss->refcnt--; /* no deadline thread for immediate cancellation */
        zap_np_unlock(&g_sig_mu);
        return;
    }
    pthread_t timer;
    if (zap_gc_pthread_create(&timer, NULL, zap_scope_deadline_main, ss) != 0) {
        g_scope_deadlines = ss->next; free(ss);
        zap_np_unlock(&g_sig_mu);
        zap_panic_typed(ZAP_EXC_RUNTIME_ERROR, zap_str_new("cannot create scope deadline timer", 34));
        return;
    }
    zap_gc_pthread_detach(timer);
    zap_np_unlock(&g_sig_mu);
}

/* `scope(cancel_on=[..], grace=ms)` (ticket #77): arm `scope` to cancel when any
 * signal in `mask` (bit N-1 = signal N) fires; `grace_ms > 0` adds a hard-exit
 * deadline measured from the first such signal. Called right after
 * zap_scope_enter; paired with zap_scope_disarm at the scope's dedent. */
void zap_scope_cancel_on(void *scope_, int64_t mask, int64_t grace_ms) {
    if (zap_signal_ensure() != 0 || mask == 0) {
        return;
    }
    Scope *sc = (Scope *)scope_;
    zap_np_lock(&g_sig_mu);
    for (int s = 1; s < ZAP_NSIG; s++) {
        if (!((uint64_t)mask & (UINT64_C(1) << (s - 1)))) {
            continue;
        }
        ScopeSigSub *n = (ScopeSigSub *)malloc(sizeof(ScopeSigSub));
        if (!n) {
            continue;
        }
        n->scope = sc;
        n->grace_ms = grace_ms;
        n->completed = 0;
        n->refcnt = 1;
        n->next = g_scope_subs[s];
        g_scope_subs[s] = n;
        zap_sig_install(s);
    }
    zap_np_unlock(&g_sig_mu);
}

/* Remove every cancel_on subscription for `scope` (its block has exited). Marks
 * each node completed so a pending grace timer stands down, and frees nodes with
 * no outstanding timer. */
void zap_scope_disarm(void *scope_) {
    Scope *sc = (Scope *)scope_;
    zap_np_lock(&g_sig_mu);
    ScopeSigSub **deadline = &g_scope_deadlines;
    while (*deadline) {
        ScopeSigSub *n = *deadline;
        if (n->scope == sc) {
            *deadline = n->next; n->completed = 1;
            if (--n->refcnt == 0) free(n);
        } else { deadline = &n->next; }
    }
    for (int s = 1; s < ZAP_NSIG; s++) {
        ScopeSigSub **pp = &g_scope_subs[s];
        while (*pp) {
            ScopeSigSub *n = *pp;
            if (n->scope == sc) {
                *pp = n->next;
                n->completed = 1;
                if (--n->refcnt == 0) {
                    free(n);
                }
            } else {
                pp = &n->next;
            }
        }
        zap_sig_release_unused(s);
    }
    zap_np_unlock(&g_sig_mu);
}

/* ---- Immix root marker: keep notify channels + sub nodes reachable -------- */
#ifdef ZAP_GC_IMMIX
static void zap_sig_mark_roots(void) {
    zap_np_lock(&g_sig_mu);
    for (ScopeSigSub *n = g_scope_deadlines; n; n = n->next) zap_gc_mark(n->scope);
    for (int s = 0; s < ZAP_NSIG; s++) {
        /* Marking each head traces the whole {next, chan} chain via the precise
         * SigSub descriptor (the marker is a transitive BFS worklist). */
        zap_gc_mark(g_sig_subs[s]);
        zap_gc_mark(g_sig_handler_channels[s]);
    }
    zap_np_unlock(&g_sig_mu);
}
#endif

/* ---- test-only: raise a signal to this process (ticket #77) --------------- *
 * Backs the internal `__raise_signal(n)` builtin used by the signal goldens.
 * PROCESS-directed (kill(getpid)) rather than thread-directed (raise), so that
 * with the handled signals masked on the caller the kernel delivers to the
 * dedicated signal thread — exactly the production path. Test scaffolding, like
 * `__signal_selftest`; it is not a public language surface. */
void zap_signal_raise(int64_t signo) {
    int s = (int)signo;
    int native = zap_sig_native(s);
#if defined(ZAP_PLATFORM_WINDOWS)
    if (s == 4 || s == 8 || s == 11) {
        raise(native);
        return;
    }
    if (g_sig_active) zap_sig_dispatch(s);
#else
    if (!native) return;
    zap_np_lock(&g_sig_mu);
    int captured = g_sig_installed[s];
    zap_np_unlock(&g_sig_mu);
    sig_atomic_t before = __atomic_load_n(&g_sig_delivered, __ATOMIC_RELAXED);
    kill(getpid(), native);
    if (!captured) return;
    /* The internal hook waits for the handler's write before a drain barrier. */
    for (int i = 0;
         i < 2000000 &&
         __atomic_load_n(&g_sig_delivered, __ATOMIC_RELAXED) == before;
         i++) {
        sched_yield();
    }
#endif
}

/* Block until the signal thread has dispatched every edge raised so far
 * (ticket #77 test sync; backs `__signal_drain`). Pushes a sentinel behind the
 * pending edges and waits for the signal thread to reach it. */
void zap_signal_drain(void) {
    if (!g_sig_active) {
        return;
    }
#if defined(ZAP_PLATFORM_WINDOWS)
    /* Windows dispatch is synchronous (the console handler calls zap_sig_dispatch
     * inline, and zap_signal_raise dispatches directly), so every edge raised so
     * far has already been delivered — nothing to drain. */
    return;
#else
    /* Precise GC (#48): this caller (typically a mutator — e.g. the main thread)
     * blocks on the condvar below, so mark it GC-safe. Otherwise a SIGUSR1
     * default handler's forced GC (stop-the-world, run on the signal thread)
     * would deadlock waiting for this thread to reach a safepoint it can never
     * reach while parked here. Its roots were flushed on entry (same contract as
     * copark's native-waiter path / scope_join). */
    zap_enter_blocking();
    const unsigned char b = ZAP_SIG_SYNC_BYTE;
    int64_t want;
    for (;;) {
        zap_np_lock(&g_sig_sync_mu);
        ssize_t written = write(g_sig_pipe[1], &b, 1);
        if (written == 1) {
            want = ++g_sig_sync_sent;
            break;
        }
        int error = errno;
        zap_np_unlock(&g_sig_sync_mu);
        if (error == EAGAIN || error == EWOULDBLOCK) {
            struct pollfd watch = {.fd = g_sig_pipe[1], .events = POLLOUT};
            poll(&watch, 1, -1);
        } else if (error != EINTR) {
            zap_leave_blocking();
            return;
        }
    }
    while (g_sig_sync_seq < want) {
        pthread_cond_wait(&g_sig_sync_cv, &g_sig_sync_mu);
    }
    zap_np_unlock(&g_sig_sync_mu);
    zap_leave_blocking();
#endif /* ZAP_PLATFORM_WINDOWS */
}

/* ---- C-level integration self-test (ticket #77) --------------------------- *
 * This exercises signal delivery and dispatch end-to-end from C. It subscribes to
 * SIGUSR2, raises it twice in quick succession (the second must COALESCE on the
 * cap-1 channel), receives exactly one delivery of the right value, confirms the
 * second was dropped, and returns the number of sub-checks that passed
 * (ZAP_SIG_SELFTEST_CHECKS on full success). */
#define ZAP_SIG_SELFTEST_CHECKS 2
int64_t zap_signal_selftest(void) {
    int64_t passed = 0;
    void *ch = zap_signal_notify(ZAP_SIG_USR2);
    if (!g_sig_active) {
        fprintf(stderr, "signal selftest: subsystem inactive\n");
        return 0;
    }
    /* Deliver two edges; coalescing means the cap-1 channel holds one. */
#if defined(ZAP_PLATFORM_WINDOWS)
    /* Windows dispatch is synchronous (zap_signal_raise -> zap_sig_dispatch), so
     * after the first raise the cap-1 channel already holds the edge and the
     * second coalesces; no spin/settle needed. SIGUSR2 is not console-reachable,
     * which is exactly why the direct-dispatch path is exercised here. */
    zap_signal_raise(ZAP_SIG_USR2);
    zap_signal_raise(ZAP_SIG_USR2); /* second edge: buffer full -> coalesced (dropped) */
#else
    /* POSIX: must be PROCESS-directed (kill(getpid)), not thread-directed (raise):
     * the handled signal is masked on this thread and unblocked only on the signal
     * thread. */
    kill(getpid(), SIGUSR2);
    /* Spin briefly so the signal thread delivers the first edge before the
     * second arrives (keeps the test deterministic without a second channel). */
    for (int i = 0; i < 100; i++) {
        struct timespec ts = {0, 1000000L}; /* 1 ms */
        nanosleep(&ts, NULL);
        zap_np_lock(&((ZapChan *)ch)->mu);
        int64_t cnt = ((ZapChan *)ch)->count;
        zap_np_unlock(&((ZapChan *)ch)->mu);
        if (cnt > 0) {
            break;
        }
    }
    kill(getpid(), SIGUSR2); /* second edge: buffer full -> coalesced (dropped) */
    struct timespec ts = {0, 20000000L}; /* 20 ms settle */
    nanosleep(&ts, NULL);
#endif
    int64_t got = zap_chan_recv_i64(ch); /* one delivery */
    if (got == ZAP_SIG_USR2) {
        passed++;
    } else {
        fprintf(stderr, "signal selftest: delivered %lld, want %d\n",
                (long long)got, ZAP_SIG_USR2);
    }
    /* The coalesced edge must have left the channel empty (no second value). */
    zap_np_lock(&((ZapChan *)ch)->mu);
    int64_t remaining = ((ZapChan *)ch)->count;
    zap_np_unlock(&((ZapChan *)ch)->mu);
    if (remaining == 0) {
        passed++;
    } else {
        fprintf(stderr, "signal selftest: %lld edges not coalesced\n",
                (long long)remaining);
    }
    return passed;
}

#include "runtime/pipe_write.inc.c"
#include "runtime/os_glob_path.inc.c"
#include "runtime/os_fs.inc.c"
#include "runtime/crypto.inc.c"
/* uuid (#975, D-0232/D-0233): after crypto.inc.c — reuses its CSPRNG/MD5/SHA-1. */
#include "runtime/uuid.inc.c"
#include "runtime/bytes.inc.c"
#include "runtime/base64.inc.c"
/* bytearray (#1385): the mutable growable byte buffer. After bytes.inc.c — it
 * reuses the `ZapStr` layout, the slice helpers, and the `zap_desc_bytearray`
 * descriptor defined below. */
#include "runtime/bytearray.inc.c"
#include "runtime/hex.inc.c"

/* `with pin(ba) as p:` for a `bytearray` (FFI-4 #544). Defined here, after the
 * `ZapByteArray` struct is in scope. Unlike `bytes`/`str` (an inline
 * `{len;data[]}`), a `ZapByteArray` is `{int64 len; int64 cap; char *data}` whose
 * `data` is a SEPARATE atomic leaf buffer, so the DATA buffer is what must be
 * pinned (the moving collector must not relocate it while C holds its address) and
 * `p.ptr`/`p.len` are `data`/`len` directly (no `{len;data}` header offset).
 * `zap_ffi_pin_bytearray` reads `data` and pins it in ONE call — no safepoint in
 * between, so the captured pointer cannot go stale — and returns it as both `p.ptr`
 * and the unpin handle; an empty bytearray (NULL data) pins nothing and yields a
 * NULL pointer with length 0. Growing the bytearray inside the region (which
 * reallocates `data`) is unsupported: the pin captures the buffer at region entry.
 * `zap_ffi_pin` is defined earlier in this file, so it is in scope here. */
void *zap_ffi_pin_bytearray(void *ba) {
    if (!ba) {
        return NULL;
    }
    void *data = ((ZapByteArray *)ba)->data;
    return zap_ffi_pin(data); /* NULL data -> no-op, returns NULL */
}
int64_t zap_ffi_bytearray_len(void *ba) {
    return ba ? ((ZapByteArray *)ba)->len : 0;
}

/* Bundled IANA timezone tables (#1045, D-0225) — must precede time_datetime,
 * which binary-searches ZAP_TZ_ZONES. */
#include "runtime/tzdata_generated.inc.c"
#include "runtime/time_datetime.inc.c"
/* ===========================================================================
 * Type descriptors for the runtime's own heap types (ticket #48). Both GC
 * builds read `.size`; the precise Immix collector also reads `.kind` and the
 * pointer-offset arrays. Codegen emits the descriptors for *user* structs and
 * closures; these cover the built-in runtime objects. See design/0008-precise-gc.
 * ========================================================================== */

static const int32_t zap_off_gobj[] = {
    (int32_t)offsetof(G, arg),
    (int32_t)offsetof(G, scope),
    (int32_t)offsetof(G, cancel_scope), /* #1398: innermost lexical cancel scope */
    (int32_t)offsetof(G, coctx), /* #1237: coroutine-local context chain head */
};
static const int32_t zap_off_sigsub[] = {
    (int32_t)offsetof(SigSub, next),
    (int32_t)offsetof(SigSub, chan),
};
/* Coroutine-local context (#1237). Each is a flat object of inline pointer
 * fields -> a precise offset table (no custom trace kind). A node's untraced
 * `value_word` (and a var's `default_word`) is deliberately absent here: a
 * scalar binding's word must NOT be scanned as a pointer (D-0078 §4.4). */
static const int32_t zap_off_ctxvar[] = {
    (int32_t)offsetof(ZapCtxVar, name),
    (int32_t)offsetof(ZapCtxVar, default_ref),
};
static const int32_t zap_off_ctxnode[] = {
    (int32_t)offsetof(ZapCtxNode, var),
    (int32_t)offsetof(ZapCtxNode, value_ref),
    (int32_t)offsetof(ZapCtxNode, next),
};
static const int32_t zap_off_ctxtoken[] = {
    (int32_t)offsetof(ZapCtxToken, prev_head),
    (int32_t)offsetof(ZapCtxToken, var),
};

/* `name` (6th field) is populated for the human-facing container types so a
 * future `type(x).name` reads naturally; `type_id` (5th) stays 0 on these
 * runtime-internal descriptors — v1 identity is pointer-identity and `type_id`
 * is reserved for a future cross-TU need (Any ADR #1724, locked #7). The finite
 * `Any`-boxable scalar/none/pair leaves, which DO carry a real name-hash, live in
 * `runtime/any.inc.c`. */
const ZapTypeDesc zap_desc_atomic = {0, ZAP_TD_ATOMIC, 0, NULL, 0, "atomic"};
const ZapTypeDesc zap_desc_ptrs = {0, ZAP_TD_ATOMIC, 0, NULL, 0, "ptrs"};
const ZapTypeDesc zap_desc_gstack = {0, ZAP_TD_ATOMIC, 0, NULL, 0, "gstack"};
const ZapTypeDesc zap_desc_list = {(int64_t)sizeof(ZapList), ZAP_TD_LIST, 0, NULL, 0, "list"};
const ZapTypeDesc zap_desc_dict = {(int64_t)sizeof(ZapDict), ZAP_TD_DICT, 0, NULL, 0, "dict"};
const ZapTypeDesc zap_desc_set = {(int64_t)sizeof(ZapSet), ZAP_TD_SET, 0, NULL, 0, "set"};
const ZapTypeDesc zap_desc_heap = {(int64_t)sizeof(ZapHeap), ZAP_TD_HEAP, 0, NULL, 0, "heap"};
const ZapTypeDesc zap_desc_chan = {(int64_t)sizeof(ZapChan), ZAP_TD_CHAN, 0, NULL, 0, "chan"};
const ZapTypeDesc zap_desc_array = {(int64_t)sizeof(ZapArray), ZAP_TD_ARRAY, 0, NULL, 0, "array"};
const ZapTypeDesc zap_desc_matchobj =
    {(int64_t)sizeof(ZapMatch), ZAP_TD_MATCH, 0, NULL, 0, "Match"};
const ZapTypeDesc zap_desc_scope = {(int64_t)sizeof(Scope), ZAP_TD_SCOPE, 0, NULL, 0, "Scope"};
const ZapTypeDesc zap_desc_atomicarray =
    {(int64_t)sizeof(ZapAtomicArray), ZAP_TD_ATOMICARRAY, 0, NULL, 0, "AtomicArray"};
/* bytearray (#1385): a fixed-size header {len, cap, data}; the `data` buffer is
 * a separate atomic leaf, forwarded by the ZAP_TD_BYTEARRAY trace case. */
const ZapTypeDesc zap_desc_bytearray =
    {(int64_t)sizeof(ZapByteArray), ZAP_TD_BYTEARRAY, 0, NULL, 0, "bytearray"};
/* ZapPy wraps a borrowed CPython reference, not a GC pointer, so it is a leaf. */
const ZapTypeDesc zap_desc_pyobj = {(int64_t)sizeof(ZapPy), ZAP_TD_ATOMIC, 0, NULL, 0, "pyobj"};
/* One-object string (#837, D-0145): header + inline byte payload. ATOMIC — the
 * inline bytes carry no pointers, so the collector never scans them and copies
 * the whole object by its stored object size on evacuation. `.size` is the
 * header only (the real size is per-object, via zap_gc_alloc_var). */
const ZapTypeDesc zap_desc_strobj = {(int64_t)sizeof(ZapStr), ZAP_TD_ATOMIC, 0,
                                     NULL, 0, "str"};
const ZapTypeDesc zap_desc_gobj =
    {(int64_t)sizeof(G), ZAP_TD_PRECISE, 4, zap_off_gobj, 0, "G"};
const ZapTypeDesc zap_desc_sigsub = {(int64_t)sizeof(SigSub), ZAP_TD_PRECISE, 2,
                                     zap_off_sigsub, 0, "SigSub"};
const ZapTypeDesc zap_desc_ctxvar = {(int64_t)sizeof(ZapCtxVar), ZAP_TD_PRECISE, 2,
                                     zap_off_ctxvar, 0, "ContextVar"};
const ZapTypeDesc zap_desc_ctxnode = {(int64_t)sizeof(ZapCtxNode), ZAP_TD_PRECISE, 3,
                                      zap_off_ctxnode, 0, "ctxnode"};
const ZapTypeDesc zap_desc_ctxtoken = {(int64_t)sizeof(ZapCtxToken), ZAP_TD_PRECISE, 2,
                                       zap_off_ctxtoken, 0, "ctxtoken"};

/* The `Any` descriptor substrate (epic #1724, #1726): the inline-scalar leaves,
 * the none-descriptor, the boxed-pair cell descriptor, and `zap_td_is_inline`.
 * Included here (not under ZAP_GC_IMMIX) so the descriptors exist in both GC
 * builds and after the container descriptors above; `runtime/gc.inc.c` (included
 * below) consults `zap_td_is_inline` for the precise-collector `Any` trace. */
#include "runtime/any.inc.c"

/* `Any` checked-downcast failure (epic #1724, issue #1727). The checked cast
 * `anyval as T` compares the boxed value's descriptor against the expected
 * type's; on a mismatch, codegen invokes this with the two `ZapTypeDesc*`
 * (actual first, expected second) and it raises a catchable `TypeError`
 * (`ZAP_EXC_TYPE_ERROR`, flat `⊂ Exception`, #1566 family) whose message names
 * both types. It never returns (it unwinds), so it is called via `invoke` and a
 * `try`/`except` catches it. Defined here, not in `any.inc.c`, because it needs
 * the exception machinery (`zap_panic_typed` / `zap_str_new`) that the
 * standalone descriptor unit test deliberately does not link. */
__attribute__((noreturn)) void zap_any_cast_fail(const ZapTypeDesc *actual,
                                                 const ZapTypeDesc *expected) {
    const char *an = (actual && actual->name) ? actual->name : "?";
    const char *en = (expected && expected->name) ? expected->name : "?";
    char buf[256];
    int n = snprintf(buf, sizeof(buf),
                     "cannot cast Any value of type '%s' to '%s'", an, en);
    if (n < 0) {
        n = 0;
    }
    if ((size_t)n >= sizeof(buf)) {
        n = (int)sizeof(buf) - 1;
    }
    zap_panic_typed(ZAP_EXC_TYPE_ERROR, zap_str_new(buf, (int64_t)n));
    /* zap_panic_typed never returns; satisfy the `noreturn` contract. */
    abort();
}

/* Runtime-name attribute miss (epic #1724, issue #1731). A `getattr`/`setattr`
 * over an `@reflect` type whose runtime `name` matches no field invokes this
 * with the receiver's static type name (a compile-time string constant, first)
 * and the offending attribute name (the runtime `str`, second). It raises a
 * catchable `AttributeError` (`ZAP_EXC_ATTRIBUTE_ERROR`, flat `⊂ Exception`)
 * whose message names both, CPython-style. It never returns (it unwinds), so it
 * is called via `invoke` and a `try`/`except` catches it. Defined here, not in
 * `any.inc.c`, for the same reason as `zap_any_cast_fail`: it needs the
 * exception machinery the standalone descriptor unit test does not link. Both
 * arguments are `ZapStr*`; a NULL (defensive) renders as the empty string. */
__attribute__((noreturn)) void zap_attribute_error(const void *type_name,
                                                   const void *attr_name) {
    const ZapStr *tn = (const ZapStr *)type_name;
    const ZapStr *an = (const ZapStr *)attr_name;
    int tlen = (tn && tn->len > 0) ? (int)tn->len : 0;
    const char *tdat = (tn && tn->len > 0) ? tn->data : "";
    int alen = (an && an->len > 0) ? (int)an->len : 0;
    const char *adat = (an && an->len > 0) ? an->data : "";
    char buf[256];
    int n = snprintf(buf, sizeof(buf),
                     "'%.*s' object has no attribute '%.*s'",
                     tlen, tdat, alen, adat);
    if (n < 0) {
        n = 0;
    }
    if ((size_t)n >= sizeof(buf)) {
        n = (int)sizeof(buf) - 1;
    }
    zap_panic_typed(ZAP_EXC_ATTRIBUTE_ERROR, zap_str_new(buf, (int64_t)n));
    /* zap_panic_typed never returns; satisfy the `noreturn` contract. */
    abort();
}

/* `type(x).name` (#1730): the human type name recorded on a value's descriptor
 * (`ZapTypeDesc.name`, #1726), returned as a freshly allocated `str`. The `Type`
 * handle wraps the `const ZapTypeDesc* desc`; this reads `desc->name` and copies
 * it into an owned Zap string. A NULL descriptor (defensive — a malformed handle)
 * yields the empty string rather than dereferencing null. */
void *zap_type_name(const ZapTypeDesc *d) {
    const char *name = (d && d->name) ? d->name : "";
    return zap_str_new(name, (int64_t)strlen(name));
}

#ifdef ZAP_GC_IMMIX
/* Custom root: the reflection registry is a static table (not a heap object)
 * holding ZapStr* names, so it must be enumerated explicitly at each GC. */
static void zap_reflect_mark_roots(void) {
    ZapReflectTable *t = &zap_reflect_table;
    if (t->items) {
        zap_gc_mark(t->items);
        for (int64_t i = 0; i < t->len; i++) {
            zap_gc_mark(t->items[i].type_name);
            zap_gc_mark(t->items[i].deco_name);
        }
    }
    /* Signature-reflection registry (I#458, D-0089): two more static tables of
     * ZapStr* names, enumerated the same way. */
    ZapParamTable *pt = &zap_param_table;
    if (pt->items) {
        zap_gc_mark(pt->items);
        for (int64_t i = 0; i < pt->len; i++) {
            zap_gc_mark(pt->items[i].owner);
            zap_gc_mark(pt->items[i].name);
            zap_gc_mark(pt->items[i].type_disp);
            zap_gc_mark(pt->items[i].annos);
        }
    }
    ZapSigTable *st = &zap_sig_table;
    if (st->items) {
        zap_gc_mark(st->items);
        for (int64_t i = 0; i < st->len; i++) {
            zap_gc_mark(st->items[i].owner);
            zap_gc_mark(st->items[i].sig);
        }
    }
}

static void threading_mark_roots(void);

/* Register the precise collector's static roots once at startup. */
__attribute__((constructor)) static void zap_gc_register_statics(void) {
    zap_gc_add_root((void **)&g_cancelled);
    zap_gc_add_root((void **)&zap_current_exc);
    zap_gc_add_root((void **)&zap_main_coctx); /* #1237: main-thread context chain */
    zap_gc_add_root_fn(zap_reflect_mark_roots);
    zap_gc_add_root_fn(threading_mark_roots);
    zap_gc_add_root_fn(zap_scope_wait_mark_roots);
    zap_gc_add_root_fn(zap_netpoll_mark_roots);
    zap_gc_add_root_fn(zap_sig_mark_roots); /* ticket #77: notify subscribers    */
    zap_gc_add_root_fn(zap_ffi_mark_all);   /* FFI-3 #543: pin/root C-held payloads */
}

/* The precise Immix collector implementation. Included last so it sees every
 * runtime type and the scheduler globals above. */
#include "runtime/gc.inc.c"
#endif

/* Runtime data-race detector hooks (`--race`, #677, epic #665, D-0114). Slice 1
 * no-op stubs, compiled unconditionally for both collectors (the detector is
 * collector-independent). Only a `--race` build calls them; the symbols must
 * link in that case. See zaprace.inc.c. */
#include "runtime/race.inc.c"

/* Numeric acceleration seam (#912, D-0179): the tier/thread knobs + capability
 * probe the array dispatcher (#904) consults. Included after `zap_maxprocs` /
 * `zap_setenv_compat` so it reads them directly. The provider thread-pool call
 * is gated behind ZAP_HAVE_BLAS, which the codegen defines only for a program
 * that links a provider. */
#include "runtime/accel/blas.inc.c"

#include "runtime/math_random.inc.c"
#include "runtime/random_python.inc.c"
/* statistics (#980, D-0243): descriptive stats over scalar lists. Included
 * after math_random so it reuses the ZapList/ZapStr helpers and libm, and the
 * Shewchuk-sum pattern from `zap_math_fsum`. The exact-arithmetic bignum helpers
 * are a self-contained fragment (stdint/math only) and come first so
 * `statistics.inc.c` sees `ZapStatsInt` and friends. */
#include "runtime/statistics_exact.inc.c"
#include "runtime/statistics.inc.c"
/* NumPy-compatible bit-exact PCG64 `Generator` surface (#930/#931, D-0189).
 * Included here, after the ZapArray helpers (array construction/access) and the
 * xoshiro block (`zap_os_entropy_u64`), so both are in scope. */
#include "runtime/accel/random.inc.c"

/* CPU-feature detection (#943, ISA-acceleration epic #139, D-0192). The shared
 * bit-taxonomy header + the malloc-free, compute-once detector every future
 * multiversioning resolver (#944) and arch intrinsic reads. Included here, after
 * the string helpers (`zap_str_new` / `zap_sys_cstr`) its `sys.cpu_*` wrappers
 * build on are in scope. */
#include "runtime/accel/cpu.inc.c"

/* SIMD byte/substring search (#945, ISA-acceleration epic #139, D-0194): the
 * first multiversioned kernel. Included after `zapcpu.inc.c` so its resolver
 * sees `zap_cpu_has`. Defines `zap_memchr_off` / `zap_memmem_off`, which the
 * string/bytes search paths (`zap_str_find_bytes`, forward-declared above) route
 * through. */
#include "runtime/accel/memchr.inc.c"
/* arch.x86_64 / arch.aarch64 intrinsic shims + hash.crc32c (I#139 Tier 2,
 * #962, D-0199). After zapcpu.inc.c so ZapStr and the cpu header are in scope. */
#include "runtime/accel/arch.inc.c"

/* SIMD sort accelerator dispatch (#933, D-0195). After zapcpu.inc.c (for
 * `zap_cpu_has`); the array sort entry points call its two functions via forward
 * declarations. The per-ISA kernels (zapxsort.cpp / zaphwysort.cpp) are linked
 * and ZAP_HAVE_SIMDSORT defined only for a program that reaches the sort path on
 * a supported arch; otherwise this seam returns 0 and the own floor runs. */
#include "runtime/accel/sortaccel.inc.c"

#include "runtime/json.inc.c"
#include "runtime/xml.inc.c"
/* Unicode NFKC tables + algorithm must precede url.inc.c, whose
 * `zap_url_check` calls `zap_unicode_nfkc_checknetloc` (#1962). */
#include "runtime/unicode_ucd_tables.inc.c"
#include "runtime/unicode_nfkc.inc.c"
#include "runtime/url.inc.c"
#include "runtime/bisect.inc.c"
#include "runtime/collections.inc.c"
/* deque ring buffer (#983, #1765): its own fragment, after the collections
 * fragment that it previously lived in. */
#include "runtime/deque.inc.c"
/* The scheduler's spawn target is a process-lifetime diagnostic name. */
static const char *zap_log_task_name(void) {
    M *worker = cur_m;
    return worker && worker->current ? worker->current->name : NULL;
}
#include "runtime/logging.inc.c"
#include "runtime/logging_dispatch.inc.c"
#include "runtime/logging_argparse.inc.c"
#include "runtime/csv.inc.c"
#include "runtime/yaml.inc.c"
#include "runtime/zlib.inc.c"
#include "runtime/bz2.inc.c"
#include "runtime/lzma.inc.c"
static Waiter *threading_q_pop(Waiter **head, Waiter **tail);
static void threading_coready(Waiter *w);
typedef enum {
    THREAD_WAIT_PENDING, THREAD_WAIT_READY, THREAD_WAIT_EXPIRED,
    THREAD_WAIT_CANCELLED, THREAD_WAIT_FAILED
} ThreadWaitResult;
static ThreadWaitResult threading_park(pthread_mutex_t *mu, Waiter **head, Waiter **tail,
                                       double secs, void *owner, int cancellable);
static int threading_wait_ready(ThreadWaitResult result);
static int copark_timed(pthread_mutex_t *mu, Waiter **head, Waiter **tail, double secs, void *owner);
static int threading_check_timeout(double secs, int lock);
#include "runtime/sync.inc.c"
#include "runtime/net_http.inc.c"
#include "runtime/tls.inc.c"
#include "runtime/crypto_jose.inc.c"
#include "runtime/threading.inc.c"
#include "runtime/profile.inc.c"

#ifdef ZAP_HAVE_DECIMAL_ENGINE
#include "runtime/decimal_engine.inc.c"
#endif
