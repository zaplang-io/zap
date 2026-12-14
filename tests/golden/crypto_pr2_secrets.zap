# Golden fixture: the `secrets` module (zaplang-io/zap#1948).
#
# Python-parity CSPRNG tokens and selection: token_bytes/token_hex/token_urlsafe
# (default 32 bytes / DEFAULT_ENTROPY), randbits(k) and randbelow(n) returning an
# arbitrary-precision bigint (so a bound far above 2**64 is exact), and choice
# over any indexed sequence (list/str/tuple/range/bytes) raising IndexError on an
# empty sequence. Randomness is tested structurally (ranges, lengths,
# membership) over many draws; no probabilistic uniqueness assertion.
import secrets

def main():
    # --- DEFAULT_ENTROPY and the default token sizes (32 bytes) ---
    assert secrets.DEFAULT_ENTROPY == 32
    assert len(secrets.token_bytes()) == 32
    assert len(secrets.token_hex()) == 64
    assert len(secrets.token_urlsafe()) > 0
    # Explicit sizes.
    assert len(secrets.token_bytes(16)) == 16
    assert len(secrets.token_hex(8)) == 16
    assert len(secrets.token_bytes(0)) == 0
    # nbytes by keyword.
    assert len(secrets.token_bytes(nbytes=24)) == 24

    # --- randbits: a k-bit value lies in [0, 2**k) ---
    assert secrets.randbits(0) == 0
    for _ in range(64):
        auto r1 = secrets.randbits(1)
        assert r1 == 0 or r1 == 1
        auto r8 = secrets.randbits(8)
        assert r8 >= 0 and r8 < 256
        auto r16 = secrets.randbits(16)
        assert r16 >= 0 and r16 < 65536
    # A bit count far above 64 stays exact (bigint); the result is non-negative
    # and strictly below 2**128.
    auto big = secrets.randbits(128)
    assert big >= 0
    assert big < 340282366920938463463374607431768211456

    # --- randbelow: a uniform draw in [0, n) ---
    for _ in range(128):
        auto b10 = secrets.randbelow(10)
        assert b10 >= 0 and b10 < 10
    assert secrets.randbelow(1) == 0
    # A bigint bound far above 2**64.
    auto bb = secrets.randbelow(1000000000000000000000000000000)
    assert bb >= 0 and bb < 1000000000000000000000000000000

    # --- choice over every supported sequence kind ---
    for _ in range(64):
        auto cs = secrets.choice("abcdef")
        assert len(cs) == 1
        assert cs == "a" or cs == "b" or cs == "c" or cs == "d" or cs == "e" or cs == "f"
        auto cl = secrets.choice([10, 20, 30])
        assert cl == 10 or cl == 20 or cl == 30
        auto ct = secrets.choice((1, 2, 3))
        assert ct == 1 or ct == 2 or ct == 3
        auto cr = secrets.choice(range(100, 110))
        assert cr >= 100 and cr < 110
        auto cb = secrets.choice(b"xyz")
        assert cb == 120 or cb == 121 or cb == 122

    # --- empty choice raises IndexError (Python secrets.choice) ---
    auto raised = False
    try:
        auto e1 = secrets.choice("")
    except IndexError:
        raised = True
    assert raised
    list[int64] empty = []
    raised = False
    try:
        auto e2 = secrets.choice(empty)
    except IndexError:
        raised = True
    assert raised

    # --- randbits(k) with k < 0 raises ValueError ---
    raised = False
    try:
        auto bad = secrets.randbits(-1)
    except ValueError:
        raised = True
    assert raised

    # --- randbelow(n) with n <= 0 raises ValueError ---
    raised = False
    try:
        auto bad2 = secrets.randbelow(0)
    except ValueError:
        raised = True
    assert raised

    print("secrets module: PASS")
