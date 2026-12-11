/* Stable Zap Signal discriminants at the native signal boundary. */
#include <signal.h>
#include <stddef.h>

#define ZAP_NSIG 65
#define ZAP_SIG_INT 2
#define ZAP_SIG_QUIT 3
#define ZAP_SIG_USR1 10
#define ZAP_SIG_USR2 12
#define ZAP_SIG_TERM 15

static int zap_sig_native(int sig) {
    switch (sig) {
#if defined(_WIN32)
    case 2: return SIGINT;
    case 4: return SIGILL;
    case 6: return SIGABRT;
    case 8: return SIGFPE;
    case 11: return SIGSEGV;
    case 15: return SIGTERM;
#ifdef SIGBREAK
    case 32: return SIGBREAK;
#endif
#else
#ifdef SIGHUP
    case 1: return SIGHUP;
#endif
#ifdef SIGINT
    case 2: return SIGINT;
#endif
#ifdef SIGQUIT
    case 3: return SIGQUIT;
#endif
#ifdef SIGILL
    case 4: return SIGILL;
#endif
#ifdef SIGTRAP
    case 5: return SIGTRAP;
#endif
#ifdef SIGABRT
    case 6: return SIGABRT;
#endif
#ifdef SIGBUS
    case 7: return SIGBUS;
#endif
#ifdef SIGFPE
    case 8: return SIGFPE;
#endif
#ifdef SIGKILL
    case 9: return SIGKILL;
#endif
#ifdef SIGUSR1
    case 10: return SIGUSR1;
#endif
#ifdef SIGSEGV
    case 11: return SIGSEGV;
#endif
#ifdef SIGUSR2
    case 12: return SIGUSR2;
#endif
#ifdef SIGPIPE
    case 13: return SIGPIPE;
#endif
#ifdef SIGALRM
    case 14: return SIGALRM;
#endif
#ifdef SIGTERM
    case 15: return SIGTERM;
#endif
#ifdef SIGSTKFLT
    case 16: return SIGSTKFLT;
#endif
#ifdef SIGCHLD
    case 17: return SIGCHLD;
#endif
#ifdef SIGCONT
    case 18: return SIGCONT;
#endif
#ifdef SIGSTOP
    case 19: return SIGSTOP;
#endif
#ifdef SIGTSTP
    case 20: return SIGTSTP;
#endif
#ifdef SIGTTIN
    case 21: return SIGTTIN;
#endif
#ifdef SIGTTOU
    case 22: return SIGTTOU;
#endif
#ifdef SIGURG
    case 23: return SIGURG;
#endif
#ifdef SIGXCPU
    case 24: return SIGXCPU;
#endif
#ifdef SIGXFSZ
    case 25: return SIGXFSZ;
#endif
#ifdef SIGVTALRM
    case 26: return SIGVTALRM;
#endif
#ifdef SIGPROF
    case 27: return SIGPROF;
#endif
#ifdef SIGWINCH
    case 28: return SIGWINCH;
#endif
#ifdef SIGIO
    case 29: return SIGIO;
#endif
#ifdef SIGPWR
    case 30: return SIGPWR;
#endif
#ifdef SIGSYS
    case 31: return SIGSYS;
#endif
#if defined(SIGRTMIN) && defined(SIGRTMAX)
    default: {
        if (sig < 34 || sig >= ZAP_NSIG) return 0;
        const int low = SIGRTMIN;
        const int high = SIGRTMAX;
        if (sig == ZAP_NSIG - 1) return high;
        const int native = low + (sig - 34);
        return native < high ? native : 0;
    }
#endif
#endif
    }
    return 0;
}

static int zap_sig_available(int sig) {
#if defined(_WIN32)
    /* Console Break historically delivers SIGQUIT. SIGUSR1/SIGUSR2 are Zap
     * diagnostic events and can be sent to this process programmatically. */
    if (sig == ZAP_SIG_QUIT || sig == ZAP_SIG_USR1 || sig == ZAP_SIG_USR2) return 1;
#endif
    return zap_sig_native(sig) != 0;
}

static int zap_sig_catchable(int sig) {
    switch (sig) {
    case 4: case 7: case 8: case 9: case 11: case 19: case 23: case 27:
        return 0;
    default:
        return zap_sig_available(sig);
    }
}

#if !defined(_WIN32)
static int zap_sig_from_native(int native) {
    if (native <= 0) return 0;
    for (int sig = 1; sig < ZAP_NSIG; ++sig) {
        if (zap_sig_native(sig) == native) return sig;
    }
    return 0;
}
#endif

static const char *zap_sig_description(int sig) {
    switch (sig) {
    case 1: return "Hangup";
    case 2: return "Interrupt";
    case 3: return "Quit";
    case 4: return "Illegal instruction";
    case 5: return "Trace/breakpoint trap";
    case 6: return "Aborted";
    case 7: return "Bus error";
    case 8: return "Floating point exception";
    case 9: return "Killed";
    case 10: return "User defined signal 1";
    case 11: return "Segmentation fault";
    case 12: return "User defined signal 2";
    case 13: return "Broken pipe";
    case 14: return "Alarm clock";
    case 15: return "Terminated";
    case 16: return "Stack fault";
    case 17: return "Child exited";
    case 18: return "Continued";
    case 19: return "Stopped (signal)";
    case 20: return "Stopped";
    case 21: return "Stopped (tty input)";
    case 22: return "Stopped (tty output)";
    case 23: return "Urgent I/O condition";
    case 24: return "CPU time limit exceeded";
    case 25: return "File size limit exceeded";
    case 26: return "Virtual timer expired";
    case 27: return "Profiling timer expired";
    case 28: return "Window changed";
    case 29: return "I/O possible";
    case 30: return "Power failure";
    case 31: return "Bad system call";
    case 32: return "Break";
    default: return sig >= 34 && sig < ZAP_NSIG ? "Real-time signal" : NULL;
    }
}

#if !defined(_WIN32)
#include <math.h>
#include <sys/time.h>

static int zap_sig_make_timeval(double value, struct timeval *result) {
    if (!isfinite(value) || value < 0.0) return 0;
    const double sec_limit = sizeof(result->tv_sec) >= 8 ? 0x1p63 : 0x1p31;
    double seconds;
    double micros = ceil(modf(value, &seconds) * 1e6);
    if (micros >= 1e6) {
        seconds++;
        micros = 0;
    }
    if (seconds >= sec_limit) return 0;
    result->tv_sec = (time_t)seconds;
    result->tv_usec = (suseconds_t)micros;
    return 1;
}
#endif
