/* zap runtime fragment: net_http.inc.c -- one translation unit: #include'd by zaprt.c at a
 * fixed position (order is semantic). NOT a standalone TU; it relies on declarations
 * made earlier in zaprt.c (and may leave a preprocessor #if open for a later
 * fragment). Registered in crates/codegen/src/runtime_manifest.rs; see
 * crates/codegen/FOLDER_ARCHITECTURE.md for the add-a-fragment checklist.
 */
/* ===========================================================================
 * net / http (ticket #104, D-0056). Plaintext TCP sockets + HTTP/1.1 client and
 * server, built on the netpoller (#80) and the M:N scheduler (#47): every
 * socket operation is non-blocking and PARKS the coroutine on a would-block
 * (freeing its worker M) via `zap_netpoll_wait`, rather than blocking an OS
 * thread or busy-polling. TLS/`https` is handled by the `tls` section below
 * (ticket #147); UDP is out of scope (plaintext TCP only). Keep-alive, chunked
 * transfer-encoding and graceful shutdown are follow-ups (noted in the PR /
 * design/0005).
 *
 * GC discipline (precise Immix): a socket op parks, and the collector traces a
 * parked G by its shadow chain only — NOT the green-stack C locals of this
 * runtime. So no GC pointer is held across a park: input payloads are copied
 * into `malloc` scratch up front, all I/O uses that scratch, and the GC result
 * objects (ZapStr, the handles below) are built only at the end with no park
 * after. This mirrors the "malloc scratch -> copy into a GC buffer" rule the
 * process (#97) and zlib (#106) runtime sections already follow.
 * ========================================================================== */
#include <errno.h>
#include <stddef.h> /* offsetof */
#if defined(ZAP_PLATFORM_POSIX)
#include <fcntl.h>
#include <netdb.h>
#include <netinet/in.h>
#include <arpa/inet.h>
#include <poll.h>
#include <sys/socket.h>
#include <sys/types.h>
#include <sys/un.h>      /* AF_UNIX / sockaddr_un (I#993) */
#include <netinet/tcp.h> /* TCP_NODELAY (I#994) */
#include <net/if.h>      /* IF_NAMESIZE / if_nametoindex (multicast interface, #1993) */
#else
/* Windows TCP sockets run on Winsock2 (<winsock2.h>/<ws2tcpip.h>, included at the
 * top under the platform seam). getaddrinfo/sockaddr_in/ntohs and the SOCKET type
 * come from there; the fd model is the netpoller's int64_t-carries-SOCKET
 * convention (A2 #196), so sockets created here are IOCP/AFD-pollable. */
#include <mstcpip.h> /* SIO_KEEPALIVE_VALS / struct tcp_keepalive (I#1157) */
#endif

#ifndef MSG_NOSIGNAL
#define MSG_NOSIGNAL 0 /* fallback: SIGPIPE possible on peer close, but compiles */
#endif

/* #1989: net.shutdown uses the POSIX SHUT_* direction selectors. Winsock spells
 * them SD_RECEIVE / SD_SEND / SD_BOTH; MinGW-w64 usually also provides the SHUT_*
 * aliases, so guard each (a no-op where they already exist, on POSIX and on the
 * MinGW headers that define them). */
#ifndef SHUT_RD
#define SHUT_RD SD_RECEIVE
#endif
#ifndef SHUT_WR
#define SHUT_WR SD_SEND
#endif
#ifndef SHUT_RDWR
#define SHUT_RDWR SD_BOTH
#endif

/* IF_NAMESIZE is a POSIX <net/if.h> constant; Windows has no fixed-size
 * equivalent for the net scope-id buffer, so provide a generous fallback. */
#ifndef IF_NAMESIZE
#define IF_NAMESIZE 64
#endif

/* ---- socket compatibility seam (I#198) ------------------------------------ *
 * On POSIX a socket is an int fd and errors come from errno; on Windows it is a
 * SOCKET (pointer-width — so the handle type is zap_fd_t, carried into the
 * netpoller as the int64_t that A2's IOCP/AFD backend expects) and errors come
 * from WSAGetLastError with the WSAE* constants. These predicates keep the shared
 * accept/connect/recv/send loops below single-shape: on POSIX they reduce to the
 * exact errno checks the Linux build always used. `socket()`/`accept()` return
 * standard Winsock sockets, which SIO_BASE_HANDLE unwraps, so they are pollable
 * by the A2 netpoller with no change to the fd model. */
#if defined(ZAP_PLATFORM_WINDOWS)
typedef SOCKET zap_fd_t;
#define ZAP_INVALID_FD INVALID_SOCKET /* SOCKET is unsigned: socket() errors give
                                       * INVALID_SOCKET, never a negative value */
#define ZAP_FD_VALID(fd) ((fd) != INVALID_SOCKET)
#define ZAP_SOCK_ERR() WSAGetLastError()
#define ZAP_SOCK_EINTR(e) ((e) == WSAEINTR)
#define ZAP_SOCK_WOULDBLOCK(e) ((e) == WSAEWOULDBLOCK)
#define ZAP_SOCK_INPROGRESS(e) ((e) == WSAEWOULDBLOCK || (e) == WSAEINPROGRESS)
#define ZAP_SOCK_ALREADY(e) ((e) == WSAEALREADY || (e) == WSAEWOULDBLOCK)
#define ZAP_SOCK_ISCONN(e) ((e) == WSAEISCONN)
static void zap_sock_close_fd(zap_fd_t fd) { closesocket(fd); }
static int zap_sock_make_nonblocking(zap_fd_t fd) {
    u_long m = 1;
    return ioctlsocket(fd, FIONBIO, &m);
}
/* Winsock needs WSAStartup before any socket call; refcounted + idempotent. */
static void zap_net_startup_once(void) {
    WSADATA wsa;
    WSAStartup(MAKEWORD(2, 2), &wsa);
}
static pthread_once_t g_net_startup_once = PTHREAD_ONCE_INIT;
static void zap_net_startup(void) { pthread_once(&g_net_startup_once, zap_net_startup_once); }
#else
typedef int zap_fd_t;
#define ZAP_INVALID_FD (-1)
#define ZAP_FD_VALID(fd) ((fd) >= 0)
#define ZAP_SOCK_ERR() errno
#define ZAP_SOCK_EINTR(e) ((e) == EINTR)
#define ZAP_SOCK_WOULDBLOCK(e) ((e) == EAGAIN || (e) == EWOULDBLOCK)
#define ZAP_SOCK_INPROGRESS(e) ((e) == EINPROGRESS)
#define ZAP_SOCK_ALREADY(e) ((e) == EALREADY)
#define ZAP_SOCK_ISCONN(e) ((e) == EISCONN)
static void zap_sock_close_fd(zap_fd_t fd) { close(fd); }
static int zap_sock_make_nonblocking(zap_fd_t fd) {
    int fl = fcntl(fd, F_GETFL, 0);
    if (fl < 0) {
        return -1;
    }
    return fcntl(fd, F_SETFL, fl | O_NONBLOCK);
}
static void zap_net_startup(void) {}
#endif

/* First occurrence of `needle` (nlen bytes) in `hay` (hlen bytes), or NULL.
 * A dependency-free stand-in for memmem (no _GNU_SOURCE requirement). */
static const char *zap_memfind(const char *hay, size_t hlen, const char *needle, size_t nlen) {
    if (nlen == 0 || hlen < nlen) {
        return NULL;
    }
    for (size_t i = 0; i + nlen <= hlen; i++) {
        if (hay[i] == needle[0] && memcmp(hay + i, needle, nlen) == 0) {
            return hay + i;
        }
    }
    return NULL;
}

/* Raise a catchable Zap exception from a C message (NUL-terminated). */
static void zap_net_panic(const char *msg) {
    zap_panic(zap_str_new(msg, (int64_t)strlen(msg)));
}

/* Raise a catchable OSError from a C message (NUL-terminated). Socket / resolver
 * I/O failures are `OSError` (socket.error is OSError in Python), so `except
 * OSError` catches them — matching #1992 for connect/DNS/send/recv and extending
 * it to the listen / accept / bind / datagram / Unix-domain failure paths (#1980).
 * `zap_net_panic` (base Exception) is kept only for out-of-memory and the
 * platform-unsupported option gates, which are not socket I/O failures. */
static void zap_net_os_panic(const char *msg) {
    zap_panic_typed(ZAP_EXC_OS_ERROR, zap_str_new(msg, (int64_t)strlen(msg)));
}

/* #2394: map a raw socket error (errno on POSIX, WSAGetLastError on Windows) to
 * the matching `ConnectionError` leaf id, or 0 when it is not a connection fault
 * (the caller then raises a plain `OSError`). CPython's socket error model routes
 * ECONNREFUSED/RESET/ABORTED and EPIPE/ESHUTDOWN to the dedicated subclasses. */
static int64_t zap_net_connection_exc_id(int err) {
#if defined(ZAP_PLATFORM_WINDOWS)
    switch (err) {
    case WSAECONNREFUSED: return ZAP_EXC_CONNECTION_REFUSED_ERROR;
    case WSAECONNRESET: return ZAP_EXC_CONNECTION_RESET_ERROR;
    case WSAECONNABORTED: return ZAP_EXC_CONNECTION_ABORTED_ERROR;
    case WSAESHUTDOWN: return ZAP_EXC_BROKEN_PIPE_ERROR; /* Winsock has no EPIPE */
    default: return 0;
    }
#else
    switch (err) {
    case ECONNREFUSED: return ZAP_EXC_CONNECTION_REFUSED_ERROR;
    case ECONNRESET: return ZAP_EXC_CONNECTION_RESET_ERROR;
    case ECONNABORTED: return ZAP_EXC_CONNECTION_ABORTED_ERROR;
#ifdef EPIPE
    case EPIPE: return ZAP_EXC_BROKEN_PIPE_ERROR;
#endif
#ifdef ESHUTDOWN
    case ESHUTDOWN: return ZAP_EXC_BROKEN_PIPE_ERROR;
#endif
    default: return 0;
    }
#endif
}

/* #2394: raise a socket I/O failure as the errno-specific exception — a
 * `ConnectionError` leaf when `err` names a connection fault, else a plain
 * `OSError` — carrying the OS `errno` and `strerror` on the exception (CPython
 * parity: `e.errno` is set, `except OSError` / `except Exception` still catch it).
 * `op` is the message prefix. `err == 0` means the errno was not captured: raise a
 * plain `OSError` with just `op` and no errno (the pre-#2394 behavior), so every
 * existing call site is unchanged until it threads a real errno. */
static void zap_net_fail_errno(const char *op, int err) {
    int64_t type_id = (err != 0) ? zap_net_connection_exc_id(err) : 0;
    if (type_id == 0) {
        type_id = ZAP_EXC_OS_ERROR;
    }
    void *description = NULL;
    void *message = zap_str_new(op, (int64_t)strlen(op));
#if !defined(ZAP_PLATFORM_WINDOWS)
    if (err != 0) {
        const char *detail = strerror(err);
        description = zap_str_new(detail, (int64_t)strlen(detail));
        message = zap_str_concat(zap_str_concat(message, zap_str_new(": ", 2)), description);
    }
#endif
    ZapException *exc = (ZapException *)zap_exception_new(type_id, message);
    exc->os_errno = err;
    exc->os_strerror = description;
    zap_raise(exc);
}

/* #2394: raise a name/address resolution failure as `gaierror` (⊂ OSError,
 * CPython's socket.gaierror), carrying the `EAI_*` code in `errno` and
 * `gai_strerror` in both the message and `strerror`. */
static void zap_net_fail_gai(const char *op, int gai_err) {
    const char *detail = gai_strerror(gai_err);
    void *description = zap_str_new(detail, (int64_t)strlen(detail));
    void *message = zap_str_concat(
        zap_str_concat(zap_str_new(op, (int64_t)strlen(op)), zap_str_new(": ", 2)), description);
    ZapException *exc = (ZapException *)zap_exception_new(ZAP_EXC_GAI_ERROR, message);
    exc->os_errno = gai_err;
    exc->os_strerror = description;
    zap_raise(exc);
}

/* #1981: reject an embedded NUL byte in a host / IP / name argument. The value
 * is used as a C string (via `zap_net_dupz` / getaddrinfo), so everything after
 * the first NUL is silently dropped — which defeats suffix-based allow-lists
 * (`host.endswith(".allowed")` passing while the connect target is something
 * else). Python raises `ValueError("embedded null byte")`; we mirror it. */
static void zap_net_reject_embedded_nul(const ZapStr *s) {
    if (s->len > 0 && memchr(s->data, '\0', (size_t)s->len)) {
        zap_panic_typed(
            ZAP_EXC_VALUE_ERROR,
            zap_str_new("net: host or name contains an embedded NUL byte",
                        sizeof("net: host or name contains an embedded NUL byte") - 1));
    }
}

/* #1981: a TCP/UDP port must fit the unsigned 16-bit range. glibc's getaddrinfo
 * service parser (`strtoul` + `htons`) performs NO range check, so an
 * out-of-range port wraps modulo 65536 (65616 -> 80, 65536 -> 0) on Linux and
 * is rejected with a resolver error on macOS — platform-divergent, silent data
 * corruption. Python raises `OverflowError`; Zap raises `ValueError` (the
 * catchable input-validation error the rest of `net` uses). Validate before the
 * port is formatted into the service string. Port 0 is accepted (an ephemeral
 * bind); a connect target of 0 is still meaningless, but the numeric bounded
 * connect path enforces 1..65535 separately. */
static void zap_net_check_port(int64_t port) {
    if (port < 0 || port > 65535) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_str_new("net: port must be in 0..65535",
                                    sizeof("net: port must be in 0..65535") - 1));
    }
}

/* #1981: a negative receive size is invalid input, not "0 bytes". `net.recv`,
 * `recvfrom` and `recvfrom_unix` previously clamped `n < 0` to 0, which the
 * caller then reads as a clean end-of-stream (an empty result), silently hiding
 * the bug. Python's `recv` raises `ValueError("negative buffersize in recv")`. */
static void zap_net_check_recv_size(int64_t n) {
    if (n < 0) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_str_new("net: receive size must be non-negative",
                                    sizeof("net: receive size must be non-negative") - 1));
    }
}

/* #1981: a socket buffer size (SO_RCVBUF / SO_SNDBUF) is a C `int`; an `int64`
 * that is negative or does not fit silently truncates (4294967296 -> 0). Reject
 * it with a ValueError before the setsockopt cast. */
static void zap_net_check_buffer_size(int64_t n) {
    if (n < 0 || n > 2147483647LL) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_str_new("net: buffer size must be in 0..2147483647",
                                    sizeof("net: buffer size must be in 0..2147483647") - 1));
    }
}

/* #1984: the effective per-park timeout composing two ms budgets where 0 means
 * "no timeout" (the nearer deadline wins, but a 0 never shortens the other). Used
 * to combine `set_timeout` (accept/send/recv) with `set_read_timeout` (recv). */
static int64_t zap_net_timeout_min(int64_t a, int64_t b) {
    if (a <= 0) return b;
    if (b <= 0) return a;
    return a < b ? a : b;
}

/* NUL-terminated malloc copy of a ZapStr's bytes (host/port/URL parsing). The
 * caller frees. Returns NULL only on allocation failure. */
static char *zap_net_dupz(const ZapStr *s) {
    char *out = (char *)malloc((size_t)s->len + 1);
    if (!out) {
        return NULL;
    }
    if (s->len > 0) {
        memcpy(out, s->data, (size_t)s->len);
    }
    out[s->len] = '\0';
    return out;
}

/* ---- IP presentation <-> wire conversion (ticket #1261) ------------------- *
 * Pure, I/O-free conversion between IP address TEXT and its network-order
 * OCTETS, exposed as `net.inet_pton(family, text) -> bytes` and
 * `net.inet_ntop(family, packed) -> str`. No sockets, no DNS. The parser and
 * formatter are hand-written (not libc inet_pton/inet_ntop) so rejection
 * semantics and the RFC 5952 canonical output are byte-identical across
 * platforms. `family` is the portable string "ipv4"/"ipv6"; every rejection
 * raises a catchable ValueError. See decisions/stdlib/1261-ip-presentation-wire.md. */

/* Raise a catchable ValueError from a NUL-terminated C message. */
static void zap_ip_value_error(const char *msg) {
    zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(msg, (int64_t)strlen(msg)));
}

/* "ipv4" -> 4, "ipv6" -> 6; anything else raises ValueError (never returns). */
static int zap_ip_family(const ZapStr *fam) {
    if (fam && fam->len == 4 && memcmp(fam->data, "ipv4", 4) == 0) {
        return 4;
    }
    if (fam && fam->len == 4 && memcmp(fam->data, "ipv6", 4) == 0) {
        return 6;
    }
    zap_ip_value_error("net: address family must be \"ipv4\" or \"ipv6\"");
    return 0; /* unreachable: zap_ip_value_error unwinds */
}

/* Hex digit value, or -1. Accepts upper/lowercase (RFC 4291 allows either on
 * input; the formatter always emits lowercase). */
static int zap_ip_hexval(int c) {
    if (c >= '0' && c <= '9') {
        return c - '0';
    }
    if (c >= 'a' && c <= 'f') {
        return c - 'a' + 10;
    }
    if (c >= 'A' && c <= 'F') {
        return c - 'A' + 10;
    }
    return -1;
}

/* Parse exactly four dotted-decimal octets of `s` (len bytes) into out[4].
 * Returns 1 on success, 0 on malformed. Rejects out-of-range octets (>255), a
 * leading zero ("01", "00"), the wrong field count, an empty octet, and any
 * non-digit or trailing junk. */
static int zap_ipv4_parse(const char *s, size_t len, unsigned char out[4]) {
    size_t i = 0;
    for (int field = 0; field < 4; field++) {
        if (field > 0) {
            if (i >= len || s[i] != '.') {
                return 0;
            }
            i++;
        }
        if (i >= len || s[i] < '0' || s[i] > '9') {
            return 0; /* each octet needs at least one digit */
        }
        int start = (int)i;
        int val = 0;
        int ndigits = 0;
        while (i < len && s[i] >= '0' && s[i] <= '9') {
            val = val * 10 + (s[i] - '0');
            ndigits++;
            if (ndigits > 3 || val > 255) {
                return 0;
            }
            i++;
        }
        /* A multi-digit octet must not start with '0' (reject "01"/"00"). */
        if (ndigits > 1 && s[start] == '0') {
            return 0;
        }
        out[field] = (unsigned char)val;
    }
    return i == len; /* reject trailing junk */
}

/* Parse an IPv6 literal `src` (srclen bytes) into out[16] network order. Handles
 * "::" zero compression and a trailing embedded IPv4 ("::ffff:1.2.3.4"). Returns
 * 1 on success, 0 on malformed: more than one "::", a group of >4 hex digits, a
 * "::" that expands to zero groups, an embedded IPv4 anywhere but last, a wrong
 * total length, or any non-hex junk. (ISC/BSD inet_pton6 shape.) */
static int zap_ipv6_parse(const char *src, size_t srclen, unsigned char out[16]) {
    unsigned char tmp[16];
    memset(tmp, 0, sizeof(tmp));
    unsigned char *tp = tmp;
    unsigned char *const endp = tmp + 16;
    unsigned char *colonp = NULL; /* where a "::" was seen, or NULL */
    const char *curtok;           /* start of the current group */
    int seen_xdigits = 0;
    unsigned int val = 0;
    size_t i = 0;

    /* A leading ':' is only legal as part of a leading "::". */
    if (i < srclen && src[i] == ':') {
        i++;
        if (i >= srclen || src[i] != ':') {
            return 0;
        }
    }
    curtok = src + i;
    while (i < srclen) {
        int ch = (unsigned char)src[i++];
        int digit = zap_ip_hexval(ch);
        if (digit >= 0) {
            val = (val << 4) | (unsigned int)digit;
            if (++seen_xdigits > 4) {
                return 0;
            }
            continue;
        }
        if (ch == ':') {
            curtok = src + i;
            if (!seen_xdigits) {
                if (colonp) {
                    return 0; /* a second "::" */
                }
                colonp = tp;
                continue;
            }
            if (i == srclen) {
                return 0; /* a trailing ':' that is not part of "::" */
            }
            if (tp + 2 > endp) {
                return 0;
            }
            *tp++ = (unsigned char)((val >> 8) & 0xff);
            *tp++ = (unsigned char)(val & 0xff);
            seen_xdigits = 0;
            val = 0;
            continue;
        }
        if (ch == '.' && (tp + 4) <= endp) {
            /* Embedded IPv4 tail: re-parse from the group start to the end. */
            size_t v4len = srclen - (size_t)(curtok - src);
            if (!zap_ipv4_parse(curtok, v4len, tp)) {
                return 0;
            }
            tp += 4;
            seen_xdigits = 0;
            i = srclen; /* the IPv4 parse consumed the remainder */
            break;
        }
        return 0; /* any other character is invalid */
    }
    if (seen_xdigits) {
        if (tp + 2 > endp) {
            return 0;
        }
        *tp++ = (unsigned char)((val >> 8) & 0xff);
        *tp++ = (unsigned char)(val & 0xff);
    }
    if (colonp != NULL) {
        /* "::" must stand for at least one group of zeros. */
        if (tp == endp) {
            return 0;
        }
        int n = (int)(tp - colonp);
        for (int j = 1; j <= n; j++) {
            endp[-j] = colonp[n - j];
            colonp[n - j] = 0;
        }
        tp = endp;
    }
    if (tp != endp) {
        return 0; /* wrong number of groups */
    }
    memcpy(out, tmp, 16);
    return 1;
}

/* Format the 16 octets `in` into canonical RFC 5952 text at `out` (needs room
 * for 46 bytes incl. NUL). Returns the string length. Lowercase, no leading
 * zeros, longest zero run (>=2 groups, leftmost on tie) compressed to "::", and
 * the IPv4-mapped prefix (::ffff:) rendered with an embedded dotted IPv4. */
static int zap_ipv6_format(const unsigned char in[16], char *out) {
    unsigned int words[8];
    for (int i = 0; i < 8; i++) {
        words[i] = ((unsigned int)in[2 * i] << 8) | (unsigned int)in[2 * i + 1];
    }
    /* Longest run of consecutive zero words (leftmost on tie). */
    int best_base = -1, best_len = 0, cur_base = -1, cur_len = 0;
    for (int i = 0; i < 8; i++) {
        if (words[i] == 0) {
            if (cur_base < 0) {
                cur_base = i;
                cur_len = 1;
            } else {
                cur_len++;
            }
            if (cur_len > best_len) {
                best_len = cur_len;
                best_base = cur_base;
            }
        } else {
            cur_base = -1;
            cur_len = 0;
        }
    }
    if (best_len < 2) { /* never compress a single zero group */
        best_base = -1;
        best_len = 0;
    }
    /* IPv4-mapped: five zero groups then 0xffff -> embed dotted IPv4. */
    int mapped = (best_base == 0 && best_len == 5 && words[5] == 0xffff);

    char *p = out;
    for (int i = 0; i < 8; i++) {
        if (best_base != -1 && i >= best_base && i < best_base + best_len) {
            if (i == best_base) {
                *p++ = ':';
            }
            continue;
        }
        if (i != 0) {
            *p++ = ':';
        }
        if (mapped && i == 6) {
            p += snprintf(p, 16, "%u.%u.%u.%u", in[12], in[13], in[14], in[15]);
            break;
        }
        p += snprintf(p, 8, "%x", words[i]);
    }
    /* A zero run that reaches the final group leaves a trailing "::". */
    if (best_base != -1 && best_base + best_len == 8) {
        *p++ = ':';
    }
    *p = '\0';
    return (int)(p - out);
}

/* net.inet_pton(family, text) -> bytes. Parse an IPv4/IPv6 literal into its
 * network-order octets (4 or 16 bytes). Raises ValueError on an unknown family,
 * malformed text, or a family/text mismatch. */
