# Golden fixture: the `hmac` module (zaplang-io/zap#1947).
#
# OpenSSL EVP_MAC-backed Python-parity HMAC: hmac.new(key, msg=None, digestmod)
# returns a streaming handle (update/digest/hexdigest/copy + name/digest_size/
# block_size); hmac.digest(key, msg, digest) is the one-shot; hmac.compare_digest
# is the strict constant-time compare. Known-answer vectors for every digestmod
# (md5, sha1, sha224, sha256, sha384, sha512, sha3_256, sha512_256, blake2b),
# including RFC 4231 (SHA-2) and RFC 2202 (MD5/SHA-1) Test Case 1, independently
# generated with Python's hmac/hashlib. Streaming-in-parts equals the one-shot,
# copy() is independent, digest is non-destructive, and the handle attributes
# match Python. Intent documentation: keep every case holding.
import crypto
import hmac

# Assert the one-shot, the streaming handle (one-shot and split), copy
# independence, non-destructive finalize, and the handle attributes all agree
# with the known-answer hex for `algo`.
def check_digest(str algo, bytes key, bytes msg, str kat_hex, int64 dsize, int64 bsize):
    # One-shot hmac.digest.
    auto d = hmac.digest(key, msg, algo)
    assert crypto.hex(d) == kat_hex
    assert len(d) == dsize
    # Streaming handle, finalized once and again (non-destructive).
    auto h = hmac.new(key, msg, algo)
    assert h.hexdigest() == kat_hex
    assert crypto.hex(h.digest()) == kat_hex
    assert h.hexdigest() == kat_hex
    assert h.name == "hmac-" + algo
    assert h.digest_size == dsize
    assert h.block_size == bsize
    # Streaming fed in two parts equals the one-shot.
    auto h2 = hmac.new(key, b"", algo)
    auto half = len(msg) // 2
    h2.update(msg[:half])
    h2.update(msg[half:])
    assert h2.hexdigest() == kat_hex
    # copy() is an independent context: mutating the copy leaves the original.
    auto h3 = h2.copy()
    h3.update(b"extra")
    assert h2.hexdigest() == kat_hex
    assert h3.hexdigest() != kat_hex

def main():
    auto key = b"key"
    auto msg = b"The quick brown fox jumps over the lazy dog"
    check_digest("md5", key, msg, "80070713463e7749b90c2dc24911e275", 16, 64)
    check_digest("sha1", key, msg, "de7c9b85b8b78aa6bc8a7a36f70a90701c9db4d9", 20, 64)
    check_digest(
        "sha224",
        key,
        msg,
        "88ff8b54675d39b8f72322e65ff945c52d96379988ada25639747e69",
        28,
        64,
    )
    check_digest(
        "sha256",
        key,
        msg,
        "f7bc83f430538424b13298e6aa6fb143ef4d59a14946175997479dbc2d1a3cd8",
        32,
        64,
    )
    check_digest(
        "sha384",
        key,
        msg,
        "d7f4727e2c0b39ae0f1e40cc96f60242d5b7801841cea6fc592c5d3e1ae50700582a96cf35e1e554995fe4e03381c237",
        48,
        128,
    )
    check_digest(
        "sha512",
        key,
        msg,
        "b42af09057bac1e2d41708e48a902e09b5ff7f12ab428a4fe86653c73dd248fb82f948a549f7b791a5b41915ee4d1ec3935357e4e2317250d0372afa2ebeeb3a",
        64,
        128,
    )
    check_digest(
        "sha3_256",
        key,
        msg,
        "8c6e0683409427f8931711b10ca92a506eb1fafa48fadd66d76126f47ac2c333",
        32,
        136,
    )
    check_digest(
        "sha512_256",
        key,
        msg,
        "7fb65e03577da9151a1016e9c2e514d4d48842857f13927f348588173dca6d89",
        32,
        128,
    )
    check_digest(
        "blake2b",
        key,
        msg,
        "92294f92c0dfb9b00ec9ae8bd94d7e7d8a036b885a499f149dfe2fd2199394aaaf6b8894a1730cccb2cd050f9bcf5062a38b51b0dab33207f8ef35ae2c9df51b",
        64,
        128,
    )

    # RFC 4231 Test Case 1: key = 0x0b * 20, data = "Hi There".
    auto k1 = crypto.unhex("0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b")
    check_digest(
        "sha256",
        k1,
        b"Hi There",
        "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7",
        32,
        64,
    )
    check_digest(
        "sha224",
        k1,
        b"Hi There",
        "896fb1128abbdf196832107cd49df33f47b4b1169912ba4f53684b22",
        28,
        64,
    )
    check_digest(
        "sha384",
        k1,
        b"Hi There",
        "afd03944d84895626b0825f4ab46907f15f9dadbe4101ec682aa034c7cebc59cfaea9ea9076ede7f4af152e8b2fa9cb6",
        48,
        128,
    )
    check_digest(
        "sha512",
        k1,
        b"Hi There",
        "87aa7cdea5ef619d4ff0b4241a1d6cb02379f4e2ce4ec2787ad0b30545e17cdedaa833b7d6b8a702038b274eaea3f4e4be9d914eeb61f1702e696c203a126854",
        64,
        128,
    )

    # RFC 2202 Test Case 1: md5 key = 0x0b * 16, sha1 key = 0x0b * 20.
    check_digest(
        "md5",
        crypto.unhex("0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b"),
        b"Hi There",
        "9294727a3638bb1c13f48ef8158bfc9d",
        16,
        64,
    )
    check_digest(
        "sha1",
        k1,
        b"Hi There",
        "b617318655057264e28bc0b6fb378c8ef146be00",
        20,
        64,
    )

    # digestmod names are ASCII-case-folded: "SHA256" resolves as "sha256".
    assert hmac.digest(b"k", b"m", "SHA256") == hmac.digest(b"k", b"m", "sha256")
    # `.name` is the lowercase Python spelling regardless of the input case.
    assert hmac.new(b"k", b"m", "SHA256").name == "hmac-sha256"

    # str key/msg (shared ZapStr byte ABI) match the bytes form.
    assert hmac.digest("key", "msg", "sha256") == hmac.digest(b"key", b"msg", "sha256")

    # msg omitted via the digestmod keyword hashes the empty message.
    assert hmac.new(b"key", digestmod="sha256").hexdigest() == crypto.hex(hmac.digest(b"key", b"", "sha256"))

    # compare_digest: equal, unequal, and length-mismatch cases; str and bytes.
    assert hmac.compare_digest(b"abc", b"abc")
    assert not hmac.compare_digest(b"abc", b"abd")
    assert not hmac.compare_digest(b"abc", b"abcd")
    assert hmac.compare_digest("abc", "abc")
    assert not hmac.compare_digest("abc", "abd")

    # An unknown digestmod raises a catchable ValueError.
    auto raised = False
    try:
        auto bad = hmac.new(b"k", b"m", "sha999")
    except ValueError:
        raised = True
    assert raised

    # compare_digest of strings with non-ASCII characters raises TypeError.
    raised = False
    try:
        auto eq = hmac.compare_digest("é", "é")
    except TypeError:
        raised = True
    assert raised

    print("hmac module: PASS")
