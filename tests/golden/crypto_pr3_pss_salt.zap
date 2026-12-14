# crypto PR3 (#1952): RSA-PSS salt length. Signing defaults to the JOSE DIGEST
# salt and now accepts crypto.PSS_SALT_MAX; verification auto-detects the salt
# length, so both a DIGEST-salt and a MAX-salt signature verify. The two embedded
# signatures were produced by OpenSSL 3.5.0 over the message
#   "zap crypto pr3 interop vector"
# with `-sigopt rsa_pss_saltlen:digest` and `:max` respectively.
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
    auto pss_digest_hex = "e7c9b6c08b91ae20a6de0c918b26a0a1d628b9079435ea09bb7f5845c7fdf7aa425126e636017ce85df10ca9c2bda3885a231e18eb6afe41ac776fcd8c9872fe412d6b7476ff5d02f718336c8d95e80fee19c08195ea56fc797e8f220f1956eb691e82d5ecc5ab0634258b0b856bce92a309eb5aed8f71db2e998cd4581fa3c62ced559216368e411c4aebdd5aa11c34e17b6fea5137014703b3df43f3cc98df8cdf4b72d40bebf1c806017e1582156e3f49a25adb9487b6901493e14d4f41006799689eb48dccb95fccef3ec92e58d1c4e2b7652bfc7d15caba06540e1d93a5ec2226a19f61227ec2422862f3e8b6cb966c01c65db476a9e8144c6f67601a57"
    auto pss_max_hex = "ad53acad723e706f664d93a618b7fca30020bbe6d4055c5467188d5644b65c26e310f5c685da14f169fa1f81776c798d4e2bc9394283a13244c7fe1987593a036b4a6e0b8336d2781ed4305af7f03f8e9c3179743a3c2d6cc3c4a5e2096c7dd60016195702a7ecfa9ea766a92c849fbf5c135ff8b4dd34aa8865a8a381746d4191af097c9377be463dac8f6408d53611e8e75e80585d120ccc014ff52f4f1092e58c62c7fe1445dbb60a57708884d40f3e4fe4d682a371aaf5bc4a560b578d25caf16cdde3d23187497e691a620fa9e8f5361fb1708e7d3dcf5ce0b074e0dd55137d873f80dd58ecfd56a70b9957a99c8401b5fb093f58a395c4e95da6ad1c7f"
    auto msg = "zap crypto pr3 interop vector"
    # 1. Both OpenSSL signatures (digest-salt and max-salt) verify via auto-detect.
    assert crypto.rsa_pss_sha256_verify(rsa_pub, msg, crypto.unhex(pss_digest_hex))
    assert crypto.rsa_pss_sha256_verify(rsa_pub, msg, crypto.unhex(pss_max_hex))

    # 2. Our own signatures at each salt length verify (round trips).
    auto s_default = crypto.rsa_pss_sha256_sign(rsa_priv, msg)
    auto s_digest = crypto.rsa_pss_sha256_sign(
        rsa_priv,
        msg,
        salt_length=crypto.PSS_SALT_DIGEST,
    )
    auto s_max = crypto.rsa_pss_sha256_sign(
        rsa_priv,
        msg,
        salt_length=crypto.PSS_SALT_MAX,
    )
    assert crypto.rsa_pss_sha256_verify(rsa_pub, msg, s_default)
    assert crypto.rsa_pss_sha256_verify(rsa_pub, msg, s_digest)
    assert crypto.rsa_pss_sha256_verify(rsa_pub, msg, s_max)
    assert not crypto.rsa_pss_sha256_verify(rsa_pub, "tampered", s_max)

    # 3. The SHA-384/512/224 PSS variants round trip at the MAX salt too.
    auto s384 = crypto.rsa_pss_sha384_sign(
        rsa_priv,
        msg,
        salt_length=crypto.PSS_SALT_MAX,
    )
    assert crypto.rsa_pss_sha384_verify(rsa_pub, msg, s384)
    auto s512 = crypto.rsa_pss_sha512_sign(rsa_priv, msg, crypto.PSS_SALT_MAX)
    assert crypto.rsa_pss_sha512_verify(rsa_pub, msg, s512)
    auto s224 = crypto.rsa_pss_sha224_sign(
        rsa_priv,
        msg,
        salt_length=crypto.PSS_SALT_MAX,
    )
    assert crypto.rsa_pss_sha224_verify(rsa_pub, msg, s224)

    # 4. An out-of-range salt_length code raises ValueError.
    auto bad = False
    try:
        auto x = crypto.rsa_pss_sha256_sign(rsa_priv, msg, 7)
    except ValueError:
        bad = True
    assert bad

    print("crypto PR3 pss salt: PASS")