void *zap_net_inet_pton(void *family_, void *text_) {
    const ZapStr *fam = (const ZapStr *)family_;
    const ZapStr *text = (const ZapStr *)text_;
    int f = zap_ip_family(fam);
    const char *s = (text && text->len > 0) ? text->data : "";
    size_t len = (text && text->len > 0) ? (size_t)text->len : 0;
    /* An embedded NUL can never belong to a valid literal; reject up front so a
     * strchr-style C view of the bytes can never be surprised. */
    if (len > 0 && memchr(s, '\0', len)) {
        zap_ip_value_error(f == 4 ? "net.inet_pton: invalid IPv4 address"
                                  : "net.inet_pton: invalid IPv6 address");
    }
    unsigned char octets[16];
    if (f == 4) {
        if (!zap_ipv4_parse(s, len, octets)) {
            zap_ip_value_error("net.inet_pton: invalid IPv4 address");
        }
        return zap_str_new((const char *)octets, 4);
    }
    if (!zap_ipv6_parse(s, len, octets)) {
        zap_ip_value_error("net.inet_pton: invalid IPv6 address");
    }
    return zap_str_new((const char *)octets, 16);
}

/* net.inet_ntop(family, packed) -> str. Format 4-/16-byte octets into canonical
 * text. Raises ValueError on an unknown family or a packed width that does not
 * match the family (not 4 for "ipv4", not 16 for "ipv6"). */
void *zap_net_inet_ntop(void *family_, void *packed_) {
    const ZapStr *fam = (const ZapStr *)family_;
    const ZapStr *packed = (const ZapStr *)packed_;
    int f = zap_ip_family(fam);
    int64_t len = packed ? packed->len : 0;
    const unsigned char *b = (const unsigned char *)(packed ? packed->data : NULL);
    char buf[48];
    if (f == 4) {
        if (len != 4) {
            zap_ip_value_error("net.inet_ntop: \"ipv4\" requires exactly 4 packed bytes");
        }
        int n = snprintf(buf, sizeof(buf), "%u.%u.%u.%u", b[0], b[1], b[2], b[3]);
        return zap_str_new(buf, n);
    }
    if (len != 16) {
        zap_ip_value_error("net.inet_ntop: \"ipv6\" requires exactly 16 packed bytes");
    }
    int n = zap_ipv6_format(b, buf);
    return zap_str_new(buf, (int64_t)n);
}

/* ---- connection transport tag (I#556) ------------------------------------- *
 * `http.read_request` / `http.respond` accept EITHER a plaintext (`net`,
 * `ZapSock`) or a TLS (`tls.accept`, `ZapTls`) connection — at the Zap type level
 * both are the one opaque `bytes` handle, so the parser/emitter must tell them
 * apart at runtime. Both handles lead with this `int kind` tag (its only aliased
 * field, read through `ZapConnHdr` — the C common-initial-sequence rule makes
 * reading a shared leading `int` well defined even where later fields differ in
 * size, e.g. `fd` is `int` vs `SOCKET` across platforms). The server transport
 * seam dispatches on it; everything else casts to the concrete handle type. */
enum { ZAP_CONN_PLAIN = 0, ZAP_CONN_TLS = 1 };
typedef struct {
    int kind;
} ZapConnHdr;

/* #1978: the raw-stream entry points (`net.send` / `net.recv` / `net.port` /
 * `net.close_conn`) must REFUSE a TLS connection handle. `ZapTls` shares this
 * leading `kind` tag with `ZapSock`, so a TLS handle reaching one of these would
 * otherwise be cast to `ZapSock` and have its payload written as plaintext on the
 * wire (or be closed without `SSL_shutdown`, leaking the session) — a silent TLS
 * bypass. The typed handles (#1977) already make `net.send(tls_handle)` a compile
 * error for statically-typed code; this is the defence-in-depth guard for the
 * erased paths (`http` accepts both transports through one handle). The TLS path
 * is `tls.send` / `tls.recv` / `tls.close_conn`, which carry the reverse guard. */
static void zap_net_require_plain(const void *c_) {
    if (((const ZapConnHdr *)c_)->kind != ZAP_CONN_PLAIN) {
        zap_panic_typed(
            ZAP_EXC_VALUE_ERROR,
            zap_str_new("net: this call does not accept a TLS connection; use tls.*",
                        sizeof("net: this call does not accept a TLS connection; use tls.*") - 1));
    }
}

/* Store a read deadline on either connection flavor (defined once `ZapTls` is in
 * scope). Lets `net.set_read_timeout`, declared above the TLS section, reach the
 * TLS handle's own `read_timeout_ms` field. */
static void zap_conn_set_read_timeout(void *c_, int64_t ms);
/* The whole-operation read-deadline twins (I#567): store / read the per-handle
 * total-request budget on either transport, dispatching on the same tag. */
static void zap_conn_set_read_deadline(void *c_, int64_t ms);
static int64_t zap_conn_read_deadline_ms(void *c_);
/* Read the OS descriptor from either connection flavor (#1986), dispatching on
 * the transport tag. Defined in the TLS section (where `ZapTls` is in scope),
 * because `ZapSock.fd` (zap_fd_t) and `ZapTls.fd` (int) differ in width on
 * Windows, so the fd cannot be read through the shared `ZapConnHdr` — only the
 * leading `kind` can. Lets `getpeername`/`getsockname`, declared here, work on a
 * plaintext OR a TLS connection (a read-only address query never touches the
 * stream, so it is safe on TLS — unlike recv/send/close). */
static zap_fd_t zap_conn_fd(void *c_);
/* Store / read the unified operation timeout (#1984) on either connection flavor,
 * dispatching on the transport tag — the set_read_timeout twins for set_timeout. */
static void zap_conn_set_timeout(void *c_, int64_t ms);
static int64_t zap_conn_timeout(void *c_);

/* ---- socket handle -------------------------------------------------------- *
 * A listener or connection. `pd` is the netpoller descriptor (plain malloc
 * infra, never GC) or NULL when the netpoller is unavailable (the defensive
 * blocking fallback). The handle is ATOMIC — `fd` is a scalar (int on POSIX,
 * SOCKET on Windows) and `pd` is non-GC, so nothing to trace. */
typedef struct {
    int kind; /* ZAP_CONN_PLAIN; shared leading tag with ZapTls (I#556). */
    zap_fd_t fd;
    void *pd;
    /* Per-read deadline in milliseconds set via `net.set_read_timeout` (I#485);
     * 0 = no timeout (park forever, the default). Consulted by `recv` and by
     * `http.read_request`'s recv loop, which bound each wait-for-readiness. */
    int64_t read_timeout_ms;
    /* Whole-operation read budget in milliseconds set via `net.set_read_deadline`
     * (I#567); 0 = none (the default). Unlike `read_timeout_ms` (recomputed each
     * park), this is turned into ONE absolute deadline at the start of a read
     * (`recv`, or a whole `http.read_request`) so it bounds the entire operation
     * regardless of byte pacing — a slow-dribble peer can no longer keep resetting
     * the per-park clock forever. The two compose: each park waits the nearer of
     * the per-park timeout and this whole-op deadline. */
    int64_t read_deadline_ms;
    /* Address family of a UDP socket (AF_INET / AF_INET6), set by the datagram
     * constructors (I#991) so `udp_bind` / `udp_connect` / `sendto` resolve the
     * target constrained to the socket's family. AF_UNSPEC (0) for the TCP
     * stream sockets, which never consult it. Appended at the tail so the
     * aliased leading `kind` and the `read_timeout_ms` / `read_deadline_ms`
     * offsets the TLS seam reads are unchanged. */
    int family;
    /* Windows keepalive timing in ms (I#1157). SIO_KEEPALIVE_VALS sets the idle
     * time and the inter-probe interval TOGETHER, but `net.set_keepalive_idle` /
     * `_interval` set them one at a time, so the last value of each is held here
     * and both are re-applied on every call. 0 = use the Windows default for
     * that field. Unused on POSIX (per-knob setsockopt options instead). */
    int64_t ka_idle_ms;
    int64_t ka_intvl_ms;
    /* Unified operation timeout in ms set via `net.set_timeout` (#1984): bounds
     * accept, send AND recv (Python's settimeout), unlike `read_timeout_ms`
     * which is read-only. 0 = none (the default; Zap keeps the park-forever
     * meaning — it does NOT adopt Python's 0 = non-blocking, since calls park
     * only the calling coroutine). Appended at the tail, like `family`. */
    int64_t timeout_ms;
} ZapSock;

static const ZapTypeDesc zap_desc_sock = {(int64_t)sizeof(ZapSock), ZAP_TD_ATOMIC, 0, NULL};

/* GC finalizer that closes a socket's fd+pd when a handle is reclaimed without an
 * explicit close_conn / `with` (#2397). Only acts when the ZapSock STILL owns its
 * fd (ZAP_FD_VALID): the http client and the TLS paths pull a socket's fd+pd out
 * and DETACH the originating ZapSock (zap_sock_detach sets fd = -1), so this skips
 * handles whose fd was handed to a raw-fd owner and never double-closes a live fd.
 * Runs at collection time: no allocation, no park, idempotent with close_conn. */
static void zap_net_sock_finalize(void *obj, void *cd);

/* Drop a ZapSock's claim on its fd+pd after the fd has been handed to a raw-fd
 * owner (the http client / TLS, which keep fd+pd in C locals across their parks
 * while the GC handle goes unrooted). After this the #2397 finalizer and a stray
 * close_conn both skip the handle, and the new owner is solely responsible for the
 * close. `-1` assigned to a Windows SOCKET is INVALID_SOCKET, so ZAP_FD_VALID reads
 * false after detach on every platform. `static inline`: the only callers are in
 * the OpenSSL-gated http/TLS section, so a `-DZAP_NO_OPENSSL` build leaves it
 * unreferenced without tripping -Wunused-function. */
static inline void zap_sock_detach(ZapSock *s) {
    s->fd = (zap_fd_t)-1;
    s->pd = NULL;
}

/* Wrap an owned fd: make it non-blocking and register it with the netpoller.
 * Returns a GC handle. No park happens here, so building the GC object is safe. */
static ZapSock *zap_sock_wrap(zap_fd_t fd) {
    zap_sock_make_nonblocking(fd);
    void *pd = zap_netpoll_open((int64_t)fd); /* NULL => blocking-poll fallback */
    ZapSock *s = (ZapSock *)zap_obj(&zap_desc_sock);
    s->kind = ZAP_CONN_PLAIN; /* ATOMIC objects are not zeroed; init explicitly. */
    s->fd = fd;
    s->pd = pd;
    s->read_timeout_ms = 0;  /* ATOMIC objects are not zeroed; init explicitly. */
    s->read_deadline_ms = 0; /* ATOMIC objects are not zeroed; init explicitly. */
    s->family = AF_UNSPEC;   /* ATOMIC objects are not zeroed; init explicitly. */
    s->ka_idle_ms = 0;       /* ATOMIC objects are not zeroed; init explicitly. */
    s->ka_intvl_ms = 0;      /* ATOMIC objects are not zeroed; init explicitly. */
    s->timeout_ms = 0;       /* ATOMIC objects are not zeroed; init explicitly. */
    /* #2397: close the fd if the handle is dropped without an explicit close. */
    zap_gc_register_finalizer(s, zap_net_sock_finalize, NULL);
    return s;
}

/* Park until `fd` is ready for `mode` (ZAP_POLL_READ / ZAP_POLL_WRITE), bounded by
 * BOTH a per-park relative `timeout_ms` (SO_RCVTIMEO-style: recomputed into a
 * fresh absolute deadline on each call — I#485) AND an absolute whole-operation
 * `whole_deadline_ns` (monotonic ns, computed ONCE at the start of a read, 0 =
 * none — I#567). The effective deadline is the NEARER of the two non-zero bounds;
 * either firing is a timeout (both raise the same TimeoutError, so they need not
 * be told apart). With the netpoller this frees the M; without it (pd == NULL)
 * fall back to a blocking poll() bracketed by enter/leave_blocking so the
 * collector treats us as stopped. Returns 0 on readiness, -1 if the descriptor
 * was closed under us, -2 on a timeout. Writers (connect/accept/send) pass 0/0
 * and only test `< 0`. */
static int zap_sock_park2(zap_fd_t fd, void *pd, int mode, int64_t timeout_ms,
                          int64_t whole_deadline_ns) {
    /* Per-park relative timeout -> a fresh absolute deadline; then take the nearer
     * of it and the whole-op deadline (0 = unbounded on either side). */
    int64_t eff = (timeout_ms > 0) ? zap_deadline_after_ms(timeout_ms) : 0;
    if (whole_deadline_ns > 0 && (eff == 0 || whole_deadline_ns < eff)) {
        eff = whole_deadline_ns;
    }
    if (pd) {
        int64_t r = zap_netpoll_wait(pd, mode, eff);
        if (r == ZAP_POLL_CANCELLED) return -3;
        if (r == ZAP_POLL_CLOSED) return -1;
        return (r == ZAP_POLL_TIMEOUT) ? -2 : 0;
    }
    /* Defensive no-netpoller fallback: bounded polling lets cancellation be
     * observed without abandoning a socket/worker. Recompute after EINTR. */
    for (;;) {
        int status = zap_io_status(NULL, eff);
        if (status) return status;
        int poll_ms = 10;
        if (eff) {
            int64_t remaining = eff - np_now_ns();
            int64_t ms = remaining > 0 ? 1 + (remaining - 1) / 1000000LL : 0;
            if (ms < poll_ms) poll_ms = (int)ms;
        }
#if defined(ZAP_PLATFORM_WINDOWS)
        WSAPOLLFD pfd;
        pfd.fd = fd;
        pfd.events = (SHORT)((mode == ZAP_POLL_READ) ? POLLRDNORM : POLLWRNORM);
        pfd.revents = 0;
        zap_enter_blocking();
        int n = WSAPoll(&pfd, 1, poll_ms);
        zap_leave_blocking();
#else
        struct pollfd pfd;
        pfd.fd = fd;
        pfd.events = (short)((mode == ZAP_POLL_READ) ? POLLIN : POLLOUT);
        pfd.revents = 0;
        zap_enter_blocking();
        int n = poll(&pfd, 1, poll_ms);
        int saved = errno;
        zap_leave_blocking();
        if (n < 0 && saved == EINTR) continue;
#endif
        if (n < 0) return -1;
        if (n > 0) return zap_io_status(NULL, eff);
    }
}

/* Park bounded only by the per-park timeout (no whole-op deadline). The common
 * case: connect/accept/send pass 0 (unbounded), and the per-park read paths that
 * do not layer a whole-op budget call through here unchanged. */
static int zap_sock_park(zap_fd_t fd, void *pd, int mode, int64_t timeout_ms) {
    return zap_sock_park2(fd, pd, mode, timeout_ms, 0);
}

/* Raise the catchable timeout exception (I#485): a socket read exceeded its
 * `net.set_read_timeout` deadline. Distinct type (TimeoutError) so it is told
 * apart from a clean EOF; thrown via the typed-panic/invoke path so it is caught
 * inside a `try` rather than aborting. */
static void zap_net_timeout_panic(void) {
    zap_panic_typed(ZAP_EXC_TIMEOUT_ERROR, zap_str_new("net: read timed out", 19));
}

/* #2394: the errno-aware form. `err` is the raw socket error captured at the
 * failing syscall (0 = not captured). A hard failure routes through
 * `zap_net_fail_errno`, which raises the ConnectionError leaf matching `err`
 * (ECONNREFUSED → ConnectionRefusedError, …) or a plain OSError, carrying errno.
 * The park-status cases (cancel / deadline) are unchanged. */
static void zap_io_panic_errno(int status, const char *message, int err) {
    if (status == -3 || g_is_cancelled()) { zap_raise(cancelled_exc()); return; }
    if (status == -2) {
        const char *timeout = "net: I/O deadline exceeded";
        zap_panic_typed(ZAP_EXC_TIMEOUT_ERROR, zap_str_new(timeout, (int64_t)strlen(timeout)));
        return;
    }
    /* A socket connect / DNS / send / recv failure is an OSError (#1992) — or,
     * since #2394, the errno-specific ConnectionError subclass — so `except
     * OSError` and `except Exception` both still catch it. */
    zap_net_fail_errno(message, err);
}

/* The errno-less form kept for the many call sites that have no captured errno:
 * a plain OSError (the pre-#2394 behavior), with the timeout / cancel cases. */
static void zap_io_panic(int status, const char *message) {
    zap_io_panic_errno(status, message, 0);
}

/* ---- net.listen / connect / accept / recv / send / port / set_read_timeout /
 * close --------------------------------------------------------------------- */

/* Resolve host:port into an addrinfo list for a STREAM socket. `passive` adds
 * AI_PASSIVE (bind side). getaddrinfo can block on real DNS, so it is bracketed
 * by enter/leave_blocking; numeric hosts (127.0.0.1, ::1) resolve without I/O.
 * On failure raises a Zap exception. Caller freeaddrinfo()s the result. */
static struct addrinfo *zap_net_resolve_flags(const ZapStr *host, int64_t port, int passive, int numeric) {
    /* #1981: validate inputs before they reach getaddrinfo, which silently wraps
     * an out-of-range port (glibc) and truncates a host at its first NUL. */
    zap_net_reject_embedded_nul(host);
    zap_net_check_port(port);
    char *hz = zap_net_dupz(host);
    if (!hz) {
        zap_net_panic("net: out of memory");
        return NULL;
    }
    char portbuf[16];
    snprintf(portbuf, sizeof portbuf, "%ld", (long)port);
    struct addrinfo hints;
    memset(&hints, 0, sizeof hints);
    hints.ai_family = AF_UNSPEC;
    hints.ai_socktype = SOCK_STREAM;
    hints.ai_protocol = IPPROTO_TCP;
    if (passive) hints.ai_flags |= AI_PASSIVE;
    if (numeric) hints.ai_flags |= AI_NUMERICHOST;
    const char *node = (host->len == 0 && passive) ? NULL : hz;
    struct addrinfo *res = NULL;
    zap_enter_blocking();
    int rc = getaddrinfo(node, portbuf, &hints, &res);
    zap_leave_blocking();
    free(hz);
    if (rc != 0) {
        zap_net_fail_gai("net: resolve failed", rc); /* #2394: gaierror, EAI code carried */
        return NULL;
    }
    if (g_is_cancelled()) {
        freeaddrinfo(res);
        zap_raise(cancelled_exc());
        return NULL;
    }
    return res;
}

static struct addrinfo *zap_net_resolve(const ZapStr *host, int64_t port, int passive) {
    return zap_net_resolve_flags(host, port, passive, 0);
}

/* net.listen(host, port, backlog=128, reuse_port=False, dualstack=False) ->
 * listener handle. Binds + listens; SO_REUSEADDR so a server can rebind an
 * ephemeral port promptly across test runs. Port 0 asks the OS for an ephemeral
 * port (read back with net.port).
 *
 * #1988 options (CPython socket.create_server parity):
 *   - `backlog` is the listen() queue depth (was fixed at 128).
 *   - `reuse_port` sets SO_REUSEPORT before bind, so several listeners can share
 *     one port and the kernel load-balances accepts across them; raises where the
 *     platform lacks SO_REUSEPORT.
 *   - `dualstack` turns IPV6_V6ONLY OFF on an IPv6 listener so it accepts both
 *     IPv4-mapped and IPv6 clients on one socket; requires the bound socket to be
 *     IPv6 (a ValueError otherwise, mirroring create_server(dualstack_ipv6=True),
 *     which demands family=AF_INET6). Left alone (OS default) when False. */
void *zap_net_listen_opts(void *host_, int64_t port, int64_t backlog, int64_t reuse_port,
                          int64_t dualstack) {
    zap_net_startup();
    /* A backlog below 1 is meaningless; clamp like CPython's create_server (which
     * passes min 0 through, but 0 means "unspecified" on some kernels), so a
     * caller that passes 0/negative still gets a usable queue. */
    int backlog_i = backlog > 0 ? (backlog > 0x7fffffff ? 0x7fffffff : (int)backlog) : 128;
    struct addrinfo *res = zap_net_resolve((const ZapStr *)host_, port, 1);
    zap_fd_t fd = ZAP_INVALID_FD;
    int bound_family = AF_UNSPEC;
    for (struct addrinfo *ai = res; ai; ai = ai->ai_next) {
        fd = socket(ai->ai_family, ai->ai_socktype, ai->ai_protocol);
        if (!ZAP_FD_VALID(fd)) {
            continue;
        }
        /* #1983: SO_REUSEADDR lets a server rebind an ephemeral port promptly
         * across restarts — but ONLY on POSIX. On Windows SO_REUSEADDR instead
         * lets another socket bind over a LIVE listener (a hijack), so CPython's
         * socket.create_server sets it only on POSIX. Mirror that. */
#ifndef _WIN32
        int one = 1;
        setsockopt(fd, SOL_SOCKET, SO_REUSEADDR, (const char *)&one, sizeof one);
#endif
        if (reuse_port) {
#ifdef SO_REUSEPORT
            int rp = 1;
            if (setsockopt(fd, SOL_SOCKET, SO_REUSEPORT, (const char *)&rp, sizeof rp) != 0) {
                zap_sock_close_fd(fd);
                fd = ZAP_INVALID_FD;
                continue;
            }
#else
            zap_sock_close_fd(fd);
            freeaddrinfo(res);
            zap_net_panic("net: reuse_port is not supported on this platform");
            return NULL;
#endif
        }
        if (dualstack) {
            if (ai->ai_family != AF_INET6) {
                /* Can only turn off V6ONLY on an IPv6 socket — try the next
                 * candidate address; if none is IPv6 we raise below. */
                zap_sock_close_fd(fd);
                fd = ZAP_INVALID_FD;
                continue;
            }
            int off = 0;
            if (setsockopt(fd, IPPROTO_IPV6, IPV6_V6ONLY, (const char *)&off, sizeof off) != 0) {
                zap_sock_close_fd(fd);
                fd = ZAP_INVALID_FD;
                continue;
            }
        }
        if (bind(fd, ai->ai_addr, (socklen_t)ai->ai_addrlen) == 0 &&
            listen(fd, backlog_i) == 0) {
            bound_family = ai->ai_family;
            break;
        }
        zap_sock_close_fd(fd);
        fd = ZAP_INVALID_FD;
    }
    freeaddrinfo(res);
    if (!ZAP_FD_VALID(fd)) {
        if (dualstack) {
            /* No IPv6 address was available for a dual-stack listener. */
            zap_net_panic("net: dualstack listen requires an IPv6 address");
            return NULL;
        }
        zap_net_os_panic("net: listen failed");
        return NULL;
    }
    (void)bound_family;
    return zap_sock_wrap(fd);
}

/* Pre-#1988 2-arg listen (default backlog 128, no reuse_port, no dualstack) —
 * every internal caller (the tls listeners in crypto_jose.inc.c) routes through
 * this so their behaviour is byte-for-byte unchanged. */
void *zap_net_listen(void *host_, int64_t port) {
    return zap_net_listen_opts(host_, port, 128, 0, 0);
}

/* net.connect(host, port) -> connection handle. Non-blocking connect: on
 * EINPROGRESS park for writability, then check SO_ERROR. Tries each resolved
 * address in turn. `bind_host` (when non-NULL) is a numeric local address the
 * socket is bound to before connecting — the http.Client `source_address`
 * capability (zaplang-io/zap#2378); `bind_port` 0 lets the OS choose the local
 * port. This is an internal connect variant, NOT a new public `net` surface:
 * `net.connect*` keep their signatures, binding `bind_host = NULL` (byte-for-byte
 * the pre-#2378 dial). See decisions/stdlib/2378-http-source-address.md. */
