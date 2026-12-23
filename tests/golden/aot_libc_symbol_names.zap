# Golden fixture: top-level Zap functions named like libc symbols must not
# hijack the C runtime or linked shared libraries (zaplang-io/zap#2454).
#
# Before #2454 the AOT backend emitted every Zap function under its own name with
# EXTERNAL linkage, so a user `def read(...)` became the program's global `read`
# symbol. Two things then went wrong:
#
#   * static capture — the C runtime (zaprt.c, linked into the same executable)
#     calls libc `open`/`read`/`write`/`socket`/`getenv`/`strlen` directly; the
#     static linker bound those calls to the Zap definitions instead;
#   * dynamic interposition — a defined global in the executable interposes the
#     same-named symbol for calls coming from shared libraries, so OpenSSL's own
#     `open()` (reached from `SSL_CTX_new` during a TLS dial) landed in Zap code
#     with C-ABI arguments and crashed ("open: embedded NUL character").
#
# Every non-`main` program function is now emitted with INTERNAL linkage, so the
# Zap names below are private to the program object and every C caller keeps
# reaching libc. Each case pins one consumer that used to be captured, plus the
# Zap-side guarantees that must not regress: the shadowing functions remain
# directly callable, usable as first-class function values, passable to C as an
# FFI callback, and `@multiversion` still dispatches.
#
# The fixture spawns a TLS peer over loopback, so it is pinned to the serial lane.

extern "c":
    def zap_cbtest_call1(cfn[(int64) -> int64] cb, int64 x) -> int64

# --- Zap functions deliberately named like libc / POSIX entry points ---

# Defined but not called by name. Its emitted symbol alone was enough to hijack
# libc `open` before #2454. Since #2458 it shadows the built-in `open` (a call
# `open(...)` in this file would reach this def), and it is emitted as the
# renamed program function `__zr_open`, so no program symbol is named `open`.
def open(str path) -> int64:
    return len(path) + 1000

def read(int64 fd) -> int64:
    return fd * 2

def write(int64 fd, str data) -> int64:
    return fd + len(data)

def socket(int64 a, int64 b, int64 c) -> int64:
    return a + b + c

def strlen(str s) -> int64:
    return -len(s)

def getpid(int64 x) -> int64:
    return x * 7 + 1

@multiversion("avx2", "sse4.2", "default")
def getenv(int64 n) -> int64:
    int64 acc = 0
    for i in range(0, n):
        acc = acc + i * i
    return acc

def apply(fn(int64) -> int64 f, int64 x) -> int64:
    return f(x)

# --- cases ---

def case_direct_calls():
    print("== case: direct_calls ==")
    print(read(21))
    print(write(1, "hello"))
    print(socket(1, 2, 3))
    print(strlen("four"))
    print(getpid(6))

def case_function_values():
    print("== case: function_values ==")
    print(apply(read, 50))
    print(apply(getpid, 2))
    fn(int64) -> int64 f = read
    print(f(4))
    auto xs = [3, 1, 2]
    print(sorted(xs, key=read))

def case_ffi_callback():
    print("== case: ffi_callback ==")
    # A libc-named Zap `def` coerced to a C function pointer: the `$cfn`
    # trampoline must stay address-takeable once the def is internal.
    print(zap_cbtest_call1(getpid, 5))
    print(zap_cbtest_call1(read, 9))

def case_multiversion():
    print("== case: multiversion ==")
    # The dispatcher is named `getenv`; the runtime reads ZAP_CPU / ZAP_PROFILE
    # through libc getenv at startup, so a still-external dispatcher would have
    # captured those calls before `main` ever ran.
    print(getenv(0))
    print(getenv(5))
    print(getenv(100))

def case_runtime_file_io():
    print("== case: runtime_file_io ==")
    # fs.write_bytes -> libc open/write; crypto.file_digest -> libc open/read.
    auto dir = fs.mkdtemp()
    auto path = os.path_join(dir, "payload.bin")
    bytes payload = b"\x00\r\n\xff" + bytes(70000) + b"end"
    fs.write_bytes(path, payload)
    assert fs.read_bytes(path) == payload
    auto digest = crypto.file_digest(path, "sha256")
    print(digest.hexdigest() == crypto.sha256_new(payload).hexdigest())
    print(len(fs.read_bytes(os.path_join(dir, "payload.bin"))))
    fs.rmtree(dir)

def tls_peer(net.Listener listener, channel[int64] release):
    auto conn = net.accept(listener)
    net.close_listener(listener)
    try:
        net.recv(conn, 1)
        auto done = <-release
    finally:
        net.close_conn(conn)

def case_openssl_dial():
    print("== case: openssl_dial ==")
    # net.listen -> libc socket; tls.connect_resolved -> SSL_CTX_new, whose
    # libcrypto initialisation calls libc open() from inside a shared library
    # (the original #2454 crash). The peer never completes the handshake, so the
    # dial must end in a clean TimeoutError.
    auto listener = net.listen("127.0.0.1", 0)
    auto port = net.port(listener)
    auto release = channel[int64]()
    spawn tls_peer(listener, release)
    auto timed_out = False
    try:
        auto conn = tls.connect_resolved(
            "localhost",
            "127.0.0.1",
            port,
            time.monotonic_ns() + 100000000,
        )
        tls.close_conn(conn)
    except TimeoutError:
        timed_out = True
    finally:
        release <- 1
    print(timed_out)

def case_runtime_strings():
    print("== case: runtime_strings ==")
    # The runtime's own C-string handling (libc strlen) is unaffected by the
    # Zap `strlen` above.
    auto s = "hello, world"
    print(len(s))
    print(s.upper())
    print(", ".join(["a", "bb", "ccc"]))
    print(str(12345) + "|" + str(3.5))

def main():
    case_direct_calls()
    case_ffi_callback()
    case_function_values()
    case_multiversion()
    case_openssl_dial()
    case_runtime_file_io()
    case_runtime_strings()
