# crypto PR3 (#1951): JWK-component export, as a walled garden. Each export is
# round-tripped back through the matching *_key_pem builder and the rebuilt key
# must sign/verify against the original, which proves the components are correct
# AND that the list[bytes] results read back as bytes under subscript. Disposable
# RSA / P-256 keys from OpenSSL 3.5.0; the Ed25519 key is generated in-process.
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
    # RSA public numbers [n, e] -> rebuild public key -> verify.
    auto pn = crypto.rsa_public_numbers(rsa_pub)
    assert len(pn) == 2
    bytes n = pn[0]
    bytes e = pn[1]
    auto rebuilt_pub = crypto.rsa_public_key_pem(n, e)
    auto sig = crypto.rsa_sha256_sign(rsa_priv, "m")
    assert crypto.rsa_sha256_verify(rebuilt_pub, "m", sig)

    # RSA private numbers -> rebuild private key -> sign.
    auto prn = crypto.rsa_private_numbers(rsa_priv)
    assert len(prn) == 8
    auto rebuilt_priv = crypto.rsa_private_key_pem(
        prn[0],
        prn[1],
        prn[2],
        prn[3],
        prn[4],
        prn[5],
        prn[6],
        prn[7],
    )
    auto sig2 = crypto.rsa_sha256_sign(rebuilt_priv, "m")
    assert crypto.rsa_sha256_verify(rsa_pub, "m", sig2)
    auto nopriv = False
    try:
        auto x = crypto.rsa_private_numbers(rsa_pub)
    except ValueError:
        nopriv = True
    assert nopriv

    # EC public numbers [x, y] -> rebuild -> verify (P-256, 32-byte coords).
    auto xy = crypto.ec_public_numbers(p256_pub)
    assert len(xy) == 2
    bytes x = xy[0]
    bytes y = xy[1]
    assert len(x) == 32 and len(y) == 32
    auto rebuilt_ecpub = crypto.p256_public_key_pem(x, y)
    auto esig = crypto.p256_sha256_sign(p256_priv, "m")
    assert crypto.p256_sha256_verify(rebuilt_ecpub, "m", esig)

    # EC private value d -> rebuild private key -> sign.
    auto d = crypto.ec_private_value(p256_priv)
    assert len(d) == 32
    auto rebuilt_ecpriv = crypto.p256_private_key_pem(d)
    auto esig2 = crypto.p256_sha256_sign(rebuilt_ecpriv, "m")
    assert crypto.p256_sha256_verify(p256_pub, "m", esig2)

    # Ed25519 raw export -> rebuild -> verify.
    auto ed = crypto.ed25519_generate()
    bytes seed = crypto.ed_private_bytes(ed)
    bytes rawpub = crypto.ed_public_bytes(ed)
    assert len(seed) == 32 and len(rawpub) == 32
    auto rebuilt_ed = crypto.ed25519_private_key_pem(seed)
    auto rebuilt_edpub = crypto.ed25519_public_key_pem(rawpub)
    auto edsig = crypto.ed25519_sign(rebuilt_ed, "m")
    assert crypto.ed25519_verify(rebuilt_edpub, "m", edsig)

    print("crypto PR3 export: PASS")