static void *zap_net_connect_bind_impl(void *host_, int64_t port, int64_t deadline_ns, int numeric,
                                       const char *bind_host, long bind_port) {
    zap_check_cancel();
    if (deadline_ns < 0 || (numeric && (port < 1 || port > 65535))) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new("net: invalid connect deadline or port", sizeof("net: invalid connect deadline or port") - 1));
        return NULL;
    }
    if (numeric) {
        const ZapStr *host = host_;
        char address[INET6_ADDRSTRLEN];
        unsigned char binary[16];
        if (host->len <= 0 || host->len >= (int64_t)sizeof(address)) {
            zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new("net: bounded connect requires a numeric IP", sizeof("net: bounded connect requires a numeric IP") - 1));
            return NULL;
        }
        memcpy(address, host->data, (size_t)host->len);
        address[host->len] = '\0';
        if (memchr(address, '\0', (size_t)host->len) ||
            (inet_pton(AF_INET, address, binary) != 1 && inet_pton(AF_INET6, address, binary) != 1)) {
            zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new("net: bounded connect requires a numeric IP", sizeof("net: bounded connect requires a numeric IP") - 1));
            return NULL;
        }
    }
    int outcome = zap_io_status(NULL, deadline_ns);
    if (outcome) { zap_io_panic(outcome, "net: connect failed"); return NULL; }
    zap_net_startup();
    struct addrinfo *res = zap_net_resolve_flags((const ZapStr *)host_, port, 0, numeric);
    zap_fd_t fd = ZAP_INVALID_FD;
    /* #2394: remember the last connect failure's errno so the final panic can
     * raise the specific ConnectionError subclass (ECONNREFUSED → refused, …). */
    int conn_errno = 0;
    for (struct addrinfo *ai = res; ai; ai = ai->ai_next) {
        outcome = zap_io_status(NULL, deadline_ns);
        if (outcome) break;
        fd = socket(ai->ai_family, ai->ai_socktype, ai->ai_protocol);
        if (!ZAP_FD_VALID(fd)) continue;
        zap_sock_make_nonblocking(fd);
        if (bind_host) {
            /* #2378: bind the chosen local address before connecting. Resolve the
             * numeric bind host for THIS address's family (so an IPv4 source is
             * bound only to an IPv4 target, and vice versa — a family mismatch
             * fails the resolve and skips this address). SO_REUSEADDR keeps a
             * reused local port out of a TIME_WAIT bind failure; bind_port 0 lets
             * the OS pick. A bind failure fails this address (try the next). */
            struct addrinfo bhints;
            struct addrinfo *bres = NULL;
            memset(&bhints, 0, sizeof bhints);
            bhints.ai_family = ai->ai_family;
            bhints.ai_socktype = SOCK_STREAM;
            bhints.ai_flags = AI_NUMERICHOST | AI_NUMERICSERV | AI_PASSIVE;
            char bportbuf[16];
            snprintf(bportbuf, sizeof bportbuf, "%ld", bind_port);
            int bound = 0;
            if (getaddrinfo(bind_host, bportbuf, &bhints, &bres) == 0 && bres) {
                int one = 1;
                setsockopt(fd, SOL_SOCKET, SO_REUSEADDR, (const char *)&one, sizeof one);
                if (bind(fd, bres->ai_addr, (socklen_t)bres->ai_addrlen) == 0) {
                    bound = 1;
                }
            }
            if (bres) freeaddrinfo(bres);
            if (!bound) {
                zap_sock_close_fd(fd);
                fd = ZAP_INVALID_FD;
                continue;
            }
        }
        void *pd = zap_netpoll_open((int64_t)fd);
        int ok = 0;
        for (;;) {
            outcome = zap_io_status(pd, deadline_ns);
            if (outcome) break;
            int rc = connect(fd, ai->ai_addr, (socklen_t)ai->ai_addrlen);
            if (rc == 0) { ok = 1; break; }
            int e = ZAP_SOCK_ERR();
            if (ZAP_SOCK_EINTR(e)) continue;
            if (ZAP_SOCK_INPROGRESS(e) || ZAP_SOCK_ALREADY(e)) {
                outcome = zap_sock_park2(fd, pd, ZAP_POLL_WRITE, 0, deadline_ns);
                if (outcome < 0) break;
                int soerr = 0;
                socklen_t sl = sizeof soerr;
                if (getsockopt(fd, SOL_SOCKET, SO_ERROR, (char *)&soerr, &sl) < 0 || soerr != 0) {
                    if (soerr != 0) conn_errno = soerr; /* #2394: the real connect errno */
                    break;
                }
                /* A stale/early writable latch is not proof of connection.
                 * SO_ERROR may still be zero while SYN is pending. */
                struct sockaddr_storage peer;
                socklen_t peer_len = sizeof peer;
                if (getpeername(fd, (struct sockaddr *)&peer, &peer_len) != 0) continue;
                ok = 1; break;
            }
            if (ZAP_SOCK_ISCONN(e)) ok = 1;
            else conn_errno = e; /* #2394: a synchronous connect failure's errno */
            break;
        }
        if (ok) {
            outcome = zap_io_status(pd, deadline_ns);
            if (outcome) ok = 0;
        }
        if (ok) {
            freeaddrinfo(res);
            ZapSock *s = (ZapSock *)zap_obj(&zap_desc_sock);
            s->kind = ZAP_CONN_PLAIN; s->fd = fd; s->pd = pd;
            s->read_timeout_ms = 0; s->read_deadline_ms = 0;
            s->family = AF_UNSPEC;
            s->ka_idle_ms = 0; s->ka_intvl_ms = 0;
            s->timeout_ms = 0;
            zap_gc_register_finalizer(s, zap_net_sock_finalize, NULL); /* #2397 */
            return s;
        }
        if (pd) zap_netpoll_close(pd);
        zap_sock_close_fd(fd);
        fd = ZAP_INVALID_FD;
        if (outcome == -2 || outcome == -3) break;
    }
    freeaddrinfo(res);
    /* #2394: raise the errno-specific ConnectionError (ConnectionRefusedError on
     * ECONNREFUSED, …), or a plain OSError when no connect errno was captured
     * (e.g. a deadline / cancel, which zap_io_panic_errno handles by status). */
    zap_io_panic_errno(outcome, "net: connect failed", conn_errno);
    return NULL;
}

/* The pre-#2378 connect (no source-address bind) — every existing caller routes
 * through this so their behavior is byte-for-byte unchanged. */
static void *zap_net_connect_impl(void *host_, int64_t port, int64_t deadline_ns, int numeric) {
    return zap_net_connect_bind_impl(host_, port, deadline_ns, numeric, NULL, 0);
}

void *zap_net_connect(void *host_, int64_t port) {
    return zap_net_connect_impl(host_, port, 0, 0);
}

/* net.connect(host, port, timeout_ms=0) (#1984): a hostname dial with an optional
 * RELATIVE timeout in ms (0 = none). A positive `timeout_ms` is turned into one
 * absolute monotonic-ns deadline covering resolution + every address attempt,
 * then dialed via the same bounded path as net.connect_deadline — so a dial that
 * cannot complete in time raises a catchable TimeoutError. A negative timeout is
 * a ValueError. `zap_net_connect` (2-arg, unbounded) stays for the TLS dial. */
void *zap_net_connect_timeout(void *host_, int64_t port, int64_t timeout_ms) {
    if (timeout_ms < 0) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_str_new("net: connect timeout must be non-negative",
                                    sizeof("net: connect timeout must be non-negative") - 1));
        return NULL;
    }
    int64_t deadline_ns = timeout_ms > 0 ? zap_deadline_after_ms(timeout_ms) : 0;
    return zap_net_connect_impl(host_, port, deadline_ns, 0);
}

/* net.connect(host, port, timeout_ms=0, source_host="", source_port=0) (#1988):
 * the full-options dial. `timeout_ms` is the #1984 relative dial timeout; the two
 * #1988 options bind a local source address before connecting (CPython
 * create_connection(source_address=...)):
 *   - `source_host` is a numeric local IP ("" = let the OS choose the source
 *     address, the pre-#1988 behaviour).
 *   - `source_port` is the local port (0 = ephemeral).
 * The bind reuses the #2378 http.Client source-address path in
 * zap_net_connect_bind_impl, which resolves the numeric source for each target
 * address's family. A negative timeout is a ValueError. */
void *zap_net_connect_opts(void *host_, int64_t port, int64_t timeout_ms, void *source_host_,
                           int64_t source_port) {
    if (timeout_ms < 0) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_str_new("net: connect timeout must be non-negative",
                                    sizeof("net: connect timeout must be non-negative") - 1));
        return NULL;
    }
    const ZapStr *sh = (const ZapStr *)source_host_;
    int64_t deadline_ns = timeout_ms > 0 ? zap_deadline_after_ms(timeout_ms) : 0;
    if (sh == NULL || sh->len == 0) {
        /* No source address: byte-for-byte the plain timeout dial. */
        return zap_net_connect_impl(host_, port, deadline_ns, 0);
    }
    /* Copy the numeric source host into a stack buffer (a connect failure in
     * zap_net_connect_bind_impl raises via longjmp, so a malloc here would leak on
     * that path). A valid numeric IP, optionally with a "%zone" scope id, fits in
     * INET6_ADDRSTRLEN + IF_NAMESIZE; anything longer is not a numeric address. */
    char bind_host[INET6_ADDRSTRLEN + IF_NAMESIZE + 1];
    if (sh->len <= 0 || (size_t)sh->len >= sizeof bind_host ||
        memchr(sh->data, '\0', (size_t)sh->len)) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_str_new("net: source_host must be a numeric IP address",
                                    sizeof("net: source_host must be a numeric IP address") - 1));
        return NULL;
    }
    memcpy(bind_host, sh->data, (size_t)sh->len);
    bind_host[sh->len] = '\0';
    return zap_net_connect_bind_impl(host_, port, deadline_ns, 0, bind_host, (long)source_port);
}

void *zap_net_connect_ip_deadline(void *ip_, int64_t port, int64_t deadline_ns) {
    return zap_net_connect_impl(ip_, port, deadline_ns, 1);
}

/* net.connect_deadline(host, port, deadline_ns) -> conn (I#1138). A HOSTNAME-aware
 * bounded TCP dial: unlike connect_ip_deadline (numeric IP only), it resolves a
 * DNS name, and the ONE absolute CLOCK_MONOTONIC-ns `deadline_ns` covers the whole
 * operation — resolution and every address attempt — through the same bounded
 * path net.connect_ip_deadline uses (numeric=0 here). Expiry raises a catchable
 * TimeoutError, distinct from a resolve failure, a connect failure, and
 * cancellation. The deadline is checked before resolution (expiry-before-work),
 * and at the first address attempt after resolution (expiry-during/after a DNS
 * lookup), then per-attempt during dialing; getaddrinfo itself has no portable
 * mid-call cancellation, so a hung resolver is caught when it returns. A zero
 * deadline is unbounded (like net.connect); a negative one raises ValueError. */
void *zap_net_connect_deadline(void *host_, int64_t port, int64_t deadline_ns) {
    return zap_net_connect_impl(host_, port, deadline_ns, 0);
}

/* net.accept(listener) -> connection handle. Parks on readability until a peer
 * connects. */
void *zap_net_accept(void *l_) {
    ZapSock *l = (ZapSock *)l_;
    zap_fd_t lfd = l->fd;
    void *lpd = l->pd;
    /* #1984: bound the wait by the listener's timeout (set_timeout, composed with
     * any set_read_timeout). 0 = none (park forever, the pre-#1984 behaviour). A
     * timed-out park raises TimeoutError instead of waiting silently. */
    int64_t accept_timeout = zap_net_timeout_min(l->timeout_ms, l->read_timeout_ms);
    for (;;) {
        zap_check_cancel();
        zap_fd_t cfd = accept(lfd, NULL, NULL);
        if (ZAP_FD_VALID(cfd)) {
            return zap_sock_wrap(cfd);
        }
        int e = ZAP_SOCK_ERR();
        if (ZAP_SOCK_EINTR(e)) {
            continue;
        }
        if (ZAP_SOCK_WOULDBLOCK(e)) {
            int status = zap_sock_park(lfd, lpd, ZAP_POLL_READ, accept_timeout);
            if (status == -2 || status == -3) {
                /* -2 = timeout -> TimeoutError; -3 = scope cancellation. */
                zap_io_panic(status, "net: accept timed out");
                return NULL;
            }
            if (status < 0) {
                zap_io_panic(status, "net: accept on a closed listener");
                return NULL;
            }
            continue;
        }
        /* #2394: ECONNABORTED -> ConnectionAbortedError; else OSError, errno set. */
        zap_net_fail_errno("net: accept failed", e);
        return NULL;
    }
}

/* net.recv(conn, n) -> str. Reads up to `n` bytes (one readiness-gated read);
 * returns an empty str on EOF. The scratch buffer is malloc (lives across the
 * park); the result is copied into a GC str at the end. */
void *zap_net_recv(void *c_, int64_t n, int64_t peek) {
    zap_net_require_plain(c_); /* #1978: refuse a TLS handle (would read raw records) */
    ZapSock *c = (ZapSock *)c_;
    zap_fd_t fd = c->fd;
    void *pd = c->pd;
    /* #1984: compose the read-specific timeout with the unified set_timeout
     * (nearer nonzero wins); 0 on both = park forever (unchanged). */
    int64_t timeout_ms = zap_net_timeout_min(c->read_timeout_ms, c->timeout_ms);
    /* Whole-operation read deadline (I#567): one absolute deadline for this recv,
     * composed with the per-park timeout at each park. 0 = none (unchanged). */
    int64_t whole_deadline_ns =
        (c->read_deadline_ms > 0) ? zap_deadline_after_ms(c->read_deadline_ms) : 0;
    /* #1991: `peek=True` sets MSG_PEEK — the bytes stay in the kernel buffer so a
     * later recv re-reads them (protocol sniffing / length-prefix lookahead). */
    int recv_flags = peek ? MSG_PEEK : 0;
    zap_net_check_recv_size(n);
    int initial = zap_io_status(pd, whole_deadline_ns);
    if (initial) { zap_io_panic(initial, "net: recv failed"); return NULL; }
    char *buf = (char *)malloc((size_t)n + 1);
    if (!buf) {
        zap_net_panic("net: out of memory");
        return NULL;
    }
    ssize_t got = 0;
    for (;;) {
        int status = zap_io_status(pd, whole_deadline_ns);
        if (status) { free(buf); zap_io_panic(status, "net: recv failed"); return NULL; }
        ssize_t r = (ssize_t)recv(fd, buf, (size_t)n, recv_flags);
        if (r >= 0) {
            got = r;
            break;
        }
        int e = ZAP_SOCK_ERR();
        if (ZAP_SOCK_EINTR(e)) {
            continue;
        }
        if (ZAP_SOCK_WOULDBLOCK(e)) {
            int p = zap_sock_park2(fd, pd, ZAP_POLL_READ, timeout_ms, whole_deadline_ns);
            if (p == -2 || p == -3) {
                free(buf);
                zap_io_panic(p, "net: recv failed");
                return NULL;
            }
            if (p < 0) {
                got = 0;
                break;
            }
            continue;
        }
        free(buf);
        /* #2394: ECONNRESET -> ConnectionResetError; else OSError, errno set. */
        zap_io_panic_errno(-1, "net: recv failed", e);
        return NULL;
    }
    void *out = zap_str_new(buf, (int64_t)got);
    free(buf);
    zap_check_cancel();
    return out;
}

/* ---- net.reader: buffered line / exact-length reads (ticket #1991) --------- *
 * A buffered reader over a plaintext socket, the free-function counterpart of
 * io.reader (D-0212, #969 — the codebase does not dispatch methods on opaque
 * handles). `net.reader(conn)` wraps the socket; `net.readline(r)` returns one
 * line (including the trailing '\n'; empty bytes at end of stream) and
 * `net.read_exact(r, n)` returns exactly `n` bytes (EOFError on a short stream).
 * Both return `bytes` and honor the socket's set_timeout / set_read_timeout /
 * set_read_deadline (the same park path as net.recv). A precise GC object: the
 * `sock` pointer is traced (so the socket outlives the reader); the fill buffer
 * is malloc, freed by a GC finalizer. Since #2017 the reader also serves a TLS
 * connection: `tls.reader(conn)` builds the SAME ZapNetReader over a `ZapTls`,
 * and `zap_net_reader_pull` dispatches the byte-read on the shared `kind` tag —
 * a plaintext socket reads raw, a TLS connection decrypts via
 * `zap_tls_reader_fill` (defined in the OpenSSL region, where `ZapTls` is known),
 * so `net.readline` / `net.read_exact` work over both transports through one
 * reader. */
#if !defined(ZAP_NO_OPENSSL)
/* #2017: fill up to `cap` decrypted bytes from a TLS connection `conn` into
 * `dst` (one readiness-gated SSL_read, parking on WANT_*; the ZapTls carries its
 * own read-timeout / deadline budget). Returns bytes read (>0), or 0 at end of
 * stream (clean close_notify OR an unclean TCP close — the suppress_ragged_eofs
 * default); raises on a genuine protocol / syscall error. Defined in
 * crypto_jose.inc.c. */
int64_t zap_tls_reader_fill(void *conn, char *dst, int64_t cap);
#endif

typedef struct {
    ZapSock *sock; /* traced: keeps the underlying socket (either transport) alive */
    char *buf;     /* malloc fill buffer; unread bytes are [start, end) */
    size_t cap;
    size_t start;
    size_t end;
    int eof;
} ZapNetReader;

static const int32_t zap_off_reader[] = {(int32_t)offsetof(ZapNetReader, sock)};
static const ZapTypeDesc zap_desc_reader = {(int64_t)sizeof(ZapNetReader), ZAP_TD_PRECISE, 1,
                                            zap_off_reader};

/* GC finalizer (#1991): free the reader's malloc fill buffer. */
static void zap_net_reader_finalize(void *obj, void *cd) {
    (void)cd;
    ZapNetReader *r = (ZapNetReader *)obj;
    if (r->buf) {
        free(r->buf);
        r->buf = NULL;
    }
}

/* net.reader(conn) -> reader. Plaintext only (raw reads; TLS has its own path). */
void *zap_net_reader(void *c_) {
    zap_net_require_plain(c_);
    ZapNetReader *r = (ZapNetReader *)zap_obj(&zap_desc_reader);
    r->sock = NULL; /* PRECISE: init the traced field before any GC-triggering call */
    r->buf = NULL;
    r->cap = 0;
    r->start = 0;
    r->end = 0;
    r->eof = 0;
    r->sock = (ZapSock *)c_;
    zap_gc_register_finalizer(r, zap_net_reader_finalize, NULL);
    return r;
}

/* Pull one chunk from the socket into the reader's buffer (compacting / growing
 * as needed). Returns bytes added (>0), or 0 at clean EOF (sets r->eof); raises
 * TimeoutError / OSError on a park failure. The two timeout budgets mirror recv. */
static int64_t zap_net_reader_pull(ZapNetReader *r, int64_t timeout_ms,
                                   int64_t whole_deadline_ns) {
    ZapSock *s = r->sock;
    zap_fd_t fd = s->fd;
    void *pd = s->pd;
    if (r->start > 0) { /* compact the unread region to the front */
        memmove(r->buf, r->buf + r->start, r->end - r->start);
        r->end -= r->start;
        r->start = 0;
    }
    if (r->end == r->cap) { /* grow when the tail is full */
        size_t ncap = r->cap ? r->cap * 2 : 4096;
        char *nb = (char *)realloc(r->buf, ncap);
        if (!nb) {
            zap_net_panic("net: out of memory");
            return 0;
        }
        r->buf = nb;
        r->cap = ncap;
    }
#if !defined(ZAP_NO_OPENSSL)
    /* #2017: a TLS connection decrypts via the OpenSSL read path (its own timeout
     * budget); the plaintext recv loop below is skipped. */
    if (((ZapConnHdr *)r->sock)->kind == ZAP_CONN_TLS) {
        int64_t got = zap_tls_reader_fill(r->sock, r->buf + r->end,
                                          (int64_t)(r->cap - r->end));
        if (got > 0) {
            r->end += (size_t)got;
            return got;
        }
        r->eof = 1;
        return 0;
    }
#endif
    for (;;) {
        int status = zap_io_status(pd, whole_deadline_ns);
        if (status) { zap_io_panic(status, "net: read failed"); return 0; }
        ssize_t got = (ssize_t)recv(fd, r->buf + r->end, r->cap - r->end, 0);
        if (got > 0) {
            r->end += (size_t)got;
            return (int64_t)got;
        }
        if (got == 0) { r->eof = 1; return 0; }
        int e = ZAP_SOCK_ERR();
        if (ZAP_SOCK_EINTR(e)) { continue; }
        if (ZAP_SOCK_WOULDBLOCK(e)) {
            int p = zap_sock_park2(fd, pd, ZAP_POLL_READ, timeout_ms, whole_deadline_ns);
            if (p == -2 || p == -3) { zap_io_panic(p, "net: read failed"); return 0; }
            if (p < 0) { r->eof = 1; return 0; } /* peer closed */
            continue;
        }
        zap_io_panic_errno(-1, "net: read failed", e); /* #2394: ECONNRESET -> reset */
        return 0;
    }
}

/* net.readline(r) -> bytes: one line including the trailing '\n'; the remaining
 * partial (no '\n') then empty bytes once the stream is drained. */
void *zap_net_readline(void *r_) {
    ZapNetReader *r = (ZapNetReader *)r_;
    /* The ZapSock timeout fields are read only for a plaintext conn; a TLS conn
     * has a different layout (#2017), and its fill owns its own budget. */
    int64_t timeout_ms = 0;
    int64_t whole_deadline_ns = 0;
    if (((ZapConnHdr *)r->sock)->kind == ZAP_CONN_PLAIN) {
        ZapSock *s = r->sock;
        timeout_ms = zap_net_timeout_min(s->read_timeout_ms, s->timeout_ms);
        whole_deadline_ns =
            (s->read_deadline_ms > 0) ? zap_deadline_after_ms(s->read_deadline_ms) : 0;
    }
    for (;;) {
        for (size_t i = r->start; i < r->end; i++) {
            if (r->buf[i] == '\n') {
                size_t linelen = i - r->start + 1;
                void *out = zap_str_new(r->buf + r->start, (int64_t)linelen);
                r->start = i + 1;
                zap_check_cancel();
                return out;
            }
        }
        if (r->eof) {
            size_t rem = r->end - r->start;
            void *out = zap_str_new(r->buf + r->start, (int64_t)rem);
            r->start = r->end;
            return out;
        }
        zap_net_reader_pull(r, timeout_ms, whole_deadline_ns);
    }
}

/* net.read_exact(r, n) -> bytes: exactly `n` bytes, or EOFError on a short
 * stream. A negative `n` is a ValueError (as net.recv). */
void *zap_net_read_exact(void *r_, int64_t n) {
    ZapNetReader *r = (ZapNetReader *)r_;
    zap_net_check_recv_size(n);
    int64_t timeout_ms = 0;
    int64_t whole_deadline_ns = 0;
    if (((ZapConnHdr *)r->sock)->kind == ZAP_CONN_PLAIN) {
        ZapSock *s = r->sock;
        timeout_ms = zap_net_timeout_min(s->read_timeout_ms, s->timeout_ms);
        whole_deadline_ns =
            (s->read_deadline_ms > 0) ? zap_deadline_after_ms(s->read_deadline_ms) : 0;
    }
    while ((int64_t)(r->end - r->start) < n) {
        if (zap_net_reader_pull(r, timeout_ms, whole_deadline_ns) == 0) {
            zap_panic_typed(
                ZAP_EXC_EOF_ERROR,
                zap_str_new("net: read_exact reached end of stream before n bytes",
                            sizeof("net: read_exact reached end of stream before n bytes") - 1));
            return NULL;
        }
    }
    void *out = zap_str_new(r->buf + r->start, n);
    r->start += (size_t)n;
    zap_check_cancel();
    return out;
}

/* Write all `len` bytes of `data` to `fd`, parking on EAGAIN. MSG_NOSIGNAL
 * suppresses SIGPIPE on a peer close (the #77 signal subsystem is left alone).
 * `data` is malloc scratch, so it survives the parks. Returns bytes written, or
 * -1 on a hard error. */
static ssize_t zap_sock_send_all_timeout(zap_fd_t fd, void *pd, const char *data, size_t len,
                                         int64_t timeout_ms, int *out_err) {
    size_t off = 0;
    if (out_err) *out_err = 0; /* #2394: the socket errno on a hard failure, else 0 */
    int initial = zap_io_status(pd, 0);
    if (initial) return initial;
    while (off < len) {
        int status = zap_io_status(pd, 0);
        if (status) return status;
        ssize_t w = (ssize_t)send(fd, data + off, len - off, MSG_NOSIGNAL);
        if (w > 0) {
            off += (size_t)w;
            continue;
        }
        if (w == 0) return -1;
        int e = ZAP_SOCK_ERR();
        if (ZAP_SOCK_EINTR(e)) {
            continue;
        }
        if (ZAP_SOCK_WOULDBLOCK(e)) {
            /* #1984: bound the write-readiness park by `timeout_ms` (0 = forever).
             * A timed-out park returns -2, which the caller turns into a
             * TimeoutError — Python's settimeout bounds send too. */
            int status = zap_sock_park(fd, pd, ZAP_POLL_WRITE, timeout_ms);
            if (status < 0) return status;
            continue;
        }
        if (out_err) *out_err = e; /* #2394: EPIPE/ECONNRESET -> BrokenPipe/Reset */
        return -1;
    }
    return (ssize_t)off;
}

