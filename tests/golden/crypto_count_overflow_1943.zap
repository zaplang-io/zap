# crypto KDF count-overflow hardening (zaplang-io/zap#1943). PBKDF2's iteration
# and key-length counts, and scrypt's dklen, were cast to a C int before being
# passed to OpenSSL, so a value above INT32_MAX (2**31-1) wrapped: a truncated
# iteration count silently weakened the derived key to its low-order remainder
# (e.g. a 2**32+1 count collapsing to a 1-iteration key), and a truncated key
# length derived only a prefix of a multi-gigabyte buffer whose tail read
# uninitialized memory. Each over-large count is now range-checked BEFORE any
# allocation or derivation and raises a catchable ValueError, matching Python's
# OverflowError / ValueError. An in-range derivation is byte-for-byte unchanged.

def expect_pbkdf2_iter_rejected(int64 iterations):
    auto raised = False
    try:
        crypto.pbkdf2_hmac("sha256", "password", "salt", iterations)
    except ValueError:
        raised = True
    assert raised

def main():
    # Iteration counts at and above INT32_MAX + 1 (2**31, 2**32, 2**32+1) are
    # rejected before deriving, so a wrapped count can never weaken the key.
    for iterations in [2147483648, 4294967296, 4294967297]:
        expect_pbkdf2_iter_rejected(iterations)
    print("pbkdf2 iteration overflow rejected")

    # Key lengths above INT32_MAX are rejected before a multi-gigabyte alloc.
    auto pbkdf2_dklen_raised = False
    try:
        crypto.pbkdf2_hmac("sha256", "p", "s", 1, 4294967312)
    except ValueError:
        pbkdf2_dklen_raised = True
    assert pbkdf2_dklen_raised

    auto scrypt_dklen_raised = False
    try:
        crypto.scrypt("p", "s", 2, 8, 1, 4294967296)
    except ValueError:
        scrypt_dklen_raised = True
    assert scrypt_dklen_raised
    print("key-length overflow rejected")

    # A normal, in-range derivation is byte-for-byte unchanged (KAT vs CPython
    # hashlib.pbkdf2_hmac("sha256", b"password", b"salt", 1000, 16)).
    assert crypto.hex(crypto.pbkdf2_hmac("sha256", "password", "salt", 1000, 16)) == "632c2812e46d4604102ba7618e9d6d7d"
    print("in-range derivation unchanged")
