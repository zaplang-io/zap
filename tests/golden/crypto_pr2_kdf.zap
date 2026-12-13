# Golden fixture: key-derivation parity (zaplang-io/zap#1949).
#
# HKDFExpand (crypto.hkdf_expand, RFC 5869 section 2.3 expand-only), the added
# KDF digest names (md5/sha3_256/sha512_256/blake2b plus ASCII case-folding) for
# pbkdf2_hmac and hkdf, and the scrypt `maxmem` keyword. Known-answer vectors:
# RFC 5869 Appendix A expand cases 1 and 3; pbkdf2 digests cross-checked against
# CPython hashlib.pbkdf2_hmac; RFC 7914 scrypt Test Vector 2. The dklen=None
# default (native length) and the dklen==0 ValueError are in crypto_pbkdf2.
import crypto

def main():
    # --- HKDF-Expand (RFC 5869) ---
    # Appendix A Test Case 1 (SHA-256): PRK, info, L = 42.
    auto prk1 = crypto.unhex(
        "077709362c2e32df0ddc3f0dc47bba6390b6c73bb50f9c3122ec844ad7c2b3e5",
    )
    auto info1 = crypto.unhex("f0f1f2f3f4f5f6f7f8f9")
    assert crypto.hex(crypto.hkdf_expand("sha256", prk1, 42, info1)) == "3cb25f25faacd57a90434f64d0362f2a2d2d0a90cf1a5a4c5db02d56ecc4c5bf34007208d5b887185865"
    # Test Case 3 (SHA-256, empty info): info omitted.
    auto prk3 = crypto.unhex(
        "19ef24a32c717b167f33a91d6f648bdf96596776afdb6377ac434c1c293ccb04",
    )
    assert crypto.hex(crypto.hkdf_expand("sha256", prk3, 42)) == "8da4e775a563c18f715f802a063c5a31b8a11f5c5ee1879ec3454e5f3c738d2d9d201395faa4b61a96c8"
    # Length control and error paths.
    assert len(crypto.hkdf_expand("sha256", prk3, 16)) == 16
    auto raised = False
    try:
        crypto.hkdf_expand("sha256", prk3, 0)
    except ValueError:
        raised = True
    assert raised
    raised = False
    try:
        crypto.hkdf_expand("sha999", prk3, 16)
    except ValueError:
        raised = True
    assert raised

    # --- pbkdf2 with the added digest names (CPython hashlib KATs) ---
    assert crypto.hex(crypto.pbkdf2_hmac("md5", "password", "salt", 1000, 32)) == "8d189946a32d883622a16ae18af0632f5791d5e7b1abb0ab1757d28ce3405614"
    assert crypto.hex(crypto.pbkdf2_hmac("sha3_256", "password", "salt", 1000, 32)) == "ee56a9b7311bb081d0bbfa8dc3c2798f30abbbec6344426829d956ed06eaecab"
    assert crypto.hex(crypto.pbkdf2_hmac("sha512_256", "password", "salt", 1000, 32)) == "f7e4fb1d98c78b615f585f974af8cd97651a244f4c5004189d136fed65652fa0"
    assert crypto.hex(crypto.pbkdf2_hmac("blake2b", "password", "salt", 1000, 32)) == "bea9c4f32ea86aa9965157f6eaa2c5e8d8e0362ea12e3af854d1d5db62b276a9"
    # ASCII case-folding: "SHA256" resolves as "sha256".
    assert crypto.pbkdf2_hmac("SHA256", "password", "salt", 1000, 32) == crypto.pbkdf2_hmac("sha256", "password", "salt", 1000, 32)
    # Omitted dklen derives the new digest's native length.
    assert len(crypto.pbkdf2_hmac("sha3_256", "password", "salt", 10)) == 32
    assert len(crypto.pbkdf2_hmac("blake2b", "password", "salt", 10)) == 64

    # --- hkdf (extract-and-expand) with the added digest names ---
    auto hk = crypto.hkdf("sha3_256", "ikm", 32)
    assert len(hk) == 32
    assert hk == crypto.hkdf("sha3_256", "ikm", 32)
    assert len(crypto.hkdf("blake2b", "ikm", 64)) == 64

    # --- scrypt maxmem (#1949) ---
    # maxmem=0 is OpenSSL's default cap; the output is independent of maxmem.
    assert crypto.hex(crypto.scrypt("password", "salt", 1024, 8, 1, 32, 0)) == "16dbc8906763c7f048977a68f9d305f7710e068ca2cd95dab372125bb3f19608"
    assert crypto.scrypt("password", "salt", 1024, 8, 1, 32) == crypto.scrypt("password", "salt", 1024, 8, 1, 32, 0)
    # A larger maxmem raises the cap (RFC 7914 Test Vector 2: N=1024, r=8, p=16).
    assert crypto.hex(crypto.scrypt("password", "NaCl", 1024, 8, 16, 64, 134217728)) == "fdbabe1c9d3472007856e7190d01e9fe7c6ad7cbc8237830e77376634b3731622eaf30d92e22a3886ff109279d9830dac727afb94a83ee6d8360cbdfa2cc0640"
    # A maxmem too small for the cost raises ValueError.
    raised = False
    try:
        crypto.scrypt("password", "salt", 1024, 8, 1, 32, 1024)
    except ValueError:
        raised = True
    assert raised
    # A negative maxmem raises ValueError.
    raised = False
    try:
        crypto.scrypt("password", "salt", 1024, 8, 1, 32, -1)
    except ValueError:
        raised = True
    assert raised

    print("crypto KDF parity: PASS")