/* The original unbounded send-all (0 = park forever). Kept so the http/TLS write
 * paths that do their own deadline handling are unchanged. */
static ssize_t zap_sock_send_all(zap_fd_t fd, void *pd, const char *data, size_t len) {
    return zap_sock_send_all_timeout(fd, pd, data, len, 0, NULL);
}

/* net.send(conn, data) -> int64 bytes written. Copies the payload to malloc
 * scratch first so no GC pointer is held across the write parks. */
int64_t zap_net_send(void *c_, void *data_) {
    zap_net_require_plain(c_); /* #1978: refuse a TLS handle (would send plaintext) */
    ZapSock *c = (ZapSock *)c_;
    zap_fd_t fd = c->fd;
    void *pd = c->pd;
    int status = zap_io_status(pd, 0);
    if (status) { zap_io_panic(status, "net: send failed"); return 0; }
    const ZapStr *data = (const ZapStr *)data_;
    size_t len = (size_t)(data->len < 0 ? 0 : data->len);
    char *scratch = (char *)malloc(len + 1);
    if (!scratch) {
        zap_net_panic("net: out of memory");
        return 0;
    }
    if (len > 0) {
        memcpy(scratch, data->data, len);
    }
    /* #1984: net.send honors set_timeout (composed with set_read_timeout is
     * read-only, so just the unified timeout here). */
    int send_err = 0;
    ssize_t w = zap_sock_send_all_timeout(fd, pd, scratch, len, c->timeout_ms, &send_err);
    free(scratch);
    if (w < 0) {
        /* #2394: a hard send failure threads its errno (EPIPE -> BrokenPipeError,
         * ECONNRESET -> ConnectionResetError); a park status (-2/-3) ignores it. */
        zap_io_panic_errno((int)w, "net: send failed", (w == -1) ? send_err : 0);
        return 0;
    }
    return (int64_t)w;
}

/* net.port(listener) -> int64. The locally bound port (host byte order), so an
 * ephemeral `net.listen(host, 0)` can be discovered and dialed. A Unix-domain
 * socket has no port, so it raises a catchable ValueError rather than reading an
 * unrelated byte of the sockaddr_un (I#1159); other families return the port. */
int64_t zap_net_port(void *s_) {
    zap_net_require_plain(s_); /* #1978: a TLS listener/conn uses tls.port */
    ZapSock *s = (ZapSock *)s_;
    struct sockaddr_storage ss;
    socklen_t sl = sizeof ss;
    if (getsockname(s->fd, (struct sockaddr *)&ss, &sl) != 0) {
        /* #1980: a closed socket (fd == -1 -> EBADF) previously returned 0, so a
         * program could not tell "port 0" from "this socket is gone". getsockname
         * failure is an OSError, matching Python. */
        zap_net_os_panic("net: port failed (socket closed or not bound)");
        return 0;
    }
    if (ss.ss_family == AF_INET6) {
        return (int64_t)ntohs(((struct sockaddr_in6 *)&ss)->sin6_port);
    }
    if (ss.ss_family == AF_INET) {
        return (int64_t)ntohs(((struct sockaddr_in *)&ss)->sin_port);
    }
    zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                    zap_str_new("net: port is undefined for a Unix-domain socket",
                                sizeof("net: port is undefined for a Unix-domain socket") - 1));
    return 0;
}

/* ---- net.getpeername / getsockname (ticket #1986) ------------------------- *
 * The remote (peer) / local address of a connection. A precise GC object with a
 * single leading pointer field (the host string, traced; the trailing `port`
 * scalar is not), unpacked by the lowerer into a `(str, int64)` tuple via the
 * two infallible getters — the ZapDatagram pattern, two fields instead of three.
 * The host is numeric (inet_ntop, RFC-5952 for IPv6, no scope id — matching the
 * #1261 inet_ntop surface; a zone id is #1995's concern). AF_UNIX has no
 * host/port, so it raises ValueError (mirrors net.port); an unconnected socket
 * (getpeername ENOTCONN) or a closed one (EBADF) raises OSError. */
typedef struct {
    ZapStr *host;
    int64_t port;
} ZapAddr;

static const int32_t zap_off_addr[] = {(int32_t)offsetof(ZapAddr, host)};
static const ZapTypeDesc zap_desc_addr = {(int64_t)sizeof(ZapAddr), ZAP_TD_PRECISE, 1,
                                          zap_off_addr};

/* Format the numeric host of a sockaddr into `out` (size `outlen`), PRESERVING an
 * IPv6 scope id so a link-local address comes back as "fe80::1%en0" (#1995) — the
 * zone the bare inet_ntop drops. getnameinfo with NI_NUMERICHOST does no DNS (so
 * no park and no network) and appends the "%zone" suffix for a scoped address,
 * while producing the identical RFC-5952 string as inet_ntop for an unscoped one.
 * `out` is left empty on a formatting failure. */
static void zap_net_format_host(const struct sockaddr *sa, socklen_t sl, char *out, size_t outlen) {
    out[0] = '\0';
    (void)getnameinfo(sa, sl, out, (socklen_t)outlen, NULL, 0, NI_NUMERICHOST | NI_NUMERICSERV);
}

/* Build a ZapAddr from a resolved sockaddr. ValueError for a Unix-domain (or any
 * non-INET) family. Builds the GC object last, no park after. */
static void *zap_net_addr_from_ss(const struct sockaddr_storage *ss) {
    char hostbuf[NI_MAXHOST];
    hostbuf[0] = '\0';
    int64_t port = 0;
    if (ss->ss_family == AF_INET6) {
        const struct sockaddr_in6 *a6 = (const struct sockaddr_in6 *)ss;
        /* #1995: scope-id-preserving format (fe80::...%zone) for link-local. */
        zap_net_format_host((const struct sockaddr *)a6, (socklen_t)sizeof *a6, hostbuf,
                            sizeof hostbuf);
        port = (int64_t)ntohs(a6->sin6_port);
    } else if (ss->ss_family == AF_INET) {
        const struct sockaddr_in *a4 = (const struct sockaddr_in *)ss;
        inet_ntop(AF_INET, &a4->sin_addr, hostbuf, sizeof hostbuf);
        port = (int64_t)ntohs(a4->sin_port);
    } else {
        zap_panic_typed(
            ZAP_EXC_VALUE_ERROR,
            zap_str_new("net: getpeername/getsockname need an IPv4/IPv6 socket (not Unix-domain)",
                        sizeof("net: getpeername/getsockname need an IPv4/IPv6 socket (not Unix-domain)") - 1));
        return NULL;
    }
    ZapAddr *out = (ZapAddr *)zap_obj(&zap_desc_addr);
    out->host = NULL;
    out->port = port;
    out->host = (ZapStr *)zap_str_new(hostbuf, (int64_t)strlen(hostbuf));
    return out;
}

/* net.getpeername(conn) -> (host, port): the remote address of a connection.
 * Works on a plaintext, connected-UDP or TLS handle (fd via zap_conn_fd). */
void *zap_net_getpeername(void *c_) {
    zap_fd_t fd = zap_conn_fd(c_);
    struct sockaddr_storage ss;
    socklen_t sl = sizeof ss;
    if (getpeername(fd, (struct sockaddr *)&ss, &sl) != 0) {
        zap_net_os_panic("net: getpeername failed (socket not connected or closed)");
        return NULL;
    }
    return zap_net_addr_from_ss(&ss);
}

/* net.getsockname(sock) -> (host, port): the local address of any socket. */
void *zap_net_getsockname(void *c_) {
    zap_fd_t fd = zap_conn_fd(c_);
    struct sockaddr_storage ss;
    socklen_t sl = sizeof ss;
    if (getsockname(fd, (struct sockaddr *)&ss, &sl) != 0) {
        zap_net_os_panic("net: getsockname failed (socket not bound or closed)");
        return NULL;
    }
    return zap_net_addr_from_ss(&ss);
}

/* ZapAddr field getters (infallible), unpacked into the (str, int64) tuple. */
void *zap_net_addr_host(void *a_) { return ((ZapAddr *)a_)->host; }
int64_t zap_net_addr_port(void *a_) { return ((ZapAddr *)a_)->port; }

/* Close a raw fd + netpoller descriptor. Used both by net.close and by the HTTP
 * client, which holds only fd+pd (never the GC handle) across its I/O parks. */
static void zap_sock_shutdown(zap_fd_t fd, void *pd) {
    if (pd) {
        zap_netpoll_close(pd);
    }
    if (ZAP_FD_VALID(fd)) {
        zap_sock_close_fd(fd);
    }
}

/* #2397: close the fd+pd of a socket reclaimed by the GC without an explicit
 * close. Skips a detached handle (fd invalid) — the http/TLS fd owner closed it —
 * and a handle already closed via close_conn. No allocation / park at GC time. */
static void zap_net_sock_finalize(void *obj, void *cd) {
    (void)cd;
    ZapSock *s = (ZapSock *)obj;
    if (ZAP_FD_VALID(s->fd)) {
        zap_sock_shutdown(s->fd, s->pd);
        s->pd = NULL;
        s->fd = (zap_fd_t)-1;
    }
}

/* net.close_conn / net.close_listener. Deregisters from the netpoller (waking
 * any parked waiter with CLOSED) and closes the fd. Idempotent-ish: a second
 * close is a harmless EBADF. */
void zap_net_close(void *s_) {
    zap_net_require_plain(s_); /* #1978: a TLS handle must be closed via tls.close_conn
                                * (SSL_shutdown + SSL_free); closing it as a raw fd here
                                * would leak the session and context. */
    ZapSock *s = (ZapSock *)s_;
    if (s->fd < 0) {
        return;
    }
    zap_sock_shutdown(s->fd, s->pd);
    s->pd = NULL;
    s->fd = -1;
}

/* net.shutdown(sock, how) (ticket #1989): half-close one or both directions of a
 * connection. `how` is "read" | "write" | "both" (a string selector, matching
 * the "ipv4"/"ipv6" style of inet_pton). Unlike close_conn it leaves the fd open,
 * so a peer sees end-of-stream on the shut direction while the socket can still be
 * read/written on the other — the request/response half-close pattern. Plaintext
 * only: shutting down the raw fd of a TLS connection would desync the session
 * (use tls.close_conn), so a TLS handle is refused (#1978). An unknown `how` is a
 * ValueError; a shutdown() syscall failure is an OSError. */
void zap_net_shutdown(void *sock_, void *how_) {
    zap_net_require_plain(sock_);
    ZapSock *s = (ZapSock *)sock_;
    const ZapStr *how = (const ZapStr *)how_;
    int flag;
    if (how->len == 4 && memcmp(how->data, "read", 4) == 0) {
        flag = SHUT_RD;
    } else if (how->len == 5 && memcmp(how->data, "write", 5) == 0) {
        flag = SHUT_WR;
    } else if (how->len == 4 && memcmp(how->data, "both", 4) == 0) {
        flag = SHUT_RDWR;
    } else {
        zap_panic_typed(
            ZAP_EXC_VALUE_ERROR,
            zap_str_new("net: shutdown direction must be \"read\", \"write\" or \"both\"",
                        sizeof("net: shutdown direction must be \"read\", \"write\" or \"both\"") - 1));
        return;
    }
    if (shutdown(s->fd, flag) != 0) {
        zap_net_os_panic("net: shutdown failed");
    }
}

/* net.set_read_timeout(conn, ms) (I#485). Store a per-read deadline on the socket
 * handle: `recv` and `http.read_request` bound each wait-for-readiness by it and
 * raise a catchable TimeoutError when it elapses. `ms == 0` restores the default
 * (no timeout, park forever). A negative `ms` is a ValueError (mirrors
 * `scope(timeout=...)`). Setting it on a listener is harmless (only reads consult
 * it). */
void zap_net_set_read_timeout(void *s_, int64_t ms) {
    if (ms < 0) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_str_new("net: read timeout must be non-negative", 39));
        return;
    }
    /* Dispatch on the transport tag so it also works on a TLS connection (I#556):
     * `http.read_request` over TLS honors the same deadline because the TLS fill
     * path reads `ZapTls.read_timeout_ms`, which lives at the handle's own offset. */
    zap_conn_set_read_timeout(s_, ms);
}

/* net.set_read_deadline(conn, ms) (I#567). Store a WHOLE-OPERATION read budget on
 * the connection handle: a `recv` or a whole `http.read_request` (headers+body)
 * that takes longer than `ms` in total raises a catchable TimeoutError, no matter
 * how the bytes are paced — so a slow-dribble (slowloris) peer that keeps resetting
 * the per-park `set_read_timeout` clock is still bounded. `ms == 0` restores the
 * default (no whole-op deadline). A negative `ms` is a ValueError (mirrors
 * `set_read_timeout`). The two compose: with both set, each park waits the nearer
 * of the per-park timeout and the whole-op deadline. Dispatches on the transport
 * tag so it applies over plaintext AND TLS (through the I#556 server seam). */
void zap_net_set_read_deadline(void *s_, int64_t ms) {
    if (ms < 0) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_str_new("net: read deadline must be non-negative", 39));
        return;
    }
    zap_conn_set_read_deadline(s_, ms);
}

/* net.set_timeout(sock, ms) (ticket #1984): the unified operation timeout —
 * Python's settimeout. Unlike set_read_timeout (reads only), it bounds accept,
 * send AND recv. `ms == 0` restores the default (no timeout). A negative `ms` is
 * a ValueError. It composes with set_read_timeout on recv (each park waits the
 * nearer of the two). Zap keeps 0 = "no timeout"; it does NOT adopt Python's
 * 0 = non-blocking (calls park only the calling coroutine). Cross-transport. */
void zap_net_set_timeout(void *s_, int64_t ms) {
    if (ms < 0) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_str_new("net: timeout must be non-negative",
                                    sizeof("net: timeout must be non-negative") - 1));
        return;
    }
    zap_conn_set_timeout(s_, ms);
}

/* net.get_timeout(sock) -> int64 ms (0 = none). The set_timeout getter (#1984). */
int64_t zap_net_get_timeout(void *s_) { return zap_conn_timeout(s_); }

/* ===========================================================================
 * net: UDP datagram sockets (ticket #991, epic #985). A connectionless
 * SOCK_DGRAM socket on the same netpoller as the TCP side: every send/recv is
 * non-blocking and PARKS on a would-block (freeing the worker M), identical in
 * shape to the stream paths above. The handle is the same `ZapSock` (so
 * `net.port`, `net.set_read_timeout`, `net.set_read_deadline`,
 * `net.set_deadline_ns` and `net.close_conn` all apply unchanged); its `family`
 * field records AF_INET / AF_INET6 so `udp_bind` / `udp_connect` / `sendto`
 * resolve a target constrained to the socket's family (no accidental v4/v6
 * cross-wiring — a mismatch raises, exactly as Python's `socket` does).
 *
 * GC discipline (precise Immix), identical to the stream section: a payload is
 * copied into malloc scratch BEFORE any park, all I/O uses that scratch, and the
 * GC result objects (the ZapStr payload, the ZapDatagram below) are built only
 * at the very end with no park after.
 * ========================================================================== */

/* The result of net.recvfrom: one datagram's payload plus the numeric sender
 * address. A precise GC object (two leading pointer fields traced; the trailing
 * `port` scalar is not) whose three fields the lowerer reads back into a
 * `(str, str, int64)` tuple — the same aggregate path `process.run` uses for its
 * `ZapProc` -> `(int64, str, str)`. */
typedef struct {
    ZapStr *data;
    ZapStr *host;
    int64_t port;
} ZapDatagram;

static const int32_t zap_off_dgram[] = {
    (int32_t)offsetof(ZapDatagram, data),
    (int32_t)offsetof(ZapDatagram, host),
};
static const ZapTypeDesc zap_desc_dgram = {(int64_t)sizeof(ZapDatagram), ZAP_TD_PRECISE,
                                           2, zap_off_dgram};

/* Resolve host:port into an addrinfo list for a DATAGRAM socket, constrained to
 * `family` (AF_INET / AF_INET6; AF_UNSPEC lets getaddrinfo pick). `passive` adds
 * AI_PASSIVE (the bind side; an empty host then means the wildcard address).
 * getaddrinfo can block on real DNS, so it is bracketed by enter/leave_blocking;
 * numeric hosts resolve without I/O. Raises a Zap exception on failure. Caller
 * freeaddrinfo()s the result. */
static struct addrinfo *zap_udp_resolve(const ZapStr *host, int64_t port, int family,
                                        int passive) {
    /* #1981: same input validation as the TCP resolver (out-of-range port /
     * embedded NUL in host). Covers udp_bind / udp_connect / sendto. */
    zap_net_reject_embedded_nul(host);
    zap_net_check_port(port);
    char *hz = zap_net_dupz(host);
    if (!hz) {
        zap_net_panic("net: out of memory");
        return NULL;
    }
    char portbuf[16];
    snprintf(portbuf, sizeof portbuf, "%ld", (long)port);
    struct addrinfo hints;
    memset(&hints, 0, sizeof hints);
    hints.ai_family = family;
    hints.ai_socktype = SOCK_DGRAM;
    hints.ai_protocol = IPPROTO_UDP;
    if (passive) hints.ai_flags |= AI_PASSIVE;
    const char *node = (host->len == 0 && passive) ? NULL : hz;
    struct addrinfo *res = NULL;
    zap_enter_blocking();
    int rc = getaddrinfo(node, portbuf, &hints, &res);
    zap_leave_blocking();
    free(hz);
    if (rc != 0) {
        zap_net_fail_gai("net: resolve failed", rc); /* #2394: gaierror, EAI code carried */
        return NULL;
    }
    if (g_is_cancelled()) {
        freeaddrinfo(res);
        zap_raise(cancelled_exc());
        return NULL;
    }
    return res;
}

/* Non-raising DGRAM resolve used by net.sendto, which has already copied its
 * payload into malloc scratch before this point: it must be able to FREE that
 * scratch before raising, so this variant reports failure via `*rc_out` /
 * `*cancelled` instead of longjmping. `*rc_out` is a getaddrinfo code (0 ok),
 * `*cancelled` is set when a scope cancellation was observed. Returns the
 * addrinfo list (caller freeaddrinfo()s) or NULL. */
static struct addrinfo *zap_udp_getaddr(const ZapStr *host, int64_t port, int family,
                                        int *rc_out, int *cancelled) {
    *rc_out = 0;
    *cancelled = 0;
    char *hz = zap_net_dupz(host);
    if (!hz) {
        *rc_out = EAI_MEMORY;
        return NULL;
    }
    char portbuf[16];
    snprintf(portbuf, sizeof portbuf, "%ld", (long)port);
    struct addrinfo hints;
    memset(&hints, 0, sizeof hints);
    hints.ai_family = family;
    hints.ai_socktype = SOCK_DGRAM;
    hints.ai_protocol = IPPROTO_UDP;
    struct addrinfo *res = NULL;
    zap_enter_blocking();
    int rc = getaddrinfo(hz, portbuf, &hints, &res);
    zap_leave_blocking();
    free(hz);
    if (rc != 0) {
        *rc_out = rc;
        return NULL;
    }
    if (g_is_cancelled()) {
        freeaddrinfo(res);
        *cancelled = 1;
        return NULL;
    }
    return res;
}

/* Create an unbound UDP socket of `family`, register it with the netpoller, and
 * return the GC handle. Shared by net.udp_socket (AF_INET) and net.udp_socket6
 * (AF_INET6). No park happens here, so building the GC object is safe. */
static void *zap_udp_socket_family(int family, const char *what) {
    zap_net_startup();
    zap_fd_t fd = socket(family, SOCK_DGRAM, IPPROTO_UDP);
    if (!ZAP_FD_VALID(fd)) {
        zap_net_os_panic(what);
        return NULL;
    }
    ZapSock *s = zap_sock_wrap(fd);
    s->family = family;
    return s;
}

/* net.udp_socket() -> sock. An unbound IPv4 (AF_INET) datagram socket. */
void *zap_udp_socket(void) {
    return zap_udp_socket_family(AF_INET, "net: udp_socket failed");
}

/* net.udp_socket6() -> sock. An unbound IPv6 (AF_INET6) datagram socket. */
void *zap_udp_socket6(void) {
    return zap_udp_socket_family(AF_INET6, "net: udp_socket6 failed");
}

/* net.udp_bind(sock, host, port). Bind a datagram socket to a local address so
 * it can receive. Port 0 asks the OS for an ephemeral port (read back with
 * net.port). An empty host is the wildcard address. Resolves constrained to the
 * socket's family, so binding an IPv6 literal on an IPv4 socket (or vice versa)
 * raises rather than silently misbehaving.
 *
 * #1983: udp_bind no longer forces SO_REUSEADDR. It used to set it
 * unconditionally right before bind (to "mirror net.listen"), which OVERWROTE a
 * caller's `set_reuseaddr(sock, False)` and let a second UDP socket bind an
 * already-used address on Linux — a datagram is then delivered to only one of
 * them, so a leftover instance can silently take traffic. Python's `bind` does
 * not set SO_REUSEADDR, so a duplicate bind raises EADDRINUSE by default; a
 * caller that wants the shared-bind behaviour opts in with `set_reuseaddr(sock,
 * True)` before `udp_bind`. */
void zap_udp_bind(void *sock_, void *host_, int64_t port) {
    ZapSock *s = (ZapSock *)sock_;
    struct addrinfo *res = zap_udp_resolve((const ZapStr *)host_, port, s->family, 1);
    int bound = 0;
    for (struct addrinfo *ai = res; ai; ai = ai->ai_next) {
        if (bind(s->fd, ai->ai_addr, (socklen_t)ai->ai_addrlen) == 0) {
            bound = 1;
            break;
        }
    }
    freeaddrinfo(res);
    if (!bound) {
        zap_net_os_panic("net: udp_bind failed");
    }
}

/* net.udp_connect(sock, host, port). Set the datagram socket's default peer so
 * net.send / net.recv (and the shared deadlines) work on it — Python's
 * `s.connect` for a SOCK_DGRAM. A UDP connect only records the peer (no
 * handshake, no network round-trip), so it does not park. Resolves constrained
 * to the socket's family. */
void zap_udp_connect(void *sock_, void *host_, int64_t port) {
    ZapSock *s = (ZapSock *)sock_;
    struct addrinfo *res = zap_udp_resolve((const ZapStr *)host_, port, s->family, 0);
    int ok = 0;
    for (struct addrinfo *ai = res; ai; ai = ai->ai_next) {
        if (connect(s->fd, ai->ai_addr, (socklen_t)ai->ai_addrlen) == 0) {
            ok = 1;
            break;
        }
    }
    freeaddrinfo(res);
    if (!ok) {
        zap_net_os_panic("net: udp_connect failed");
    }
}

/* net.sendto(sock, data, host, port) -> int64 bytes sent. Send ONE datagram to
 * host:port. The payload is copied to malloc scratch up front so no GC pointer
 * is held across the resolve/send parks. Resolves constrained to the socket's
 * family; parks for writability on a would-block. A datagram is sent whole, so a
 * short sendto is a hard error, not a partial write to retry. */
