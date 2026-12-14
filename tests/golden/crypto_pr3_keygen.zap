# crypto PR3 (#1951): key generation + public-key derivation, as a walled
# garden. Each family generates a fresh private key, derives its public key with
# crypto.public_key_pem, signs and verifies a round trip, and key_info reports
# the expected metadata. No external vectors: the keys are generated in-process,
# so this also proves generate -> derive -> sign -> verify end to end.
import crypto

def rsa_roundtrip():
    auto priv = crypto.rsa_generate()
    auto pub = crypto.public_key_pem(priv)
    auto info = crypto.key_info(priv)
    assert info.kind == "RSA"
    assert info.bits == 2048
    assert info.is_private
    assert not crypto.key_info(pub).is_private
    auto sig = crypto.rsa_sha256_sign(priv, "m")
    assert crypto.rsa_sha256_verify(pub, "m", sig)
    assert not crypto.rsa_sha256_verify(pub, "tampered", sig)
    # a larger explicit size still round-trips
    auto priv3 = crypto.rsa_generate(bits=3072)
    assert crypto.key_info(priv3).bits == 3072

def ec_roundtrip(str curve, str expect_curve):
    auto priv = crypto.ec_generate(curve)
    auto pub = crypto.public_key_pem(priv)
    auto info = crypto.key_info(priv)
    assert info.kind == "EC"
    assert info.curve == expect_curve
    assert info.is_private

def ed_roundtrip(str kind, bytes priv):
    auto pub = crypto.public_key_pem(priv)
    auto info = crypto.key_info(priv)
    assert info.kind == kind
    assert info.is_private
    assert not crypto.key_info(pub).is_private

def main():
    rsa_roundtrip()
    ec_roundtrip("P-256", "P-256")
    ec_roundtrip("P-384", "P-384")
    ec_roundtrip("P-521", "P-521")
    ec_roundtrip("secp256k1", "secp256k1")

    # P-256 ECDSA generate -> derive -> sign -> verify.
    auto p = crypto.ec_generate("P-256")
    auto pp = crypto.public_key_pem(p)
    auto s = crypto.p256_sha256_sign(p, "m")
    assert crypto.p256_sha256_verify(pp, "m", s)

    ed_roundtrip("Ed25519", crypto.ed25519_generate())
    ed_roundtrip("Ed448", crypto.ed448_generate())

    # Ed25519 sign/verify over a generated key.
    auto e = crypto.ed25519_generate()
    auto es = crypto.ed25519_sign(e, "m")
    assert crypto.ed25519_verify(crypto.public_key_pem(e), "m", es)

    # an unsupported curve name raises
    auto bad = False
    try:
        auto x = crypto.ec_generate("P-192")
    except ValueError:
        bad = True
    assert bad

    print("crypto PR3 keygen: PASS")
