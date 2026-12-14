# crypto PR3 (#1952): DER <-> JOSE r||s ECDSA conversion helpers (D-0126 amended:
# DER is surfaced only through these explicit helpers, never on the sign/verify
# path). The embedded DER signatures were produced by OpenSSL 3.5.0
# (`openssl dgst -sha256 -sign key`) over the message
#   "zap crypto pr3 interop vector"
# so converting them to r||s and verifying proves interop with external DER
# tooling (TLS / X.509 / WebAuthn).
import crypto

def main():
    auto p256_priv = """
-----BEGIN PRIVATE KEY-----
MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgRWWrggeWdeKyeUC4
S1ZyooET5DWHpi0ju1uM9ICF/sGhRANCAATUcdwDwrvH0WrODEnPYEL4KSQl4Pan
IUTuH8o3fj66gtidpTfWLPzsyIfse6Z/pZAarGP2wj5AJs2zO0h78I01
-----END PRIVATE KEY-----
"""
    auto p256_pub = """
-----BEGIN PUBLIC KEY-----
MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAE1HHcA8K7x9FqzgxJz2BC+CkkJeD2
pyFE7h/KN34+uoLYnaU31iz87MiH7Humf6WQGqxj9sI+QCbNsztIe/CNNQ==
-----END PUBLIC KEY-----
"""
    auto k1_priv = """
-----BEGIN PRIVATE KEY-----
MIGEAgEAMBAGByqGSM49AgEGBSuBBAAKBG0wawIBAQQgiWeaIHbWd+fwVmd/zXky
nah3pduof/ZFG/1+I1o16VmhRANCAASjghx9eNYLHRjr4/Fkz5JK7++FLl6v9EPd
b1hlFRuSIqpLW6iJ+PeiAZQ66RIsp1jNJZr2ch+1OpTU03PGQcDB
-----END PRIVATE KEY-----
"""
    auto k1_pub = """
-----BEGIN PUBLIC KEY-----
MFYwEAYHKoZIzj0CAQYFK4EEAAoDQgAEo4IcfXjWCx0Y6+PxZM+SSu/vhS5er/RD
3W9YZRUbkiKqS1uoifj3ogGUOukSLKdYzSWa9nIftTqU1NNzxkHAwQ==
-----END PUBLIC KEY-----
"""
    auto p256_der_hex = "30460221008d975102e48e32b0e950a9baa15faf7a446ac4b997ae7119a1d6e7f039fcaefd022100cee78f3e013ef06cc999ab5bafc812bdb3e7a8eb6725ea1c07f1c1310c7b0248"
    auto k1_der_hex = "3046022100ba3a601f35d8ac40305c72c25fa330e571050670250dc4adff01f73aac2c827c022100c4f5bc1698a5a48a5c48b7f8b6f2f6c57ed1aaa061d2ae9f6fb6e310bfaa347a"
    auto msg = "zap crypto pr3 interop vector"
    # 1. An OpenSSL DER P-256 signature -> r||s -> verify.
    auto rs = crypto.ecdsa_der_to_rs(crypto.unhex(p256_der_hex), "P-256")
    assert len(rs) == 64
    assert crypto.p256_sha256_verify(p256_pub, msg, rs)

    # 2. r||s -> DER -> r||s is a faithful round trip.
    auto der2 = crypto.ecdsa_rs_to_der(rs, "P-256")
    auto rs2 = crypto.ecdsa_der_to_rs(der2, "P-256")
    assert rs == rs2

    # 3. A Zap r||s signature converts to DER and back, and still verifies.
    auto zrs = crypto.p256_sha256_sign(p256_priv, msg)
    auto zder = crypto.ecdsa_rs_to_der(zrs, "P-256")
    auto zrs2 = crypto.ecdsa_der_to_rs(zder, "P-256")
    assert crypto.p256_sha256_verify(p256_pub, msg, zrs2)

    # 4. secp256k1 interop: an OpenSSL DER secp256k1 signature verifies.
    auto krs = crypto.ecdsa_der_to_rs(crypto.unhex(k1_der_hex), "secp256k1")
    assert len(krs) == 64
    assert crypto.secp256k1_sha256_verify(k1_pub, msg, krs)

    # 5. Malformed DER and a wrong-length r||s both raise ValueError.
    auto bad1 = False
    try:
        auto a = crypto.ecdsa_der_to_rs(b"not-der", "P-256")
    except ValueError:
        bad1 = True
    assert bad1
    auto bad2 = False
    try:
        auto b = crypto.ecdsa_rs_to_der(b"short", "P-256")
    except ValueError:
        bad2 = True
    assert bad2

    print("crypto PR3 der ecdsa: PASS")