int64_t zap_udp_sendto(void *sock_, void *data_, void *host_, int64_t port) {
    ZapSock *s = (ZapSock *)sock_;
    zap_fd_t fd = s->fd;
    void *pd = s->pd;
    const ZapStr *data = (const ZapStr *)data_;
    size_t len = (size_t)(data->len < 0 ? 0 : data->len);
    char *scratch = (char *)malloc(len + 1);
    if (!scratch) {
        zap_net_panic("net: out of memory");
        return 0;
    }
    if (len > 0) {
        memcpy(scratch, data->data, len);
    }
    /* Resolve after the payload is safely in malloc scratch (no GC pointer held
     * across getaddrinfo's blocking window). The non-raising variant lets us free
     * scratch before raising on a resolve failure. */
    int rc = 0, cancelled = 0;
    struct addrinfo *res = zap_udp_getaddr((const ZapStr *)host_, port, s->family, &rc, &cancelled);
    if (!res) {
        free(scratch);
        if (cancelled) {
            zap_raise(cancelled_exc());
            return 0;
        }
        zap_net_fail_gai("net: resolve failed", rc); /* #2394: gaierror, EAI code carried */
        return 0;
    }
    int initial = zap_io_status(pd, 0);
    if (initial) {
        free(scratch);
        freeaddrinfo(res);
        zap_io_panic(initial, "net: sendto failed");
        return 0;
    }
    ssize_t sent = -1;
    int hard_err = 0;
    for (struct addrinfo *ai = res; ai; ai = ai->ai_next) {
        for (;;) {
            int status = zap_io_status(pd, 0);
            if (status) {
                free(scratch);
                freeaddrinfo(res);
                zap_io_panic(status, "net: sendto failed");
                return 0;
            }
            ssize_t w = (ssize_t)sendto(fd, scratch, len, MSG_NOSIGNAL, ai->ai_addr,
                                        (socklen_t)ai->ai_addrlen);
            if (w >= 0) {
                sent = w;
                break;
            }
            int e = ZAP_SOCK_ERR();
            if (ZAP_SOCK_EINTR(e)) {
                continue;
            }
            if (ZAP_SOCK_WOULDBLOCK(e)) {
                int p = zap_sock_park(fd, pd, ZAP_POLL_WRITE, 0);
                if (p < 0) {
                    free(scratch);
                    freeaddrinfo(res);
                    zap_io_panic(p, "net: sendto failed");
                    return 0;
                }
                continue;
            }
            hard_err = 1; /* this address family/route failed; try the next ai */
            break;
        }
        if (sent >= 0) {
            break;
        }
    }
    free(scratch);
    freeaddrinfo(res);
    if (sent < 0) {
        zap_net_os_panic(hard_err ? "net: sendto failed" : "net: sendto: unresolved address");
        return 0;
    }
    return (int64_t)sent;
}

/* net.recvfrom(sock, n) -> (data, host, port). Receive ONE datagram (up to `n`
 * bytes; any excess is discarded, standard SOCK_DGRAM truncation) and report the
 * numeric sender address. Honors net.set_read_timeout / net.set_read_deadline
 * exactly as net.recv (same park path). A zero-length datagram is a valid empty
 * payload (not EOF); a socket closed under a parked recvfrom yields an empty
 * datagram with an empty host, mirroring net.recv's EOF. The scratch buffer is
 * malloc (lives across the park); the ZapStr payload, the numeric host and the
 * ZapDatagram are built only at the end with no park after. */
void *zap_udp_recvfrom(void *sock_, int64_t n) {
    ZapSock *s = (ZapSock *)sock_;
    zap_fd_t fd = s->fd;
    void *pd = s->pd;
    int64_t timeout_ms = s->read_timeout_ms;
    int64_t whole_deadline_ns =
        (s->read_deadline_ms > 0) ? zap_deadline_after_ms(s->read_deadline_ms) : 0;
    zap_net_check_recv_size(n);
    int initial = zap_io_status(pd, whole_deadline_ns);
    if (initial) {
        zap_io_panic(initial, "net: recvfrom failed");
        return NULL;
    }
    char *buf = (char *)malloc((size_t)n + 1);
    if (!buf) {
        zap_net_panic("net: out of memory");
        return NULL;
    }
    struct sockaddr_storage ss;
    memset(&ss, 0, sizeof ss);
    ssize_t got = 0;
    int have = 0; /* 0 until a datagram (possibly empty) is received */
    for (;;) {
        int status = zap_io_status(pd, whole_deadline_ns);
        if (status) {
            free(buf);
            zap_io_panic(status, "net: recvfrom failed");
            return NULL;
        }
        socklen_t slen = sizeof ss;
        ssize_t r = (ssize_t)recvfrom(fd, buf, (size_t)n, 0, (struct sockaddr *)&ss, &slen);
        if (r >= 0) {
            got = r;
            have = 1;
            break;
        }
        int e = ZAP_SOCK_ERR();
        if (ZAP_SOCK_EINTR(e)) {
            continue;
        }
        if (ZAP_SOCK_WOULDBLOCK(e)) {
            int p = zap_sock_park2(fd, pd, ZAP_POLL_READ, timeout_ms, whole_deadline_ns);
            if (p == -2 || p == -3) {
                free(buf);
                zap_io_panic(p, "net: recvfrom failed");
                return NULL;
            }
            if (p < 0) {
                got = 0;
                have = 0; /* closed under us -> empty datagram, empty host */
                break;
            }
            continue;
        }
        free(buf);
        zap_io_panic_errno(-1, "net: recvfrom failed", e); /* #2394 */
        return NULL;
    }

    /* Format the numeric sender address into a stack buffer (no allocation, no
     * park). getaddrinfo is not needed on the receive side. */
    char hostbuf[NI_MAXHOST];
    hostbuf[0] = '\0';
    int64_t sport = 0;
    if (have) {
        if (ss.ss_family == AF_INET6) {
            struct sockaddr_in6 *a6 = (struct sockaddr_in6 *)&ss;
            /* #1995: scope-id-preserving format for a link-local sender. */
            zap_net_format_host((struct sockaddr *)a6, (socklen_t)sizeof *a6, hostbuf,
                                sizeof hostbuf);
            sport = (int64_t)ntohs(a6->sin6_port);
        } else if (ss.ss_family == AF_INET) {
            struct sockaddr_in *a4 = (struct sockaddr_in *)&ss;
            inet_ntop(AF_INET, &a4->sin_addr, hostbuf, sizeof hostbuf);
            sport = (int64_t)ntohs(a4->sin_port);
        }
    }

    /* Build the GC results last, no park after (precise-Immix discipline): the
     * container first, then each field is filled from a fresh allocation and
     * stored immediately — the same order process.run uses for ZapProc. */
    ZapDatagram *out = (ZapDatagram *)zap_obj(&zap_desc_dgram);
    out->data = NULL;
    out->host = NULL;
    out->port = sport;
    out->data = (ZapStr *)zap_str_new(buf, (int64_t)got);
    free(buf);
    out->host = (ZapStr *)zap_str_new(hostbuf, (int64_t)strlen(hostbuf));
    zap_check_cancel();
    return out;
}

/* net.recvfrom field getters (infallible), unpacked into the (str, str, int64)
 * tuple by the lowerer. */
void *zap_udp_dgram_data(void *d_) { return ((ZapDatagram *)d_)->data; }
void *zap_udp_dgram_host(void *d_) { return ((ZapDatagram *)d_)->host; }
int64_t zap_udp_dgram_port(void *d_) { return ((ZapDatagram *)d_)->port; }

/* ===========================================================================
 * net: DNS resolution surface (ticket #992, epic #985). The name-resolution
 * primitives — forward (`lookup_host` + family-restricted `lookup_ipv4` /
 * `lookup_ipv6`) and reverse (`lookup_addr`) — so a program can resolve a name
 * to addresses itself (pre-resolve, cache, pick a family, health-check by IP)
 * instead of only resolving implicitly inside `net.connect`. Matches Python's
 * `socket.getaddrinfo` / `gethostbyname` and Go's `net.LookupHost` /
 * `LookupIP` / `LookupAddr`. The results are plain `list[str]` of numeric IPs
 * (forward) or hostnames (reverse), which the existing `net.connect(ip, port)`
 * / `net.connect_ip_deadline` consume directly — no opaque addrinfo handle.
 *
 * Real DNS can block, so every getaddrinfo/getnameinfo is bracketed by
 * enter/leave_blocking (the collector treats the thread as stopped); numeric
 * inputs resolve without network I/O. GC discipline: the C library's addrinfo
 * is malloc (never GC) and is consulted only before the GC list/strings are
 * built, so no GC pointer is held across the blocking window — the same shape
 * `fs.glob` uses to build a `list[str]`.
 * ========================================================================== */

/* net.lookup_host / lookup_ipv4 / lookup_ipv6 shared core: resolve `name` to a
 * list[str] of numeric IPs, restricted to `family` (AF_UNSPEC = both A + AAAA).
 * `ai_socktype = SOCK_STREAM` so each address appears once (not once per
 * socktype). Raises on a resolve failure. */
static void *zap_net_lookup_family(void *name_, int family) {
    const ZapStr *name = (const ZapStr *)name_;
    char *hz = zap_net_dupz(name);
    if (!hz) {
        zap_net_panic("net: out of memory");
        return NULL;
    }
    zap_net_startup();
    struct addrinfo hints;
    memset(&hints, 0, sizeof hints);
    hints.ai_family = family;
    hints.ai_socktype = SOCK_STREAM;
    struct addrinfo *res = NULL;
    zap_enter_blocking();
    int rc = getaddrinfo(hz, NULL, &hints, &res);
    zap_leave_blocking();
    free(hz);
    if (rc != 0) {
        zap_net_fail_gai("net: lookup failed", rc); /* #2394: gaierror, EAI code carried */
        return NULL;
    }
    if (g_is_cancelled()) {
        freeaddrinfo(res);
        zap_raise(cancelled_exc());
        return NULL;
    }
    void *out = zap_list_new();
    for (struct addrinfo *ai = res; ai; ai = ai->ai_next) {
        char ipbuf[NI_MAXHOST];
        ipbuf[0] = '\0';
        if (ai->ai_family == AF_INET6) {
            /* #1995: preserve a scope id (fe80::...%zone) a plain inet_ntop drops. */
            zap_net_format_host(ai->ai_addr, (socklen_t)ai->ai_addrlen, ipbuf, sizeof ipbuf);
        } else if (ai->ai_family == AF_INET) {
            inet_ntop(AF_INET, &((struct sockaddr_in *)ai->ai_addr)->sin_addr, ipbuf,
                      sizeof ipbuf);
        } else {
            continue;
        }
        zap_list_push_ptr(out, zap_str_new(ipbuf, (int64_t)strlen(ipbuf)));
    }
    freeaddrinfo(res);
    zap_check_cancel();
    return out;
}

/* net.lookup_host(name) -> list[str]. All addresses (A + AAAA). */
void *zap_net_lookup_host(void *name_) { return zap_net_lookup_family(name_, AF_UNSPEC); }

/* net.lookup_ipv4(name) -> list[str]. IPv4 (A) addresses only. */
void *zap_net_lookup_ipv4(void *name_) { return zap_net_lookup_family(name_, AF_INET); }

/* net.lookup_ipv6(name) -> list[str]. IPv6 (AAAA) addresses only. */
void *zap_net_lookup_ipv6(void *name_) { return zap_net_lookup_family(name_, AF_INET6); }

/* net.lookup_addr(ip) -> list[str]. Reverse (PTR) lookup of a numeric IP to its
 * hostname(s). A malformed (non-numeric) IP raises ValueError; an IP with no
 * reverse record yields an EMPTY list (not an error), so the common "no PTR"
 * case is distinguishable from a bad address. getnameinfo returns one canonical
 * name, so the list carries at most one entry (the `list[str]` shape still
 * mirrors Go's `LookupAddr`). */
void *zap_net_lookup_addr(void *ip_) {
    const ZapStr *ip = (const ZapStr *)ip_;
    char *ipz = zap_net_dupz(ip);
    if (!ipz) {
        zap_net_panic("net: out of memory");
        return NULL;
    }
    zap_net_startup();
    struct sockaddr_storage ss;
    memset(&ss, 0, sizeof ss);
    socklen_t sl = 0;
    unsigned char bin[16];
    if (inet_pton(AF_INET, ipz, bin) == 1) {
        struct sockaddr_in *a4 = (struct sockaddr_in *)&ss;
        a4->sin_family = AF_INET;
        memcpy(&a4->sin_addr, bin, 4);
        sl = (socklen_t)sizeof(struct sockaddr_in);
    } else if (inet_pton(AF_INET6, ipz, bin) == 1) {
        struct sockaddr_in6 *a6 = (struct sockaddr_in6 *)&ss;
        a6->sin6_family = AF_INET6;
        memcpy(&a6->sin6_addr, bin, 16);
        sl = (socklen_t)sizeof(struct sockaddr_in6);
    } else {
        free(ipz);
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_str_new("net: lookup_addr requires a numeric IP",
                                    sizeof("net: lookup_addr requires a numeric IP") - 1));
        return NULL;
    }
    free(ipz);
    char host[NI_MAXHOST];
    host[0] = '\0';
    zap_enter_blocking();
    int rc = getnameinfo((struct sockaddr *)&ss, sl, host, sizeof host, NULL, 0, NI_NAMEREQD);
    zap_leave_blocking();
    if (g_is_cancelled()) {
        zap_raise(cancelled_exc());
        return NULL;
    }
    int no_record = (rc == EAI_NONAME);
#ifdef EAI_NODATA
    no_record = no_record || (rc == EAI_NODATA);
#endif
    if (rc != 0 && !no_record) {
        zap_net_fail_gai("net: reverse lookup failed", rc); /* #2394: gaierror */
        return NULL;
    }
    void *out = zap_list_new();
    if (rc == 0) {
        zap_list_push_ptr(out, zap_str_new(host, (int64_t)strlen(host)));
    }
    zap_check_cancel();
    return out;
}

/* ===========================================================================
 * net: resolver & host helpers (ticket #1995, epic #2000). The host-name and
 * structured-resolution surface CPython's `socket` has but #992 left out:
 *   - gethostname() / getfqdn() — this machine's name.
 *   - getaddrinfo(host, port) -> list[(family, host, port)] — structured numeric
 *     resolution WITH ports, family as "ipv4"/"ipv6" (the #992 no-AF_*-constants
 *     style). Ordered list[tuple] (dict/set order is unspecified in Zap).
 *   - getnameinfo(ip, port) -> (host, service) — reverse of getaddrinfo.
 *   - getservbyname(name) / getservbyport(port) — the /etc/services name<->port
 *     map (revisits #992's deferral of service-name resolution).
 * Scope ids (fe80::1%en0) are preserved by zap_net_format_host, which #992's
 * lookup_host / lookup_ipv6 and the datagram receivers now route through.
 *
 * GC/park discipline as in #992: getaddrinfo/getnameinfo are bracketed by
 * enter/leave_blocking; the C addrinfo/servent are malloc/static (never GC) and
 * consulted only before the GC results are built, so no GC pointer is held across
 * the blocking window.
 * ========================================================================== */

/* net.gethostname() -> str. This machine's configured host name. */
void *zap_net_gethostname(void) {
    zap_net_startup();
    char buf[256];
    buf[0] = '\0';
    if (gethostname(buf, (int)sizeof buf) != 0) {
        zap_net_os_panic("net: gethostname failed");
        return NULL;
    }
    buf[sizeof buf - 1] = '\0'; /* gethostname may not NUL-terminate on truncation */
    return zap_str_new(buf, (int64_t)strlen(buf));
}

/* net.getfqdn() -> str. The fully-qualified domain name for this host: the
 * canonical name from resolving gethostname(), falling back to the bare host
 * name when there is no canonical record (CPython socket.getfqdn behaviour). */
void *zap_net_getfqdn(void) {
    zap_net_startup();
    char buf[256];
    buf[0] = '\0';
    if (gethostname(buf, (int)sizeof buf) != 0) {
        zap_net_os_panic("net: getfqdn failed");
        return NULL;
    }
    buf[sizeof buf - 1] = '\0';
    struct addrinfo hints;
    memset(&hints, 0, sizeof hints);
    hints.ai_family = AF_UNSPEC;
    hints.ai_socktype = SOCK_STREAM;
    hints.ai_flags = AI_CANONNAME;
    struct addrinfo *res = NULL;
    zap_enter_blocking();
    int rc = getaddrinfo(buf, NULL, &hints, &res);
    zap_leave_blocking();
    if (g_is_cancelled()) {
        if (res) {
            freeaddrinfo(res);
        }
        zap_raise(cancelled_exc());
        return NULL;
    }
    const char *fqdn = buf;
    if (rc == 0 && res && res->ai_canonname && res->ai_canonname[0] != '\0') {
        fqdn = res->ai_canonname;
    }
    void *out = zap_str_new(fqdn, (int64_t)strlen(fqdn)); /* copies before free */
    if (res) {
        freeaddrinfo(res);
    }
    zap_check_cancel();
    return out;
}

/* net.getaddrinfo(host, port) result handle: a flat array of resolved endpoints,
 * built once in the runtime and unpacked into a list[(family, host, port)] by the
 * lowerer (the http.req_headers count+getters pattern). ATOMIC (no GC pointers —
 * the host strings are C char and the getters build a fresh ZapStr each call);
 * the malloc'd entries are released by a finalizer. */
typedef struct {
    int family;            /* AF_INET / AF_INET6 */
    int64_t port;          /* host byte order */
    char host[NI_MAXHOST]; /* numeric, scope-id preserving */
} ZapAIEntry;

typedef struct {
    int64_t count;
    ZapAIEntry *entries; /* malloc; freed by the finalizer */
} ZapAddrInfo;

static const ZapTypeDesc zap_desc_addrinfo = {(int64_t)sizeof(ZapAddrInfo), ZAP_TD_ATOMIC, 0, NULL};

static void zap_net_addrinfo_finalize(void *obj, void *cd) {
    (void)cd;
    ZapAddrInfo *h = (ZapAddrInfo *)obj;
    if (h->entries) {
        free(h->entries);
        h->entries = NULL;
    }
}

/* net.getaddrinfo(host, port) -> list[(str family, str host, int64 port)].
 * `ai_socktype = SOCK_STREAM` so each address appears once (not once per socket
 * type), matching #992's lookup_host. An empty host resolves the loopback /
 * wildcard per the resolver; a numeric host resolves with no network. */
void *zap_net_getaddrinfo(void *host_, int64_t port) {
    const ZapStr *host = (const ZapStr *)host_;
    zap_net_check_port(port); /* #1981: 0..65535 */
    char *hz = NULL;
    if (host->len > 0) {
        zap_net_reject_embedded_nul(host);
        hz = zap_net_dupz(host);
        if (!hz) {
            zap_net_panic("net: out of memory");
            return NULL;
        }
    }
    zap_net_startup();
    struct addrinfo hints;
    memset(&hints, 0, sizeof hints);
    hints.ai_family = AF_UNSPEC;
    hints.ai_socktype = SOCK_STREAM;
    char portbuf[16];
    snprintf(portbuf, sizeof portbuf, "%ld", (long)port);
    struct addrinfo *res = NULL;
    zap_enter_blocking();
    int rc = getaddrinfo(hz, portbuf, &hints, &res);
    zap_leave_blocking();
    free(hz);
    if (rc != 0) {
        zap_net_fail_gai("net: getaddrinfo failed", rc); /* #2394: gaierror */
        return NULL;
    }
    if (g_is_cancelled()) {
        freeaddrinfo(res);
        zap_raise(cancelled_exc());
        return NULL;
    }
    int64_t n = 0;
    for (struct addrinfo *a = res; a; a = a->ai_next) {
        if (a->ai_family == AF_INET || a->ai_family == AF_INET6) {
            n++;
        }
    }
    ZapAIEntry *entries = NULL;
    if (n > 0) {
        entries = (ZapAIEntry *)calloc((size_t)n, sizeof(ZapAIEntry));
        if (!entries) {
            freeaddrinfo(res);
            zap_net_panic("net: out of memory");
            return NULL;
        }
    }
    int64_t i = 0;
    for (struct addrinfo *a = res; a; a = a->ai_next) {
        if (a->ai_family != AF_INET && a->ai_family != AF_INET6) {
            continue;
        }
        entries[i].family = a->ai_family;
        if (a->ai_family == AF_INET6) {
            zap_net_format_host(a->ai_addr, (socklen_t)a->ai_addrlen, entries[i].host,
                                sizeof entries[i].host);
            entries[i].port = (int64_t)ntohs(((struct sockaddr_in6 *)a->ai_addr)->sin6_port);
        } else {
            inet_ntop(AF_INET, &((struct sockaddr_in *)a->ai_addr)->sin_addr, entries[i].host,
                      sizeof entries[i].host);
            entries[i].port = (int64_t)ntohs(((struct sockaddr_in *)a->ai_addr)->sin_port);
        }
        i++;
    }
    freeaddrinfo(res);
    ZapAddrInfo *out = (ZapAddrInfo *)zap_obj(&zap_desc_addrinfo);
    out->count = n;         /* ATOMIC objects are not zeroed; init explicitly. */
    out->entries = entries; /* ATOMIC objects are not zeroed; init explicitly. */
    zap_gc_register_finalizer(out, zap_net_addrinfo_finalize, NULL);
    zap_check_cancel();
    return out;
}

/* Infallible getters unpacked by the lowerer into the (family, host, port) tuples.
 * The index is always in 0..count (the lowerer's counted loop). */
int64_t zap_net_ai_count(void *h_) { return ((ZapAddrInfo *)h_)->count; }
void *zap_net_ai_family(void *h_, int64_t i) {
    const ZapAIEntry *e = &((ZapAddrInfo *)h_)->entries[i];
    const char *f = (e->family == AF_INET6) ? "ipv6" : "ipv4";
    return zap_str_new(f, (int64_t)strlen(f));
}
void *zap_net_ai_host(void *h_, int64_t i) {
    const ZapAIEntry *e = &((ZapAddrInfo *)h_)->entries[i];
    return zap_str_new(e->host, (int64_t)strlen(e->host));
}
int64_t zap_net_ai_port(void *h_, int64_t i) { return ((ZapAddrInfo *)h_)->entries[i].port; }

/* net.getnameinfo(ip, port) result handle: the resolved (host, service) pair,
 * unpacked into a (str, str) tuple by the lowerer. Precise GC with two traced
 * string fields (the ZapUnixDatagram shape). */
typedef struct {
    ZapStr *host;
    ZapStr *service;
} ZapNameInfo;

static const int32_t zap_off_nameinfo[] = {(int32_t)offsetof(ZapNameInfo, host),
                                           (int32_t)offsetof(ZapNameInfo, service)};
static const ZapTypeDesc zap_desc_nameinfo = {(int64_t)sizeof(ZapNameInfo), ZAP_TD_PRECISE, 2,
                                              zap_off_nameinfo};

/* net.getnameinfo(ip, port) -> (host, service): resolve a numeric IP + port to a
 * host name and service name (reverse of getaddrinfo). A non-numeric IP raises
 * ValueError; a resolver failure raises OSError. */
void *zap_net_getnameinfo(void *ip_, int64_t port) {
    const ZapStr *ip = (const ZapStr *)ip_;
    zap_net_check_port(port);
    zap_net_reject_embedded_nul(ip);
    char *ipz = zap_net_dupz(ip);
    if (!ipz) {
        zap_net_panic("net: out of memory");
        return NULL;
    }
    zap_net_startup();
    struct sockaddr_storage ss;
    memset(&ss, 0, sizeof ss);
    socklen_t sl = 0;
    unsigned char bin[16];
    if (inet_pton(AF_INET, ipz, bin) == 1) {
        struct sockaddr_in *a4 = (struct sockaddr_in *)&ss;
        a4->sin_family = AF_INET;
        memcpy(&a4->sin_addr, bin, 4);
        a4->sin_port = htons((unsigned short)port);
        sl = (socklen_t)sizeof(struct sockaddr_in);
    } else if (inet_pton(AF_INET6, ipz, bin) == 1) {
        struct sockaddr_in6 *a6 = (struct sockaddr_in6 *)&ss;
        a6->sin6_family = AF_INET6;
        memcpy(&a6->sin6_addr, bin, 16);
        a6->sin6_port = htons((unsigned short)port);
        sl = (socklen_t)sizeof(struct sockaddr_in6);
    } else {
        free(ipz);
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_str_new("net: getnameinfo requires a numeric IP",
                                    sizeof("net: getnameinfo requires a numeric IP") - 1));
        return NULL;
    }
    free(ipz);
    char host[NI_MAXHOST];
    char serv[NI_MAXSERV];
    host[0] = '\0';
    serv[0] = '\0';
    zap_enter_blocking();
    int rc = getnameinfo((struct sockaddr *)&ss, sl, host, sizeof host, serv, sizeof serv, 0);
    zap_leave_blocking();
    if (g_is_cancelled()) {
        zap_raise(cancelled_exc());
        return NULL;
    }
    if (rc != 0) {
        zap_net_fail_gai("net: getnameinfo failed", rc); /* #2394: gaierror */
        return NULL;
    }
    /* Build the GC object last (precise-Immix discipline): both pointer fields
     * NULL first, then each filled from a fresh allocation and stored. */
    ZapNameInfo *out = (ZapNameInfo *)zap_obj(&zap_desc_nameinfo);
    out->host = NULL;
    out->service = NULL;
    out->host = (ZapStr *)zap_str_new(host, (int64_t)strlen(host));
    out->service = (ZapStr *)zap_str_new(serv, (int64_t)strlen(serv));
    zap_check_cancel();
    return out;
}

