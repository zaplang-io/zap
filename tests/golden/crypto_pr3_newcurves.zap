# crypto PR3 (#1952): the added curve/hash pairs secp256k1 (ES256K), Ed448, and
# RSA SHA-224 / SHA-1-verify, as a walled garden. Interop signatures over
#   "zap crypto pr3 interop vector"
# were produced with OpenSSL 3.5.0; key_info now accepts secp256k1 and Ed448.
import crypto

def main():
    auto rsa_priv = """
-----BEGIN PRIVATE KEY-----
MIIEvwIBADANBgkqhkiG9w0BAQEFAASCBKkwggSlAgEAAoIBAQDtJ1cFf7hJ3HCI
Jeo2xqe/t/q1VnhKd4zHasHnWYBFm054g6EKEc5s8fYFiJY4zayxskfGeNCe4+Oq
ehwPVs2pJKXkdiJTM7iWO5xAOEXs2sMS88cxwYlEi6qxK5yBwqHzWd5RHoxqdmCX
4hRZskLSQSNMC5pJibONDbVSs8oz6FSEBU2FH5toLHjPvqnJP+1SC+Hq5YGlvC+c
I4f5tSJUXgDrWeEcx6VPxLIr6FnbBdK00KR8Zt1HnQTpNlgvdpecE3fLbA9ubiaA
NvyoKHWDVFuAMSiXuEB8UlKUUhOAnEf/TlKyHXesiKQ4P6RaT9f8IrSRb6aF4cI2
ygr3LYsvAgMBAAECggEANTY7h2dWAXSt506ik/HVF+Z/IYsqaIMUmnYw1ek2J+gm
HlJiovDF4ZoU+r7f/hTgJ+r5weW/4bb+kXTesO5oLQilFHMRVpvnUgZEFADMZ83a
MXlze42ScEfqX+CKOG9kiUbj5E23cffnyoyWxl2CMs0cz2ZXEyMLn52wzsK6nxSW
tw2wJtWJVAnYeGYoIUkv7cVf76sbgOHVn8njaHn7QQdtwiC6+M0K7PcVeZck/eon
egoJYq7jrzkUlhKnEN1wjfWKv1b4Ve9K7vOI4RZ3AUxA/NxRWu2/11citJLKNHMD
2sJPm99qfCTSPRRohPM2I9l2tee5Ghc9nzrFl8TDqQKBgQD3jilj7IUe4/z/K8or
JbnNqMfBb1pFfqab/36TPdCSznvI6lkyesrCte08vZpm4Q+nYhKGYDmihd1646DK
H2jwBq35z3s36rz9HTt1x/VuF/HuHiU5SiwjESF9V2kjlyzJGYFpXkovdlUimzdj
PvbN3lJK769eG5QQV2glSYc0kwKBgQD1Plfg877IC0+5qqn9/uGNX6w88hTQzwYB
DTy1C5ofzxge8U8A821VvoW3MMUn9/CKD1NtdyJXq9oJ/jdMyYU/WUORJ0/Hbhx9
n/DbqhYGHjAyfHfd+gRUEGufXKw8VVmxvGqPs9X087F9KI3yAuSN1Q0bs9lVmN3h
q21NnknsdQKBgQCmH51A8/iFOUOOzQj3GXLtQuUBtsLiPdJ6fuKm1mWADtZchn7i
9CnarhEMoMPbZA6IKbT6vdoPaTuuetBsstVNtX3MVOKALKM0TAiZyly1y5XLUCl0
n4Ss55MMtLrWal1geiAw4FhyLzuEZJqvnBItJpMcvGl3gpRCvxUhaI01xwKBgQD0
e+AzvAq3dr9WAtNRCSVmQLh+UX964sfDiKS6gAR4LYaIYlw2QHcBAdxf0djajYxY
tgqfmCK+b+4ABFSw0j1p990p+ZzI3fa9LhN5iUhHdRTrX7ZHrpVeELiZuFNkGlo+
m+1HsSpc9gw9D47icwvScVCOC29gq/KWpMVkmaZseQKBgQC58Wg5P4Q+7uO9NKWF
T8oDj4JzzG7FCvW86TYtdbzNRY8EjB6HmO16L5pnBgxOGSxyDrYbuLyHA59Legvt
iBLWBBoaESYCnnlg01eVgpns/DzJTEofvYo65juL0JFUwRygV+nrqkLKd1iZO7AM
IyPPAKfMG6T7OkyqvSyk4Q0Efg==
-----END PRIVATE KEY-----
"""
    auto rsa_pub = """
-----BEGIN PUBLIC KEY-----
MIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEA7SdXBX+4SdxwiCXqNsan
v7f6tVZ4SneMx2rB51mARZtOeIOhChHObPH2BYiWOM2ssbJHxnjQnuPjqnocD1bN
qSSl5HYiUzO4ljucQDhF7NrDEvPHMcGJRIuqsSucgcKh81neUR6ManZgl+IUWbJC
0kEjTAuaSYmzjQ21UrPKM+hUhAVNhR+baCx4z76pyT/tUgvh6uWBpbwvnCOH+bUi
VF4A61nhHMelT8SyK+hZ2wXStNCkfGbdR50E6TZYL3aXnBN3y2wPbm4mgDb8qCh1
g1RbgDEol7hAfFJSlFITgJxH/05Ssh13rIikOD+kWk/X/CK0kW+mheHCNsoK9y2L
LwIDAQAB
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
    auto ed448_priv = """
