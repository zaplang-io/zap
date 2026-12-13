# Golden fixture: AEAD breadth (zaplang-io/zap#1950).
#
# AES-128/192/256-GCM (the key length selects the cipher), an 8..128-byte GCM
# nonce, AESGCM.generate_key / ChaCha20Poly1305.generate_key, and the distinct
# crypto.InvalidTag (subclass of ValueError) for an authentication failure. The
# AES-256 / ChaCha20-Poly1305 32-byte-key, 12-byte-nonce surface is in the
# crypto_aead case. Known-answer vectors: the McGrew/NIST GCM "zero" tags for
# each key size, the McGrew AES-128-GCM Test Case 4, and an 8-byte-nonce value,
# all generated with OpenSSL's EVP (the same backend the runtime uses).
import crypto

def main():
    # --- NIST/McGrew "zero" tags per key size (empty plaintext and AAD) ---
    auto n12 = crypto.unhex("000000000000000000000000")
    assert crypto.hex(crypto.aes256gcm_encrypt(crypto.unhex("00000000000000000000000000000000"), n12, b"")) == "58e2fccefa7e3061367f1d57a4e7455a"
    assert crypto.hex(crypto.aes256gcm_encrypt(crypto.unhex("000000000000000000000000000000000000000000000000"), n12, b"")) == "cd33b28ac773f74ba00ed1f312572435"
    assert crypto.hex(crypto.aes256gcm_encrypt(crypto.unhex("0000000000000000000000000000000000000000000000000000000000000000"), n12, b"")) == "530f8afbc74536b9a963b4f1c4cb738b"

    # --- McGrew AES-128-GCM Test Case 4 (ct || tag) and its round-trip ---
    auto k128 = crypto.unhex("feffe9928665731c6d6a8f9467308308")
    auto n128 = crypto.unhex("cafebabefacedbaddecaf888")
    auto pt = crypto.unhex(
        "d9313225f88406e5a55909c5aff5269a86a7a9531534f7da2e4c303d8a318a721c3c0c95956809532fcf0e2449a6b525b16aedf5aa0de657ba637b39",
    )
    auto aad = crypto.unhex("feedfacedeadbeeffeedfacedeadbeefabaddad2")
    auto ct128 = crypto.aes256gcm_encrypt(k128, n128, pt, aad)
    assert crypto.hex(ct128) == "42831ec2217774244b7221b784d0d49ce3aa212f2c02a4e035c17e2329aca12e21d514b25466931c7d8f6a5aac84aa051ba30b396a0aac973d58e0915bc94fbc3221a5db94fae95ae7121a47"
    assert crypto.aes256gcm_decrypt(k128, n128, ct128, aad) == pt

    # --- Round-trips for all three key sizes (AAD and no AAD) ---
    for keylen in [16, 24, 32]:
        auto k = crypto.random_bytes(keylen)
        auto n = crypto.random_bytes(12)
        auto c = crypto.aes256gcm_encrypt(k, n, b"a message", b"hdr")
        assert crypto.aes256gcm_decrypt(k, n, c, b"hdr") == b"a message"
        auto c2 = crypto.aes256gcm_encrypt(k, n, b"no aad")
        assert crypto.aes256gcm_decrypt(k, n, c2) == b"no aad"

    # --- Wide nonces (8..128 bytes) ---
    auto zk = crypto.unhex(
        "0000000000000000000000000000000000000000000000000000000000000000",
    )
    assert crypto.hex(crypto.aes256gcm_encrypt(zk, crypto.unhex("0011223344556677"), b"hi")) == "821bcc8226c8cdb049aff98652be14dc5fd2"
    for nlen in [8, 12, 13, 16, 64, 128]:
        auto wn = crypto.random_bytes(nlen)
        auto wk = crypto.random_bytes(16)
        auto wc = crypto.aes256gcm_encrypt(wk, wn, b"wide")
        assert crypto.aes256gcm_decrypt(wk, wn, wc) == b"wide"

    # --- Key / nonce length validation (plain ValueError) ---
    for badkey in [15, 20, 33]:
        auto raisedk = False
        try:
            crypto.aes256gcm_encrypt(crypto.random_bytes(badkey), n12, b"x")
        except ValueError:
            raisedk = True
        assert raisedk
    for badnonce in [0, 7, 129]:
        auto raisedn = False
        try:
            crypto.aes256gcm_encrypt(zk, crypto.random_bytes(badnonce), b"x")
        except ValueError:
            raisedn = True
        assert raisedn

    # --- generate_key ---
    assert len(crypto.aesgcm_generate_key(128)) == 16
    assert len(crypto.aesgcm_generate_key(192)) == 24
    assert len(crypto.aesgcm_generate_key(256)) == 32
    assert len(crypto.chacha20poly1305_generate_key()) == 32
    # A generated key round-trips.
    auto gk = crypto.aesgcm_generate_key(256)
    auto gn = crypto.random_bytes(12)
    assert crypto.aes256gcm_decrypt(gk, gn, crypto.aes256gcm_encrypt(gk, gn, b"gen")) == b"gen"
    auto ck = crypto.chacha20poly1305_generate_key()
    assert crypto.chacha20poly1305_decrypt(ck, n12, crypto.chacha20poly1305_encrypt(ck, n12, b"gen")) == b"gen"
    # A bad bit_length raises ValueError.
    auto raisedb = False
    try:
        crypto.aesgcm_generate_key(64)
    except ValueError:
        raisedb = True
    assert raisedb

    # --- An authentication failure raises crypto.InvalidTag (⊂ ValueError) ---
    auto key = crypto.random_bytes(32)
    auto nonce = crypto.random_bytes(12)
    auto good = crypto.aes256gcm_encrypt(key, nonce, b"secret")
    auto tampered = bytes([good[0] ^ 1]) + good[1:]
    # Caught specifically as crypto.InvalidTag.
    auto as_tag = False
    try:
        crypto.aes256gcm_decrypt(key, nonce, tampered)
    except crypto.InvalidTag:
        as_tag = True
    assert as_tag
    # And still caught by the broader except ValueError.
    auto as_ve = False
    try:
        crypto.aes256gcm_decrypt(key, nonce, tampered)
    except ValueError:
        as_ve = True
    assert as_ve
    # A bad key LENGTH is a plain ValueError, distinguishable from InvalidTag:
    # the InvalidTag clause does not catch it; the ValueError clause does.
    auto len_as_tag = False
    auto len_as_ve = False
    try:
        crypto.aes256gcm_encrypt(crypto.random_bytes(15), nonce, b"x")
    except crypto.InvalidTag:
        len_as_tag = True
    except ValueError:
        len_as_ve = True
    assert len_as_ve and not len_as_tag

    print("crypto AEAD breadth: PASS")