void *zap_net_ni_host(void *h_) { return ((ZapNameInfo *)h_)->host; }
void *zap_net_ni_service(void *h_) { return ((ZapNameInfo *)h_)->service; }

/* net.getservbyname(name) -> int64. The port for a service name (the /etc/services
 * map), e.g. "https" -> 443. An unknown service raises OSError. Checks both TCP
 * and UDP entries (proto = any). */
int64_t zap_net_getservbyname(void *name_) {
    const ZapStr *name = (const ZapStr *)name_;
    zap_net_reject_embedded_nul(name);
    char *nz = zap_net_dupz(name);
    if (!nz) {
        zap_net_panic("net: out of memory");
        return 0;
    }
    zap_net_startup();
    struct servent *se = getservbyname(nz, NULL);
    int64_t result = se ? (int64_t)ntohs((unsigned short)se->s_port) : -1;
    free(nz);
    if (result < 0) {
        zap_net_os_panic("net: unknown service name");
        return 0;
    }
    return result;
}

/* net.getservbyport(port) -> str. The canonical service name for a port, e.g.
 * 443 -> "https". An unmapped port raises OSError. */
void *zap_net_getservbyport(int64_t port) {
    zap_net_check_port(port);
    zap_net_startup();
    struct servent *se = getservbyport(htons((unsigned short)port), NULL);
    if (!se || !se->s_name) {
        zap_net_os_panic("net: unknown service port");
        return NULL;
    }
    return zap_str_new(se->s_name, (int64_t)strlen(se->s_name));
}

/* ===========================================================================
 * net: Unix domain sockets (AF_UNIX; ticket #993, epic #985). Local IPC over a
 * filesystem socket path — the transport Docker, systemd, local databases and
 * agent daemons speak. Stream sockets (`listen_unix` / `connect_unix`) mirror
 * the TCP server/client exactly and REUSE `net.accept` / `recv` / `send` /
 * `close_conn` / `close_listener` / the read deadlines unchanged (they drive the
 * `ZapSock` fd/pd). Datagram sockets (`unixgram_socket` / `unixgram_bind` /
 * `sendto_unix` / `recvfrom_unix`) mirror the #991 UDP paths but address peers by
 * path. Everything runs non-blocking on the netpoller, parking on a would-block,
 * exactly like the INET transports.
 *
 * POSIX-only: AF_UNIX `SOCK_DGRAM` does not exist on Windows and `SOCK_STREAM`
 * AF_UNIX there carries caveats, so the Windows build raises a clear "not
 * supported" error (peer credentials, abstract namespaces etc. are POSIX too).
 * ========================================================================== */
#if defined(ZAP_PLATFORM_POSIX)

/* Fill a sockaddr_un from a pathname. Returns the addrlen, or 0 when the path is
 * empty, too long for sun_path, or contains an embedded NUL (all ValueErrors in
 * the callers). Only filesystem pathnames are supported (not Linux abstract
 * names, whose leading NUL this rejects). */
static socklen_t zap_unix_fill(struct sockaddr_un *addr, const ZapStr *path) {
    size_t plen = (size_t)(path->len < 0 ? 0 : path->len);
    if (plen == 0 || plen >= sizeof(addr->sun_path)) {
        return 0;
    }
    if (memchr(path->data, '\0', plen)) {
        return 0;
    }
    memset(addr, 0, sizeof *addr);
    addr->sun_family = AF_UNIX;
    memcpy(addr->sun_path, path->data, plen);
    addr->sun_path[plen] = '\0';
    return (socklen_t)(offsetof(struct sockaddr_un, sun_path) + plen + 1);
}

static void zap_unix_bad_path(void) {
    zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                    zap_str_new("net: invalid unix socket path",
                                sizeof("net: invalid unix socket path") - 1));
}

/* net.listen_unix(path) -> listener. Bind a stream AF_UNIX socket to `path` and
 * listen. The path must not already exist (bind fails EADDRINUSE on a stale
 * socket file — remove it first, as in Python/Go). */
void *zap_net_listen_unix(void *path_) {
    struct sockaddr_un addr;
    socklen_t al = zap_unix_fill(&addr, (const ZapStr *)path_);
    if (al == 0) {
        zap_unix_bad_path();
        return NULL;
    }
    zap_fd_t fd = socket(AF_UNIX, SOCK_STREAM, 0);
    if (!ZAP_FD_VALID(fd)) {
        zap_net_os_panic("net: listen_unix failed");
        return NULL;
    }
    if (bind(fd, (struct sockaddr *)&addr, al) != 0 || listen(fd, 128) != 0) {
        zap_sock_close_fd(fd);
        zap_net_os_panic("net: listen_unix failed");
        return NULL;
    }
    ZapSock *s = zap_sock_wrap(fd);
    s->family = AF_UNIX;
    return s;
}

/* net.connect_unix(path) -> conn. Non-blocking AF_UNIX stream connect, parking
 * for writability on EINPROGRESS and checking SO_ERROR (a full listener backlog
 * is the usual would-block). */
void *zap_net_connect_unix(void *path_) {
    zap_check_cancel();
    struct sockaddr_un addr;
    socklen_t al = zap_unix_fill(&addr, (const ZapStr *)path_);
    if (al == 0) {
        zap_unix_bad_path();
        return NULL;
    }
    zap_fd_t fd = socket(AF_UNIX, SOCK_STREAM, 0);
    if (!ZAP_FD_VALID(fd)) {
        zap_net_os_panic("net: connect_unix failed");
        return NULL;
    }
    zap_sock_make_nonblocking(fd);
    void *pd = zap_netpoll_open((int64_t)fd);
    int ok = 0;
    int conn_errno = 0; /* #2394: the connect failure errno for the final panic */
    for (;;) {
        int rc = connect(fd, (struct sockaddr *)&addr, al);
        if (rc == 0) {
            ok = 1;
            break;
        }
        int e = ZAP_SOCK_ERR();
        if (ZAP_SOCK_EINTR(e)) {
            continue;
        }
        if (ZAP_SOCK_INPROGRESS(e) || ZAP_SOCK_ALREADY(e)) {
            int p = zap_sock_park(fd, pd, ZAP_POLL_WRITE, 0);
            if (p < 0) {
                break;
            }
            int soerr = 0;
            socklen_t sl = sizeof soerr;
            if (getsockopt(fd, SOL_SOCKET, SO_ERROR, (char *)&soerr, &sl) < 0 || soerr != 0) {
                if (soerr != 0) conn_errno = soerr;
                break;
            }
            ok = 1;
            break;
        }
        if (ZAP_SOCK_ISCONN(e)) {
            ok = 1;
        } else {
            conn_errno = e;
        }
        break;
    }
    if (!ok) {
        if (pd) {
            zap_netpoll_close(pd);
        }
        zap_sock_close_fd(fd);
        /* #2394: ECONNREFUSED -> ConnectionRefusedError; else OSError, errno set. */
        zap_net_fail_errno("net: connect_unix failed", conn_errno);
        return NULL;
    }
    ZapSock *s = (ZapSock *)zap_obj(&zap_desc_sock);
    s->kind = ZAP_CONN_PLAIN;
    s->fd = fd;
    s->pd = pd;
    s->read_timeout_ms = 0;
    s->read_deadline_ms = 0;
    s->family = AF_UNIX;
    s->ka_idle_ms = 0;
    s->ka_intvl_ms = 0;
    s->timeout_ms = 0;
    zap_gc_register_finalizer(s, zap_net_sock_finalize, NULL); /* #2397 */
    return s;
}

/* net.unixgram_socket() -> sock. An unbound AF_UNIX datagram socket. */
void *zap_net_unixgram_socket(void) {
    zap_fd_t fd = socket(AF_UNIX, SOCK_DGRAM, 0);
    if (!ZAP_FD_VALID(fd)) {
        zap_net_os_panic("net: unixgram_socket failed");
        return NULL;
    }
    ZapSock *s = zap_sock_wrap(fd);
    s->family = AF_UNIX;
    return s;
}

/* net.unixgram_bind(sock, path). Bind a datagram AF_UNIX socket to `path` so it
 * can receive (and so peers learn its address for replies). */
void zap_net_unixgram_bind(void *sock_, void *path_) {
    ZapSock *s = (ZapSock *)sock_;
    struct sockaddr_un addr;
    socklen_t al = zap_unix_fill(&addr, (const ZapStr *)path_);
    if (al == 0) {
        zap_unix_bad_path();
        return;
    }
    if (bind(s->fd, (struct sockaddr *)&addr, al) != 0) {
        zap_net_os_panic("net: unixgram_bind failed");
    }
}

/* net.sendto_unix(sock, data, path) -> int64 bytes sent. Send ONE datagram to a
 * path. Payload copied to malloc scratch before any park (GC discipline). */
int64_t zap_net_sendto_unix(void *sock_, void *data_, void *path_) {
    ZapSock *s = (ZapSock *)sock_;
    const ZapStr *data = (const ZapStr *)data_;
    size_t len = (size_t)(data->len < 0 ? 0 : data->len);
    struct sockaddr_un addr;
    socklen_t al = zap_unix_fill(&addr, (const ZapStr *)path_);
    if (al == 0) {
        zap_unix_bad_path();
        return 0;
    }
    char *scratch = (char *)malloc(len + 1);
    if (!scratch) {
        zap_net_panic("net: out of memory");
        return 0;
    }
    if (len > 0) {
        memcpy(scratch, data->data, len);
    }
    int initial = zap_io_status(s->pd, 0);
    if (initial) {
        free(scratch);
        zap_io_panic(initial, "net: sendto_unix failed");
        return 0;
    }
    ssize_t sent = -1;
    for (;;) {
        int status = zap_io_status(s->pd, 0);
        if (status) {
            free(scratch);
            zap_io_panic(status, "net: sendto_unix failed");
            return 0;
        }
        ssize_t w = (ssize_t)sendto(s->fd, scratch, len, MSG_NOSIGNAL,
                                    (struct sockaddr *)&addr, al);
        if (w >= 0) {
            sent = w;
            break;
        }
        int e = ZAP_SOCK_ERR();
        if (ZAP_SOCK_EINTR(e)) {
            continue;
        }
        if (ZAP_SOCK_WOULDBLOCK(e)) {
            int p = zap_sock_park(s->fd, s->pd, ZAP_POLL_WRITE, 0);
            if (p < 0) {
                free(scratch);
                zap_io_panic(p, "net: sendto_unix failed");
                return 0;
            }
            continue;
        }
        free(scratch);
        zap_net_os_panic("net: sendto_unix failed");
        return 0;
    }
    free(scratch);
    return (int64_t)sent;
}

/* The result of net.recvfrom_unix: one datagram's payload + the sender's bound
 * path ("" for an unbound/abstract sender). Precise GC (two pointer fields), the
 * same aggregate shape as ZapDatagram, unpacked into a (str, str) tuple. */
typedef struct {
    ZapStr *data;
    ZapStr *path;
} ZapUnixDatagram;

static const int32_t zap_off_unixdgram[] = {
    (int32_t)offsetof(ZapUnixDatagram, data),
    (int32_t)offsetof(ZapUnixDatagram, path),
};
static const ZapTypeDesc zap_desc_unixdgram = {(int64_t)sizeof(ZapUnixDatagram),
                                               ZAP_TD_PRECISE, 2, zap_off_unixdgram};

/* net.recvfrom_unix(sock, n) -> (data, path). Receive ONE datagram and report
 * the sender's bound pathname. Honors net.set_read_timeout / set_read_deadline,
 * exactly as net.recvfrom. A zero-length datagram is a valid empty payload; a
 * socket closed under a parked recvfrom yields an empty payload + empty path. */
void *zap_net_recvfrom_unix(void *sock_, int64_t n) {
    ZapSock *s = (ZapSock *)sock_;
    zap_fd_t fd = s->fd;
    void *pd = s->pd;
    int64_t timeout_ms = s->read_timeout_ms;
    int64_t whole_deadline_ns =
        (s->read_deadline_ms > 0) ? zap_deadline_after_ms(s->read_deadline_ms) : 0;
    zap_net_check_recv_size(n);
    int initial = zap_io_status(pd, whole_deadline_ns);
    if (initial) {
        zap_io_panic(initial, "net: recvfrom_unix failed");
        return NULL;
    }
    char *buf = (char *)malloc((size_t)n + 1);
    if (!buf) {
        zap_net_panic("net: out of memory");
        return NULL;
    }
    struct sockaddr_un src;
    memset(&src, 0, sizeof src);
    ssize_t got = 0;
    int have = 0;
    socklen_t slen = 0;
    for (;;) {
        int status = zap_io_status(pd, whole_deadline_ns);
        if (status) {
            free(buf);
            zap_io_panic(status, "net: recvfrom_unix failed");
            return NULL;
        }
        slen = (socklen_t)sizeof src;
        ssize_t r =
            (ssize_t)recvfrom(fd, buf, (size_t)n, 0, (struct sockaddr *)&src, &slen);
        if (r >= 0) {
            got = r;
            have = 1;
            break;
        }
        int e = ZAP_SOCK_ERR();
        if (ZAP_SOCK_EINTR(e)) {
            continue;
        }
        if (ZAP_SOCK_WOULDBLOCK(e)) {
            int p = zap_sock_park2(fd, pd, ZAP_POLL_READ, timeout_ms, whole_deadline_ns);
            if (p == -2 || p == -3) {
                free(buf);
                zap_io_panic(p, "net: recvfrom_unix failed");
                return NULL;
            }
            if (p < 0) {
                got = 0;
                have = 0;
                break;
            }
            continue;
        }
        free(buf);
        zap_io_panic_errno(-1, "net: recvfrom_unix failed", e); /* #2394 */
        return NULL;
    }

    /* The sender's pathname: present only when the address carries more than the
     * family (a bound pathname socket); unbound/abstract senders give "". */
    int64_t pathlen = 0;
    if (have && (size_t)slen > offsetof(struct sockaddr_un, sun_path) &&
        src.sun_path[0] != '\0') {
        pathlen = (int64_t)strnlen(src.sun_path, sizeof src.sun_path);
    }

    ZapUnixDatagram *out = (ZapUnixDatagram *)zap_obj(&zap_desc_unixdgram);
    out->data = NULL;
    out->path = NULL;
    out->data = (ZapStr *)zap_str_new(buf, (int64_t)got);
    free(buf);
    out->path = (ZapStr *)zap_str_new(src.sun_path, pathlen);
    zap_check_cancel();
    return out;
}

void *zap_net_unixdgram_data(void *d_) { return ((ZapUnixDatagram *)d_)->data; }
void *zap_net_unixdgram_path(void *d_) { return ((ZapUnixDatagram *)d_)->path; }

#else /* !ZAP_PLATFORM_POSIX: AF_UNIX is POSIX-only. */

static void zap_unix_unsupported(void) {
    zap_net_panic("net: Unix domain sockets are not supported on this platform");
}
void *zap_net_listen_unix(void *path_) {
    (void)path_;
    zap_unix_unsupported();
    return NULL;
}
void *zap_net_connect_unix(void *path_) {
    (void)path_;
    zap_unix_unsupported();
    return NULL;
}
void *zap_net_unixgram_socket(void) {
    zap_unix_unsupported();
    return NULL;
}
void zap_net_unixgram_bind(void *sock_, void *path_) {
    (void)sock_;
    (void)path_;
    zap_unix_unsupported();
}
int64_t zap_net_sendto_unix(void *sock_, void *data_, void *path_) {
    (void)sock_;
    (void)data_;
    (void)path_;
    zap_unix_unsupported();
    return 0;
}
void *zap_net_recvfrom_unix(void *sock_, int64_t n) {
    (void)sock_;
    (void)n;
    zap_unix_unsupported();
    return NULL;
}
void *zap_net_unixdgram_data(void *d_) {
    (void)d_;
    return NULL;
}
void *zap_net_unixdgram_path(void *d_) {
    (void)d_;
    return NULL;
}

#endif /* ZAP_PLATFORM_POSIX */


/* ===========================================================================
 * net: socket options (ticket #994, epic #985). Named setters/getters over the
 * common socket options, in the same explicit-name style as the rest of `net`
 * (Zap exposes no SOL_SOCKET / SO_* / level constants): address reuse, Nagle
 * (TCP_NODELAY), keepalive, and send/receive buffer sizes. setsockopt /
 * getsockopt are portable (Winsock has the same SO_* / TCP_NODELAY), so these
 * are not platform-guarded — except SO_REUSEPORT, which does not exist
 * everywhere. A setsockopt/getsockopt failure (e.g. a TCP-only option on a
 * non-TCP socket) raises a catchable error. Set address/reuse options on an
 * unbound socket (e.g. net.udp_socket) before net.*_bind; buffer sizes and
 * TCP_NODELAY apply to an established connection. The OS may round or double a
 * requested buffer size, so a getter can report more than was set.
 * ========================================================================== */

static void zap_net_setopt_int(void *sock_, int level, int opt, int val, const char *what) {
    ZapSock *s = (ZapSock *)sock_;
    if (setsockopt(s->fd, level, opt, (const char *)&val, (socklen_t)sizeof val) != 0) {
        zap_net_os_panic(what);
    }
}

static int64_t zap_net_getopt_int(void *sock_, int level, int opt, const char *what) {
    ZapSock *s = (ZapSock *)sock_;
    int val = 0;
    socklen_t sl = (socklen_t)sizeof val;
    if (getsockopt(s->fd, level, opt, (char *)&val, &sl) != 0) {
        zap_net_os_panic(what);
        return 0;
    }
    return (int64_t)val;
}

/* net.set_reuseaddr(sock, on) — SO_REUSEADDR (prompt listener rebind). */
void zap_net_set_reuseaddr(void *s, int64_t on) {
    zap_net_setopt_int(s, SOL_SOCKET, SO_REUSEADDR, on != 0, "net: set_reuseaddr failed");
}

/* net.set_reuseport(sock, on) — SO_REUSEPORT (load-balance across listeners).
 * Not available on every platform; raises there. */
void zap_net_set_reuseport(void *s, int64_t on) {
#ifdef SO_REUSEPORT
    zap_net_setopt_int(s, SOL_SOCKET, SO_REUSEPORT, on != 0, "net: set_reuseport failed");
#else
    (void)s;
    (void)on;
    zap_net_panic("net: SO_REUSEPORT is not supported on this platform");
#endif
}

/* net.set_nodelay(sock, on) — TCP_NODELAY (disable Nagle, low-latency). */
void zap_net_set_nodelay(void *s, int64_t on) {
    zap_net_setopt_int(s, IPPROTO_TCP, TCP_NODELAY, on != 0, "net: set_nodelay failed");
}

/* net.set_keepalive(sock, on) — SO_KEEPALIVE (idle-connection health probes). */
void zap_net_set_keepalive(void *s, int64_t on) {
    zap_net_setopt_int(s, SOL_SOCKET, SO_KEEPALIVE, on != 0, "net: set_keepalive failed");
}

/* net.set_recv_buffer(sock, nbytes) — SO_RCVBUF. */
void zap_net_set_recv_buffer(void *s, int64_t n) {
    zap_net_check_buffer_size(n); /* #1981: reject negative / out-of-int-range */
    zap_net_setopt_int(s, SOL_SOCKET, SO_RCVBUF, (int)n, "net: set_recv_buffer failed");
}

/* net.set_send_buffer(sock, nbytes) — SO_SNDBUF. */
void zap_net_set_send_buffer(void *s, int64_t n) {
    zap_net_check_buffer_size(n); /* #1981: reject negative / out-of-int-range */
    zap_net_setopt_int(s, SOL_SOCKET, SO_SNDBUF, (int)n, "net: set_send_buffer failed");
}

/* net.get_nodelay(sock) -> bool (TCP_NODELAY). */
int64_t zap_net_get_nodelay(void *s) {
    return zap_net_getopt_int(s, IPPROTO_TCP, TCP_NODELAY, "net: get_nodelay failed") != 0;
}

/* net.get_keepalive(sock) -> bool (SO_KEEPALIVE). */
int64_t zap_net_get_keepalive(void *s) {
    return zap_net_getopt_int(s, SOL_SOCKET, SO_KEEPALIVE, "net: get_keepalive failed") != 0;
}

/* net.get_recv_buffer(sock) -> int64 (SO_RCVBUF; the OS value, possibly rounded
 * up or doubled from what was set). */
int64_t zap_net_get_recv_buffer(void *s) {
    return zap_net_getopt_int(s, SOL_SOCKET, SO_RCVBUF, "net: get_recv_buffer failed");
}

/* net.get_send_buffer(sock) -> int64 (SO_SNDBUF). */
int64_t zap_net_get_send_buffer(void *s) {
    return zap_net_getopt_int(s, SOL_SOCKET, SO_SNDBUF, "net: get_send_buffer failed");
}

/* ===========================================================================
 * net: more socket options (ticket #1993, follow-up to #994). Broadcast permit
 * (SO_BROADCAST), SO_LINGER (abortive/bounded close), IPV6_V6ONLY (dual-stack
 * control at any time), the unicast TTL / hop limit (IP_TTL / IPV6_UNICAST_HOPS),
 * and the reuse getters #994 left out — all in the same explicit named set_/get_
 * style (Zap exposes no SO_* / level constants). A setsockopt/getsockopt failure
 * (e.g. a v6-only option on a v4 socket) raises a catchable error.
 * ========================================================================== */

/* The socket's address family, read from the kernel via getsockname rather than
 * the handle's cached `family`: TCP stream sockets leave `family` at AF_UNSPEC
 * (only the datagram constructors set it), so the cache cannot drive IP_TTL vs
 * IPV6_UNICAST_HOPS dispatch. Falls back to the cached family if getsockname
 * fails. */
static int zap_sock_domain(void *sock_) {
    ZapSock *s = (ZapSock *)sock_;
    struct sockaddr_storage ss;
    socklen_t sl = (socklen_t)sizeof ss;
    if (getsockname(s->fd, (struct sockaddr *)&ss, &sl) == 0) {
        return ss.ss_family;
    }
    return s->family;
}

static void zap_net_opt_range_error(const char *msg) {
    zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(msg, (int64_t)strlen(msg)));
}

/* net.set_broadcast(sock, on) — SO_BROADCAST (permit UDP broadcast sends, which
 * the kernel refuses by default). net.get_broadcast(sock) -> bool. */
void zap_net_set_broadcast(void *s, int64_t on) {
    zap_net_setopt_int(s, SOL_SOCKET, SO_BROADCAST, on != 0, "net: set_broadcast failed");
}
int64_t zap_net_get_broadcast(void *s) {
    return zap_net_getopt_int(s, SOL_SOCKET, SO_BROADCAST, "net: get_broadcast failed") != 0;
}

/* net.set_linger(sock, seconds) — SO_LINGER. `seconds < 0` turns lingering OFF
 * (the default: close returns at once, the kernel flushes in the background).
 * `seconds >= 0` turns it ON with that timeout: close blocks until the data is
 * acknowledged or the timer expires, and `seconds == 0` makes close ABORTIVE (an
 * RST, no TIME_WAIT). net.get_linger(sock) -> int64 (-1 when off, else the
 * timeout seconds). */
void zap_net_set_linger(void *sock_, int64_t seconds) {
    ZapSock *s = (ZapSock *)sock_;
    struct linger lg;
    memset(&lg, 0, sizeof lg);
    if (seconds < 0) {
        lg.l_onoff = 0;
        lg.l_linger = 0;
    } else {
        if (seconds > 0x7fff) {
            seconds = 0x7fff; /* l_linger is a short on some platforms */
        }
        lg.l_onoff = 1;
        lg.l_linger = (int)seconds;
    }
    if (setsockopt(s->fd, SOL_SOCKET, SO_LINGER, (const char *)&lg, (socklen_t)sizeof lg) != 0) {
        zap_net_os_panic("net: set_linger failed");
    }
}
int64_t zap_net_get_linger(void *sock_) {
    ZapSock *s = (ZapSock *)sock_;
    struct linger lg;
    memset(&lg, 0, sizeof lg);
    socklen_t sl = (socklen_t)sizeof lg;
    if (getsockopt(s->fd, SOL_SOCKET, SO_LINGER, (char *)&lg, &sl) != 0) {
        zap_net_os_panic("net: get_linger failed");
        return 0;
    }
    return lg.l_onoff ? (int64_t)lg.l_linger : -1;
}