-----BEGIN PRIVATE KEY-----
MEcCAQAwBQYDK2VxBDsEOaq1/LVnD3dHf8Z+LVV7jsU7ynZx6DBOTVZJS00sVF+n
Iq2K6QVeH2GX7pK1WTxK05O29xfUqSWZ2Q==
-----END PRIVATE KEY-----
"""
    auto ed448_pub = """
-----BEGIN PUBLIC KEY-----
MEMwBQYDK2VxAzoAolkkqEVmTndEC4+QMgvZlP4DIk9XI37JFiYe0PWrtn70HuQ9
oi1AHgG9TtE72LlTYE3tfRb57b0A
-----END PUBLIC KEY-----
"""
    auto rsa224_hex = "b1a2ca13d4e603999263387296b12f55a39d557454c0385d1d41480b2e9d47fc18372350a9ddc03f0ecc5046174616bbd28adb4bac7a0090fad0e79442ab7e0c13be21abe2ecc031637a28f0219a063a80e53a36cf8c806792f15f920338aaa7701c4ff081451630e5e0f501ccbd14a5bc9319e33fa2b38875999abd83d48bbf0565675adc13d2ae703c3a7c0dc149cc771e279a1a29e2ec6a55094fc70aa2b7aba08ae7b4f70723ce6ba338eafeb850f5803c0f00aa29ad72029459e21f88b8750c14625c4e18fa93d11455a04a685b016a7cc8ed470e43e13ea1e82dc461a3e971f5ca45f2081680cb095444fbcdee4625b2f116415a21a8b38ee37095d096"
    auto rsa1_hex = "59fa2774b417854fc479133aee778b54568adebcd295d75f51d79206654187a288eaf9ad2d5b4ca87168dcab68dd26b9dc99b90324c0e651b459ffd8c956f1b4a446c83858d24f75cb3f9abe317bd2515fc3bbb5643d969efabf65abbb37a37da9f1c1f54076bb7aeab5c0af4368dac49d32ab823b576b4a21d66ff9715cb62488f5e0d5ba4b534045727a23c47a07c3365f7bc427be0b277157e77c0ddfa6d9bbb73303bf5a026030c8e2a5eda03201ac82d7cf06a418ed7f13eac1113e8d6fd9a3985ff85639388c8b90c3888bb4bd73b7b961fc7d95b5946e0f7c4edaf5d61862bf5740301d5bb74d20b194cc33498d4e9c139c895add80c65c41f8120898"
    auto k1_der_hex = "3046022100ba3a601f35d8ac40305c72c25fa330e571050670250dc4adff01f73aac2c827c022100c4f5bc1698a5a48a5c48b7f8b6f2f6c57ed1aaa061d2ae9f6fb6e310bfaa347a"
    auto ed448_sig_hex = "34f25309b72eacfa8e32221dc37ce851201d2cf0f0ab1f0a11fc27477b7dd0c5fec28f29db50e30948811fb3aada0611e3f4280fc750492380b61ca0eb1b52e8496e0606ec05b4b2c68e64db4b51d0e50bda76c3e046c40eefd000a4634154321653ed01e93749a03d75fe61423739fc3500"
    auto msg = "zap crypto pr3 interop vector"
    # secp256k1 sign/verify round trip + OpenSSL DER interop.
    auto ksig = crypto.secp256k1_sha256_sign(k1_priv, msg)
    assert len(ksig) == 64
    assert crypto.secp256k1_sha256_verify(k1_pub, msg, ksig)
    assert not crypto.secp256k1_sha256_verify(k1_pub, "tampered", ksig)
    auto krs = crypto.ecdsa_der_to_rs(crypto.unhex(k1_der_hex), "secp256k1")
    assert crypto.secp256k1_sha256_verify(k1_pub, msg, krs)
    assert crypto.key_info(k1_priv).kind == "EC"
    assert crypto.key_info(k1_priv).curve == "secp256k1"

    # Ed448 sign/verify round trip + OpenSSL interop.
    auto e4 = crypto.ed448_sign(ed448_priv, msg)
    assert len(e4) == 114
    assert crypto.ed448_verify(ed448_pub, msg, e4)
    assert crypto.ed448_verify(ed448_pub, msg, crypto.unhex(ed448_sig_hex))
    assert not crypto.ed448_verify(ed448_pub, "tampered", e4)
    assert crypto.key_info(ed448_priv).kind == "Ed448"

    # RSA SHA-224 round trip + OpenSSL interop.
    auto s224 = crypto.rsa_sha224_sign(rsa_priv, msg)
    assert crypto.rsa_sha224_verify(rsa_pub, msg, s224)
    assert crypto.rsa_sha224_verify(rsa_pub, msg, crypto.unhex(rsa224_hex))
    assert not crypto.rsa_sha224_verify(rsa_pub, "tampered", s224)

    # RSA SHA-1 verify (counterpart to the existing rsa_sha1_sign).
    auto s1 = crypto.rsa_sha1_sign(rsa_priv, msg)
    assert crypto.rsa_sha1_verify(rsa_pub, msg, s1)
    assert crypto.rsa_sha1_verify(rsa_pub, msg, crypto.unhex(rsa1_hex))
    assert not crypto.rsa_sha1_verify(rsa_pub, "tampered", s1)

    # Ed448 raw export round trip.
    bytes seed = crypto.ed_private_bytes(ed448_priv)
    bytes rawpub = crypto.ed_public_bytes(ed448_priv)
    assert len(seed) == 57 and len(rawpub) == 57
    auto rebuilt = crypto.ed448_private_key_pem(seed)
    auto rpub = crypto.ed448_public_key_pem(rawpub)
    assert crypto.ed448_verify(rpub, msg, crypto.ed448_sign(rebuilt, msg))

    print("crypto PR3 new curves: PASS")
