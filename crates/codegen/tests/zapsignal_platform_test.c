#define _POSIX_C_SOURCE 200809L
#include <assert.h>
#include <string.h>

#include "../src/runtime/signal_platform.inc.c"

int main(void) {
    assert(zap_sig_native(2) == SIGINT);
    assert(zap_sig_native(6) == SIGABRT);
    assert(zap_sig_native(15) == SIGTERM);
    assert(zap_sig_available(2));
    assert(zap_sig_catchable(2));
    assert(zap_sig_catchable(15));
    assert(!zap_sig_catchable(4) && !zap_sig_catchable(11));
    assert(!zap_sig_catchable(9) && !zap_sig_catchable(19));
    assert(!zap_sig_catchable(23) && !zap_sig_catchable(27));
    assert(!zap_sig_available(-1) && !zap_sig_available(ZAP_NSIG));
    assert(!zap_sig_description(-1) && !zap_sig_description(ZAP_NSIG));
    assert(strcmp(zap_sig_description(2), "Interrupt") == 0);
#ifndef _WIN32
    assert(zap_sig_native(10) == SIGUSR1);
    assert(zap_sig_native(12) == SIGUSR2);
    assert(zap_sig_native(14) == SIGALRM);
    assert(zap_sig_native(31) == SIGSYS);
    for (int sig = 1; sig < ZAP_NSIG; ++sig) {
        if (zap_sig_available(sig)) {
            assert(zap_sig_from_native(zap_sig_native(sig)) == sig);
        }
    }
    assert(zap_sig_from_native(0) == 0);
    struct timeval result;
    assert(zap_sig_make_timeval(0.0, &result) && result.tv_sec == 0 && result.tv_usec == 0);
    assert(zap_sig_make_timeval(0.000000001, &result) && result.tv_usec == 1);
    assert(zap_sig_make_timeval(1.999999999, &result) && result.tv_sec == 2 && result.tv_usec == 0);
    assert(!zap_sig_make_timeval(-0.5, &result));
    assert(!zap_sig_make_timeval(NAN, &result));
    assert(!zap_sig_make_timeval(INFINITY, &result));
    assert(!zap_sig_make_timeval(0x1p63, &result));
#if defined(SIGRTMIN) && defined(SIGRTMAX)
    assert(zap_sig_native(34) == SIGRTMIN);
    assert(zap_sig_native(64) == SIGRTMAX);
    assert(zap_sig_catchable(64));
#endif
#else
    assert(!zap_sig_available(14));
    assert(zap_sig_available(10) && zap_sig_catchable(10));
#endif
    return 0;
}