/* net.set_v6only(sock, on) / get_v6only(sock) — IPV6_V6ONLY. On an IPv6 socket,
 * whether it is restricted to IPv6 (True) or accepts IPv4-mapped peers too
 * (False, dual-stack). Creation-time control is net.listen(dualstack=); this is
 * the standalone option (e.g. before net.udp_bind on an IPv6 datagram socket). */
void zap_net_set_v6only(void *s, int64_t on) {
    zap_net_setopt_int(s, IPPROTO_IPV6, IPV6_V6ONLY, on != 0, "net: set_v6only failed");
}
int64_t zap_net_get_v6only(void *s) {
    return zap_net_getopt_int(s, IPPROTO_IPV6, IPV6_V6ONLY, "net: get_v6only failed") != 0;
}

/* net.set_ttl(sock, hops) / get_ttl(sock) — the UNICAST TTL (IPv4 IP_TTL) or hop
 * limit (IPv6 IPV6_UNICAST_HOPS), 0..255: how many routers an ordinary (non-
 * multicast) datagram/segment may cross. Family-dispatched on the kernel's view
 * of the socket (works on a TCP socket, whose cached family is AF_UNSPEC). The
 * multicast counterpart is net.set_multicast_ttl. */
void zap_net_set_ttl(void *sock_, int64_t hops) {
    if (hops < 0 || hops > 255) {
        zap_net_opt_range_error("net: ttl must be 0..255");
        return;
    }
    int fam = zap_sock_domain(sock_);
    if (fam == AF_INET6) {
        zap_net_setopt_int(sock_, IPPROTO_IPV6, IPV6_UNICAST_HOPS, (int)hops, "net: set_ttl failed");
    } else if (fam == AF_INET) {
        zap_net_setopt_int(sock_, IPPROTO_IP, IP_TTL, (int)hops, "net: set_ttl failed");
    } else {
        zap_net_opt_range_error("net: set_ttl requires an IPv4/IPv6 socket");
    }
}
int64_t zap_net_get_ttl(void *sock_) {
    int fam = zap_sock_domain(sock_);
    if (fam == AF_INET6) {
        return zap_net_getopt_int(sock_, IPPROTO_IPV6, IPV6_UNICAST_HOPS, "net: get_ttl failed");
    } else if (fam == AF_INET) {
        return zap_net_getopt_int(sock_, IPPROTO_IP, IP_TTL, "net: get_ttl failed");
    }
    zap_net_opt_range_error("net: get_ttl requires an IPv4/IPv6 socket");
    return 0;
}

/* The reuse getters #994 omitted. net.get_reuseaddr(sock) -> bool. */
int64_t zap_net_get_reuseaddr(void *s) {
    return zap_net_getopt_int(s, SOL_SOCKET, SO_REUSEADDR, "net: get_reuseaddr failed") != 0;
}
/* net.get_reuseport(sock) -> bool. Raises where SO_REUSEPORT is unsupported. */
int64_t zap_net_get_reuseport(void *s) {
#ifdef SO_REUSEPORT
    return zap_net_getopt_int(s, SOL_SOCKET, SO_REUSEPORT, "net: get_reuseport failed") != 0;
#else
    (void)s;
    zap_net_panic("net: SO_REUSEPORT is not supported on this platform");
    return 0;
#endif
}

/* ===========================================================================
 * net: TCP keepalive interval tuning (ticket #1141, follow-up to #994). #994's
 * `set_keepalive` only toggles SO_KEEPALIVE on/off, leaving the probe timing at
 * the OS default (often a ~2h idle on Linux). These tune the idle time before
 * the first probe, the interval between probes, and the probe count before the
 * connection is dropped — in seconds / count, matching the POSIX knobs. Call
 * `net.set_keepalive(sock, True)` first for them to take effect.
 *
 * POSIX uses the per-knob setsockopt options: the idle-time option differs by OS
 * (Linux TCP_KEEPIDLE vs macOS/BSD TCP_KEEPALIVE, both seconds), interval and
 * count are TCP_KEEPINTVL / TCP_KEEPCNT. Windows (I#1157) has no per-knob options
 * and no probe-count knob: idle + interval are set TOGETHER, in milliseconds, via
 * the SIO_KEEPALIVE_VALS ioctl (which also turns keepalive on), so the two setters
 * each stash their value on the handle and re-apply both; `set_keepalive_count`
 * and all three getters raise a catchable "not supported" error there. A knob a
 * platform does not expose at all raises likewise. A non-positive value is a
 * ValueError.
 * ========================================================================== */

/* The idle-before-first-probe option: TCP_KEEPIDLE on Linux, TCP_KEEPALIVE on
 * macOS/BSD (both take seconds). */
#if defined(TCP_KEEPIDLE)
#define ZAP_TCP_KEEPIDLE TCP_KEEPIDLE
#elif defined(TCP_KEEPALIVE)
#define ZAP_TCP_KEEPIDLE TCP_KEEPALIVE
#endif

#if defined(ZAP_PLATFORM_WINDOWS)
/* Re-apply both keepalive times via SIO_KEEPALIVE_VALS (I#1157). Windows couples
 * the idle time and the inter-probe interval in one ioctl and has no count knob;
 * `onoff = 1` also enables keepalive. An unset (0) value uses the Windows default
 * (7200000 ms idle / 1000 ms interval), so setting one does not clobber the other.
 * Raises on failure (e.g. called on an unconnected socket). */
static void zap_net_win_apply_keepalive(ZapSock *s, const char *what) {
    struct tcp_keepalive ka;
    ka.onoff = 1;
    ka.keepalivetime = (u_long)(s->ka_idle_ms > 0 ? s->ka_idle_ms : 7200000);
    ka.keepaliveinterval = (u_long)(s->ka_intvl_ms > 0 ? s->ka_intvl_ms : 1000);
    DWORD out = 0;
    if (WSAIoctl(s->fd, SIO_KEEPALIVE_VALS, &ka, (DWORD)sizeof ka, NULL, 0, &out, NULL,
                 NULL) != 0) {
        zap_net_os_panic(what);
    }
}
#endif

static void zap_net_keepalive_check_positive(int64_t v) {
    if (v <= 0) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_str_new("net: keepalive value must be positive",
                                    sizeof("net: keepalive value must be positive") - 1));
    }
}

/* net.set_keepalive_idle(sock, seconds) — seconds a connection may be idle before
 * the first keepalive probe. */
void zap_net_set_keepalive_idle(void *s, int64_t seconds) {
    zap_net_keepalive_check_positive(seconds);
#if defined(ZAP_PLATFORM_WINDOWS)
    ZapSock *sk = (ZapSock *)s;
    sk->ka_idle_ms = seconds * 1000;
    zap_net_win_apply_keepalive(sk, "net: set_keepalive_idle failed");
#elif defined(ZAP_TCP_KEEPIDLE)
    zap_net_setopt_int(s, IPPROTO_TCP, ZAP_TCP_KEEPIDLE, (int)seconds,
                       "net: set_keepalive_idle failed");
#else
    (void)s;
    zap_net_panic("net: keepalive idle tuning is not supported on this platform");
#endif
}

/* net.set_keepalive_interval(sock, seconds) — seconds between probes. */
void zap_net_set_keepalive_interval(void *s, int64_t seconds) {
    zap_net_keepalive_check_positive(seconds);
#if defined(ZAP_PLATFORM_WINDOWS)
    ZapSock *sk = (ZapSock *)s;
    sk->ka_intvl_ms = seconds * 1000;
    zap_net_win_apply_keepalive(sk, "net: set_keepalive_interval failed");
#elif defined(TCP_KEEPINTVL)
    zap_net_setopt_int(s, IPPROTO_TCP, TCP_KEEPINTVL, (int)seconds,
                       "net: set_keepalive_interval failed");
#else
    (void)s;
    zap_net_panic("net: keepalive interval tuning is not supported on this platform");
#endif
}

/* net.set_keepalive_count(sock, count) — failed probes before the connection is
 * dropped. Windows has no count knob (SIO_KEEPALIVE_VALS) -> raises. */
void zap_net_set_keepalive_count(void *s, int64_t count) {
    zap_net_keepalive_check_positive(count);
#if defined(ZAP_PLATFORM_WINDOWS)
    (void)s;
    zap_net_panic("net: keepalive probe count is not supported on this platform");
#elif defined(TCP_KEEPCNT)
    zap_net_setopt_int(s, IPPROTO_TCP, TCP_KEEPCNT, (int)count,
                       "net: set_keepalive_count failed");
#else
    (void)s;
    zap_net_panic("net: keepalive count tuning is not supported on this platform");
#endif
}

/* net.get_keepalive_idle(sock) -> int64 seconds. Windows has no symmetric read
 * for the SIO_KEEPALIVE_VALS settings -> raises. */
int64_t zap_net_get_keepalive_idle(void *s) {
#if defined(ZAP_PLATFORM_WINDOWS)
    (void)s;
    zap_net_panic("net: reading keepalive timing is not supported on this platform");
    return 0;
#elif defined(ZAP_TCP_KEEPIDLE)
    return zap_net_getopt_int(s, IPPROTO_TCP, ZAP_TCP_KEEPIDLE, "net: get_keepalive_idle failed");
#else
    (void)s;
    zap_net_panic("net: keepalive idle tuning is not supported on this platform");
    return 0;
#endif
}

/* net.get_keepalive_interval(sock) -> int64 seconds. */
int64_t zap_net_get_keepalive_interval(void *s) {
#if defined(ZAP_PLATFORM_WINDOWS)
    (void)s;
    zap_net_panic("net: reading keepalive timing is not supported on this platform");
    return 0;
#elif defined(TCP_KEEPINTVL)
    return zap_net_getopt_int(s, IPPROTO_TCP, TCP_KEEPINTVL, "net: get_keepalive_interval failed");
#else
    (void)s;
    zap_net_panic("net: keepalive interval tuning is not supported on this platform");
    return 0;
#endif
}

/* net.get_keepalive_count(sock) -> int64. */
int64_t zap_net_get_keepalive_count(void *s) {
#if defined(ZAP_PLATFORM_WINDOWS)
    (void)s;
    zap_net_panic("net: keepalive probe count is not supported on this platform");
    return 0;
#elif defined(TCP_KEEPCNT)
    return zap_net_getopt_int(s, IPPROTO_TCP, TCP_KEEPCNT, "net: get_keepalive_count failed");
#else
    (void)s;
    zap_net_panic("net: keepalive count tuning is not supported on this platform");
    return 0;
#endif
}

/* ===========================================================================
 * net: UDP multicast (ticket #1142, follow-up to #991/#994). Join/leave a
 * multicast group and the senders' TTL / loopback options, family-dispatched on
 * the socket's AF_INET / AF_INET6 (the #991 explicit-family model): the group
 * literal must parse in the socket's family. The default interface is used
 * (an explicit-interface argument is a follow-up). A malformed group or an
 * out-of-range TTL is a ValueError; a setsockopt failure (e.g. no multicast
 * route) is a catchable error.
 *
 * Membership uses the structured ip_mreq / ipv6_mreq options. The IPv4 TTL /
 * loopback scalars want a u_char on POSIX (BSD/macOS require it; Linux accepts
 * it) and a DWORD on Windows; the IPv6 hops / loopback want an int everywhere.
 * ========================================================================== */

static void zap_net_mcast_value_error(const char *msg) {
    zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(msg, (int64_t)strlen(msg)));
}

/* Join (opt4=IP_ADD_MEMBERSHIP / opt6=IPV6_JOIN_GROUP) or leave
 * (IP_DROP_MEMBERSHIP / IPV6_LEAVE_GROUP) a group. `iface` selects the interface
 * (#1993): for IPv4 it is a numeric local interface address (e.g. "10.0.0.2");
 * for IPv6 it is an interface NAME (e.g. "en0"), resolved to its index. A NULL or
 * empty `iface` uses the default interface. */
static void zap_net_mcast_membership(void *sock_, void *group_, const char *iface, int opt4,
                                     int opt6, const char *what) {
    ZapSock *s = (ZapSock *)sock_;
    char *gz = zap_net_dupz((const ZapStr *)group_);
    if (!gz) {
        zap_net_panic("net: out of memory");
        return;
    }
    int have_iface = iface && iface[0] != '\0';
    int rc;
    if (s->family == AF_INET) {
        struct ip_mreq mreq;
        memset(&mreq, 0, sizeof mreq);
        if (inet_pton(AF_INET, gz, &mreq.imr_multiaddr) != 1) {
            free(gz);
            zap_net_mcast_value_error("net: invalid IPv4 multicast group");
            return;
        }
        if (have_iface) {
            if (inet_pton(AF_INET, iface, &mreq.imr_interface) != 1) {
                free(gz);
                zap_net_mcast_value_error("net: multicast interface must be a numeric IPv4 address");
                return;
            }
        } else {
            mreq.imr_interface.s_addr = htonl(INADDR_ANY);
        }
        rc = setsockopt(s->fd, IPPROTO_IP, opt4, (const char *)&mreq, (socklen_t)sizeof mreq);
    } else if (s->family == AF_INET6) {
        struct ipv6_mreq mreq;
        memset(&mreq, 0, sizeof mreq);
        if (inet_pton(AF_INET6, gz, &mreq.ipv6mr_multiaddr) != 1) {
            free(gz);
            zap_net_mcast_value_error("net: invalid IPv6 multicast group");
            return;
        }
        if (have_iface) {
#if defined(ZAP_PLATFORM_POSIX)
            /* `if_nametoindex` lives in <net/if.h> and links with libc on POSIX; on
             * Windows it needs iphlpapi, which the runtime does not link, so the
             * IPv6 interface-by-name selection is a documented platform gap there
             * (the default interface still works). */
            unsigned int idx = if_nametoindex(iface);
            if (idx == 0) {
                free(gz);
                zap_net_mcast_value_error("net: unknown IPv6 multicast interface name");
                return;
            }
            mreq.ipv6mr_interface = idx;
#else
            free(gz);
            zap_net_panic(
                "net: selecting an IPv6 multicast interface by name is not supported on this platform");
            return;
#endif
        } else {
            mreq.ipv6mr_interface = 0; /* default interface */
        }
        rc = setsockopt(s->fd, IPPROTO_IPV6, opt6, (const char *)&mreq, (socklen_t)sizeof mreq);
    } else {
        free(gz);
        zap_net_mcast_value_error("net: multicast requires an IPv4/IPv6 UDP socket");
        return;
    }
    free(gz);
    if (rc != 0) {
        zap_net_os_panic(what);
    }
}

/* net.join_multicast(sock, group, interface="") — #1993 adds the optional
 * interface selector (numeric IPv4 address, or an IPv6 interface name). */
void zap_net_join_multicast(void *s, void *g, void *iface_) {
    const ZapStr *iface = (const ZapStr *)iface_;
    if (iface && iface->len > 0) {
        zap_net_reject_embedded_nul(iface);
        char *iz = zap_net_dupz(iface);
        if (!iz) {
            zap_net_panic("net: out of memory");
            return;
        }
        /* zap_net_mcast_membership can raise (longjmp) on a bad group/iface, which
         * would leak iz — copy into a stack buffer first (an interface spec fits in
         * INET6_ADDRSTRLEN for a v4 address or IF_NAMESIZE for a v6 name). */
        char ibuf[INET6_ADDRSTRLEN + IF_NAMESIZE + 1];
        size_t ilen = strlen(iz);
        if (ilen >= sizeof ibuf) {
            free(iz);
            zap_net_mcast_value_error("net: multicast interface specifier too long");
            return;
        }
        memcpy(ibuf, iz, ilen + 1);
        free(iz);
        zap_net_mcast_membership(s, g, ibuf, IP_ADD_MEMBERSHIP, IPV6_JOIN_GROUP,
                                 "net: join_multicast failed");
        return;
    }
    zap_net_mcast_membership(s, g, NULL, IP_ADD_MEMBERSHIP, IPV6_JOIN_GROUP,
                             "net: join_multicast failed");
}

/* net.leave_multicast(sock, group) — on the default interface. */
void zap_net_leave_multicast(void *s, void *g) {
    zap_net_mcast_membership(s, g, NULL, IP_DROP_MEMBERSHIP, IPV6_LEAVE_GROUP,
                             "net: leave_multicast failed");
}

/* net.set_multicast_if(sock, interface) — the OUTGOING interface for multicast
 * sends (IP_MULTICAST_IF / IPV6_MULTICAST_IF). IPv4 takes a numeric local
 * interface address; IPv6 takes an interface name (resolved to its index). */
void zap_net_set_multicast_if(void *sock_, void *iface_) {
    ZapSock *s = (ZapSock *)sock_;
    const ZapStr *iface = (const ZapStr *)iface_;
    if (!iface || iface->len == 0) {
        zap_net_mcast_value_error("net: set_multicast_if requires an interface");
        return;
    }
    zap_net_reject_embedded_nul(iface);
    char iz[INET6_ADDRSTRLEN + IF_NAMESIZE + 1];
    if ((size_t)iface->len >= sizeof iz) {
        zap_net_mcast_value_error("net: multicast interface specifier too long");
        return;
    }
    memcpy(iz, iface->data, (size_t)iface->len);
    iz[iface->len] = '\0';
    if (s->family == AF_INET) {
        struct in_addr ia;
        memset(&ia, 0, sizeof ia);
        if (inet_pton(AF_INET, iz, &ia) != 1) {
            zap_net_mcast_value_error("net: multicast interface must be a numeric IPv4 address");
            return;
        }
        if (setsockopt(s->fd, IPPROTO_IP, IP_MULTICAST_IF, (const char *)&ia, (socklen_t)sizeof ia) !=
            0) {
            zap_net_os_panic("net: set_multicast_if failed");
        }
    } else if (s->family == AF_INET6) {
#if defined(ZAP_PLATFORM_POSIX)
        /* `if_nametoindex` needs iphlpapi on Windows, which the runtime does not
         * link, so IPv6 interface selection by name is POSIX-only (see
         * zap_net_mcast_membership). */
        unsigned int idx = if_nametoindex(iz);
        if (idx == 0) {
            zap_net_mcast_value_error("net: unknown IPv6 multicast interface name");
            return;
        }
        if (setsockopt(s->fd, IPPROTO_IPV6, IPV6_MULTICAST_IF, (const char *)&idx,
                       (socklen_t)sizeof idx) != 0) {
            zap_net_os_panic("net: set_multicast_if failed");
        }
#else
        zap_net_panic(
            "net: selecting an IPv6 multicast interface by name is not supported on this platform");
#endif
    } else {
        zap_net_mcast_value_error("net: multicast requires an IPv4/IPv6 UDP socket");
    }
}

/* Set an IPv4 multicast scalar option with the platform-correct optval width
 * (u_char on POSIX, DWORD on Windows). */
static int zap_net_mcast_set4(zap_fd_t fd, int opt, int val) {
#if defined(ZAP_PLATFORM_WINDOWS)
    DWORD v = (DWORD)val;
    return setsockopt(fd, IPPROTO_IP, opt, (const char *)&v, (socklen_t)sizeof v);
#else
    unsigned char v = (unsigned char)val;
    return setsockopt(fd, IPPROTO_IP, opt, &v, (socklen_t)sizeof v);
#endif
}

/* net.set_multicast_ttl(sock, hops) — IP_MULTICAST_TTL / IPV6_MULTICAST_HOPS
 * (0..255). Controls how far outgoing multicast datagrams propagate. */
void zap_net_set_multicast_ttl(void *sock_, int64_t hops) {
    ZapSock *s = (ZapSock *)sock_;
    if (hops < 0 || hops > 255) {
        zap_net_mcast_value_error("net: multicast TTL must be 0..255");
        return;
    }
    if (s->family == AF_INET) {
        if (zap_net_mcast_set4(s->fd, IP_MULTICAST_TTL, (int)hops) != 0) {
            zap_net_os_panic("net: set_multicast_ttl failed");
        }
    } else if (s->family == AF_INET6) {
        zap_net_setopt_int(s, IPPROTO_IPV6, IPV6_MULTICAST_HOPS, (int)hops,
                           "net: set_multicast_ttl failed");
    } else {
        zap_net_mcast_value_error("net: multicast requires an IPv4/IPv6 UDP socket");
    }
}

/* net.set_multicast_loopback(sock, on) — IP_MULTICAST_LOOP / IPV6_MULTICAST_LOOP.
 * Whether this host also receives its own outgoing multicast. */
void zap_net_set_multicast_loopback(void *sock_, int64_t on) {
    ZapSock *s = (ZapSock *)sock_;
    if (s->family == AF_INET) {
        if (zap_net_mcast_set4(s->fd, IP_MULTICAST_LOOP, on != 0) != 0) {
            zap_net_os_panic("net: set_multicast_loopback failed");
        }
    } else if (s->family == AF_INET6) {
        zap_net_setopt_int(s, IPPROTO_IPV6, IPV6_MULTICAST_LOOP, on != 0,
                           "net: set_multicast_loopback failed");
    } else {
        zap_net_mcast_value_error("net: multicast requires an IPv4/IPv6 UDP socket");
    }
}

/* Read an IPv4 multicast scalar option with the platform-correct optval width
 * (u_char on POSIX, DWORD on Windows), the getter twin of zap_net_mcast_set4. */
static int zap_net_mcast_get4(zap_fd_t fd, int opt, const char *what) {
#if defined(ZAP_PLATFORM_WINDOWS)
    DWORD v = 0;
    socklen_t sl = (socklen_t)sizeof v;
    if (getsockopt(fd, IPPROTO_IP, opt, (char *)&v, &sl) != 0) {
        zap_net_os_panic(what);
        return 0;
    }
    return (int)v;
#else
    unsigned char v = 0;
    socklen_t sl = (socklen_t)sizeof v;
    if (getsockopt(fd, IPPROTO_IP, opt, &v, &sl) != 0) {
        zap_net_os_panic(what);
        return 0;
    }
    return (int)v;
#endif
}

/* net.get_multicast_ttl(sock) -> int64 (IP_MULTICAST_TTL / IPV6_MULTICAST_HOPS). */
int64_t zap_net_get_multicast_ttl(void *sock_) {
    ZapSock *s = (ZapSock *)sock_;
    if (s->family == AF_INET) {
        return (int64_t)zap_net_mcast_get4(s->fd, IP_MULTICAST_TTL, "net: get_multicast_ttl failed");
    } else if (s->family == AF_INET6) {
        return zap_net_getopt_int(s, IPPROTO_IPV6, IPV6_MULTICAST_HOPS,
                                  "net: get_multicast_ttl failed");
    }
    zap_net_mcast_value_error("net: multicast requires an IPv4/IPv6 UDP socket");
    return 0;
}

/* net.get_multicast_loopback(sock) -> bool (IP_MULTICAST_LOOP / IPV6_MULTICAST_LOOP). */
int64_t zap_net_get_multicast_loopback(void *sock_) {
    ZapSock *s = (ZapSock *)sock_;
    if (s->family == AF_INET) {
        return zap_net_mcast_get4(s->fd, IP_MULTICAST_LOOP, "net: get_multicast_loopback failed") !=
               0;
    } else if (s->family == AF_INET6) {
        return zap_net_getopt_int(s, IPPROTO_IPV6, IPV6_MULTICAST_LOOP,
                                  "net: get_multicast_loopback failed") != 0;
    }
    zap_net_mcast_value_error("net: multicast requires an IPv4/IPv6 UDP socket");
    return 0;
}

/* ===========================================================================
 * net: AF_UNIX peer credentials (ticket #1143, follow-up to #993). Read the
 * connecting peer's uid / gid / pid off a connected Unix-domain stream socket —
 * the authorization pattern a local daemon uses to check who is talking to it.
 * `net.peer_cred(sock) -> (uid, gid, pid)`.
 *
 * The socket must be an AF_UNIX socket (checked via getsockname, so it works on
 * both a connect_unix client and an accept()ed server conn regardless of the
 * handle's cached family). Linux only for now, via SO_PEERCRED: glibc hides
 * `struct ucred` without _GNU_SOURCE (which this runtime does not define), so we
 * read into our own struct matching the kernel's {pid, uid, gid} ABI. macOS/BSD
 * (getpeereid + LOCAL_PEERPID) and Windows have no equivalent here yet and raise
 * a catchable "not supported" error.
 * ========================================================================== */

/* uid / gid / pid of the peer, read back into an (int64, int64, int64) tuple by
 * the lowerer. Plain scalars, so an ATOMIC GC object (nothing to trace). */
typedef struct {
    int64_t uid;
    int64_t gid;
    int64_t pid;
} ZapPeerCred;

static const ZapTypeDesc zap_desc_peercred = {(int64_t)sizeof(ZapPeerCred), ZAP_TD_ATOMIC, 0,
                                              NULL};

void *zap_net_peer_cred(void *sock_) {
#if defined(ZAP_PLATFORM_POSIX)
    ZapSock *s = (ZapSock *)sock_;
    struct sockaddr_storage ss;
    socklen_t sl = (socklen_t)sizeof ss;
    if (getsockname(s->fd, (struct sockaddr *)&ss, &sl) != 0 || ss.ss_family != AF_UNIX) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_str_new("net: peer_cred requires a Unix-domain socket",
                                    sizeof("net: peer_cred requires a Unix-domain socket") - 1));
        return NULL;
    }
#if defined(__linux__) && defined(SO_PEERCRED)
    /* Kernel ABI of `struct ucred`; declared locally to avoid the _GNU_SOURCE
     * requirement glibc puts on the real definition. */
    struct zap_ucred {
        pid_t pid;
        uid_t uid;
        gid_t gid;
    } cr;
    socklen_t cl = (socklen_t)sizeof cr;
    if (getsockopt(s->fd, SOL_SOCKET, SO_PEERCRED, &cr, &cl) != 0) {
        zap_net_os_panic("net: peer_cred failed");
        return NULL;
    }
    ZapPeerCred *r = (ZapPeerCred *)zap_obj(&zap_desc_peercred);
    r->uid = (int64_t)cr.uid;
    r->gid = (int64_t)cr.gid;
    r->pid = (int64_t)cr.pid;
    return r;
#else
    (void)sock_;
    zap_net_panic("net: peer_cred is not supported on this platform");
    return NULL;
#endif
#else /* !ZAP_PLATFORM_POSIX */
    (void)sock_;
    zap_net_panic("net: peer_cred is not supported on this platform");
    return NULL;
#endif
}

int64_t zap_net_peer_cred_uid(void *c_) { return ((ZapPeerCred *)c_)->uid; }
int64_t zap_net_peer_cred_gid(void *c_) { return ((ZapPeerCred *)c_)->gid; }
int64_t zap_net_peer_cred_pid(void *c_) { return ((ZapPeerCred *)c_)->pid; }

/* ===========================================================================
 * net: descriptors — socketpair / fileno / adopt-from-fd / fd passing
 * (ticket #1996, epic #2000). POSIX only (AF_UNIX + SCM_RIGHTS); the Winsock
 * build raises OSError for the fd-passing surface, matching the option-gate
 * style of the rest of `net`. See decisions/stdlib/1996-net-descriptors.md.
 * =========================================================================== */

/* net.socketpair() -> (net.Socket, net.Socket): a connected AF_UNIX stream pair.
 * The two handles are traced (PRECISE), so building the second socket (which may
 * trigger a collection) never reclaims the first. */
typedef struct {
    ZapSock *a;
    ZapSock *b;
} ZapSockPair;
static const int32_t zap_off_sockpair[] = {(int32_t)offsetof(ZapSockPair, a),
                                           (int32_t)offsetof(ZapSockPair, b)};
static const ZapTypeDesc zap_desc_sockpair = {(int64_t)sizeof(ZapSockPair), ZAP_TD_PRECISE, 2,
                                              zap_off_sockpair};

void *zap_net_socketpair(void) {
#if defined(ZAP_PLATFORM_WINDOWS)
    zap_net_panic("net: socketpair is not supported on this platform");
    return NULL;
#else
    zap_net_startup();
    int fds[2];
    if (socketpair(AF_UNIX, SOCK_STREAM, 0, fds) != 0) {
        zap_net_fail_errno("net: socketpair failed", ZAP_SOCK_ERR());
        return NULL;
    }
    ZapSockPair *p = (ZapSockPair *)zap_obj(&zap_desc_sockpair);
    p->a = NULL; /* PRECISE: init both traced fields before any GC-triggering call */
    p->b = NULL;
    /* zap_sock_wrap allocates (and may collect): store each result immediately so
     * `p` (a live C root) keeps the already-wrapped socket traced. */
    p->a = zap_sock_wrap((zap_fd_t)fds[0]);
    p->b = zap_sock_wrap((zap_fd_t)fds[1]);
    return p;
#endif
}
void *zap_net_pair_a(void *p_) { return ((ZapSockPair *)p_)->a; }
void *zap_net_pair_b(void *p_) { return ((ZapSockPair *)p_)->b; }

/* net.fileno(sock) -> int64: the raw OS descriptor, or -1 on a closed/detached
 * handle (CPython parity). Plaintext only (a TLS handle hides its fd). Read-only:
 * never detaches, so the socket still owns and will close the fd. */
int64_t zap_net_fileno(void *c_) {
    zap_net_require_plain(c_);
    ZapSock *s = (ZapSock *)c_;
    if (!ZAP_FD_VALID(s->fd)) {
        return -1;
    }
    return (int64_t)s->fd;
}

/* Adopt an inherited descriptor as an owned socket handle (#1996): systemd socket
 * activation, a zero-downtime restart handing over a listener, or a parent passing
 * a connected fd. Takes OWNERSHIP (no dup — matches CPython's socket(fileno=fd),
 * NOT fromfd which dups): the returned handle's close / finalizer closes the fd.
 * A negative fd is a ValueError; a non-descriptor fd is an OSError (EBADF). */
static void *zap_net_adopt_fd(int64_t fd) {
    if (fd < 0) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_str_new("net: fd must be non-negative",
                                    sizeof("net: fd must be non-negative") - 1));
        return NULL;
    }
#if !defined(ZAP_PLATFORM_WINDOWS)
    if (fcntl((int)fd, F_GETFD) == -1) {
        zap_net_fail_errno("net: not a valid descriptor", errno);
        return NULL;
    }
#endif
    zap_net_startup();
    return zap_sock_wrap((zap_fd_t)fd);
}
void *zap_net_socket_from_fd(int64_t fd) { return zap_net_adopt_fd(fd); }
void *zap_net_listener_from_fd(int64_t fd) { return zap_net_adopt_fd(fd); }

/* net.send_fds(sock, data, fds) -> int64: send `data` together with a list of
 * descriptors over an AF_UNIX socket via SCM_RIGHTS (one sendmsg; returns the
 * data bytes sent, which may be < len, as CPython's send_fds). Requires at least
 * one data byte and one fd (SCM_RIGHTS cannot travel on an empty datagram). */
int64_t zap_net_send_fds(void *sock_, void *data_, void *fds_) {
#if defined(ZAP_PLATFORM_WINDOWS)
    (void)sock_;
    (void)data_;
    (void)fds_;
    zap_net_panic("net: send_fds is not supported on this platform");
    return 0;
#else
    zap_net_require_plain(sock_);
    ZapSock *s = (ZapSock *)sock_;
    const ZapStr *data = (const ZapStr *)data_;
    ZapList *fds = (ZapList *)fds_;
    int64_t nfds = fds ? zap_list_len(fds) : 0;
    int64_t dlen = (data && data->len > 0) ? data->len : 0;
    if (nfds <= 0) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_str_new("net: send_fds requires at least one descriptor",
                                    sizeof("net: send_fds requires at least one descriptor") - 1));
        return 0;
    }
    if (dlen <= 0) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_str_new("net: send_fds requires at least one data byte",
                                    sizeof("net: send_fds requires at least one data byte") - 1));
        return 0;
    }
    size_t fdbytes = (size_t)nfds * sizeof(int);
    /* Copy the payload and the fd array to malloc scratch so no GC object is held
     * across the write parks. */
    char *scratch = (char *)malloc((size_t)dlen);
    int *fdarr = (int *)malloc(fdbytes);
    size_t clen = CMSG_SPACE(fdbytes);
    char *cmsgbuf = (char *)calloc(1, clen);
    if (!scratch || !fdarr || !cmsgbuf) {
        free(scratch);
        free(fdarr);
        free(cmsgbuf);
        zap_net_panic("net: out of memory");
        return 0;
    }
    memcpy(scratch, data->data, (size_t)dlen);
    for (int64_t i = 0; i < nfds; i++) {
        fdarr[i] = (int)zap_list_get_i64(fds, i);
    }
    struct iovec iov;
    iov.iov_base = scratch;
    iov.iov_len = (size_t)dlen;
    struct msghdr msg;
    memset(&msg, 0, sizeof msg);
    msg.msg_iov = &iov;
    msg.msg_iovlen = 1;
    msg.msg_control = cmsgbuf;
    msg.msg_controllen = clen;
    struct cmsghdr *cm = CMSG_FIRSTHDR(&msg);
    cm->cmsg_level = SOL_SOCKET;
    cm->cmsg_type = SCM_RIGHTS;
    cm->cmsg_len = CMSG_LEN(fdbytes);
    memcpy(CMSG_DATA(cm), fdarr, fdbytes);
    int64_t result = 0;
    for (;;) {
        int st = zap_io_status(s->pd, 0);
        if (st) {
            zap_io_panic(st, "net: send_fds failed");
            break;
        }
        ssize_t w = sendmsg(s->fd, &msg, MSG_NOSIGNAL);
        if (w >= 0) {
            result = (int64_t)w;
            break;
        }
        int e = ZAP_SOCK_ERR();
        if (ZAP_SOCK_EINTR(e)) {
            continue;
        }
        if (ZAP_SOCK_WOULDBLOCK(e)) {
            int p = zap_sock_park(s->fd, s->pd, ZAP_POLL_WRITE, s->timeout_ms);
            if (p < 0) {
                zap_io_panic(p, "net: send_fds failed");
                break;
            }
            continue;
        }
        zap_io_panic_errno(-1, "net: send_fds failed", e);
        break;
    }
    free(scratch);
    free(fdarr);
    free(cmsgbuf);
    zap_check_cancel();
    return result;
#endif
}

/* net.recv_fds(sock, bufsize, maxfds) -> (data, fds): receive up to `bufsize`
 * data bytes and up to `maxfds` descriptors passed via SCM_RIGHTS. Returns the
 * data as `str` and the received fds as an ORDERED `list[int64]`. (CPython's
 * recv_fds also returns msg_flags + the sender address; Zap returns the (data,
 * fds) pair — see the ADR.) */
typedef struct {
    ZapStr *data;
    ZapList *fds;
} ZapRecvFds;
static const int32_t zap_off_recvfds[] = {(int32_t)offsetof(ZapRecvFds, data),
                                          (int32_t)offsetof(ZapRecvFds, fds)};
static const ZapTypeDesc zap_desc_recvfds = {(int64_t)sizeof(ZapRecvFds), ZAP_TD_PRECISE, 2,
                                             zap_off_recvfds};

void *zap_net_recv_fds(void *sock_, int64_t bufsize, int64_t maxfds) {
#if defined(ZAP_PLATFORM_WINDOWS)
    (void)sock_;
    (void)bufsize;
    (void)maxfds;
    zap_net_panic("net: recv_fds is not supported on this platform");
    return NULL;
#else
    zap_net_require_plain(sock_);
    ZapSock *s = (ZapSock *)sock_;
    if (bufsize < 0 || maxfds < 0) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_str_new("net: recv_fds sizes must be non-negative",
                                    sizeof("net: recv_fds sizes must be non-negative") - 1));
        return NULL;
    }
    size_t dcap = (size_t)(bufsize > 0 ? bufsize : 1);
    size_t fdbytes = (size_t)(maxfds > 0 ? maxfds : 1) * sizeof(int);
    char *buf = (char *)malloc(dcap);
    size_t clen = CMSG_SPACE(fdbytes);
    char *cmsgbuf = (char *)malloc(clen);
    if (!buf || !cmsgbuf) {
        free(buf);
        free(cmsgbuf);
        zap_net_panic("net: out of memory");
        return NULL;
    }
    int64_t timeout_ms = zap_net_timeout_min(s->read_timeout_ms, s->timeout_ms);
    struct iovec iov;
    iov.iov_base = buf;
    iov.iov_len = (size_t)bufsize;
    struct msghdr msg;
    ssize_t r = 0;
    int ok = 0;
    for (;;) {
        int st = zap_io_status(s->pd, 0);
        if (st) {
            free(buf);
            free(cmsgbuf);
            zap_io_panic(st, "net: recv_fds failed");
            return NULL;
        }
        memset(&msg, 0, sizeof msg);
        msg.msg_iov = &iov;
        msg.msg_iovlen = 1;
        msg.msg_control = cmsgbuf;
        msg.msg_controllen = clen;
        r = recvmsg(s->fd, &msg, 0);
        if (r >= 0) {
            ok = 1;
            break;
        }
        int e = ZAP_SOCK_ERR();
        if (ZAP_SOCK_EINTR(e)) {
            continue;
        }
        if (ZAP_SOCK_WOULDBLOCK(e)) {
            int p = zap_sock_park(s->fd, s->pd, ZAP_POLL_READ, timeout_ms);
            if (p == -2 || p == -3) {
                free(buf);
                free(cmsgbuf);
                zap_io_panic(p, "net: recv_fds failed");
                return NULL;
            }
            if (p < 0) {
                r = 0; /* peer closed -> empty data, no fds */
                ok = 1;
                break;
            }
            continue;
        }
        free(buf);
        free(cmsgbuf);
        zap_io_panic_errno(-1, "net: recv_fds failed", e);
        return NULL;
    }
    (void)ok;
    /* Build the GC result last; the data buffer and cmsg stay in malloc scratch,
     * so each zap_list_push / zap_str_new (which may collect) never touches live
     * descriptors. `out` is a C root; both traced fields are NULL-initialised
     * before any further allocation. */
    ZapRecvFds *out = (ZapRecvFds *)zap_obj(&zap_desc_recvfds);
    out->data = NULL;
    out->fds = NULL;
    out->fds = (ZapList *)zap_list_new();
    for (struct cmsghdr *cm = CMSG_FIRSTHDR(&msg); cm != NULL; cm = CMSG_NXTHDR(&msg, cm)) {
        if (cm->cmsg_level == SOL_SOCKET && cm->cmsg_type == SCM_RIGHTS) {
            size_t payload = cm->cmsg_len - CMSG_LEN(0);
            size_t nf = payload / sizeof(int);
            int *fdp = (int *)(void *)CMSG_DATA(cm);
            for (size_t i = 0; i < nf; i++) {
                zap_list_push_i64(out->fds, (int64_t)fdp[i]);
            }
        }
    }
    out->data = (ZapStr *)zap_str_new(buf, (int64_t)(r > 0 ? r : 0));
    free(buf);
    free(cmsgbuf);
    zap_check_cancel();
    return out;
#endif
}
void *zap_net_rfds_data(void *o_) { return ((ZapRecvFds *)o_)->data; }
void *zap_net_rfds_fds(void *o_) { return ((ZapRecvFds *)o_)->fds; }

/* ===========================================================================
 * net: zero-copy / buffer I/O — recv_into / recvfrom_into / sendfile
 * (ticket #2395, epic #2000, deferred from #1991). See
 * decisions/stdlib/2395-net-buffer-io.md.
 * =========================================================================== */

/* net.recv_into(conn, buf, nbytes=0) -> int64: read directly into the caller's
 * bytearray (no intermediate allocation), returning the count (0 at EOF). Fills
 * at most min(len(buf), nbytes) bytes; nbytes <= 0 means the whole buffer. Does
 * NOT change the buffer's length (CPython recv_into parity). Honors the socket
 * timeouts. The bytearray's `data` is a GC atomic buffer a park may relocate, so
 * it is re-read AFTER each park, immediately before the recv (no allocation in
 * between) — the same discipline as zap_bytearray_grow. */
int64_t zap_net_recv_into(void *c_, void *buf_, int64_t nbytes) {
    zap_net_require_plain(c_);
    ZapSock *c = (ZapSock *)c_;
    zap_fd_t fd = c->fd;
    void *pd = c->pd;
    ZapByteArray *ba = (ZapByteArray *)buf_;
    if (nbytes < 0) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_str_new("net: recv_into nbytes must be non-negative",
                                    sizeof("net: recv_into nbytes must be non-negative") - 1));
        return 0;
    }
    int64_t cap = ba->len; /* the writable region is the buffer's current length */
    int64_t want = (nbytes > 0 && nbytes < cap) ? nbytes : cap;
    if (want <= 0) {
        return 0;
    }
    int64_t timeout_ms = zap_net_timeout_min(c->read_timeout_ms, c->timeout_ms);
    int64_t whole_deadline_ns =
        (c->read_deadline_ms > 0) ? zap_deadline_after_ms(c->read_deadline_ms) : 0;
    int initial = zap_io_status(pd, whole_deadline_ns);
    if (initial) {
        zap_io_panic(initial, "net: recv_into failed");
        return 0;
    }
    for (;;) {
        int status = zap_io_status(pd, whole_deadline_ns);
        if (status) {
            zap_io_panic(status, "net: recv_into failed");
            return 0;
        }
        char *dst = ba->data; /* re-read AFTER any park: the buffer may have moved */
        ssize_t r = (ssize_t)recv(fd, dst, (size_t)want, 0);
        if (r >= 0) {
            zap_check_cancel();
            return (int64_t)r;
        }
        int e = ZAP_SOCK_ERR();
        if (ZAP_SOCK_EINTR(e)) {
            continue;
        }
        if (ZAP_SOCK_WOULDBLOCK(e)) {
            int p = zap_sock_park2(fd, pd, ZAP_POLL_READ, timeout_ms, whole_deadline_ns);
            if (p == -2 || p == -3) {
                zap_io_panic(p, "net: recv_into failed");
                return 0;
            }
            if (p < 0) {
                return 0; /* peer closed -> EOF */
            }
            continue;
        }
        zap_io_panic_errno(-1, "net: recv_into failed", e); /* #2394 */
        return 0;
    }
}

/* net.recvfrom_into(sock, buf) -> (count, host, port): a datagram counterpart of
 * recv_into that also reports the sender address. Fills the bytearray (no
 * allocation) and returns the byte count plus the numeric sender host/port. */
typedef struct {
    int64_t count;
    ZapStr *host;
    int64_t port;
} ZapRecvFromInto;
static const int32_t zap_off_rfi[] = {(int32_t)offsetof(ZapRecvFromInto, host)};
static const ZapTypeDesc zap_desc_rfi = {(int64_t)sizeof(ZapRecvFromInto), ZAP_TD_PRECISE, 1,
                                         zap_off_rfi};

void *zap_net_recvfrom_into(void *sock_, void *buf_) {
    zap_net_require_plain(sock_);
    ZapSock *s = (ZapSock *)sock_;
    zap_fd_t fd = s->fd;
    void *pd = s->pd;
    ZapByteArray *ba = (ZapByteArray *)buf_;
    int64_t want = ba->len;
    int64_t timeout_ms = zap_net_timeout_min(s->read_timeout_ms, s->timeout_ms);
    int64_t whole_deadline_ns =
        (s->read_deadline_ms > 0) ? zap_deadline_after_ms(s->read_deadline_ms) : 0;
    struct sockaddr_storage ss;
    socklen_t slen;
    ssize_t got = 0;
    int have = 0;
    int initial = zap_io_status(pd, whole_deadline_ns);
    if (initial) {
        zap_io_panic(initial, "net: recvfrom_into failed");
        return NULL;
    }
    for (;;) {
        int status = zap_io_status(pd, whole_deadline_ns);
        if (status) {
            zap_io_panic(status, "net: recvfrom_into failed");
            return NULL;
        }
        slen = (socklen_t)sizeof ss;
        char *dst = ba->data; /* re-read AFTER any park: the buffer may have moved */
        got = recvfrom(fd, dst, (size_t)(want > 0 ? want : 0), 0, (struct sockaddr *)&ss, &slen);
        if (got >= 0) {
            have = 1;
            break;
        }
        int e = ZAP_SOCK_ERR();
        if (ZAP_SOCK_EINTR(e)) {
            continue;
        }
        if (ZAP_SOCK_WOULDBLOCK(e)) {
            int p = zap_sock_park2(fd, pd, ZAP_POLL_READ, timeout_ms, whole_deadline_ns);
            if (p == -2 || p == -3) {
                zap_io_panic(p, "net: recvfrom_into failed");
                return NULL;
            }
            if (p < 0) {
                got = 0;
                have = 0;
                break;
            }
            continue;
        }
        zap_io_panic_errno(-1, "net: recvfrom_into failed", e);
        return NULL;
    }
    char hostbuf[NI_MAXHOST];
    hostbuf[0] = '\0';
    int64_t sport = 0;
    if (have) {
        if (ss.ss_family == AF_INET6) {
            struct sockaddr_in6 *a6 = (struct sockaddr_in6 *)&ss;
            zap_net_format_host((struct sockaddr *)a6, (socklen_t)sizeof *a6, hostbuf,
                                sizeof hostbuf);
            sport = (int64_t)ntohs(a6->sin6_port);
        } else if (ss.ss_family == AF_INET) {
            struct sockaddr_in *a4 = (struct sockaddr_in *)&ss;
            inet_ntop(AF_INET, &a4->sin_addr, hostbuf, sizeof hostbuf);
            sport = (int64_t)ntohs(a4->sin_port);
        }
    }
    ZapRecvFromInto *out = (ZapRecvFromInto *)zap_obj(&zap_desc_rfi);
    out->host = NULL; /* PRECISE: init the traced field before any allocation */
    out->count = (int64_t)(got > 0 ? got : 0);
    out->port = sport;
    out->host = (ZapStr *)zap_str_new(hostbuf, (int64_t)strlen(hostbuf));
    zap_check_cancel();
    return out;
}
int64_t zap_net_rfi_count(void *o_) { return ((ZapRecvFromInto *)o_)->count; }
void *zap_net_rfi_host(void *o_) { return ((ZapRecvFromInto *)o_)->host; }
int64_t zap_net_rfi_port(void *o_) { return ((ZapRecvFromInto *)o_)->port; }

/* net.sendfile(conn, path) -> int64: stream a file's whole contents to the
 * socket, returning the bytes sent. Honors the socket send timeout. Portable
 * read+send streaming (the file is read into a scratch buffer, written with the
 * park-aware send-all) — correct on every platform; a kernel sendfile(2) fast
 * path is a transparent future optimization that does not change the behavior.
 * DIVERGENCE (ADR): takes a file PATH, not an open file object (Zap has no
 * socket-shaped file-object parity). Plaintext only (a TLS stream must go through
 * the TLS write path). */
int64_t zap_net_sendfile(void *c_, void *path_) {
    zap_net_require_plain(c_);
    ZapSock *c = (ZapSock *)c_;
    const ZapStr *path = (const ZapStr *)path_;
    zap_net_reject_embedded_nul(path);
    char *pz = zap_net_dupz(path);
    if (!pz) {
        zap_net_panic("net: out of memory");
        return 0;
    }
    FILE *f = fopen(pz, "rb");
    int open_errno = errno;
    free(pz);
    if (!f) {
        zap_net_fail_errno("net: sendfile open failed", open_errno);
        return 0;
    }
    zap_fd_t fd = c->fd;
    void *pd = c->pd;
    char chunk[65536];
    int64_t total = 0;
    for (;;) {
        size_t r = fread(chunk, 1, sizeof chunk, f);
        if (r == 0) {
            if (ferror(f)) {
                fclose(f);
                zap_net_os_panic("net: sendfile read failed");
                return 0;
            }
            break; /* EOF */
        }
        int send_err = 0;
        ssize_t w = zap_sock_send_all_timeout(fd, pd, chunk, r, c->timeout_ms, &send_err);
        if (w < 0) {
            fclose(f);
            zap_io_panic_errno((int)w, "net: sendfile failed", (w == -1) ? send_err : 0);
            return 0;
        }
        total += (int64_t)w;
    }
    fclose(f);
    zap_check_cancel();
    return total;
}
