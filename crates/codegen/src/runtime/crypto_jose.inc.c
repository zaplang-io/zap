/* zap runtime fragment: crypto_jose.inc.c -- one translation unit: #include'd by zaprt.c at a
 * fixed position (order is semantic). NOT a standalone TU; it relies on declarations
 * made earlier in zaprt.c (and may leave a preprocessor #if open for a later
 * fragment). Registered in crates/codegen/src/runtime_manifest.rs; see
 * crates/codegen/FOLDER_ARCHITECTURE.md for the add-a-fragment checklist.
 */
#if !defined(ZAP_NO_OPENSSL)
#include <openssl/bn.h>
#include <openssl/core_names.h> /* OSSL_MAC_PARAM_DIGEST: EVP_MAC HMAC (#1947)  */
#include <openssl/crypto.h> /* CRYPTO_memcmp: constant-time compare (#729)     */
#include <openssl/ec.h>
#include <openssl/ecdsa.h>
#include <openssl/err.h>
#include <openssl/evp.h>
#include <openssl/kdf.h> /* PBKDF2 / HKDF key derivation (#762, #763)           */
#include <openssl/obj_mac.h>
#include <openssl/objects.h>
#include <openssl/pem.h>
#include <openssl/rsa.h>
#include <openssl/ssl.h>
#include <openssl/x509v3.h>

/* ==========================================================================
 * crypto: constant-time byte comparison (ticket #729, D-0131)
 * --------------------------------------------------------------------------
 * `crypto.constant_time_eq(a, b)` returns 1 iff the two byte sequences are
 * equal, comparing them in time independent of their byte *contents*, so a
 * verifier cannot learn through timing how many leading bytes matched (the
 * classic MAC-comparison side channel the downstream JWT library needs, #729).
 *
 * Backed by OpenSSL's `CRYPTO_memcmp`, which is written to compare every byte
 * with no early-out and no data-dependent branch (unlike libc `memcmp`, which
 * the compiler/CPU may short-circuit). OpenSSL is already linked (`-lssl
 * -lcrypto`) for `tls`/RSA, so this needs no new dependency and lives here with
 * the other OpenSSL-backed crypto entries rather than in the self-contained
 * reference-hash section above.
 *
 * Guarantee (see D-0131): for EQUAL-LENGTH inputs the running time is
 * independent of the byte contents. A LENGTH DIFFERENCE is reported as a
 * mismatch (return 0) and the length itself is observable — in the HMAC use
 * case the digest length is a public constant, so this leaks nothing secret.
 * Crucially there is NO branch on byte *contents*: the only early return is on
 * the (non-secret) length. `str` and `bytes` share the `ZapStr*` ABI; empty
 * inputs are valid (two empty inputs are equal). No GC safepoint runs across
 * the call and no allocation is performed. */
int64_t zap_crypto_constant_time_eq(void *a, void *b) {
    const ZapStr *x = (const ZapStr *)a;
    const ZapStr *y = (const ZapStr *)b;
    if (x->len != y->len) {
        /* Length is not secret (it is public in the MAC-comparison use case);
         * this is the only early-out and it never inspects byte contents. */
        return 0;
    }
    /* CRYPTO_memcmp compares all `len` bytes with data-independent timing and
     * returns 0 iff they are equal. With len == 0 it inspects no bytes and
     * returns 0, so two empty inputs compare equal. */
    return CRYPTO_memcmp(x->data, y->data, (size_t)x->len) == 0 ? 1 : 0;
}

/* ==========================================================================
 * crypto: key derivation functions — PBKDF2-HMAC (#762) and HKDF (#763, D-0132)
 * --------------------------------------------------------------------------
 * Both ride OpenSSL (already linked). PBKDF2 (PKCS5_PBKDF2_HMAC) is the only
 * sound password-storage primitive in the stdlib; HKDF (RFC 5869, via the
 * EVP_PKEY_HKDF derive interface) turns one high-entropy secret into one or
 * more sub-keys. Both accept the SHA family by name — "sha1", "sha224",
 * "sha256", "sha384", "sha512" — matching the hashes the module already
 * exposes; an unknown name raises a catchable ValueError. `password`/`salt`/
 * `ikm`/`info` are str|bytes (ZapStr ABI); the derived key is a fresh `bytes`
 * value built last, after the OpenSSL objects are freed. No GC safepoint runs
 * across the derive calls. */

/* Map a Zap hash name to an OpenSSL digest, or NULL if unsupported (#1949).
 * ASCII-case-folded, so "SHA256" and "sha256" both resolve (hashlib.new accepts
 * either). The set matches Python's hashlib/cryptography KDF digests: the SHA-1,
 * SHA-2 and SHA-3/BLAKE2 families plus md5. md5 is permitted because Python's
 * pbkdf2_hmac/HKDF accept it (callers choosing a KDF digest already know the
 * cost); it remains a poor choice, documented, not blocked. */
static const EVP_MD *zap_crypto_kdf_md(const ZapStr *name) {
    size_t n = (size_t)name->len;
    char low[16];
    if (n == 0 || n >= sizeof low) {
        return NULL;
    }
    for (size_t i = 0; i < n; i++) {
        unsigned char c = (unsigned char)name->data[i];
        if (c >= 'A' && c <= 'Z') {
            c = (unsigned char)(c - 'A' + 'a');
        }
        low[i] = (char)c;
    }
    low[n] = '\0';
    if (strcmp(low, "md5") == 0) return EVP_md5();
    if (strcmp(low, "sha1") == 0) return EVP_sha1();
    if (strcmp(low, "sha224") == 0) return EVP_sha224();
    if (strcmp(low, "sha256") == 0) return EVP_sha256();
    if (strcmp(low, "sha384") == 0) return EVP_sha384();
    if (strcmp(low, "sha512") == 0) return EVP_sha512();
    if (strcmp(low, "sha3_256") == 0) return EVP_sha3_256();
    if (strcmp(low, "sha512_256") == 0) return EVP_sha512_256();
    if (strcmp(low, "blake2b") == 0) return EVP_blake2b512();
    return NULL;
}

__attribute__((noreturn)) static void zap_crypto_kdf_raise(const char *msg) {
    zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(msg, (int64_t)strlen(msg)));
    abort(); /* unreachable: zap_panic_typed unwinds */
}

/* An allocation failure of a KDF/AEAD scratch buffer is a catchable MemoryError
 * (#1943), aligning with #1581/#1600: the buffer is a sized, bounded libc
 * allocation, and these entry points lower through an invoke, so a
 * try/except MemoryError catches it. Previously they raised a ValueError. */
__attribute__((noreturn)) static void zap_crypto_kdf_oom(const char *msg) {
    zap_panic_typed(ZAP_EXC_MEMORY_ERROR, zap_str_new(msg, (int64_t)strlen(msg)));
    abort(); /* unreachable: zap_panic_typed unwinds */
}

/* Range-check an int64 byte length or count before the (int) cast OpenSSL's
 * byte-oriented KDF/AEAD APIs require (#1943). OpenSSL takes a C `int` for these
 * lengths, so a value above INT32_MAX would wrap when cast: a truncated PBKDF2
 * iteration count silently weakens the derived key to the low-order remainder,
 * a truncated key length derives only a prefix (the tail reading uninitialized
 * memory), and a truncated AEAD plaintext/AAD drops or de-authenticates the
 * bytes past the wrap. Python's hashlib/cryptography raise OverflowError for the
 * same inputs; Zap raises a catchable ValueError (checked BEFORE any allocation,
 * so a hostile length cannot first reserve gigabytes). A negative value — which
 * cannot occur for a real length but can for a wrapped uint64 count coerced to
 * i64 (#1946) — is rejected too. `what` names the offending parameter. The
 * value is returned as an `int` for the call site once it is known to fit. */
static int zap_crypto_int_len(int64_t v, const char *what) {
    if (v < 0 || v > (int64_t)INT32_MAX) {
        char buf[192];
        int m = snprintf(buf, sizeof buf,
                         "crypto: %s must be between 0 and %d bytes (a larger value would "
                         "truncate when passed to OpenSSL)",
                         what, (int)INT32_MAX);
        size_t len = (m > 0 && (size_t)m < sizeof buf) ? (size_t)m : sizeof buf - 1;
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(buf, (int64_t)len));
    }
    return (int)v;
}

/* crypto.pbkdf2_hmac(hash_name, password, salt, iterations, dklen) -> bytes.
 * Mirrors Python hashlib.pbkdf2_hmac. `dklen == INT64_MIN` is the "default"
 * sentinel the lowering passes for an omitted/None `dklen` — it means the
 * backing hash's native digest length (#1949, replacing the earlier D-0132
 * `dklen == 0` sentinel). Any other non-positive `dklen` (0 or negative) is a
 * ValueError, matching CPython's `ValueError: key length must be greater than
 * 0.`. `iterations <= 0` or an unknown hash name also raise ValueError. */
void *zap_crypto_pbkdf2_hmac(void *hash_name, void *password, void *salt,
                             int64_t iterations, int64_t dklen) {
    const EVP_MD *md = zap_crypto_kdf_md((const ZapStr *)hash_name);
    if (!md) {
        zap_crypto_kdf_raise(
            "crypto.pbkdf2_hmac: unsupported hash_name (use md5/sha1/sha224/"
            "sha256/sha384/sha512/sha3_256/sha512_256/blake2b)");
    }
    if (iterations <= 0) {
        zap_crypto_kdf_raise("crypto.pbkdf2_hmac: iterations must be positive");
    }
    // Range-check the iteration count before deriving (#1943): a count above
    // INT32_MAX would wrap to a different (smaller) value and silently produce a
    // weakened key.
    int c_iterations = zap_crypto_int_len(iterations, "pbkdf2_hmac iterations");
    size_t keylen;
    int c_keylen;
    if (dklen == INT64_MIN) {
        // Omitted/None: the hash's native digest length.
        int dl = EVP_MD_get_size(md);
        keylen = dl > 0 ? (size_t)dl : 0;
        c_keylen = (int)keylen;
    } else if (dklen <= 0) {
        // An explicit 0 (or negative) key length is rejected (CPython: "key
        // length must be greater than 0.").
        zap_crypto_kdf_raise("crypto.pbkdf2_hmac: key length must be greater than 0");
    } else {
        c_keylen = zap_crypto_int_len(dklen, "pbkdf2_hmac dklen");
        keylen = (size_t)dklen;
    }
    const ZapStr *p = (const ZapStr *)password;
    const ZapStr *s = (const ZapStr *)salt;
    int c_plen = zap_crypto_int_len(p->len, "pbkdf2_hmac password length");
    int c_slen = zap_crypto_int_len(s->len, "pbkdf2_hmac salt length");
    uint8_t *out = (uint8_t *)malloc(keylen ? keylen : 1);
    if (!out) {
        zap_crypto_kdf_oom("crypto.pbkdf2_hmac: out of memory");
    }
    int ok = PKCS5_PBKDF2_HMAC(p->data, c_plen,
                               (const unsigned char *)s->data, c_slen,
                               c_iterations, md, c_keylen, out) == 1;
    if (!ok) {
        free(out);
        zap_crypto_kdf_raise("crypto.pbkdf2_hmac: derivation failed");
    }
    void *result = zap_str_new((const char *)out, (int64_t)keylen);
    free(out);
    return result;
}

/* crypto.hkdf(hash_name, ikm, length, salt, info) -> bytes. RFC 5869
 * extract-and-expand. `length` must be in 1..=255*HashLen (else ValueError). An
 * empty `salt` is replaced with the RFC-mandated HashLen zero string explicitly,
 * so the result is identical across OpenSSL versions regardless of their
 * no-salt default. An unknown hash name raises ValueError. */
void *zap_crypto_hkdf(void *hash_name, void *ikm, int64_t length, void *salt,
                      void *info) {
    const EVP_MD *md = zap_crypto_kdf_md((const ZapStr *)hash_name);
    if (!md) {
        zap_crypto_kdf_raise(
            "crypto.hkdf: unsupported hash_name (use md5/sha1/sha224/sha256/"
            "sha384/sha512/sha3_256/sha512_256/blake2b)");
    }
    int dl = EVP_MD_get_size(md);
    size_t hashlen = dl > 0 ? (size_t)dl : 0;
    if (length <= 0) {
        zap_crypto_kdf_raise("crypto.hkdf: length must be positive");
    }
    if (hashlen == 0 || (size_t)length > 255u * hashlen) {
        zap_crypto_kdf_raise("crypto.hkdf: length too large (max 255*HashLen)");
    }
    const ZapStr *k = (const ZapStr *)ikm;
    const ZapStr *s = (const ZapStr *)salt;
    const ZapStr *inf = (const ZapStr *)info;

    /* RFC 5869 §2.2: an unset/empty salt is HashLen zero bytes. */
    uint8_t zero_salt[64];
    const unsigned char *salt_ptr = (const unsigned char *)s->data;
    size_t salt_len = (size_t)s->len;
    if (salt_len == 0) {
        memset(zero_salt, 0, hashlen);
        salt_ptr = zero_salt;
        salt_len = hashlen;
    }

    // Range-check the ikm / salt / info byte lengths before the (int) casts
    // OpenSSL's HKDF API requires (#1943): a length above INT32_MAX would wrap.
    int c_salt_len = zap_crypto_int_len((int64_t)salt_len, "hkdf salt length");
    int c_ikm_len = zap_crypto_int_len(k->len, "hkdf ikm length");
    int c_info_len = zap_crypto_int_len(inf->len, "hkdf info length");
    size_t outlen = (size_t)length;
    uint8_t *out = (uint8_t *)malloc(outlen ? outlen : 1);
    if (!out) {
        zap_crypto_kdf_oom("crypto.hkdf: out of memory");
    }
    EVP_PKEY_CTX *pctx = EVP_PKEY_CTX_new_id(EVP_PKEY_HKDF, NULL);
    int ok = pctx && EVP_PKEY_derive_init(pctx) == 1 &&
             EVP_PKEY_CTX_set_hkdf_md(pctx, md) == 1 &&
             EVP_PKEY_CTX_set1_hkdf_salt(pctx, salt_ptr, c_salt_len) == 1 &&
             EVP_PKEY_CTX_set1_hkdf_key(pctx, (const unsigned char *)k->data,
                                        c_ikm_len) == 1 &&
             EVP_PKEY_CTX_add1_hkdf_info(pctx, (const unsigned char *)inf->data,
                                         c_info_len) == 1 &&
             EVP_PKEY_derive(pctx, out, &outlen) == 1 && outlen == (size_t)length;
    if (pctx) {
        EVP_PKEY_CTX_free(pctx);
    }
    if (!ok) {
        free(out);
        zap_crypto_kdf_raise("crypto.hkdf: derivation failed");
    }
    void *result = zap_str_new((const char *)out, (int64_t)length);
    free(out);
    return result;
}

/* crypto.hkdf_expand(hash_name, prk, length, info) -> bytes (#1949, RFC 5869
 * §2.3 expand-only). Unlike crypto.hkdf (extract-and-expand), this takes an
 * already-extracted pseudorandom key `prk` and runs only the expand step, so it
 * mirrors `cryptography`'s HKDFExpand. `length` must be in 1..=255*HashLen; an
 * unknown hash name or a derivation failure raises ValueError. */
void *zap_crypto_hkdf_expand(void *hash_name, void *prk, int64_t length,
                             void *info) {
    const EVP_MD *md = zap_crypto_kdf_md((const ZapStr *)hash_name);
    if (!md) {
        zap_crypto_kdf_raise(
            "crypto.hkdf_expand: unsupported hash_name (use md5/sha1/sha224/"
            "sha256/sha384/sha512/sha3_256/sha512_256/blake2b)");
    }
    int dl = EVP_MD_get_size(md);
    size_t hashlen = dl > 0 ? (size_t)dl : 0;
    if (length <= 0) {
        zap_crypto_kdf_raise("crypto.hkdf_expand: length must be positive");
    }
    if (hashlen == 0 || (size_t)length > 255u * hashlen) {
        zap_crypto_kdf_raise("crypto.hkdf_expand: length too large (max 255*HashLen)");
    }
    const ZapStr *k = (const ZapStr *)prk;
    const ZapStr *inf = (const ZapStr *)info;
    int c_prk_len = zap_crypto_int_len(k->len, "hkdf_expand prk length");
    int c_info_len = zap_crypto_int_len(inf->len, "hkdf_expand info length");
    size_t outlen = (size_t)length;
    uint8_t *out = (uint8_t *)malloc(outlen ? outlen : 1);
    if (!out) {
        zap_crypto_kdf_oom("crypto.hkdf_expand: out of memory");
    }
    EVP_PKEY_CTX *pctx = EVP_PKEY_CTX_new_id(EVP_PKEY_HKDF, NULL);
    int ok = pctx && EVP_PKEY_derive_init(pctx) == 1 &&
             EVP_PKEY_CTX_hkdf_mode(pctx, EVP_PKEY_HKDEF_MODE_EXPAND_ONLY) == 1 &&
             EVP_PKEY_CTX_set_hkdf_md(pctx, md) == 1 &&
             EVP_PKEY_CTX_set1_hkdf_key(pctx, (const unsigned char *)k->data,
                                        c_prk_len) == 1 &&
             EVP_PKEY_CTX_add1_hkdf_info(pctx, (const unsigned char *)inf->data,
                                         c_info_len) == 1 &&
             EVP_PKEY_derive(pctx, out, &outlen) == 1 && outlen == (size_t)length;
    if (pctx) {
        EVP_PKEY_CTX_free(pctx);
    }
    if (!ok) {
        free(out);
        zap_crypto_kdf_raise("crypto.hkdf_expand: derivation failed");
    }
    void *result = zap_str_new((const char *)out, (int64_t)length);
    free(out);
    return result;
}

/* crypto.scrypt(password, salt, n, r, p, dklen, maxmem) -> bytes (ticket #775,
 * D-0134; maxmem added #1949). OpenSSL EVP_PBE_scrypt, mirroring Python
 * hashlib.scrypt. `n` must be a power of two greater than 1; `r`, `p`, and
 * `dklen` must be positive. `maxmem` is the memory-cost ceiling in bytes: 0
 * selects OpenSSL's default (~32 MiB), a positive value raises or lowers it
 * (Python's `maxmem`). A bad parameter, an over-budget cost, or a derivation
 * failure raises a catchable ValueError. */
void *zap_crypto_scrypt(void *password, void *salt, int64_t n, int64_t r,
                        int64_t p, int64_t dklen, int64_t maxmem) {
    if (n <= 1 || (n & (n - 1)) != 0) {
        zap_crypto_kdf_raise("crypto.scrypt: n must be a power of two greater than 1");
    }
    if (r <= 0) {
        zap_crypto_kdf_raise("crypto.scrypt: r must be positive");
    }
    if (p <= 0) {
        zap_crypto_kdf_raise("crypto.scrypt: p must be positive");
    }
    if (dklen <= 0) {
        zap_crypto_kdf_raise("crypto.scrypt: dklen must be positive");
    }
    if (maxmem < 0) {
        zap_crypto_kdf_raise("crypto.scrypt: maxmem must be non-negative");
    }
    // Cap dklen at INT32_MAX (#1943), matching Python's hashlib.scrypt, which
    // raises ValueError for a dklen of 2**31 or more. OpenSSL's EVP_PBE_scrypt
    // takes a size_t key length, so an over-large dklen does not wrap here, but
    // it would attempt a multi-gigabyte derivation whose tail was never written;
    // rejecting before the allocation matches CPython and the PBKDF2 behaviour.
    (void)zap_crypto_int_len(dklen, "scrypt dklen");
    const ZapStr *pw = (const ZapStr *)password;
    const ZapStr *s = (const ZapStr *)salt;
    size_t keylen = (size_t)dklen;
    uint8_t *out = (uint8_t *)malloc(keylen);
    if (!out) {
        zap_crypto_kdf_oom("crypto.scrypt: out of memory");
    }
    int ok = EVP_PBE_scrypt(pw->data, (size_t)pw->len,
                            (const unsigned char *)s->data, (size_t)s->len,
                            (uint64_t)n, (uint64_t)r, (uint64_t)p,
                            (uint64_t)maxmem /* 0 => OpenSSL default (~32 MiB) */,
                            out, keylen) == 1;
    if (!ok) {
        free(out);
        zap_crypto_kdf_raise("crypto.scrypt: derivation failed (parameters too large?)");
    }
    void *result = zap_str_new((const char *)out, (int64_t)keylen);
    free(out);
    return result;
}

/* AEAD symmetric encryption (ticket #772, D-0135): AES-256-GCM and
 * ChaCha20-Poly1305 over OpenSSL EVP, mirroring the shape of Python's
 * `cryptography` AESGCM/ChaCha20Poly1305. The 256-bit key and 96-bit (12-byte)
 * nonce are fixed-width; the 16-byte authentication tag is appended to the
 * ciphertext (output = ciphertext || tag). A bad key/nonce length raises
 * ValueError; on decrypt, a ciphertext shorter than the tag, or any
 * authentication failure (tampered ciphertext/AAD/nonce/key), raises a catchable
 * ValueError rather than returning unauthenticated plaintext. */
#define ZAP_AEAD_TAG_LEN 16
#define ZAP_AEAD_KEY_LEN 32
#define ZAP_AEAD_NONCE_LEN 12

/* AES-GCM accepts a 128/192/256-bit key (#1950); the cipher is chosen by key
 * length. Returns NULL for any other length. */
static const EVP_CIPHER *zap_crypto_aes_gcm_cipher(int64_t keylen) {
    switch (keylen) {
    case 16:
        return EVP_aes_128_gcm();
    case 24:
        return EVP_aes_192_gcm();
    case 32:
        return EVP_aes_256_gcm();
    default:
        return NULL;
    }
}

/* Validate an AES-GCM key/nonce (#1950): key 16/24/32 bytes, nonce 8..128 bytes
 * (the range `cryptography` accepts). Resolves the key-length-specific cipher.
 * A bad length raises a plain ValueError (distinct from the crypto.InvalidTag an
 * authentication failure raises). */
static const EVP_CIPHER *zap_crypto_aes_gcm_validate(const ZapStr *k, const ZapStr *nn) {
    const EVP_CIPHER *cipher = zap_crypto_aes_gcm_cipher(k->len);
    if (!cipher) {
        zap_crypto_kdf_raise("crypto AES-GCM: key must be 16, 24, or 32 bytes");
    }
    if (nn->len < 8 || nn->len > 128) {
        zap_crypto_kdf_raise("crypto AES-GCM: nonce must be between 8 and 128 bytes");
    }
    return cipher;
}

/* ChaCha20-Poly1305 requires a 32-byte key and 12-byte nonce (#1950, unchanged
 * from D-0135; `cryptography` fixes both). */
static void zap_crypto_chacha_validate(const ZapStr *k, const ZapStr *nn) {
    if (k->len != ZAP_AEAD_KEY_LEN) {
        zap_crypto_kdf_raise("crypto ChaCha20Poly1305: key must be 32 bytes");
    }
    if (nn->len != ZAP_AEAD_NONCE_LEN) {
        zap_crypto_kdf_raise("crypto ChaCha20Poly1305: nonce must be 12 bytes");
    }
}

/* Seal with a resolved cipher and the caller-validated key/nonce. The IV length
 * is taken from the nonce (12 for ChaCha, 8..128 for AES-GCM). */
static void *zap_crypto_aead_seal(const EVP_CIPHER *cipher, void *key, void *nonce,
                                  void *plaintext, void *aad) {
    const ZapStr *k = (const ZapStr *)key;
    const ZapStr *nn = (const ZapStr *)nonce;
    const ZapStr *pt = (const ZapStr *)plaintext;
    const ZapStr *ad = (const ZapStr *)aad;
    // Range-check the plaintext and AAD byte lengths before the (int) casts
    // EVP_EncryptUpdate requires (#1943): a length above INT32_MAX would wrap,
    // dropping or de-authenticating every byte past the wrap. cryptography raises
    // OverflowError here; Zap raises a catchable ValueError before allocating.
    int c_ptlen = zap_crypto_int_len(pt->len, "AEAD plaintext length");
    int c_adlen = zap_crypto_int_len(ad->len, "AEAD associated-data length");
    size_t ptlen = (size_t)pt->len;
    uint8_t *out = (uint8_t *)malloc(ptlen + ZAP_AEAD_TAG_LEN);
    if (!out) {
        zap_crypto_kdf_oom("crypto AEAD: out of memory");
    }
    EVP_CIPHER_CTX *ctx = EVP_CIPHER_CTX_new();
    int outl = 0, tmpl = 0;
    int ok = ctx != NULL &&
             EVP_EncryptInit_ex(ctx, cipher, NULL, NULL, NULL) == 1 &&
             EVP_CIPHER_CTX_ctrl(ctx, EVP_CTRL_AEAD_SET_IVLEN, (int)nn->len,
                                 NULL) == 1 &&
             EVP_EncryptInit_ex(ctx, NULL, NULL, (const unsigned char *)k->data,
                                (const unsigned char *)nn->data) == 1;
    if (ok && ad->len > 0) {
        ok = EVP_EncryptUpdate(ctx, NULL, &outl, (const unsigned char *)ad->data,
                               c_adlen) == 1;
    }
    if (ok && ptlen > 0) {
        ok = EVP_EncryptUpdate(ctx, out, &outl, (const unsigned char *)pt->data,
                               c_ptlen) == 1;
    }
    if (ok) {
        /* GCM / Poly1305 are stream ciphers: Final emits no extra bytes. */
        ok = EVP_EncryptFinal_ex(ctx, out + ptlen, &tmpl) == 1 &&
             EVP_CIPHER_CTX_ctrl(ctx, EVP_CTRL_AEAD_GET_TAG, ZAP_AEAD_TAG_LEN,
                                 out + ptlen) == 1;
    }
    if (ctx) {
        EVP_CIPHER_CTX_free(ctx);
    }
    if (!ok) {
        free(out);
        zap_crypto_kdf_raise("crypto AEAD: encryption failed");
    }
    void *result = zap_str_new((const char *)out, (int64_t)(ptlen + ZAP_AEAD_TAG_LEN));
    free(out);
    return result;
}

static void *zap_crypto_aead_open(const EVP_CIPHER *cipher, void *key, void *nonce,
                                  void *ciphertext, void *aad) {
    const ZapStr *k = (const ZapStr *)key;
    const ZapStr *nn = (const ZapStr *)nonce;
    const ZapStr *ct = (const ZapStr *)ciphertext;
    const ZapStr *ad = (const ZapStr *)aad;
    if (ct->len < ZAP_AEAD_TAG_LEN) {
        zap_crypto_kdf_raise("crypto AEAD: ciphertext too short (missing tag)");
    }
    size_t ctlen = (size_t)ct->len - ZAP_AEAD_TAG_LEN;
    const unsigned char *tag = (const unsigned char *)ct->data + ctlen;
    // Range-check the ciphertext and AAD byte lengths before the (int) casts
    // EVP_DecryptUpdate requires (#1943): a wrap would leave the bytes past it
    // unauthenticated. ctlen is ct->len minus the tag, so the check names the
    // full ciphertext length.
    int c_ctlen = zap_crypto_int_len((int64_t)ctlen, "AEAD ciphertext length");
    int c_adlen = zap_crypto_int_len(ad->len, "AEAD associated-data length");
    uint8_t *out = (uint8_t *)malloc(ctlen ? ctlen : 1);
    if (!out) {
        zap_crypto_kdf_oom("crypto AEAD: out of memory");
    }
    EVP_CIPHER_CTX *ctx = EVP_CIPHER_CTX_new();
    int outl = 0, tmpl = 0;
    int ok = ctx != NULL &&
             EVP_DecryptInit_ex(ctx, cipher, NULL, NULL, NULL) == 1 &&
             EVP_CIPHER_CTX_ctrl(ctx, EVP_CTRL_AEAD_SET_IVLEN, (int)nn->len,
                                 NULL) == 1 &&
             EVP_DecryptInit_ex(ctx, NULL, NULL, (const unsigned char *)k->data,
                                (const unsigned char *)nn->data) == 1;
    if (ok && ad->len > 0) {
        ok = EVP_DecryptUpdate(ctx, NULL, &outl, (const unsigned char *)ad->data,
                               c_adlen) == 1;
    }
    if (ok && ctlen > 0) {
        ok = EVP_DecryptUpdate(ctx, out, &outl, (const unsigned char *)ct->data,
                               c_ctlen) == 1;
    }
    if (ok) {
        ok = EVP_CIPHER_CTX_ctrl(ctx, EVP_CTRL_AEAD_SET_TAG, ZAP_AEAD_TAG_LEN,
                                 (void *)tag) == 1;
    }
    /* The tag is verified here; a mismatch makes Final return 0. */
    int authed = ok && EVP_DecryptFinal_ex(ctx, out + ctlen, &tmpl) == 1;
    if (ctx) {
        EVP_CIPHER_CTX_free(ctx);
    }
    if (!ok) {
        free(out);
        zap_crypto_kdf_raise("crypto AEAD: decryption setup failed");
    }
    if (!authed) {
        free(out);
        /* #1950: an authentication failure (tampered ciphertext/AAD/nonce, or a
         * wrong key) raises crypto.InvalidTag (⊂ ValueError), distinct from the
         * plain ValueError a bad key/nonce LENGTH raises. (zap_crypto_cstr is
         * defined later in this TU, so build the message with zap_str_new here.) */
        {
            const char *m = "crypto AEAD: authentication failed (tag mismatch)";
            zap_panic_typed(ZAP_EXC_INVALID_TAG, zap_str_new(m, (int64_t)strlen(m)));
        }
    }
    void *result = zap_str_new((const char *)out, (int64_t)ctlen);
    free(out);
    return result;
}

/* AES-GCM (#772, D-0135; key/nonce breadth #1950): the key length selects
 * AES-128/192/256-GCM; the nonce is 8..128 bytes. */
void *zap_crypto_aes256gcm_encrypt(void *key, void *nonce, void *pt, void *aad) {
    const EVP_CIPHER *cipher =
        zap_crypto_aes_gcm_validate((const ZapStr *)key, (const ZapStr *)nonce);
    return zap_crypto_aead_seal(cipher, key, nonce, pt, aad);
}
void *zap_crypto_aes256gcm_decrypt(void *key, void *nonce, void *ct, void *aad) {
    const EVP_CIPHER *cipher =
        zap_crypto_aes_gcm_validate((const ZapStr *)key, (const ZapStr *)nonce);
    return zap_crypto_aead_open(cipher, key, nonce, ct, aad);
}
void *zap_crypto_chacha20poly1305_encrypt(void *key, void *nonce, void *pt, void *aad) {
    zap_crypto_chacha_validate((const ZapStr *)key, (const ZapStr *)nonce);
    return zap_crypto_aead_seal(EVP_chacha20_poly1305(), key, nonce, pt, aad);
}
void *zap_crypto_chacha20poly1305_decrypt(void *key, void *nonce, void *ct, void *aad) {
    zap_crypto_chacha_validate((const ZapStr *)key, (const ZapStr *)nonce);
    return zap_crypto_aead_open(EVP_chacha20_poly1305(), key, nonce, ct, aad);
}

/* AEAD key generation (#1950): AESGCM.generate_key(bit_length) and
 * ChaCha20Poly1305.generate_key(). Both draw from the OS CSPRNG. */
void *zap_crypto_aesgcm_generate_key(int64_t bit_length) {
    if (bit_length != 128 && bit_length != 192 && bit_length != 256) {
        zap_crypto_kdf_raise("crypto AES-GCM: generate_key bit_length must be 128, 192, or 256");
    }
    return zap_crypto_random_bytes(bit_length / 8);
}
void *zap_crypto_chacha20poly1305_generate_key(void) {
    return zap_crypto_random_bytes(ZAP_AEAD_KEY_LEN);
}

/* ==========================================================================
 * crypto: RSA PKCS#1 v1.5 signing (ticket #628, D-0102)
 * --------------------------------------------------------------------------
 * The only OpenSSL-backed entries in the `crypto` module — the hashing/HMAC/
 * CSPRNG section above is deliberately self-contained, but RSA (bignum
 * modular exponentiation + ASN.1 key parsing) would be a large, security-
 * sensitive reimplementation, and OpenSSL is already linked (`-lssl -lcrypto`)
 * for `tls`. They live here, below the OpenSSL includes, rather than in the
 * reference-hash section.
 *
 * `zap_crypto_rsa_sha1_sign` / `..._sha256_sign` load a PEM private key
 * (PKCS#1 `BEGIN RSA PRIVATE KEY` or PKCS#8 `BEGIN PRIVATE KEY`, both handled
 * transparently by PEM_read_bio_PrivateKey) and return the RAW PKCS#1 v1.5
 * signature over the message digest as a `bytes` value — callers base64 /
 * CloudFront-encode as needed (CloudFront signed URLs, #628). A malformed key
 * or a signing failure raises a catchable ValueError. No GC safepoint runs
 * across the EVP calls, and the OpenSSL objects are non-GC heap freed before
 * return; the GC `bytes` result is the last allocation, mirroring the hash
 * one-shots. */
/* Shared RSA contract: keep key-family and padding policy identical for
 * SHA-1/SHA-256 signing and SHA-256 verification (#642). RSA-PSS-only keys
 * have their own base id and are deliberately excluded. */
static int zap_crypto_is_rsa_key(EVP_PKEY *pkey) {
    return pkey && EVP_PKEY_base_id(pkey) == EVP_PKEY_RSA;
}

/* Zero-returning passphrase callback (defined with the key-management section
 * below): makes an encrypted PEM key fail deterministically instead of
 * prompting on the controlling terminal. Forward-declared so the RSA signer and
 * verifier below install it on PEM_read_bio_* (#1944). */
static int zap_crypto_no_pw(char *buf, int size, int rwflag, void *u);

static int zap_crypto_rsa_init(EVP_MD_CTX *ctx, EVP_PKEY *pkey,
                              const EVP_MD *md, int signing) {
    EVP_PKEY_CTX *pctx = NULL; /* owned by ctx */
    if (!ctx || !zap_crypto_is_rsa_key(pkey)) {
        return 0;
    }
    int ok = signing ? EVP_DigestSignInit(ctx, &pctx, md, NULL, pkey)
                     : EVP_DigestVerifyInit(ctx, &pctx, md, NULL, pkey);
    return ok == 1 && pctx &&
           EVP_PKEY_CTX_set_rsa_padding(pctx, RSA_PKCS1_PADDING) == 1;
}

/* Diagnostics use the caller's logging threshold/stream/format, with no key,
 * message, signature, or OpenSSL error details. The borrowed literal is consumed
 * synchronously by logging; no GC allocation or new public API is needed. */
static int64_t zap_crypto_rsa_verify_reject(const char *reason) {
    /* Consumed synchronously by logging (no park, no safepoint between the alloc
     * and the read), so a one-object GC string (#837) is safe here. */
    void *message = zap_str_new(reason, (int64_t)strlen(reason));
    zap_logging_log(10, message); /* DEBUG; default threshold is WARNING */
    return 0;
}

static void *zap_crypto_rsa_sign(const EVP_MD *md, void *pem, void *data) {
    ZapStr *k = (ZapStr *)pem;
    ZapStr *d = (ZapStr *)data;
    BIO *bio = BIO_new_mem_buf(k->data, (int)k->len);
    /* Never prompt on an encrypted key (#1944): install the zero-returning
     * passphrase callback, as every other signer does. With a NULL callback
     * OpenSSL's default handler ran, printing "Enter PEM pass phrase:" on the
     * terminal and blocking (or consuming stdin). An encrypted key now fails
     * deterministically with the catchable ValueError below. */
    EVP_PKEY *pkey =
        bio ? PEM_read_bio_PrivateKey(bio, NULL, zap_crypto_no_pw, NULL) : NULL;
    if (bio) {
        BIO_free(bio);
    }
    if (!pkey) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_str_new("crypto: could not parse RSA private key from PEM", 48));
    }
    /* EVP accepts many key families. The RSA-named API must not silently
     * become ECDSA/DSA or RSA-PSS when handed another PEM key type (#642). */
    if (!zap_crypto_is_rsa_key(pkey)) {
        EVP_PKEY_free(pkey);
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_str_new("crypto: RSA private key required",
                                    sizeof("crypto: RSA private key required") - 1));
    }
    EVP_MD_CTX *ctx = EVP_MD_CTX_new();
    unsigned char *sig = NULL;
    size_t siglen = 0;
    int ok = zap_crypto_rsa_init(ctx, pkey, md, 1) &&
             EVP_DigestSign(ctx, NULL, &siglen, (const unsigned char *)d->data,
                            (size_t)d->len) == 1 &&
             (sig = (unsigned char *)malloc(siglen ? siglen : 1)) != NULL &&
             EVP_DigestSign(ctx, sig, &siglen, (const unsigned char *)d->data,
                            (size_t)d->len) == 1;
    if (!ok) {
        free(sig);
        EVP_MD_CTX_free(ctx);
        EVP_PKEY_free(pkey);
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_str_new("crypto: RSA signing failed", 26));
    }
    void *out = zap_str_new((const char *)sig, (int64_t)siglen);
    free(sig);
    EVP_MD_CTX_free(ctx);
    EVP_PKEY_free(pkey);
    return out;
}

void *zap_crypto_rsa_sha1_sign(void *pem, void *data) {
    return zap_crypto_rsa_sign(EVP_sha1(), pem, data);
}
void *zap_crypto_rsa_sha256_sign(void *pem, void *data) {
    return zap_crypto_rsa_sign(EVP_sha256(), pem, data);
}

/* Verify an RSA-SHA256 PKCS#1 v1.5 signature against a PEM public key
 * (`BEGIN PUBLIC KEY`). Returns 1 on a valid signature, 0 otherwise — a bad
 * key or any verification failure is a plain `false`, never a panic (#628). */
int64_t zap_crypto_rsa_sha256_verify(void *pem, void *data, void *sig) {
    ZapStr *k = (ZapStr *)pem;
    ZapStr *d = (ZapStr *)data;
    ZapStr *s = (ZapStr *)sig;
    BIO *bio = BIO_new_mem_buf(k->data, (int)k->len);
    /* Install the zero-returning passphrase callback for consistency with the
     * other loaders (#1944): a public-key PEM is never passphrase-protected, so
     * this only guarantees no prompt can ever appear on this path. */
    EVP_PKEY *pkey =
        bio ? PEM_read_bio_PUBKEY(bio, NULL, zap_crypto_no_pw, NULL) : NULL;
    if (bio) {
        BIO_free(bio);
    }
    if (!pkey) {
        return zap_crypto_rsa_verify_reject("crypto.rsa_sha256_verify: invalid public-key PEM");
    }
    if (!zap_crypto_is_rsa_key(pkey)) {
        EVP_PKEY_free(pkey);
        return zap_crypto_rsa_verify_reject("crypto.rsa_sha256_verify: ordinary RSA public key required");
    }
    EVP_MD_CTX *ctx = EVP_MD_CTX_new();
    int initialized = zap_crypto_rsa_init(ctx, pkey, EVP_sha256(), 0);
    int64_t ok = 0;
    if (initialized) {
        ok = EVP_DigestVerify(ctx, (const unsigned char *)s->data, (size_t)s->len,
                              (const unsigned char *)d->data, (size_t)d->len) == 1
                 ? 1
                 : 0;
    }
    EVP_MD_CTX_free(ctx);
    EVP_PKEY_free(pkey);
    if (!initialized) {
        return zap_crypto_rsa_verify_reject("crypto.rsa_sha256_verify: PKCS#1 v1.5 initialization failed");
    }
    return ok;
}

/* ==========================================================================
 * crypto: validated asymmetric-key metadata/import + P-256 ECDSA + Ed25519
 * (ticket #643, D-0126)
 * --------------------------------------------------------------------------
 * A validated, OpenSSL-backed surface over three key families (RSA, P-256 EC,
 * Ed25519) for the JWT library (zaplang-io/jwt). Everything here is PEM- or
 * raw-component-based and exposes NO raw OpenSSL state:
 *   - key_info getters introspect a supported PEM key (kind/bits/curve/private);
 *     `key_kind` is the validating gate and raises a catchable ValueError on an
 *     unparseable, unsupported, or encrypted key.
 *   - `*_public_key_pem` build a validated SubjectPublicKeyInfo PEM from JWK
 *     integer/octet components (RSA n/e, P-256 x/y, Ed25519 x).
 *   - ES256 (`p256_sha256_*`) uses the JOSE fixed-width 64-byte r||s encoding
 *     exclusively (DER is never surfaced; it is converted internally through
 *     ECDSA_SIG for OpenSSL). Ed25519 (`ed25519_*`) is pure Ed25519 over the
 *     original message (RFC 8032) — no implicit SHA-256, no Ed25519ph.
 * Algorithm/key-family/role binding is strict: signing loads only a PRIVATE key
 * of the exact family (a public PEM fails the private read -> ValueError); a
 * verifier loads only a PUBLIC key of the exact family and returns `false` on any
 * mismatch; a wrong curve, wrong family, or wrong signature length can never
 * silently select another primitive. Key loading NEVER prompts on stdin: a
 * zero-returning passphrase callback makes encrypted keys fail deterministically.
 * Signing raises a catchable ValueError on failure; verification is always a
 * plain boolean (bad key / bad signature -> `false`), mirroring the RSA surface.
 * OpenSSL objects are non-GC heap freed before return; the GC `bytes` result is
 * the last allocation, as in the hash one-shots. The APIs compile on the unified
 * post-1.1.0 OpenSSL API and LibreSSL (some calls are deprecated-but-present on
 * OpenSSL 3.x; the build does not use -Werror). */

/* Upper bounds on imported RSA components, to keep imports bounded (#643). A
 * 1024-byte modulus is an 8192-bit key — larger than any JWK RS256 deployment —
 * and a public exponent needs only a few bytes (65537 is 3). */
#define ZAP_CRYPTO_RSA_N_MAX 1024
#define ZAP_CRYPTO_RSA_E_MAX 16
/* P-256 affine coordinates and Ed25519 public keys are exactly 32 bytes; ES256
 * and Ed25519 signatures are exactly 64 bytes (RFC 7518 §3.4 / RFC 8032). */
#define ZAP_CRYPTO_P256_COORD_LEN 32
#define ZAP_CRYPTO_ED25519_KEY_LEN 32
#define ZAP_CRYPTO_JOSE_SIG_LEN 64

/* Never supply a passphrase: encrypted PEM keys fail deterministically instead
 * of OpenSSL's default of prompting on the controlling terminal (#643). */
static int zap_crypto_no_pw(char *buf, int size, int rwflag, void *u) {
    (void)buf;
    (void)size;
    (void)rwflag;
    (void)u;
    return 0;
}

/* A GC `str` from a NUL-terminated C literal, length measured with strlen so the
 * error-message literals below never carry a miscounted length. */
static void *zap_crypto_cstr(const char *s) {
    return zap_str_new(s, (int64_t)strlen(s));
}

/* Load a PEM key, trying a private key first and then a public key, over
 * independent read-only memory BIOs (a read-only mem BIO is consumed by the
 * first read). `*is_private` is set to 1/0 on success. Returns NULL if neither
 * parse succeeds (including encrypted keys, via the zero-returning callback). */
static EVP_PKEY *zap_crypto_pem_to_pkey(ZapStr *pem, int *is_private) {
    BIO *b1 = BIO_new_mem_buf(pem->data, (int)pem->len);
    EVP_PKEY *pkey =
        b1 ? PEM_read_bio_PrivateKey(b1, NULL, zap_crypto_no_pw, NULL) : NULL;
    if (b1) {
        BIO_free(b1);
    }
    if (pkey) {
        if (is_private) {
            *is_private = 1;
        }
        return pkey;
    }
    BIO *b2 = BIO_new_mem_buf(pem->data, (int)pem->len);
    pkey = b2 ? PEM_read_bio_PUBKEY(b2, NULL, zap_crypto_no_pw, NULL) : NULL;
    if (b2) {
        BIO_free(b2);
    }
    if (pkey && is_private) {
        *is_private = 0;
    }
    return pkey;
}

/* Copy a memory BIO's whole contents into a fresh GC `bytes`/`str` value. */
static void *zap_crypto_bio_to_bytes(BIO *bio) {
    BUF_MEM *bptr = NULL;
    BIO_get_mem_ptr(bio, &bptr);
    if (!bptr || !bptr->data) {
        return zap_crypto_cstr("");
    }
    return zap_str_new(bptr->data, (int64_t)bptr->length);
}

/* The P-256 (prime256v1) group NID of an EC `pkey`, or NID_undef for a non-EC
 * key. Uses the legacy `EVP_PKEY_get0_EC_KEY` accessor (present on OpenSSL
 * 1.1+/3.x and LibreSSL). */
static int zap_crypto_ec_curve_nid(EVP_PKEY *pkey) {
    if (!pkey || EVP_PKEY_base_id(pkey) != EVP_PKEY_EC) {
        return NID_undef;
    }
    const EC_KEY *ec = EVP_PKEY_get0_EC_KEY(pkey);
    if (!ec) {
        return NID_undef;
    }
    const EC_GROUP *grp = EC_KEY_get0_group(ec);
    return grp ? EC_GROUP_get_curve_name(grp) : NID_undef;
}

/* crypto.key_info getters (#643). `key_kind` validates and is the gate. */
void *zap_crypto_key_kind(void *pem) {
    int is_priv = 0;
    EVP_PKEY *pkey = zap_crypto_pem_to_pkey((ZapStr *)pem, &is_priv);
    if (!pkey) {
        zap_panic_typed(
            ZAP_EXC_VALUE_ERROR,
            zap_crypto_cstr("crypto.key_info: could not parse a supported "
                        "public/private key from PEM (encrypted keys are "
                        "rejected)"));
    }
    const char *kind = NULL;
    int unsupported_curve = 0;
    switch (EVP_PKEY_base_id(pkey)) {
    case EVP_PKEY_RSA:
        kind = "RSA";
        break;
    case EVP_PKEY_EC: {
        /* Only P-256 / P-384 / P-521 are supported (#1944, D-0126): no signer or
         * verifier in the module works with any other curve, so `key_info` must
         * reject it (a catchable ValueError) rather than report, say,
         * `secp256k1` or `secp224r1` as a usable EC key. `key_kind` is the
         * validating gate, so rejecting here rejects the whole `key_info`. */
        int nid = zap_crypto_ec_curve_nid(pkey);
        if (nid == NID_X9_62_prime256v1 || nid == NID_secp384r1 ||
            nid == NID_secp521r1 || nid == NID_secp256k1) {
            /* secp256k1 (#1952) joins the three NIST curves as a supported EC
             * curve, now that the module has secp256k1 sign/verify. */
            kind = "EC";
        } else {
            unsupported_curve = 1;
        }
        break;
    }
    case EVP_PKEY_ED25519:
        kind = "Ed25519";
        break;
    case EVP_PKEY_ED448:
        kind = "Ed448";
        break;
    default:
        break;
    }
    EVP_PKEY_free(pkey);
    if (unsupported_curve) {
        zap_panic_typed(
            ZAP_EXC_VALUE_ERROR,
            zap_crypto_cstr("crypto.key_info: unsupported EC curve (only P-256, "
                        "P-384, and P-521 are supported)"));
    }
    if (!kind) {
        zap_panic_typed(
            ZAP_EXC_VALUE_ERROR,
            zap_crypto_cstr("crypto.key_info: unsupported key type (expected RSA, "
                        "EC, or Ed25519)"));
    }
    return zap_str_new(kind, (int64_t)strlen(kind));
}

int64_t zap_crypto_key_bits(void *pem) {
    int is_priv = 0;
    EVP_PKEY *pkey = zap_crypto_pem_to_pkey((ZapStr *)pem, &is_priv);
    if (!pkey) {
        return 0;
    }
    int bits = EVP_PKEY_bits(pkey);
    EVP_PKEY_free(pkey);
    return (int64_t)(bits > 0 ? bits : 0);
}

void *zap_crypto_key_curve(void *pem) {
    int is_priv = 0;
    EVP_PKEY *pkey = zap_crypto_pem_to_pkey((ZapStr *)pem, &is_priv);
    const char *curve = "";
    if (pkey) {
        switch (zap_crypto_ec_curve_nid(pkey)) {
        case NID_X9_62_prime256v1:
            curve = "P-256";
            break;
        case NID_secp384r1:
            curve = "P-384";
            break;
        case NID_secp521r1:
            curve = "P-521";
            break;
        case NID_secp256k1:
            curve = "secp256k1";
            break;
        case NID_undef:
            curve = "";
            break;
        default:
            /* An unsupported curve is already rejected by `key_kind` (#1944),
             * the validating gate `key_info` runs first, so this getter never
             * reaches here for a real `key_info` call. Report "" rather than the
             * OpenSSL short name so an unsupported curve can never leak out. */
            curve = "";
            break;
        }
    }
    void *out = zap_str_new(curve, (int64_t)strlen(curve));
    if (pkey) {
        EVP_PKEY_free(pkey);
    }
    return out;
}

int64_t zap_crypto_key_is_private(void *pem) {
    int is_priv = 0;
    EVP_PKEY *pkey = zap_crypto_pem_to_pkey((ZapStr *)pem, &is_priv);
    if (pkey) {
        EVP_PKEY_free(pkey);
    }
    return is_priv ? 1 : 0;
}

/* Serialize a built public-key EVP_PKEY as SubjectPublicKeyInfo PEM bytes, then
 * free it. Raises ValueError (via `reason`) if serialization fails. */
static void *zap_crypto_pkey_to_pub_pem(EVP_PKEY *pkey, const char *reason) {
    BIO *bio = BIO_new(BIO_s_mem());
    int ok = bio && PEM_write_bio_PUBKEY(bio, pkey) == 1;
    void *out = ok ? zap_crypto_bio_to_bytes(bio) : NULL;
    if (bio) {
        BIO_free(bio);
    }
    EVP_PKEY_free(pkey);
    if (!ok) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_str_new(reason, (int64_t)strlen(reason)));
    }
    return out;
}

void *zap_crypto_rsa_public_key_pem(void *n_bytes, void *e_bytes) {
    ZapStr *n = (ZapStr *)n_bytes;
    ZapStr *e = (ZapStr *)e_bytes;
    if (n->len <= 0 || e->len <= 0 || n->len > ZAP_CRYPTO_RSA_N_MAX ||
        e->len > ZAP_CRYPTO_RSA_E_MAX) {
        zap_panic_typed(
            ZAP_EXC_VALUE_ERROR,
            zap_crypto_cstr("crypto.rsa_public_key_pem: n/e out of bounds"));
    }
    BIGNUM *bn = BN_bin2bn((const unsigned char *)n->data, (int)n->len, NULL);
    BIGNUM *be = BN_bin2bn((const unsigned char *)e->data, (int)e->len, NULL);
    /* BN_bin2bn reads an unsigned big-endian integer, so both are >= 0. A usable
     * RSA public key needs an odd modulus (product of odd primes) and an odd
     * exponent >= 3 (an even e is not invertible mod lambda(n)). */
    int valid = bn && be && !BN_is_zero(bn) && !BN_is_zero(be) &&
                BN_is_odd(bn) && BN_is_odd(be) && BN_cmp(be, BN_value_one()) > 0;
    if (!valid) {
        BN_free(bn);
        BN_free(be);
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_crypto_cstr("crypto.rsa_public_key_pem: invalid RSA "
                                    "public parameters (n must be odd, e must "
                                    "be an odd integer > 1)"));
    }
    RSA *rsa = RSA_new();
    EVP_PKEY *pkey = EVP_PKEY_new();
    /* RSA_set0_key takes ownership of bn/be on success; d is NULL for a public
     * key. EVP_PKEY_assign_RSA takes ownership of rsa on success. */
    if (!rsa || !pkey || RSA_set0_key(rsa, bn, be, NULL) != 1) {
        BN_free(bn);
        BN_free(be);
        RSA_free(rsa);
        EVP_PKEY_free(pkey);
        zap_panic_typed(
            ZAP_EXC_VALUE_ERROR,
            zap_crypto_cstr("crypto.rsa_public_key_pem: key assembly failed"));
    }
    if (EVP_PKEY_assign_RSA(pkey, rsa) != 1) {
        RSA_free(rsa);
        EVP_PKEY_free(pkey);
        zap_panic_typed(
            ZAP_EXC_VALUE_ERROR,
            zap_crypto_cstr("crypto.rsa_public_key_pem: key assembly failed"));
    }
    return zap_crypto_pkey_to_pub_pem(
        pkey, "crypto.rsa_public_key_pem: PEM serialization failed");
}

void *zap_crypto_p256_public_key_pem(void *x_bytes, void *y_bytes) {
    ZapStr *x = (ZapStr *)x_bytes;
    ZapStr *y = (ZapStr *)y_bytes;
    if (x->len != ZAP_CRYPTO_P256_COORD_LEN ||
        y->len != ZAP_CRYPTO_P256_COORD_LEN) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_crypto_cstr("crypto.p256_public_key_pem: each "
                                    "coordinate must be exactly 32 bytes"));
    }
    EC_KEY *ec = EC_KEY_new_by_curve_name(NID_X9_62_prime256v1);
    BIGNUM *bx = BN_bin2bn((const unsigned char *)x->data, (int)x->len, NULL);
    BIGNUM *by = BN_bin2bn((const unsigned char *)y->data, (int)y->len, NULL);
    /* set_public_key_affine_coordinates rejects a point not on the curve; the
     * follow-up EC_KEY_check_key rejects the point at infinity and bad order. */
    int on_curve = ec && bx && by &&
                   EC_KEY_set_public_key_affine_coordinates(ec, bx, by) == 1 &&
                   EC_KEY_check_key(ec) == 1;
    BN_free(bx);
    BN_free(by);
    if (!on_curve) {
        EC_KEY_free(ec);
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_crypto_cstr("crypto.p256_public_key_pem: (x, y) is not "
                                    "a valid point on P-256"));
    }
    EVP_PKEY *pkey = EVP_PKEY_new();
    if (!pkey || EVP_PKEY_assign_EC_KEY(pkey, ec) != 1) {
        EC_KEY_free(ec);
        EVP_PKEY_free(pkey);
        zap_panic_typed(
            ZAP_EXC_VALUE_ERROR,
            zap_crypto_cstr("crypto.p256_public_key_pem: key assembly failed"));
    }
    return zap_crypto_pkey_to_pub_pem(
        pkey, "crypto.p256_public_key_pem: PEM serialization failed");
}

void *zap_crypto_ed25519_public_key_pem(void *x_bytes) {
    ZapStr *x = (ZapStr *)x_bytes;
    if (x->len != ZAP_CRYPTO_ED25519_KEY_LEN) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_crypto_cstr("crypto.ed25519_public_key_pem: public key "
                                    "must be exactly 32 bytes"));
    }
    EVP_PKEY *pkey = EVP_PKEY_new_raw_public_key(
        EVP_PKEY_ED25519, NULL, (const unsigned char *)x->data, (size_t)x->len);
    if (!pkey) {
        zap_panic_typed(
            ZAP_EXC_VALUE_ERROR,
            zap_crypto_cstr("crypto.ed25519_public_key_pem: invalid Ed25519 public "
                        "key"));
    }
    return zap_crypto_pkey_to_pub_pem(
        pkey, "crypto.ed25519_public_key_pem: PEM serialization failed");
}

/* Private-key PEM builders from private JWK components (ticket #778, D-0136):
 * the symmetric counterparts to the *_public_key_pem builders above. Each
 * assembles an EVP_PKEY from raw components, lets OpenSSL validate it, and emits
 * an unencrypted PKCS#8 `BEGIN PRIVATE KEY` PEM. All ASN.1/DER stays in OpenSSL
 * (D-0126). Malformed/inconsistent components raise a catchable ValueError. */

/* Serialize a built private-key EVP_PKEY as PKCS#8 PEM bytes, then free it. */
static void *zap_crypto_pkey_to_priv_pem(EVP_PKEY *pkey, const char *reason) {
    BIO *bio = BIO_new(BIO_s_mem());
    int ok =
        bio && PEM_write_bio_PrivateKey(bio, pkey, NULL, NULL, 0, NULL, NULL) == 1;
    void *out = ok ? zap_crypto_bio_to_bytes(bio) : NULL;
    if (bio) {
        BIO_free(bio);
    }
    EVP_PKEY_free(pkey);
    if (!ok) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_str_new(reason, (int64_t)strlen(reason)));
    }
    return out;
}

void *zap_crypto_rsa_private_key_pem(void *n_b, void *e_b, void *d_b, void *p_b,
                                     void *q_b, void *dp_b, void *dq_b,
                                     void *qi_b) {
    ZapStr *parts[8] = {(ZapStr *)n_b,  (ZapStr *)e_b,  (ZapStr *)d_b,
                        (ZapStr *)p_b,  (ZapStr *)q_b,  (ZapStr *)dp_b,
                        (ZapStr *)dq_b, (ZapStr *)qi_b};
    for (int i = 0; i < 8; i++) {
        if (parts[i]->len <= 0 || parts[i]->len > ZAP_CRYPTO_RSA_N_MAX) {
            zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                            zap_crypto_cstr("crypto.rsa_private_key_pem: a "
                                            "component is empty or too large"));
        }
    }
    BIGNUM *bn[8];
    int built = 1;
    for (int i = 0; i < 8; i++) {
        bn[i] = BN_bin2bn((const unsigned char *)parts[i]->data,
                          (int)parts[i]->len, NULL);
        if (!bn[i]) {
            built = 0;
        }
    }
    RSA *rsa = built ? RSA_new() : NULL;
    EVP_PKEY *pkey = rsa ? EVP_PKEY_new() : NULL;
    /* set0_* take ownership of their BIGNUMs only on success; track transfers so
     * cleanup frees exactly the untransferred ones (RSA_free frees the rest). */
    int owned_key = 0, owned_fac = 0, owned_crt = 0;
    if (rsa && pkey) {
        owned_key = RSA_set0_key(rsa, bn[0], bn[1], bn[2]) == 1;
        if (owned_key) {
            owned_fac = RSA_set0_factors(rsa, bn[3], bn[4]) == 1;
        }
        if (owned_fac) {
            owned_crt = RSA_set0_crt_params(rsa, bn[5], bn[6], bn[7]) == 1;
        }
    }
    /* RSA_check_key verifies p*q == n, e*d ≡ 1, and the CRT exponents/coeff. */
    int ok = owned_crt && RSA_check_key(rsa) == 1;
    if (!ok) {
        if (!owned_key) {
            for (int i = 0; i < 8; i++) {
                BN_free(bn[i]);
            }
        } else if (!owned_fac) {
            for (int i = 3; i < 8; i++) {
                BN_free(bn[i]);
            }
        } else if (!owned_crt) {
            for (int i = 5; i < 8; i++) {
                BN_free(bn[i]);
            }
        }
        RSA_free(rsa);
        EVP_PKEY_free(pkey);
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_crypto_cstr("crypto.rsa_private_key_pem: inconsistent "
                                        "or invalid RSA private components"));
    }
    if (EVP_PKEY_assign_RSA(pkey, rsa) != 1) {
        RSA_free(rsa);
        EVP_PKEY_free(pkey);
        zap_panic_typed(
            ZAP_EXC_VALUE_ERROR,
            zap_crypto_cstr("crypto.rsa_private_key_pem: key assembly failed"));
    }
    return zap_crypto_pkey_to_priv_pem(
        pkey, "crypto.rsa_private_key_pem: PEM serialization failed");
}

void *zap_crypto_p256_private_key_pem(void *d_bytes) {
    ZapStr *d = (ZapStr *)d_bytes;
    if (d->len != ZAP_CRYPTO_P256_COORD_LEN) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_crypto_cstr("crypto.p256_private_key_pem: scalar d "
                                        "must be exactly 32 bytes"));
    }
    EC_KEY *ec = EC_KEY_new_by_curve_name(NID_X9_62_prime256v1);
    BIGNUM *bd = BN_bin2bn((const unsigned char *)d->data, (int)d->len, NULL);
    const EC_GROUP *grp = ec ? EC_KEY_get0_group(ec) : NULL;
    BIGNUM *order = BN_new();
    BN_CTX *ctx = BN_CTX_new();
    EC_POINT *pub = grp ? EC_POINT_new(grp) : NULL;
    /* d must lie in [1, n-1]; derive the public point pub = d*G and let
     * EC_KEY_check_key confirm the pair is consistent and on the curve. */
    int ok = ec && bd && grp && order && ctx && pub &&
             EC_GROUP_get_order(grp, order, ctx) == 1 && !BN_is_zero(bd) &&
             BN_cmp(bd, order) < 0 && EC_KEY_set_private_key(ec, bd) == 1 &&
             EC_POINT_mul(grp, pub, bd, NULL, NULL, ctx) == 1 &&
             EC_KEY_set_public_key(ec, pub) == 1 && EC_KEY_check_key(ec) == 1;
    BN_free(bd);
    BN_free(order);
    BN_CTX_free(ctx);
    EC_POINT_free(pub);
    if (!ok) {
        EC_KEY_free(ec);
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_crypto_cstr("crypto.p256_private_key_pem: invalid "
                                        "P-256 private scalar"));
    }
    EVP_PKEY *pkey = EVP_PKEY_new();
    if (!pkey || EVP_PKEY_assign_EC_KEY(pkey, ec) != 1) {
        EC_KEY_free(ec);
        EVP_PKEY_free(pkey);
        zap_panic_typed(
            ZAP_EXC_VALUE_ERROR,
            zap_crypto_cstr("crypto.p256_private_key_pem: key assembly failed"));
    }
    return zap_crypto_pkey_to_priv_pem(
        pkey, "crypto.p256_private_key_pem: PEM serialization failed");
}

void *zap_crypto_ed25519_private_key_pem(void *d_bytes) {
    ZapStr *d = (ZapStr *)d_bytes;
    if (d->len != ZAP_CRYPTO_ED25519_KEY_LEN) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_crypto_cstr("crypto.ed25519_private_key_pem: seed "
                                        "must be exactly 32 bytes"));
    }
    EVP_PKEY *pkey = EVP_PKEY_new_raw_private_key(
        EVP_PKEY_ED25519, NULL, (const unsigned char *)d->data, (size_t)d->len);
    if (!pkey) {
        zap_panic_typed(
            ZAP_EXC_VALUE_ERROR,
            zap_crypto_cstr("crypto.ed25519_private_key_pem: invalid Ed25519 seed"));
    }
    return zap_crypto_pkey_to_priv_pem(
        pkey, "crypto.ed25519_private_key_pem: PEM serialization failed");
}

/* ES256 signing (#643): load a P-256 private key, sign SHA-256 of the message,
 * and return the signature as JOSE fixed-width 64-byte r||s. Raises ValueError
 * on a non-private key, a non-P-256 key, or a signing failure. */
void *zap_crypto_p256_sha256_sign(void *pem, void *msg) {
    ZapStr *k = (ZapStr *)pem;
    ZapStr *m = (ZapStr *)msg;
    BIO *bio = BIO_new_mem_buf(k->data, (int)k->len);
    EVP_PKEY *pkey =
        bio ? PEM_read_bio_PrivateKey(bio, NULL, zap_crypto_no_pw, NULL) : NULL;
    if (bio) {
        BIO_free(bio);
    }
    if (!pkey) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_crypto_cstr("crypto.p256_sha256_sign: could not parse a "
                                    "P-256 private key from PEM"));
    }
    if (zap_crypto_ec_curve_nid(pkey) != NID_X9_62_prime256v1) {
        EVP_PKEY_free(pkey);
        zap_panic_typed(
            ZAP_EXC_VALUE_ERROR,
            zap_crypto_cstr("crypto.p256_sha256_sign: a P-256 (prime256v1) private "
                        "key is required"));
    }
    EVP_MD_CTX *ctx = EVP_MD_CTX_new();
    unsigned char *der = NULL;
    size_t derlen = 0;
    int ok =
        ctx &&
        EVP_DigestSignInit(ctx, NULL, EVP_sha256(), NULL, pkey) == 1 &&
        EVP_DigestSign(ctx, NULL, &derlen, (const unsigned char *)m->data,
                       (size_t)m->len) == 1 &&
        (der = (unsigned char *)malloc(derlen ? derlen : 1)) != NULL &&
        EVP_DigestSign(ctx, der, &derlen, (const unsigned char *)m->data,
                       (size_t)m->len) == 1;
    EVP_MD_CTX_free(ctx);
    EVP_PKEY_free(pkey);
    /* Convert the DER ECDSA-Sig-Value to JOSE fixed-width 64-byte r||s. */
    unsigned char jose[ZAP_CRYPTO_JOSE_SIG_LEN];
    const unsigned char *dp = der;
    ECDSA_SIG *sig = ok ? d2i_ECDSA_SIG(NULL, &dp, (long)derlen) : NULL;
    if (sig) {
        const BIGNUM *r = NULL;
        const BIGNUM *s = NULL;
        ECDSA_SIG_get0(sig, &r, &s);
        if (BN_bn2binpad(r, jose, 32) != 32 ||
            BN_bn2binpad(s, jose + 32, 32) != 32) {
            ok = 0;
        }
        ECDSA_SIG_free(sig);
    } else {
        ok = 0;
    }
    free(der);
    if (!ok) {
        zap_panic_typed(
            ZAP_EXC_VALUE_ERROR,
            zap_crypto_cstr("crypto.p256_sha256_sign: ECDSA signing failed"));
    }
    return zap_str_new((const char *)jose, ZAP_CRYPTO_JOSE_SIG_LEN);
}

int64_t zap_crypto_p256_sha256_verify(void *pem, void *msg, void *sig) {
    ZapStr *k = (ZapStr *)pem;
    ZapStr *m = (ZapStr *)msg;
    ZapStr *s = (ZapStr *)sig;
    BIO *bio = BIO_new_mem_buf(k->data, (int)k->len);
    EVP_PKEY *pkey =
        bio ? PEM_read_bio_PUBKEY(bio, NULL, zap_crypto_no_pw, NULL) : NULL;
    if (bio) {
        BIO_free(bio);
    }
    if (!pkey) {
        return zap_crypto_rsa_verify_reject(
            "crypto.p256_sha256_verify: invalid public-key PEM");
    }
    if (zap_crypto_ec_curve_nid(pkey) != NID_X9_62_prime256v1) {
        EVP_PKEY_free(pkey);
        return zap_crypto_rsa_verify_reject(
            "crypto.p256_sha256_verify: a P-256 public key is required");
    }
    if (s->len != ZAP_CRYPTO_JOSE_SIG_LEN) {
        EVP_PKEY_free(pkey);
        return zap_crypto_rsa_verify_reject(
            "crypto.p256_sha256_verify: signature must be 64 bytes (JOSE r||s)");
    }
    /* Rebuild the DER ECDSA-Sig-Value from the JOSE r||s halves. */
    ECDSA_SIG *es = ECDSA_SIG_new();
    BIGNUM *r = BN_bin2bn((const unsigned char *)s->data, 32, NULL);
    BIGNUM *sv = BN_bin2bn((const unsigned char *)s->data + 32, 32, NULL);
    unsigned char *der = NULL;
    int derlen = 0;
    int built = es && r && sv && ECDSA_SIG_set0(es, r, sv) == 1;
    if (built) {
        derlen = i2d_ECDSA_SIG(es, &der); /* allocates der */
    } else {
        BN_free(r);
        BN_free(sv);
    }
    int64_t ok = 0;
    if (built && derlen > 0) {
        EVP_MD_CTX *ctx = EVP_MD_CTX_new();
        ok = (ctx &&
              EVP_DigestVerifyInit(ctx, NULL, EVP_sha256(), NULL, pkey) == 1 &&
              EVP_DigestVerify(ctx, der, (size_t)derlen,
                               (const unsigned char *)m->data,
                               (size_t)m->len) == 1)
                 ? 1
                 : 0;
        EVP_MD_CTX_free(ctx);
    }
    OPENSSL_free(der);
    ECDSA_SIG_free(es); /* frees r/sv once set0 took ownership */
    EVP_PKEY_free(pkey);
    if (!ok) {
        return zap_crypto_rsa_verify_reject(
            "crypto.p256_sha256_verify: signature did not verify");
    }
    return 1;
}

/* Pure Ed25519 signing (#643, RFC 8032): one-shot EVP_DigestSign with no digest
 * over the original message. Returns the 64-byte signature. */
void *zap_crypto_ed25519_sign(void *pem, void *msg) {
    ZapStr *k = (ZapStr *)pem;
    ZapStr *m = (ZapStr *)msg;
    BIO *bio = BIO_new_mem_buf(k->data, (int)k->len);
    EVP_PKEY *pkey =
        bio ? PEM_read_bio_PrivateKey(bio, NULL, zap_crypto_no_pw, NULL) : NULL;
    if (bio) {
        BIO_free(bio);
    }
    if (!pkey) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_crypto_cstr("crypto.ed25519_sign: could not parse an "
                                    "Ed25519 private key from PEM"));
    }
    if (EVP_PKEY_base_id(pkey) != EVP_PKEY_ED25519) {
        EVP_PKEY_free(pkey);
        zap_panic_typed(
            ZAP_EXC_VALUE_ERROR,
            zap_crypto_cstr("crypto.ed25519_sign: an Ed25519 private key is required"));
    }
    EVP_MD_CTX *ctx = EVP_MD_CTX_new();
    unsigned char sig[ZAP_CRYPTO_JOSE_SIG_LEN];
    size_t siglen = sizeof(sig);
    int ok = ctx &&
             EVP_DigestSignInit(ctx, NULL, NULL, NULL, pkey) == 1 &&
             EVP_DigestSign(ctx, sig, &siglen, (const unsigned char *)m->data,
                            (size_t)m->len) == 1 &&
             siglen == ZAP_CRYPTO_JOSE_SIG_LEN;
    EVP_MD_CTX_free(ctx);
    EVP_PKEY_free(pkey);
    if (!ok) {
        zap_panic_typed(
            ZAP_EXC_VALUE_ERROR,
            zap_crypto_cstr("crypto.ed25519_sign: Ed25519 signing failed"));
    }
    return zap_str_new((const char *)sig, ZAP_CRYPTO_JOSE_SIG_LEN);
}

int64_t zap_crypto_ed25519_verify(void *pem, void *msg, void *sig) {
    ZapStr *k = (ZapStr *)pem;
    ZapStr *m = (ZapStr *)msg;
    ZapStr *s = (ZapStr *)sig;
    BIO *bio = BIO_new_mem_buf(k->data, (int)k->len);
    EVP_PKEY *pkey =
        bio ? PEM_read_bio_PUBKEY(bio, NULL, zap_crypto_no_pw, NULL) : NULL;
    if (bio) {
        BIO_free(bio);
    }
    if (!pkey) {
        return zap_crypto_rsa_verify_reject(
            "crypto.ed25519_verify: invalid public-key PEM");
    }
    if (EVP_PKEY_base_id(pkey) != EVP_PKEY_ED25519) {
        EVP_PKEY_free(pkey);
        return zap_crypto_rsa_verify_reject(
            "crypto.ed25519_verify: an Ed25519 public key is required");
    }
    if (s->len != ZAP_CRYPTO_JOSE_SIG_LEN) {
        EVP_PKEY_free(pkey);
        return zap_crypto_rsa_verify_reject(
            "crypto.ed25519_verify: signature must be exactly 64 bytes");
    }
    EVP_MD_CTX *ctx = EVP_MD_CTX_new();
    int64_t ok = (ctx &&
                  EVP_DigestVerifyInit(ctx, NULL, NULL, NULL, pkey) == 1 &&
                  EVP_DigestVerify(ctx, (const unsigned char *)s->data,
                                   (size_t)s->len,
                                   (const unsigned char *)m->data,
                                   (size_t)m->len) == 1)
                     ? 1
                     : 0;
    EVP_MD_CTX_free(ctx);
    EVP_PKEY_free(pkey);
    if (!ok) {
        return zap_crypto_rsa_verify_reject(
            "crypto.ed25519_verify: signature did not verify");
    }
    return 1;
}

/* ==========================================================================
 * crypto: SHA-3 and BLAKE2 hash families (ticket #770, D-0133)
 * --------------------------------------------------------------------------
 * Unlike the SHA-1/2 + MD5 core above (self-contained FIPS/RFC C), SHA-3 and
 * BLAKE2 are taken from OpenSSL's `EVP_Digest` (both present in OpenSSL
 * 1.1.1+/3.x, already linked) rather than hand-porting Keccak / BLAKE2 — a
 * deliberate trade recorded in D-0133. Streaming contexts own an EVP_MD_CTX
 * for the duration of a with statement (#795). BLAKE2b defaults to 512-bit
 * and BLAKE2s to 256-bit output, matching Python hashlib.blake2b/blake2s. */
static void *zap_crypto_evp_oneshot_hex(const EVP_MD *md, void *data) {
    const ZapStr *d = (const ZapStr *)data;
    unsigned char out[EVP_MAX_MD_SIZE];
    unsigned int outlen = 0;
    if (EVP_Digest((const unsigned char *)d->data, (size_t)d->len, out, &outlen,
                   md, NULL) != 1) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_crypto_cstr("crypto: hash computation failed"));
    }
    return zap_crypto_hex_str(out, (size_t)outlen);
}
void *zap_crypto_sha3_224(void *data) {
    return zap_crypto_evp_oneshot_hex(EVP_sha3_224(), data);
}
void *zap_crypto_sha3_384(void *data) {
    return zap_crypto_evp_oneshot_hex(EVP_sha3_384(), data);
}
void *zap_crypto_sha3_256(void *data) {
    return zap_crypto_evp_oneshot_hex(EVP_sha3_256(), data);
}
void *zap_crypto_sha3_512(void *data) {
    return zap_crypto_evp_oneshot_hex(EVP_sha3_512(), data);
}
void *zap_crypto_blake2b(void *data) {
    return zap_crypto_evp_oneshot_hex(EVP_blake2b512(), data);
}
void *zap_crypto_blake2s(void *data) {
    return zap_crypto_evp_oneshot_hex(EVP_blake2s256(), data);
}

#define ZAP_CRYPTO_EVP_HASH_TAG UINT64_C(0x5a41504845565001)

/* The GC moves this atomic wrapper as bytes. Its pointers refer to an OpenSSL
 * context, scheduler storage, and a static compiler literal. Close clears
 * the context before releasing it so aliases cannot access freed memory. */
typedef struct {
    uint64_t tag;
    EVP_MD_CTX *ctx;
    const void *owner;
    const ZapStr *name;
} ZapEvpHash;

static const void *zap_crypto_evp_hash_owner(void) {
    /* Scheduler storage can be reused, so this pointer check is advisory.
     * The with cleanup clears ctx at the end of the resource's lifetime. */
    M **slot = zap_cur_m_slot();
    M *m = *slot;
    return (m && m->current) ? (const void *)m->current : (const void *)slot;
}

static _Noreturn void zap_crypto_evp_hash_error(int64_t type, const char *message) {
    zap_panic_typed(type, zap_crypto_cstr(message));
    abort();
}

static ZapEvpHash *zap_crypto_evp_hash_live(void *handle) {
    ZapEvpHash *hash = zap_crypto_context_payload(handle, sizeof(*hash), ZAP_CRYPTO_EVP_HASH_TAG);
    if (hash->owner != zap_crypto_evp_hash_owner() || !hash->ctx) {
        zap_crypto_evp_hash_error(ZAP_EXC_VALUE_ERROR, "crypto: hash is closed or belongs to another coroutine");
    }
    return hash;
}

static ZapStr *zap_crypto_evp_hash_wrap(const ZapStr *name) {
    ZapStr *handle = zap_str_alloc(sizeof(ZapEvpHash));
    ZapEvpHash *hash = (ZapEvpHash *)(void *)handle->data;
    *hash = (ZapEvpHash){
        .tag = ZAP_CRYPTO_EVP_HASH_TAG,
        .owner = zap_crypto_evp_hash_owner(),
        .name = name,
    };
    return handle;
}

static EVP_MD_CTX *zap_crypto_evp_hash_alloc(void) {
    EVP_MD_CTX *ctx = EVP_MD_CTX_new();
    if (!ctx) {
        zap_crypto_evp_hash_error(ZAP_EXC_MEMORY_ERROR, "crypto: cannot allocate hash context");
    }
    return ctx;
}

static EVP_MD_CTX *zap_crypto_evp_hash_snapshot(const EVP_MD_CTX *source) {
    EVP_MD_CTX *copy = zap_crypto_evp_hash_alloc();
    if (EVP_MD_CTX_copy_ex(copy, source) != 1) {
        EVP_MD_CTX_free(copy);
        zap_crypto_evp_hash_error(ZAP_EXC_VALUE_ERROR, "crypto: cannot copy hash state");
    }
    return copy;
}

/* Lowering supplies both names as compiler literals from the shared registry. */
void *zap_crypto_evp_hash_open(const ZapStr *name, const ZapStr *evp_name, const ZapStr *data) {
    const EVP_MD *method = EVP_get_digestbyname(zap_sys_cstr(evp_name, "crypto"));
    if (!method) {
        zap_crypto_evp_hash_error(ZAP_EXC_VALUE_ERROR, "crypto: unsupported scoped hash algorithm");
    }
    ZapStr *handle = zap_crypto_evp_hash_wrap(name);
    ZapEvpHash *hash = (ZapEvpHash *)(void *)handle->data;
    EVP_MD_CTX *ctx = zap_crypto_evp_hash_alloc();
    if (EVP_DigestInit_ex(ctx, method, NULL) != 1 ||
        EVP_DigestUpdate(ctx, data->data, (size_t)data->len) != 1) {
        EVP_MD_CTX_free(ctx);
        zap_crypto_evp_hash_error(ZAP_EXC_VALUE_ERROR, "crypto: cannot initialize hash");
    }
    hash->ctx = ctx;
    return handle;
}

void zap_crypto_evp_hash_close(ZapStr *handle) {
    ZapEvpHash *hash = (ZapEvpHash *)(void *)handle->data;
    EVP_MD_CTX *ctx = hash->ctx;
    hash->ctx = NULL;
    EVP_MD_CTX_free(ctx);
}

void *zap_crypto_evp_hash_copy(void *handle) {
    ZapEvpHash *source = zap_crypto_evp_hash_live(handle);
    ZapStr *copy = zap_crypto_evp_hash_wrap(source->name);
    ZapEvpHash *hash = (ZapEvpHash *)(void *)copy->data;
    hash->ctx = zap_crypto_evp_hash_snapshot(source->ctx);
    return copy;
}

void zap_crypto_evp_hash_update(void *handle, const ZapStr *data) {
    ZapEvpHash *hash = zap_crypto_evp_hash_live(handle);
    if (EVP_DigestUpdate(hash->ctx, data->data, (size_t)data->len) != 1) {
        zap_crypto_evp_hash_close(handle);
        zap_crypto_evp_hash_error(ZAP_EXC_VALUE_ERROR, "crypto: cannot update hash");
    }
}

static void *zap_crypto_evp_hash_result(void *handle, int hex) {
    EVP_MD_CTX *copy = zap_crypto_evp_hash_snapshot(zap_crypto_evp_hash_live(handle)->ctx);
    unsigned char out[EVP_MAX_MD_SIZE];
    unsigned int len = 0;
    int ok = EVP_DigestFinal_ex(copy, out, &len);
    EVP_MD_CTX_free(copy);
    if (ok != 1) {
        zap_crypto_evp_hash_error(ZAP_EXC_VALUE_ERROR, "crypto: cannot finalize hash");
    }
    return hex ? zap_crypto_hex_str(out, len) : zap_str_new((const char *)out, len);
}

void *zap_crypto_evp_hash_digest(void *handle) {
    return zap_crypto_evp_hash_result(handle, 0);
}

void *zap_crypto_evp_hash_hexdigest(void *handle) {
    return zap_crypto_evp_hash_result(handle, 1);
}

const ZapStr *zap_crypto_evp_hash_name(void *handle) {
    return zap_crypto_evp_hash_live(handle)->name;
}

int64_t zap_crypto_evp_hash_digest_size(void *handle) {
    return EVP_MD_CTX_size(zap_crypto_evp_hash_live(handle)->ctx);
}

int64_t zap_crypto_evp_hash_block_size(void *handle) {
    return EVP_MD_CTX_block_size(zap_crypto_evp_hash_live(handle)->ctx);
}

/* ===========================================================================
 * crypto: the `hmac` module (zaplang-io/zap#1947) — OpenSSL EVP_MAC-backed HMAC.
 * ---------------------------------------------------------------------------
 * Python-parity `hmac`: hmac.new(key, msg, digestmod) returns a streaming
 * handle with update/digest/hexdigest/copy methods and name/digest_size/
 * block_size attributes; hmac.digest(key, msg, digestmod) is the one-shot raw
 * digest; hmac.compare_digest(a, b) is the strict constant-time compare.
 *
 * Unlike the self-contained streaming HMAC (crypto.hmac_new, sha1/sha2 only),
 * this routes through OpenSSL so every digest `cryptography`/`hashlib` expose is
 * available — md5, sha1, sha224, sha256, sha384, sha512, sha3_256, sha512_256,
 * blake2b. The handle owns an EVP_MAC_CTX* that lives outside the GC heap; it is
 * freed by a GC finalizer (zap_gc_register_finalizer, the same mechanism FFI's
 * ffi.on_finalize uses) when the handle becomes unreachable — so, unlike the
 * scoped EVP hash handle, no `with` block is required. The finalize/digest paths
 * dup the context (EVP_MAC_CTX_dup) so the handle stays usable (non-destructive).
 * The handle payload is pointer-free apart from the out-of-heap ctx pointer the
 * precise collector's out-of-heap guard skips: the digest name is stored inline
 * (never a heap ZapStr that could be collected while the handle lives). */

/* Map a Zap digestmod name (ASCII-case-folded) to the OpenSSL digest name the
 * HMAC provider resolves, or NULL if unsupported. The returned string is also a
 * valid EVP_get_digestbyname spelling (used for the block size). Mirrors the
 * hashlib/cryptography names in the issue: blake2b is BLAKE2b-512. */
static const char *zap_crypto_hmac_evp_digest(const ZapStr *name) {
    size_t n = (size_t)name->len;
    char low[16];
    if (n == 0 || n >= sizeof low) {
        return NULL;
    }
    for (size_t i = 0; i < n; i++) {
        unsigned char c = (unsigned char)name->data[i];
        if (c >= 'A' && c <= 'Z') {
            c = (unsigned char)(c - 'A' + 'a');
        }
        low[i] = (char)c;
    }
    low[n] = '\0';
    if (strcmp(low, "md5") == 0) return "MD5";
    if (strcmp(low, "sha1") == 0) return "SHA1";
    if (strcmp(low, "sha224") == 0) return "SHA224";
    if (strcmp(low, "sha256") == 0) return "SHA256";
    if (strcmp(low, "sha384") == 0) return "SHA384";
    if (strcmp(low, "sha512") == 0) return "SHA512";
    if (strcmp(low, "sha3_256") == 0) return "SHA3-256";
    if (strcmp(low, "sha512_256") == 0) return "SHA512-256";
    if (strcmp(low, "blake2b") == 0) return "BLAKE2B512";
    return NULL;
}

#define ZAP_CRYPTO_EVP_HMAC_TAG UINT64_C(0x5a41504845564d01)

/* The GC moves this wrapper as bytes. `ctx` points at an OpenSSL HMAC context
 * outside the GC heap (skipped by the out-of-heap guard) and is freed by the
 * registered finalizer. The digestmod name is stored inline so `.name` never
 * dereferences a collected heap pointer. */
typedef struct {
    uint64_t tag;
    EVP_MAC_CTX *ctx;
    int32_t digest_size;
    int32_t block_size;
    uint8_t namelen;      /* length of the stored digestmod name */
    char name[16];        /* the canonical lowercase digestmod name, inline */
} ZapEvpHmac;

static _Noreturn void zap_crypto_hmac_bad_name(void) {
    zap_panic_typed(
        ZAP_EXC_VALUE_ERROR,
        zap_crypto_cstr("hmac: unsupported digestmod (use md5/sha1/sha224/sha256/"
                        "sha384/sha512/sha3_256/sha512_256/blake2b)"));
    abort();
}

static ZapEvpHmac *zap_crypto_evp_hmac_payload(void *handle) {
    ZapEvpHmac *h = zap_crypto_context_payload(handle, sizeof(ZapEvpHmac),
                                               ZAP_CRYPTO_EVP_HMAC_TAG);
    if (!h->ctx) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_crypto_cstr("hmac: context is not initialized"));
    }
    return h;
}

/* Free the out-of-heap OpenSSL context when the handle is collected (#1947). */
static void zap_crypto_evp_hmac_finalize(void *obj, void *cd) {
    (void)obj;
    EVP_MAC_CTX_free((EVP_MAC_CTX *)cd);
}

/* Lowercase the digestmod name into the inline buffer (caller guarantees it
 * resolved via zap_crypto_hmac_evp_digest, so it fits). */
static void zap_crypto_evp_hmac_store_name(ZapEvpHmac *h, const ZapStr *name) {
    size_t n = (size_t)name->len;
    if (n >= sizeof h->name) {
        n = sizeof h->name - 1;
    }
    for (size_t i = 0; i < n; i++) {
        unsigned char c = (unsigned char)name->data[i];
        if (c >= 'A' && c <= 'Z') {
            c = (unsigned char)(c - 'A' + 'a');
        }
        h->name[i] = (char)c;
    }
    h->namelen = (uint8_t)n;
}

/* hmac.new(key, msg, digestmod) backing: build the EVP_MAC HMAC context, feed
 * the optional initial message, and arm the finalizer. */
void *zap_crypto_evp_hmac_open(void *digestmod, void *key, void *msg) {
    const ZapStr *dg = (const ZapStr *)digestmod;
    const ZapStr *k = (const ZapStr *)key;
    const ZapStr *m = (const ZapStr *)msg;
    const char *ossl = zap_crypto_hmac_evp_digest(dg);
    if (!ossl) {
        zap_crypto_hmac_bad_name();
    }
    const EVP_MD *md = EVP_get_digestbyname(ossl);
    EVP_MAC *mac = EVP_MAC_fetch(NULL, "HMAC", NULL);
    EVP_MAC_CTX *ctx = mac ? EVP_MAC_CTX_new(mac) : NULL;
    if (mac) {
        EVP_MAC_free(mac); /* ctx holds its own reference */
    }
    if (!ctx) {
        zap_crypto_kdf_oom("hmac: cannot allocate context");
    }
    OSSL_PARAM params[2] = {
        OSSL_PARAM_construct_utf8_string(OSSL_MAC_PARAM_DIGEST, (char *)ossl, 0),
        OSSL_PARAM_construct_end(),
    };
    if (EVP_MAC_init(ctx, (const unsigned char *)k->data, (size_t)k->len, params) != 1) {
        EVP_MAC_CTX_free(ctx);
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_crypto_cstr("hmac: cannot initialize context"));
    }
    if (m->len > 0 && EVP_MAC_update(ctx, (const unsigned char *)m->data,
                                     (size_t)m->len) != 1) {
        EVP_MAC_CTX_free(ctx);
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_crypto_cstr("hmac: cannot update context"));
    }
    ZapStr *handle = zap_str_alloc((int64_t)sizeof(ZapEvpHmac));
    ZapEvpHmac *h = (ZapEvpHmac *)(void *)handle->data;
    memset(h, 0, sizeof(*h));
    h->tag = ZAP_CRYPTO_EVP_HMAC_TAG;
    h->ctx = ctx;
    h->digest_size = (int32_t)EVP_MAC_CTX_get_mac_size(ctx);
    h->block_size = md ? (int32_t)EVP_MD_get_block_size(md) : 0;
    zap_crypto_evp_hmac_store_name(h, dg);
    zap_gc_register_finalizer(handle, zap_crypto_evp_hmac_finalize, ctx);
    return handle;
}

void zap_crypto_evp_hmac_update(void *handle, void *data) {
    ZapEvpHmac *h = zap_crypto_evp_hmac_payload(handle);
    const ZapStr *d = (const ZapStr *)data;
    if (d->len > 0 && EVP_MAC_update(h->ctx, (const unsigned char *)d->data,
                                     (size_t)d->len) != 1) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_crypto_cstr("hmac: cannot update context"));
    }
}

/* Finalize a dup of the context so the handle stays usable (non-destructive,
 * matching the streaming hash handle and Python's HMAC). */
static size_t zap_crypto_evp_hmac_finalize_copy(ZapEvpHmac *h, unsigned char *out,
                                                size_t cap) {
    EVP_MAC_CTX *copy = EVP_MAC_CTX_dup(h->ctx);
    if (!copy) {
        zap_crypto_kdf_oom("hmac: cannot copy context");
    }
    size_t outlen = 0;
    int ok = EVP_MAC_final(copy, out, &outlen, cap) == 1;
    EVP_MAC_CTX_free(copy);
    if (!ok) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_crypto_cstr("hmac: cannot finalize context"));
    }
    return outlen;
}

void *zap_crypto_evp_hmac_digest(void *handle) {
    ZapEvpHmac *h = zap_crypto_evp_hmac_payload(handle);
    unsigned char out[EVP_MAX_MD_SIZE];
    size_t n = zap_crypto_evp_hmac_finalize_copy(h, out, sizeof out);
    return zap_str_new((const char *)out, (int64_t)n);
}

void *zap_crypto_evp_hmac_hexdigest(void *handle) {
    ZapEvpHmac *h = zap_crypto_evp_hmac_payload(handle);
    unsigned char out[EVP_MAX_MD_SIZE];
    size_t n = zap_crypto_evp_hmac_finalize_copy(h, out, sizeof out);
    return zap_crypto_hex_str(out, n);
}

void *zap_crypto_evp_hmac_copy(void *handle) {
    ZapEvpHmac *src = zap_crypto_evp_hmac_payload(handle);
    EVP_MAC_CTX *copy = EVP_MAC_CTX_dup(src->ctx);
    if (!copy) {
        zap_crypto_kdf_oom("hmac: cannot copy context");
    }
    ZapStr *out = zap_str_alloc((int64_t)sizeof(ZapEvpHmac));
    ZapEvpHmac *h = (ZapEvpHmac *)(void *)out->data;
    memcpy(h, src, sizeof(ZapEvpHmac));
    h->ctx = copy;
    zap_gc_register_finalizer(out, zap_crypto_evp_hmac_finalize, copy);
    return out;
}

/* `.name` is Python's "hmac-<algo>" (lowercase), built fresh from the inline
 * digestmod name — so no heap pointer is stored in the GC-bytes handle. */
void *zap_crypto_evp_hmac_name(void *handle) {
    ZapEvpHmac *h = zap_crypto_evp_hmac_payload(handle);
    char buf[32];
    memcpy(buf, "hmac-", 5);
    size_t n = h->namelen;
    if (n > sizeof buf - 6) {
        n = sizeof buf - 6;
    }
    memcpy(buf + 5, h->name, n);
    return zap_str_new(buf, (int64_t)(5 + n));
}

int64_t zap_crypto_evp_hmac_digest_size(void *handle) {
    return zap_crypto_evp_hmac_payload(handle)->digest_size;
}

int64_t zap_crypto_evp_hmac_block_size(void *handle) {
    return zap_crypto_evp_hmac_payload(handle)->block_size;
}

/* hmac.digest(key, msg, digestmod) -> bytes: the one-shot raw HMAC. */
void *zap_crypto_evp_hmac_oneshot(void *digestmod, void *key, void *msg) {
    const ZapStr *dg = (const ZapStr *)digestmod;
    const ZapStr *k = (const ZapStr *)key;
    const ZapStr *m = (const ZapStr *)msg;
    const char *ossl = zap_crypto_hmac_evp_digest(dg);
    if (!ossl) {
        zap_crypto_hmac_bad_name();
    }
    EVP_MAC *mac = EVP_MAC_fetch(NULL, "HMAC", NULL);
    EVP_MAC_CTX *ctx = mac ? EVP_MAC_CTX_new(mac) : NULL;
    if (mac) {
        EVP_MAC_free(mac);
    }
    if (!ctx) {
        zap_crypto_kdf_oom("hmac: cannot allocate context");
    }
    OSSL_PARAM params[2] = {
        OSSL_PARAM_construct_utf8_string(OSSL_MAC_PARAM_DIGEST, (char *)ossl, 0),
        OSSL_PARAM_construct_end(),
    };
    unsigned char out[EVP_MAX_MD_SIZE];
    size_t outlen = 0;
    int ok = EVP_MAC_init(ctx, (const unsigned char *)k->data, (size_t)k->len, params) == 1 &&
             (m->len == 0 ||
              EVP_MAC_update(ctx, (const unsigned char *)m->data, (size_t)m->len) == 1) &&
             EVP_MAC_final(ctx, out, &outlen, sizeof out) == 1;
    EVP_MAC_CTX_free(ctx);
    if (!ok) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_crypto_cstr("hmac.digest: computation failed"));
    }
    return zap_str_new((const char *)out, (int64_t)outlen);
}

/* hmac.compare_digest(a, b) -> bool: the strict Python compare. `is_str` is 1
 * when both operands are statically `str` (sema guarantees both-str or
 * both-bytes-like, never mixed); then any non-ASCII byte raises TypeError, as
 * CPython does. The comparison is constant-time in the byte contents for
 * equal-length inputs (CRYPTO_memcmp); a length difference returns false and is
 * observable, matching hmac.compare_digest. */
int64_t zap_crypto_compare_digest(void *a, void *b, int64_t is_str) {
    const ZapStr *x = (const ZapStr *)a;
    const ZapStr *y = (const ZapStr *)b;
    if (is_str) {
        for (int64_t i = 0; i < x->len; i++) {
            if ((unsigned char)x->data[i] > 0x7f) {
                goto non_ascii;
            }
        }
        for (int64_t i = 0; i < y->len; i++) {
            if ((unsigned char)y->data[i] > 0x7f) {
                goto non_ascii;
            }
        }
    }
    if (x->len != y->len) {
        return 0;
    }
    return CRYPTO_memcmp(x->data, y->data, (size_t)x->len) == 0 ? 1 : 0;
non_ascii:
    zap_panic_typed(
        ZAP_EXC_TYPE_ERROR,
        zap_crypto_cstr("hmac.compare_digest: comparing strings with non-ASCII "
                        "characters is not supported"));
    abort();
}

/* SHAKE lengths are counted in bytes before hex encoding. Bound the one-shot
 * allocation so very large requests fail before allocating or entering EVP. */
enum { ZAP_CRYPTO_SHAKE_MAX_OUTPUT = 16 * 1024 * 1024 };

static void *zap_crypto_shake(const EVP_MD *md, const ZapStr *data, int64_t length) {
    if (length < 0) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_crypto_cstr("crypto: negative SHAKE length"));
    }
    if (length > ZAP_CRYPTO_SHAKE_MAX_OUTPUT) {
        zap_panic_typed(ZAP_EXC_OVERFLOW_ERROR, zap_crypto_cstr("crypto: SHAKE length exceeds 16 MiB"));
    }
    if (length == 0) {
        return zap_str_alloc(0);
    }
    size_t n = (size_t)length;
    unsigned char *digest = malloc(n);
    if (!digest) {
        zap_panic_typed(ZAP_EXC_MEMORY_ERROR, zap_crypto_cstr("crypto: cannot allocate SHAKE output"));
    }
    EVP_MD_CTX *ctx = EVP_MD_CTX_new();
    int ok = ctx
        && EVP_DigestInit_ex(ctx, md, NULL) == 1
        && EVP_DigestUpdate(ctx, data->data, (size_t)data->len) == 1
        && EVP_DigestFinalXOF(ctx, digest, n) == 1;
    EVP_MD_CTX_free(ctx);
    if (!ok) {
        free(digest);
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_crypto_cstr("crypto: SHAKE computation failed"));
    }
    void *hex = zap_crypto_hex_str(digest, n);
    free(digest);
    return hex;
}

void *zap_crypto_shake_128(void *data, int64_t length) {
    return zap_crypto_shake(EVP_shake128(), data, length);
}

void *zap_crypto_shake_256(void *data, int64_t length) {
    return zap_crypto_shake(EVP_shake256(), data, length);
}

/* ==========================================================================
 * crypto: RSA-PSS (PS256/384/512) and RSA PKCS#1 v1.5 SHA-384/512 (ticket
 * #768, D-0133)
 * --------------------------------------------------------------------------
 * Broadens RSA signing beyond PKCS#1 v1.5/SHA-256 (#628/D-0102). PSS is the
 * JOSE-recommended scheme; RS384/RS512 need the larger SHA-2 digests (#765).
 * Shared contract with the existing RSA entries: the key must be an ordinary
 * RSA key (RSA-PSS-only keys have their own base id and are excluded); signing
 * raises a catchable ValueError on failure; verification returns a plain
 * boolean, false on any mismatch/tamper, never a panic. For PSS the salt length
 * is the digest length and MGF1 uses the same hash (the JOSE convention). */
/* Translate the stable Zap-level salt-length code (crypto.PSS_SALT_DIGEST = 0,
 * crypto.PSS_SALT_MAX = 1) to the OpenSSL RSA_PSS_SALTLEN_* sentinel. Keeping a
 * stable code here means the OpenSSL negative sentinels never leak into the
 * language ABI, and the signing default stays the JOSE DIGEST convention
 * (D-0133). Any other code is a catchable ValueError (#1952). */
static int zap_crypto_pss_saltlen(int64_t code, const char *fname) {
    if (code == 0) {
        return RSA_PSS_SALTLEN_DIGEST;
    }
    if (code == 1) {
        return RSA_PSS_SALTLEN_MAX;
    }
    char msg[96];
    snprintf(msg, sizeof(msg),
             "%s: salt_length must be crypto.PSS_SALT_DIGEST or "
             "crypto.PSS_SALT_MAX",
             fname);
    zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_crypto_cstr(msg));
    return RSA_PSS_SALTLEN_DIGEST; /* unreachable: zap_panic_typed does not return */
}

static void *zap_crypto_rsa_sign_ex(const EVP_MD *md, int padding,
                                    int pss_saltlen, void *pem, void *data,
                                    const char *fname) {
    ZapStr *k = (ZapStr *)pem;
    ZapStr *d = (ZapStr *)data;
    BIO *bio = BIO_new_mem_buf(k->data, (int)k->len);
    EVP_PKEY *pkey =
        bio ? PEM_read_bio_PrivateKey(bio, NULL, zap_crypto_no_pw, NULL) : NULL;
    if (bio) {
        BIO_free(bio);
    }
    if (!pkey) {
        char msg[96];
        snprintf(msg, sizeof(msg), "%s: could not parse RSA private key from PEM",
                 fname);
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_crypto_cstr(msg));
    }
    if (!zap_crypto_is_rsa_key(pkey)) {
        EVP_PKEY_free(pkey);
        char msg[64];
        snprintf(msg, sizeof(msg), "%s: RSA private key required", fname);
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_crypto_cstr(msg));
    }
    EVP_MD_CTX *ctx = EVP_MD_CTX_new();
    EVP_PKEY_CTX *pctx = NULL;
    unsigned char *sig = NULL;
    size_t siglen = 0;
    int ok = ctx && EVP_DigestSignInit(ctx, &pctx, md, NULL, pkey) == 1 && pctx &&
             EVP_PKEY_CTX_set_rsa_padding(pctx, padding) == 1;
    if (ok && padding == RSA_PKCS1_PSS_PADDING) {
        ok = EVP_PKEY_CTX_set_rsa_pss_saltlen(pctx, pss_saltlen) == 1 &&
             EVP_PKEY_CTX_set_rsa_mgf1_md(pctx, md) == 1;
    }
    ok = ok &&
         EVP_DigestSign(ctx, NULL, &siglen, (const unsigned char *)d->data,
                        (size_t)d->len) == 1 &&
         (sig = (unsigned char *)malloc(siglen ? siglen : 1)) != NULL &&
         EVP_DigestSign(ctx, sig, &siglen, (const unsigned char *)d->data,
                        (size_t)d->len) == 1;
    if (!ok) {
        free(sig);
        EVP_MD_CTX_free(ctx);
        EVP_PKEY_free(pkey);
        char msg[48];
        snprintf(msg, sizeof(msg), "%s: signing failed", fname);
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_crypto_cstr(msg));
    }
    void *out = zap_str_new((const char *)sig, (int64_t)siglen);
    free(sig);
    EVP_MD_CTX_free(ctx);
    EVP_PKEY_free(pkey);
    return out;
}

static int64_t zap_crypto_rsa_verify_ex(const EVP_MD *md, int padding, void *pem,
                                        void *data, void *sig,
                                        const char *reason) {
    ZapStr *k = (ZapStr *)pem;
    ZapStr *d = (ZapStr *)data;
    ZapStr *s = (ZapStr *)sig;
    BIO *bio = BIO_new_mem_buf(k->data, (int)k->len);
    EVP_PKEY *pkey =
        bio ? PEM_read_bio_PUBKEY(bio, NULL, zap_crypto_no_pw, NULL) : NULL;
    if (bio) {
        BIO_free(bio);
    }
    if (!pkey) {
        return zap_crypto_rsa_verify_reject(reason);
    }
    if (!zap_crypto_is_rsa_key(pkey)) {
        EVP_PKEY_free(pkey);
        return zap_crypto_rsa_verify_reject(reason);
    }
    EVP_MD_CTX *ctx = EVP_MD_CTX_new();
    EVP_PKEY_CTX *pctx = NULL;
    int init = ctx && EVP_DigestVerifyInit(ctx, &pctx, md, NULL, pkey) == 1 &&
               pctx && EVP_PKEY_CTX_set_rsa_padding(pctx, padding) == 1;
    if (init && padding == RSA_PKCS1_PSS_PADDING) {
        /* Auto-detect the salt length on verify (#1952): RSA_PSS_SALTLEN_AUTO
         * recovers the salt length from the encoded signature, so a signature
         * made with the JOSE DIGEST salt (the signing default) AND one made with
         * the maximum salt both verify. This is strictly more permissive than the
         * former DIGEST-only check, so every existing JOSE signature still
         * verifies and the goldens are unchanged. */
        init = EVP_PKEY_CTX_set_rsa_pss_saltlen(pctx, RSA_PSS_SALTLEN_AUTO) == 1 &&
               EVP_PKEY_CTX_set_rsa_mgf1_md(pctx, md) == 1;
    }
    int64_t ok = 0;
    if (init) {
        ok = EVP_DigestVerify(ctx, (const unsigned char *)s->data, (size_t)s->len,
                              (const unsigned char *)d->data, (size_t)d->len) == 1
                 ? 1
                 : 0;
    }
    EVP_MD_CTX_free(ctx);
    EVP_PKEY_free(pkey);
    return ok ? 1 : zap_crypto_rsa_verify_reject(reason);
}

void *zap_crypto_rsa_sha384_sign(void *pem, void *data) {
    return zap_crypto_rsa_sign_ex(EVP_sha384(), RSA_PKCS1_PADDING,
                                  RSA_PSS_SALTLEN_DIGEST, pem, data,
                                  "crypto.rsa_sha384_sign");
}
void *zap_crypto_rsa_sha512_sign(void *pem, void *data) {
    return zap_crypto_rsa_sign_ex(EVP_sha512(), RSA_PKCS1_PADDING,
                                  RSA_PSS_SALTLEN_DIGEST, pem, data,
                                  "crypto.rsa_sha512_sign");
}
int64_t zap_crypto_rsa_sha384_verify(void *pem, void *data, void *sig) {
    return zap_crypto_rsa_verify_ex(EVP_sha384(), RSA_PKCS1_PADDING, pem, data,
                                    sig, "crypto.rsa_sha384_verify failed");
}
int64_t zap_crypto_rsa_sha512_verify(void *pem, void *data, void *sig) {
    return zap_crypto_rsa_verify_ex(EVP_sha512(), RSA_PKCS1_PADDING, pem, data,
                                    sig, "crypto.rsa_sha512_verify failed");
}
/* RSA PKCS#1 v1.5 SHA-1 verify (#1951): the verifier counterpart to the existing
 * `rsa_sha1_sign` (used for CloudFront signed URLs). SHA-1 PKCS#1 v1.5 is legacy;
 * exposed only to round-trip / verify legacy signatures. */
int64_t zap_crypto_rsa_sha1_verify(void *pem, void *data, void *sig) {
    return zap_crypto_rsa_verify_ex(EVP_sha1(), RSA_PKCS1_PADDING, pem, data, sig,
                                    "crypto.rsa_sha1_verify failed");
}
/* RSA PKCS#1 v1.5 / PSS SHA-224 (#1952): completes the SHA-2 family for RSA
 * signatures; SHA-224 was the one missing hash. */
void *zap_crypto_rsa_sha224_sign(void *pem, void *data) {
    return zap_crypto_rsa_sign_ex(EVP_sha224(), RSA_PKCS1_PADDING,
                                  RSA_PSS_SALTLEN_DIGEST, pem, data,
                                  "crypto.rsa_sha224_sign");
}
int64_t zap_crypto_rsa_sha224_verify(void *pem, void *data, void *sig) {
    return zap_crypto_rsa_verify_ex(EVP_sha224(), RSA_PKCS1_PADDING, pem, data,
                                    sig, "crypto.rsa_sha224_verify failed");
}
void *zap_crypto_rsa_pss_sha224_sign(void *pem, void *data, int64_t salt_code) {
    return zap_crypto_rsa_sign_ex(
        EVP_sha224(), RSA_PKCS1_PSS_PADDING,
        zap_crypto_pss_saltlen(salt_code, "crypto.rsa_pss_sha224_sign"), pem, data,
        "crypto.rsa_pss_sha224_sign");
}
int64_t zap_crypto_rsa_pss_sha224_verify(void *pem, void *data, void *sig) {
    return zap_crypto_rsa_verify_ex(EVP_sha224(), RSA_PKCS1_PSS_PADDING, pem, data,
                                    sig, "crypto.rsa_pss_sha224_verify failed");
}
void *zap_crypto_rsa_pss_sha256_sign(void *pem, void *data, int64_t salt_code) {
    return zap_crypto_rsa_sign_ex(
        EVP_sha256(), RSA_PKCS1_PSS_PADDING,
        zap_crypto_pss_saltlen(salt_code, "crypto.rsa_pss_sha256_sign"), pem, data,
        "crypto.rsa_pss_sha256_sign");
}
void *zap_crypto_rsa_pss_sha384_sign(void *pem, void *data, int64_t salt_code) {
    return zap_crypto_rsa_sign_ex(
        EVP_sha384(), RSA_PKCS1_PSS_PADDING,
        zap_crypto_pss_saltlen(salt_code, "crypto.rsa_pss_sha384_sign"), pem, data,
        "crypto.rsa_pss_sha384_sign");
}
void *zap_crypto_rsa_pss_sha512_sign(void *pem, void *data, int64_t salt_code) {
    return zap_crypto_rsa_sign_ex(
        EVP_sha512(), RSA_PKCS1_PSS_PADDING,
        zap_crypto_pss_saltlen(salt_code, "crypto.rsa_pss_sha512_sign"), pem, data,
        "crypto.rsa_pss_sha512_sign");
}
int64_t zap_crypto_rsa_pss_sha256_verify(void *pem, void *data, void *sig) {
    return zap_crypto_rsa_verify_ex(EVP_sha256(), RSA_PKCS1_PSS_PADDING, pem, data,
                                    sig, "crypto.rsa_pss_sha256_verify failed");
}
int64_t zap_crypto_rsa_pss_sha384_verify(void *pem, void *data, void *sig) {
    return zap_crypto_rsa_verify_ex(EVP_sha384(), RSA_PKCS1_PSS_PADDING, pem, data,
                                    sig, "crypto.rsa_pss_sha384_verify failed");
}
int64_t zap_crypto_rsa_pss_sha512_verify(void *pem, void *data, void *sig) {
    return zap_crypto_rsa_verify_ex(EVP_sha512(), RSA_PKCS1_PSS_PADDING, pem, data,
                                    sig, "crypto.rsa_pss_sha512_verify failed");
}

/* ==========================================================================
 * crypto: additional JOSE ECDSA curves P-384 (ES384) and P-521 (ES512)
 * (ticket #769, D-0133)
 * --------------------------------------------------------------------------
 * Same validated path and DER<->JOSE fixed-width r||s conversion as the P-256
 * code (#643); the only parameters are the curve NID, the coordinate byte width
 * (P-384: 48, P-521: 66 — note 521 bits rounds up to 66 bytes), and the digest.
 * DER is never surfaced. Import validates the point is on the curve. */
static void *zap_crypto_ec_public_key_pem(int nid, size_t coord, void *x_bytes,
                                          void *y_bytes, const char *fname) {
    ZapStr *x = (ZapStr *)x_bytes;
    ZapStr *y = (ZapStr *)y_bytes;
    if ((size_t)x->len != coord || (size_t)y->len != coord) {
        char msg[96];
        snprintf(msg, sizeof(msg), "%s: each coordinate must be exactly %zu bytes",
                 fname, coord);
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_crypto_cstr(msg));
    }
    EC_KEY *ec = EC_KEY_new_by_curve_name(nid);
    BIGNUM *bx = BN_bin2bn((const unsigned char *)x->data, (int)x->len, NULL);
    BIGNUM *by = BN_bin2bn((const unsigned char *)y->data, (int)y->len, NULL);
    int on_curve = ec && bx && by &&
                   EC_KEY_set_public_key_affine_coordinates(ec, bx, by) == 1 &&
                   EC_KEY_check_key(ec) == 1;
    BN_free(bx);
    BN_free(by);
    if (!on_curve) {
        EC_KEY_free(ec);
        char msg[80];
        snprintf(msg, sizeof(msg), "%s: (x, y) is not a valid point on the curve",
                 fname);
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_crypto_cstr(msg));
    }
    EVP_PKEY *pkey = EVP_PKEY_new();
    if (!pkey || EVP_PKEY_assign_EC_KEY(pkey, ec) != 1) {
        EC_KEY_free(ec);
        EVP_PKEY_free(pkey);
        char msg[64];
        snprintf(msg, sizeof(msg), "%s: key assembly failed", fname);
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_crypto_cstr(msg));
    }
    return zap_crypto_pkey_to_pub_pem(pkey, fname);
}

static void *zap_crypto_ecdsa_sign_jose(int nid, size_t coord, const EVP_MD *md,
                                        void *pem, void *msg, const char *fname) {
    ZapStr *k = (ZapStr *)pem;
    ZapStr *m = (ZapStr *)msg;
    BIO *bio = BIO_new_mem_buf(k->data, (int)k->len);
    EVP_PKEY *pkey =
        bio ? PEM_read_bio_PrivateKey(bio, NULL, zap_crypto_no_pw, NULL) : NULL;
    if (bio) {
        BIO_free(bio);
    }
    if (!pkey) {
        char e[80];
        snprintf(e, sizeof(e), "%s: could not parse an EC private key from PEM",
                 fname);
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_crypto_cstr(e));
    }
    if (zap_crypto_ec_curve_nid(pkey) != nid) {
        EVP_PKEY_free(pkey);
        char e[80];
        snprintf(e, sizeof(e), "%s: a private key on the matching curve is required",
                 fname);
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_crypto_cstr(e));
    }
    EVP_MD_CTX *ctx = EVP_MD_CTX_new();
    unsigned char *der = NULL;
    size_t derlen = 0;
    int ok = ctx && EVP_DigestSignInit(ctx, NULL, md, NULL, pkey) == 1 &&
             EVP_DigestSign(ctx, NULL, &derlen, (const unsigned char *)m->data,
                            (size_t)m->len) == 1 &&
             (der = (unsigned char *)malloc(derlen ? derlen : 1)) != NULL &&
             EVP_DigestSign(ctx, der, &derlen, (const unsigned char *)m->data,
                            (size_t)m->len) == 1;
    EVP_MD_CTX_free(ctx);
    EVP_PKEY_free(pkey);
    unsigned char jose[132]; /* 2 * 66 (P-521) upper bound */
    const unsigned char *dp = der;
    ECDSA_SIG *es = ok ? d2i_ECDSA_SIG(NULL, &dp, (long)derlen) : NULL;
    if (es) {
        const BIGNUM *r = NULL;
        const BIGNUM *s = NULL;
        ECDSA_SIG_get0(es, &r, &s);
        if (BN_bn2binpad(r, jose, (int)coord) != (int)coord ||
            BN_bn2binpad(s, jose + coord, (int)coord) != (int)coord) {
            ok = 0;
        }
        ECDSA_SIG_free(es);
    } else {
        ok = 0;
    }
    free(der);
    if (!ok) {
        char e[64];
        snprintf(e, sizeof(e), "%s: ECDSA signing failed", fname);
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_crypto_cstr(e));
    }
    return zap_str_new((const char *)jose, (int64_t)(2 * coord));
}

static int64_t zap_crypto_ecdsa_verify_jose(int nid, size_t coord,
                                            const EVP_MD *md, void *pem, void *msg,
                                            void *sig, const char *reason) {
    ZapStr *k = (ZapStr *)pem;
    ZapStr *m = (ZapStr *)msg;
    ZapStr *s = (ZapStr *)sig;
    BIO *bio = BIO_new_mem_buf(k->data, (int)k->len);
    EVP_PKEY *pkey =
        bio ? PEM_read_bio_PUBKEY(bio, NULL, zap_crypto_no_pw, NULL) : NULL;
    if (bio) {
        BIO_free(bio);
    }
    if (!pkey) {
        return zap_crypto_rsa_verify_reject(reason);
    }
    if (zap_crypto_ec_curve_nid(pkey) != nid) {
        EVP_PKEY_free(pkey);
        return zap_crypto_rsa_verify_reject(reason);
    }
    if ((size_t)s->len != 2 * coord) {
        EVP_PKEY_free(pkey);
        return zap_crypto_rsa_verify_reject(reason);
    }
    ECDSA_SIG *es = ECDSA_SIG_new();
    BIGNUM *r = BN_bin2bn((const unsigned char *)s->data, (int)coord, NULL);
    BIGNUM *sv = BN_bin2bn((const unsigned char *)s->data + coord, (int)coord, NULL);
    unsigned char *der = NULL;
    int derlen = 0;
    int built = es && r && sv && ECDSA_SIG_set0(es, r, sv) == 1;
    if (built) {
        derlen = i2d_ECDSA_SIG(es, &der);
    } else {
        BN_free(r);
        BN_free(sv);
    }
    int64_t ok = 0;
    if (built && derlen > 0) {
        EVP_MD_CTX *ctx = EVP_MD_CTX_new();
        ok = (ctx && EVP_DigestVerifyInit(ctx, NULL, md, NULL, pkey) == 1 &&
              EVP_DigestVerify(ctx, der, (size_t)derlen,
                               (const unsigned char *)m->data, (size_t)m->len) == 1)
                 ? 1
                 : 0;
        EVP_MD_CTX_free(ctx);
    }
    OPENSSL_free(der);
    ECDSA_SIG_free(es);
    EVP_PKEY_free(pkey);
    return ok ? 1 : zap_crypto_rsa_verify_reject(reason);
}

void *zap_crypto_p384_public_key_pem(void *x_bytes, void *y_bytes) {
    return zap_crypto_ec_public_key_pem(NID_secp384r1, 48, x_bytes, y_bytes,
                                        "crypto.p384_public_key_pem");
}
void *zap_crypto_p521_public_key_pem(void *x_bytes, void *y_bytes) {
    return zap_crypto_ec_public_key_pem(NID_secp521r1, 66, x_bytes, y_bytes,
                                        "crypto.p521_public_key_pem");
}
void *zap_crypto_p384_sha384_sign(void *pem, void *msg) {
    return zap_crypto_ecdsa_sign_jose(NID_secp384r1, 48, EVP_sha384(), pem, msg,
                                      "crypto.p384_sha384_sign");
}
int64_t zap_crypto_p384_sha384_verify(void *pem, void *msg, void *sig) {
    return zap_crypto_ecdsa_verify_jose(NID_secp384r1, 48, EVP_sha384(), pem, msg,
                                        sig, "crypto.p384_sha384_verify failed");
}
void *zap_crypto_p521_sha512_sign(void *pem, void *msg) {
    return zap_crypto_ecdsa_sign_jose(NID_secp521r1, 66, EVP_sha512(), pem, msg,
                                      "crypto.p521_sha512_sign");
}
int64_t zap_crypto_p521_sha512_verify(void *pem, void *msg, void *sig) {
    return zap_crypto_ecdsa_verify_jose(NID_secp521r1, 66, EVP_sha512(), pem, msg,
                                        sig, "crypto.p521_sha512_verify failed");
}

/* ==========================================================================
 * crypto: asymmetric key management + signature interop
 * (tickets #1951, #1952; epic #1940, D-0126 amended per decisions/stdlib)
 * --------------------------------------------------------------------------
 * Key generation (RSA/EC/Ed25519/Ed448), public-key derivation, password- and
 * DER-encoded key loading, JWK-component export, the missing P-384/P-521 private
 * builders and rsa_sha1_verify (#1951); plus r||s<->DER ECDSA conversion
 * helpers, secp256k1 (ES256K), Ed448 and SHA-224 (#1952). Everything stays
 * PEM/raw-component based and exposes no raw OpenSSL state (D-0126); DER is only
 * surfaced through the explicit ecdsa_*_der helpers and the DER load functions.
 * Portable across OpenSSL 1.1.1+/3.x (the keygen/raw-key/d2i APIs used here are
 * all present on both). Key loading never prompts: encrypted keys without a
 * password fail deterministically through the zero-returning callback, and a
 * supplied password is fed through zap_crypto_pw_cb. */

#define ZAP_CRYPTO_ED448_KEY_LEN 57
#define ZAP_CRYPTO_ED448_SIG_LEN 114

/* Resolve a JWK/JOSE curve name to its OpenSSL NID and fixed coordinate width.
 * Returns 1 for a supported curve (P-256, P-384, P-521, secp256k1), else 0. */
static int zap_crypto_curve_from_name(const ZapStr *name, int *nid,
                                      size_t *coord) {
    const struct {
        const char *name;
        int nid;
        size_t coord;
    } table[] = {
        {"P-256", NID_X9_62_prime256v1, 32},
        {"P-384", NID_secp384r1, 48},
        {"P-521", NID_secp521r1, 66},
        {"secp256k1", NID_secp256k1, 32},
    };
    for (size_t i = 0; i < sizeof(table) / sizeof(table[0]); i++) {
        size_t l = strlen(table[i].name);
        if ((size_t)name->len == l && memcmp(name->data, table[i].name, l) == 0) {
            *nid = table[i].nid;
            *coord = table[i].coord;
            return 1;
        }
    }
    return 0;
}

/* Coordinate width of a supported EC curve NID, or 0 for an unsupported one. */
static size_t zap_crypto_ec_coord(int nid) {
    switch (nid) {
    case NID_X9_62_prime256v1:
    case NID_secp256k1:
        return 32;
    case NID_secp384r1:
        return 48;
    case NID_secp521r1:
        return 66;
    default:
        return 0;
    }
}

/* A caller-supplied passphrase for an encrypted private key. Unlike
 * zap_crypto_no_pw (which always returns 0, so encrypted keys fail), this copies
 * the password the caller passed in `u`. Never prompts. */
struct zap_crypto_pwbuf {
    const char *data;
    int len;
};
static int zap_crypto_pw_cb(char *buf, int size, int rwflag, void *u) {
    (void)rwflag;
    struct zap_crypto_pwbuf *pw = (struct zap_crypto_pwbuf *)u;
    if (!pw || pw->len <= 0 || pw->len > size) {
        return 0;
    }
    memcpy(buf, pw->data, (size_t)pw->len);
    return pw->len;
}

/* A BIGNUM as a minimal-length big-endian GC `bytes` (JWK integer encoding). */
static void *zap_crypto_bn_to_bytes(const BIGNUM *bn) {
    int len = bn ? BN_num_bytes(bn) : 0;
    unsigned char *buf = (unsigned char *)malloc(len ? (size_t)len : 1);
    if (!buf) {
        zap_panic_typed(
            ZAP_EXC_MEMORY_ERROR,
            zap_crypto_cstr("crypto: out of memory building a key component"));
    }
    if (len) {
        BN_bn2bin(bn, buf);
    }
    void *out = zap_str_new((const char *)buf, (int64_t)len);
    free(buf);
    return out;
}

/* A BIGNUM as a fixed-width big-endian GC `bytes` (JWK EC coordinate / scalar,
 * left-padded to the curve width). Raises ValueError if it will not fit. */
static void *zap_crypto_bn_to_fixed(const BIGNUM *bn, size_t width) {
    unsigned char buf[80]; /* >= 66 (P-521) */
    if (!bn || width > sizeof(buf) ||
        BN_bn2binpad(bn, buf, (int)width) != (int)width) {
        zap_panic_typed(
            ZAP_EXC_VALUE_ERROR,
            zap_crypto_cstr("crypto: could not encode an EC key component"));
    }
    return zap_str_new((const char *)buf, (int64_t)width);
}

/* ---- key generation (#1951): fresh private key, PKCS#8 PEM out ---- */

/* RSA key generation with the standard public exponent 65537. `bits` is bounded
 * to [512, 16384] (a weaker key is rejected; a larger one is impractical). */
void *zap_crypto_rsa_generate(int64_t bits) {
    if (bits < 512 || bits > 16384) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_crypto_cstr("crypto.rsa_generate: bits must be between "
                                        "512 and 16384"));
    }
    EVP_PKEY_CTX *ctx = EVP_PKEY_CTX_new_id(EVP_PKEY_RSA, NULL);
    EVP_PKEY *pkey = NULL;
    int ok = ctx && EVP_PKEY_keygen_init(ctx) == 1 &&
             EVP_PKEY_CTX_set_rsa_keygen_bits(ctx, (int)bits) == 1 &&
             EVP_PKEY_keygen(ctx, &pkey) == 1;
    EVP_PKEY_CTX_free(ctx);
    if (!ok) {
        EVP_PKEY_free(pkey);
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_crypto_cstr("crypto.rsa_generate: key generation failed"));
    }
    return zap_crypto_pkey_to_priv_pem(
        pkey, "crypto.rsa_generate: PEM serialization failed");
}

/* EC key generation on a named curve (P-256/P-384/P-521/secp256k1). The named
 * curve is encoded (not explicit parameters), so the PEM is interoperable. */
void *zap_crypto_ec_generate(void *curve) {
    int nid = NID_undef;
    size_t coord = 0;
    if (!zap_crypto_curve_from_name((ZapStr *)curve, &nid, &coord)) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_crypto_cstr("crypto.ec_generate: unsupported curve "
                                        "(expected P-256, P-384, P-521, or "
                                        "secp256k1)"));
    }
    EC_KEY *ec = EC_KEY_new_by_curve_name(nid);
    int ok = ec && EC_KEY_generate_key(ec) == 1;
    if (ok) {
        EC_KEY_set_asn1_flag(ec, OPENSSL_EC_NAMED_CURVE);
    }
    EVP_PKEY *pkey = ok ? EVP_PKEY_new() : NULL;
    if (!ok || !pkey || EVP_PKEY_assign_EC_KEY(pkey, ec) != 1) {
        EC_KEY_free(ec);
        EVP_PKEY_free(pkey);
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_crypto_cstr("crypto.ec_generate: key generation failed"));
    }
    return zap_crypto_pkey_to_priv_pem(
        pkey, "crypto.ec_generate: PEM serialization failed");
}

/* Ed25519 / Ed448 generation (raw EdDSA key types). */
static void *zap_crypto_ed_generate(int type, const char *fname) {
    EVP_PKEY_CTX *ctx = EVP_PKEY_CTX_new_id(type, NULL);
    EVP_PKEY *pkey = NULL;
    int ok = ctx && EVP_PKEY_keygen_init(ctx) == 1 &&
             EVP_PKEY_keygen(ctx, &pkey) == 1;
    EVP_PKEY_CTX_free(ctx);
    if (!ok) {
        EVP_PKEY_free(pkey);
        char msg[64];
        snprintf(msg, sizeof(msg), "%s: key generation failed", fname);
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_crypto_cstr(msg));
    }
    return zap_crypto_pkey_to_priv_pem(pkey, fname);
}
void *zap_crypto_ed25519_generate(void) {
    return zap_crypto_ed_generate(EVP_PKEY_ED25519, "crypto.ed25519_generate");
}
void *zap_crypto_ed448_generate(void) {
    return zap_crypto_ed_generate(EVP_PKEY_ED448, "crypto.ed448_generate");
}

/* ---- public-key derivation (#1951) ---- */

/* The SubjectPublicKeyInfo PEM for the key in `pem` (a private key yields its
 * public half; a public PEM is normalized). Raises ValueError on a bad key. */
void *zap_crypto_public_key_pem(void *pem) {
    int is_priv = 0;
    EVP_PKEY *pkey = zap_crypto_pem_to_pkey((ZapStr *)pem, &is_priv);
    if (!pkey) {
        zap_panic_typed(
            ZAP_EXC_VALUE_ERROR,
            zap_crypto_cstr("crypto.public_key_pem: could not parse a key from PEM"));
    }
    return zap_crypto_pkey_to_pub_pem(
        pkey, "crypto.public_key_pem: PEM serialization failed");
}

/* ---- password / DER key loading (#1951): normalize to PEM ---- */

/* Load a (possibly encrypted) private-key PEM and re-emit it as an unencrypted
 * PKCS#8 PEM. A non-empty password decrypts; an empty password never prompts
 * (an encrypted key then fails with a catchable ValueError). */
void *zap_crypto_load_pem_private_key(void *data, void *password) {
    ZapStr *d = (ZapStr *)data;
    ZapStr *pw = (ZapStr *)password;
    BIO *bio = BIO_new_mem_buf(d->data, (int)d->len);
    EVP_PKEY *pkey = NULL;
    if (bio) {
        if (pw->len > 0) {
            struct zap_crypto_pwbuf p = {pw->data, (int)pw->len};
            pkey = PEM_read_bio_PrivateKey(bio, NULL, zap_crypto_pw_cb, &p);
        } else {
            pkey = PEM_read_bio_PrivateKey(bio, NULL, zap_crypto_no_pw, NULL);
        }
        BIO_free(bio);
    }
    if (!pkey) {
        zap_panic_typed(
            ZAP_EXC_VALUE_ERROR,
            zap_crypto_cstr("crypto.load_pem_private_key: could not parse the "
                            "private key (wrong password, or an unsupported or "
                            "encrypted key)"));
    }
    return zap_crypto_pkey_to_priv_pem(
        pkey, "crypto.load_pem_private_key: PEM serialization failed");
}

/* Load a DER-encoded private key (PKCS#8, possibly encrypted; or a traditional
 * SEC1/PKCS#1 key) and re-emit it as an unencrypted PKCS#8 PEM. */
void *zap_crypto_load_der_private_key(void *data, void *password) {
    ZapStr *d = (ZapStr *)data;
    ZapStr *pw = (ZapStr *)password;
    EVP_PKEY *pkey = NULL;
    BIO *bio = BIO_new_mem_buf(d->data, (int)d->len);
    if (bio) {
        struct zap_crypto_pwbuf p = {pw->data, (int)pw->len};
        pkey = d2i_PKCS8PrivateKey_bio(
            bio, NULL, (pw->len > 0) ? zap_crypto_pw_cb : zap_crypto_no_pw,
            (pw->len > 0) ? (void *)&p : NULL);
        BIO_free(bio);
    }
    if (!pkey) {
        /* Fallback for an unencrypted traditional (SEC1 EC / PKCS#1 RSA) DER. */
        const unsigned char *pp = (const unsigned char *)d->data;
        pkey = d2i_AutoPrivateKey(NULL, &pp, (long)d->len);
    }
    if (!pkey) {
        zap_panic_typed(
            ZAP_EXC_VALUE_ERROR,
            zap_crypto_cstr("crypto.load_der_private_key: could not parse the "
                            "private key (wrong password or unsupported DER)"));
    }
    return zap_crypto_pkey_to_priv_pem(
        pkey, "crypto.load_der_private_key: PEM serialization failed");
}

/* Load a DER-encoded SubjectPublicKeyInfo public key and re-emit it as PEM. */
void *zap_crypto_load_der_public_key(void *data) {
    ZapStr *d = (ZapStr *)data;
    const unsigned char *pp = (const unsigned char *)d->data;
    EVP_PKEY *pkey = d2i_PUBKEY(NULL, &pp, (long)d->len);
    if (!pkey) {
        zap_panic_typed(
            ZAP_EXC_VALUE_ERROR,
            zap_crypto_cstr("crypto.load_der_public_key: could not parse an SPKI "
                            "public key from DER"));
    }
    return zap_crypto_pkey_to_pub_pem(
        pkey, "crypto.load_der_public_key: PEM serialization failed");
}

/* Re-emit a private-key PEM as a password-encrypted PKCS#8 PEM (AES-256-CBC).
 * The password must not be empty. Complements the loaders for round trips. */
void *zap_crypto_encrypt_pem_private_key(void *pem, void *password) {
    ZapStr *pw = (ZapStr *)password;
    if (pw->len <= 0) {
        zap_panic_typed(
            ZAP_EXC_VALUE_ERROR,
            zap_crypto_cstr("crypto.encrypt_pem_private_key: password must not be "
                            "empty"));
    }
    int is_priv = 0;
    EVP_PKEY *pkey = zap_crypto_pem_to_pkey((ZapStr *)pem, &is_priv);
    if (!pkey || !is_priv) {
        if (pkey) {
            EVP_PKEY_free(pkey);
        }
        zap_panic_typed(
            ZAP_EXC_VALUE_ERROR,
            zap_crypto_cstr("crypto.encrypt_pem_private_key: a private-key PEM is "
                            "required"));
    }
    BIO *bio = BIO_new(BIO_s_mem());
    int ok = bio && PEM_write_bio_PrivateKey(bio, pkey, EVP_aes_256_cbc(),
                                             (unsigned char *)pw->data,
                                             (int)pw->len, NULL, NULL) == 1;
    void *out = ok ? zap_crypto_bio_to_bytes(bio) : NULL;
    if (bio) {
        BIO_free(bio);
    }
    EVP_PKEY_free(pkey);
    if (!ok) {
        zap_panic_typed(
            ZAP_EXC_VALUE_ERROR,
            zap_crypto_cstr("crypto.encrypt_pem_private_key: PEM serialization "
                            "failed"));
    }
    return out;
}

/* ---- JWK-component export (#1951): list[bytes] of big-endian integers ---- */

void *zap_crypto_rsa_public_numbers(void *pem) {
    int is_priv = 0;
    EVP_PKEY *pkey = zap_crypto_pem_to_pkey((ZapStr *)pem, &is_priv);
    const RSA *rsa = pkey ? EVP_PKEY_get0_RSA(pkey) : NULL;
    if (!rsa) {
        if (pkey) {
            EVP_PKEY_free(pkey);
        }
        zap_panic_typed(
            ZAP_EXC_VALUE_ERROR,
            zap_crypto_cstr("crypto.rsa_public_numbers: an RSA key is required"));
    }
    const BIGNUM *n = NULL;
    const BIGNUM *e = NULL;
    RSA_get0_key(rsa, &n, &e, NULL);
    void *out = zap_list_new();
    zap_list_push_ptr(out, zap_crypto_bn_to_bytes(n));
    zap_list_push_ptr(out, zap_crypto_bn_to_bytes(e));
    EVP_PKEY_free(pkey);
    return out;
}

void *zap_crypto_rsa_private_numbers(void *pem) {
    int is_priv = 0;
    EVP_PKEY *pkey = zap_crypto_pem_to_pkey((ZapStr *)pem, &is_priv);
    const RSA *rsa = pkey ? EVP_PKEY_get0_RSA(pkey) : NULL;
    const BIGNUM *n = NULL;
    const BIGNUM *e = NULL;
    const BIGNUM *d = NULL;
    const BIGNUM *p = NULL;
    const BIGNUM *q = NULL;
    const BIGNUM *dp = NULL;
    const BIGNUM *dq = NULL;
    const BIGNUM *qi = NULL;
    if (rsa) {
        RSA_get0_key(rsa, &n, &e, &d);
        RSA_get0_factors(rsa, &p, &q);
        RSA_get0_crt_params(rsa, &dp, &dq, &qi);
    }
    if (!rsa || !d || !p || !q || !dp || !dq || !qi) {
        if (pkey) {
            EVP_PKEY_free(pkey);
        }
        zap_panic_typed(
            ZAP_EXC_VALUE_ERROR,
            zap_crypto_cstr("crypto.rsa_private_numbers: an RSA private key with "
                            "CRT parameters is required"));
    }
    void *out = zap_list_new();
    zap_list_push_ptr(out, zap_crypto_bn_to_bytes(n));
    zap_list_push_ptr(out, zap_crypto_bn_to_bytes(e));
    zap_list_push_ptr(out, zap_crypto_bn_to_bytes(d));
    zap_list_push_ptr(out, zap_crypto_bn_to_bytes(p));
    zap_list_push_ptr(out, zap_crypto_bn_to_bytes(q));
    zap_list_push_ptr(out, zap_crypto_bn_to_bytes(dp));
    zap_list_push_ptr(out, zap_crypto_bn_to_bytes(dq));
    zap_list_push_ptr(out, zap_crypto_bn_to_bytes(qi));
    EVP_PKEY_free(pkey);
    return out;
}

void *zap_crypto_ec_public_numbers(void *pem) {
    int is_priv = 0;
    EVP_PKEY *pkey = zap_crypto_pem_to_pkey((ZapStr *)pem, &is_priv);
    int nid = pkey ? zap_crypto_ec_curve_nid(pkey) : NID_undef;
    size_t coord = zap_crypto_ec_coord(nid);
    const EC_KEY *ec = (pkey && coord) ? EVP_PKEY_get0_EC_KEY(pkey) : NULL;
    const EC_POINT *point = ec ? EC_KEY_get0_public_key(ec) : NULL;
    const EC_GROUP *group = ec ? EC_KEY_get0_group(ec) : NULL;
    BIGNUM *x = BN_new();
    BIGNUM *y = BN_new();
    BN_CTX *bctx = BN_CTX_new();
    int ok = point && group && x && y && bctx &&
             EC_POINT_get_affine_coordinates(group, point, x, y, bctx) == 1;
    void *out = NULL;
    if (ok) {
        out = zap_list_new();
        zap_list_push_ptr(out, zap_crypto_bn_to_fixed(x, coord));
        zap_list_push_ptr(out, zap_crypto_bn_to_fixed(y, coord));
    }
    BN_free(x);
    BN_free(y);
    BN_CTX_free(bctx);
    if (pkey) {
        EVP_PKEY_free(pkey);
    }
    if (!ok) {
        zap_panic_typed(
            ZAP_EXC_VALUE_ERROR,
            zap_crypto_cstr("crypto.ec_public_numbers: a supported EC key is "
                            "required"));
    }
    return out;
}

void *zap_crypto_ec_private_value(void *pem) {
    int is_priv = 0;
    EVP_PKEY *pkey = zap_crypto_pem_to_pkey((ZapStr *)pem, &is_priv);
    int nid = pkey ? zap_crypto_ec_curve_nid(pkey) : NID_undef;
    size_t coord = zap_crypto_ec_coord(nid);
    const EC_KEY *ec = (pkey && coord) ? EVP_PKEY_get0_EC_KEY(pkey) : NULL;
    const BIGNUM *d = ec ? EC_KEY_get0_private_key(ec) : NULL;
    if (!d) {
        if (pkey) {
            EVP_PKEY_free(pkey);
        }
        zap_panic_typed(
            ZAP_EXC_VALUE_ERROR,
            zap_crypto_cstr("crypto.ec_private_value: a supported EC private key "
                            "is required"));
    }
    void *out = zap_crypto_bn_to_fixed(d, coord);
    EVP_PKEY_free(pkey);
    return out;
}

static void *zap_crypto_ed_raw(void *pem, int want_private, const char *fname) {
    int is_priv = 0;
    EVP_PKEY *pkey = zap_crypto_pem_to_pkey((ZapStr *)pem, &is_priv);
    int base = pkey ? EVP_PKEY_base_id(pkey) : 0;
    if (!pkey || (base != EVP_PKEY_ED25519 && base != EVP_PKEY_ED448) ||
        (want_private && !is_priv)) {
        if (pkey) {
            EVP_PKEY_free(pkey);
        }
        char msg[80];
        snprintf(msg, sizeof(msg), "%s: an EdDSA %s key is required", fname,
                 want_private ? "private" : "public or private");
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_crypto_cstr(msg));
    }
    unsigned char buf[ZAP_CRYPTO_ED448_KEY_LEN];
    size_t len = 0;
    int ok = (want_private
                  ? EVP_PKEY_get_raw_private_key(pkey, NULL, &len)
                  : EVP_PKEY_get_raw_public_key(pkey, NULL, &len)) == 1 &&
             len > 0 && len <= sizeof(buf) &&
             (want_private ? EVP_PKEY_get_raw_private_key(pkey, buf, &len)
                           : EVP_PKEY_get_raw_public_key(pkey, buf, &len)) == 1;
    EVP_PKEY_free(pkey);
    if (!ok) {
        char msg[64];
        snprintf(msg, sizeof(msg), "%s: could not read the raw key", fname);
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_crypto_cstr(msg));
    }
    return zap_str_new((const char *)buf, (int64_t)len);
}
void *zap_crypto_ed_public_bytes(void *pem) {
    return zap_crypto_ed_raw(pem, 0, "crypto.ed_public_bytes");
}
void *zap_crypto_ed_private_bytes(void *pem) {
    return zap_crypto_ed_raw(pem, 1, "crypto.ed_private_bytes");
}

/* ---- missing private-key builders (#1951) + new curves (#1952) ---- */

/* Generic EC private-key PEM builder from a raw scalar `d` (the parameterized
 * form of the existing zap_crypto_p256_private_key_pem), reused for P-384,
 * P-521 (#1951) and secp256k1 (#1952). `d` must lie in [1, n-1]; the public
 * point is derived and the pair validated. */
static void *zap_crypto_ec_private_key_pem(int nid, size_t coord, void *d_bytes,
                                           const char *fname) {
    ZapStr *d = (ZapStr *)d_bytes;
    if ((size_t)d->len != coord) {
        char msg[96];
        snprintf(msg, sizeof(msg), "%s: scalar d must be exactly %zu bytes", fname,
                 coord);
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_crypto_cstr(msg));
    }
    EC_KEY *ec = EC_KEY_new_by_curve_name(nid);
    BIGNUM *bd = BN_bin2bn((const unsigned char *)d->data, (int)d->len, NULL);
    const EC_GROUP *grp = ec ? EC_KEY_get0_group(ec) : NULL;
    BIGNUM *order = BN_new();
    BN_CTX *ctx = BN_CTX_new();
    EC_POINT *pub = grp ? EC_POINT_new(grp) : NULL;
    int ok = ec && bd && grp && order && ctx && pub &&
             EC_GROUP_get_order(grp, order, ctx) == 1 && !BN_is_zero(bd) &&
             BN_cmp(bd, order) < 0 && EC_KEY_set_private_key(ec, bd) == 1 &&
             EC_POINT_mul(grp, pub, bd, NULL, NULL, ctx) == 1 &&
             EC_KEY_set_public_key(ec, pub) == 1 && EC_KEY_check_key(ec) == 1;
    if (ok) {
        EC_KEY_set_asn1_flag(ec, OPENSSL_EC_NAMED_CURVE);
    }
    BN_free(bd);
    BN_free(order);
    BN_CTX_free(ctx);
    EC_POINT_free(pub);
    if (!ok) {
        EC_KEY_free(ec);
        char msg[80];
        snprintf(msg, sizeof(msg), "%s: invalid private scalar", fname);
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_crypto_cstr(msg));
    }
    EVP_PKEY *pkey = EVP_PKEY_new();
    if (!pkey || EVP_PKEY_assign_EC_KEY(pkey, ec) != 1) {
        EC_KEY_free(ec);
        EVP_PKEY_free(pkey);
        char msg[64];
        snprintf(msg, sizeof(msg), "%s: key assembly failed", fname);
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_crypto_cstr(msg));
    }
    return zap_crypto_pkey_to_priv_pem(pkey, fname);
}
void *zap_crypto_p384_private_key_pem(void *d_bytes) {
    return zap_crypto_ec_private_key_pem(NID_secp384r1, 48, d_bytes,
                                         "crypto.p384_private_key_pem");
}
void *zap_crypto_p521_private_key_pem(void *d_bytes) {
    return zap_crypto_ec_private_key_pem(NID_secp521r1, 66, d_bytes,
                                         "crypto.p521_private_key_pem");
}
void *zap_crypto_secp256k1_private_key_pem(void *d_bytes) {
    return zap_crypto_ec_private_key_pem(NID_secp256k1, 32, d_bytes,
                                         "crypto.secp256k1_private_key_pem");
}
void *zap_crypto_secp256k1_public_key_pem(void *x_bytes, void *y_bytes) {
    return zap_crypto_ec_public_key_pem(NID_secp256k1, 32, x_bytes, y_bytes,
                                        "crypto.secp256k1_public_key_pem");
}
/* secp256k1 ECDSA (ES256K): SHA-256, 64-byte JOSE r||s (#1952). */
void *zap_crypto_secp256k1_sha256_sign(void *pem, void *msg) {
    return zap_crypto_ecdsa_sign_jose(NID_secp256k1, 32, EVP_sha256(), pem, msg,
                                      "crypto.secp256k1_sha256_sign");
}
int64_t zap_crypto_secp256k1_sha256_verify(void *pem, void *msg, void *sig) {
    return zap_crypto_ecdsa_verify_jose(NID_secp256k1, 32, EVP_sha256(), pem, msg,
                                        sig,
                                        "crypto.secp256k1_sha256_verify failed");
}

/* ---- Ed448 (#1952), the generic EdDSA path (also backs Ed25519's twin) ---- */
static void *zap_crypto_ed_sign(int type, size_t siglen, void *pem, void *msg,
                                const char *fname) {
    ZapStr *k = (ZapStr *)pem;
    ZapStr *m = (ZapStr *)msg;
    BIO *bio = BIO_new_mem_buf(k->data, (int)k->len);
    EVP_PKEY *pkey =
        bio ? PEM_read_bio_PrivateKey(bio, NULL, zap_crypto_no_pw, NULL) : NULL;
    if (bio) {
        BIO_free(bio);
    }
    if (!pkey) {
        char e[80];
        snprintf(e, sizeof(e), "%s: could not parse the private key from PEM",
                 fname);
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_crypto_cstr(e));
    }
    if (EVP_PKEY_base_id(pkey) != type) {
        EVP_PKEY_free(pkey);
        char e[80];
        snprintf(e, sizeof(e), "%s: a matching private key is required", fname);
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_crypto_cstr(e));
    }
    EVP_MD_CTX *ctx = EVP_MD_CTX_new();
    unsigned char sig[ZAP_CRYPTO_ED448_SIG_LEN];
    size_t sl = sizeof(sig);
    int ok = ctx && EVP_DigestSignInit(ctx, NULL, NULL, NULL, pkey) == 1 &&
             EVP_DigestSign(ctx, sig, &sl, (const unsigned char *)m->data,
                            (size_t)m->len) == 1 &&
             sl == siglen;
    EVP_MD_CTX_free(ctx);
    EVP_PKEY_free(pkey);
    if (!ok) {
        char e[64];
        snprintf(e, sizeof(e), "%s: signing failed", fname);
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_crypto_cstr(e));
    }
    return zap_str_new((const char *)sig, (int64_t)siglen);
}
static int64_t zap_crypto_ed_verify(int type, size_t siglen, void *pem, void *msg,
                                    void *sig, const char *reason) {
    ZapStr *k = (ZapStr *)pem;
    ZapStr *m = (ZapStr *)msg;
    ZapStr *s = (ZapStr *)sig;
    BIO *bio = BIO_new_mem_buf(k->data, (int)k->len);
    EVP_PKEY *pkey =
        bio ? PEM_read_bio_PUBKEY(bio, NULL, zap_crypto_no_pw, NULL) : NULL;
    if (bio) {
        BIO_free(bio);
    }
    if (!pkey) {
        return zap_crypto_rsa_verify_reject(reason);
    }
    if (EVP_PKEY_base_id(pkey) != type || (size_t)s->len != siglen) {
        EVP_PKEY_free(pkey);
        return zap_crypto_rsa_verify_reject(reason);
    }
    EVP_MD_CTX *ctx = EVP_MD_CTX_new();
    int64_t ok = (ctx && EVP_DigestVerifyInit(ctx, NULL, NULL, NULL, pkey) == 1 &&
                  EVP_DigestVerify(ctx, (const unsigned char *)s->data,
                                   (size_t)s->len, (const unsigned char *)m->data,
                                   (size_t)m->len) == 1)
                     ? 1
                     : 0;
    EVP_MD_CTX_free(ctx);
    EVP_PKEY_free(pkey);
    return ok ? 1 : zap_crypto_rsa_verify_reject(reason);
}
void *zap_crypto_ed448_sign(void *pem, void *msg) {
    return zap_crypto_ed_sign(EVP_PKEY_ED448, ZAP_CRYPTO_ED448_SIG_LEN, pem, msg,
                              "crypto.ed448_sign");
}
int64_t zap_crypto_ed448_verify(void *pem, void *msg, void *sig) {
    return zap_crypto_ed_verify(EVP_PKEY_ED448, ZAP_CRYPTO_ED448_SIG_LEN, pem, msg,
                                sig, "crypto.ed448_verify failed");
}
void *zap_crypto_ed448_public_key_pem(void *x_bytes) {
    ZapStr *x = (ZapStr *)x_bytes;
    if (x->len != ZAP_CRYPTO_ED448_KEY_LEN) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_crypto_cstr("crypto.ed448_public_key_pem: public key "
                                        "must be exactly 57 bytes"));
    }
    EVP_PKEY *pkey = EVP_PKEY_new_raw_public_key(
        EVP_PKEY_ED448, NULL, (const unsigned char *)x->data, (size_t)x->len);
    if (!pkey) {
        zap_panic_typed(
            ZAP_EXC_VALUE_ERROR,
            zap_crypto_cstr("crypto.ed448_public_key_pem: invalid Ed448 public "
                            "key"));
    }
    return zap_crypto_pkey_to_pub_pem(
        pkey, "crypto.ed448_public_key_pem: PEM serialization failed");
}
void *zap_crypto_ed448_private_key_pem(void *d_bytes) {
    ZapStr *d = (ZapStr *)d_bytes;
    if (d->len != ZAP_CRYPTO_ED448_KEY_LEN) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_crypto_cstr("crypto.ed448_private_key_pem: seed must "
                                        "be exactly 57 bytes"));
    }
    EVP_PKEY *pkey = EVP_PKEY_new_raw_private_key(
        EVP_PKEY_ED448, NULL, (const unsigned char *)d->data, (size_t)d->len);
    if (!pkey) {
        zap_panic_typed(
            ZAP_EXC_VALUE_ERROR,
            zap_crypto_cstr("crypto.ed448_private_key_pem: invalid Ed448 seed"));
    }
    return zap_crypto_pkey_to_priv_pem(
        pkey, "crypto.ed448_private_key_pem: PEM serialization failed");
}

/* ---- ECDSA r||s <-> DER conversion helpers (#1952, D-0126 amended) ---- */

/* JOSE fixed-width r||s -> DER-encoded ECDSA-Sig-Value. `curve` names the curve
 * (for the coordinate width). Raises ValueError on a wrong length. */
void *zap_crypto_ecdsa_rs_to_der(void *rs_bytes, void *curve) {
    ZapStr *rs = (ZapStr *)rs_bytes;
    int nid = NID_undef;
    size_t coord = 0;
    if (!zap_crypto_curve_from_name((ZapStr *)curve, &nid, &coord)) {
        zap_panic_typed(
            ZAP_EXC_VALUE_ERROR,
            zap_crypto_cstr("crypto.ecdsa_rs_to_der: unsupported curve"));
    }
    if ((size_t)rs->len != 2 * coord) {
        zap_panic_typed(
            ZAP_EXC_VALUE_ERROR,
            zap_crypto_cstr("crypto.ecdsa_rs_to_der: r||s length does not match "
                            "the curve"));
    }
    ECDSA_SIG *es = ECDSA_SIG_new();
    BIGNUM *r = BN_bin2bn((const unsigned char *)rs->data, (int)coord, NULL);
    BIGNUM *s = BN_bin2bn((const unsigned char *)rs->data + coord, (int)coord, NULL);
    unsigned char *der = NULL;
    int derlen = 0;
    int built = es && r && s && ECDSA_SIG_set0(es, r, s) == 1;
    if (built) {
        derlen = i2d_ECDSA_SIG(es, &der);
    } else {
        BN_free(r);
        BN_free(s);
    }
    void *out =
        (built && derlen > 0) ? zap_str_new((const char *)der, (int64_t)derlen)
                              : NULL;
    OPENSSL_free(der);
    ECDSA_SIG_free(es);
    if (!out) {
        zap_panic_typed(
            ZAP_EXC_VALUE_ERROR,
            zap_crypto_cstr("crypto.ecdsa_rs_to_der: conversion failed"));
    }
    return out;
}

/* DER-encoded ECDSA-Sig-Value -> JOSE fixed-width r||s. The DER must be fully
 * consumed (no trailing bytes) and r/s must fit the curve width. */
void *zap_crypto_ecdsa_der_to_rs(void *der_bytes, void *curve) {
    ZapStr *d = (ZapStr *)der_bytes;
    int nid = NID_undef;
    size_t coord = 0;
    if (!zap_crypto_curve_from_name((ZapStr *)curve, &nid, &coord)) {
        zap_panic_typed(
            ZAP_EXC_VALUE_ERROR,
            zap_crypto_cstr("crypto.ecdsa_der_to_rs: unsupported curve"));
    }
    const unsigned char *pp = (const unsigned char *)d->data;
    ECDSA_SIG *es = d2i_ECDSA_SIG(NULL, &pp, (long)d->len);
    unsigned char jose[132]; /* 2 * 66 (P-521) upper bound */
    int ok = 0;
    if (es) {
        if (pp == (const unsigned char *)d->data + d->len) {
            const BIGNUM *r = NULL;
            const BIGNUM *s = NULL;
            ECDSA_SIG_get0(es, &r, &s);
            if (BN_bn2binpad(r, jose, (int)coord) == (int)coord &&
                BN_bn2binpad(s, jose + coord, (int)coord) == (int)coord) {
                ok = 1;
            }
        }
        ECDSA_SIG_free(es);
    }
    if (!ok) {
        zap_panic_typed(
            ZAP_EXC_VALUE_ERROR,
            zap_crypto_cstr("crypto.ecdsa_der_to_rs: malformed DER signature, or a "
                            "value too large for the curve"));
    }
    return zap_str_new((const char *)jose, (int64_t)(2 * coord));
}

/* OpenSSL's stock socket BIO calls write/send without MSG_NOSIGNAL. A peer
 * reset can therefore terminate the process during SSL_read's alert write or
 * best-effort SSL_shutdown, bypassing Zap's exception/resource cleanup. Keep
 * suppression socket-local: Linux uses MSG_NOSIGNAL, Darwin SO_NOSIGPIPE, and
 * Winsock has no SIGPIPE. Do not alter the application's signal disposition.
 * This BIO never owns the fd; the runtime closes it after SSL_free. */
static pthread_once_t g_tls_bio_once = PTHREAD_ONCE_INIT;
static BIO_METHOD *g_tls_bio_method;

static int zap_tls_bio_create(BIO *bio) {
    BIO_set_init(bio, 0);
    BIO_set_shutdown(bio, BIO_NOCLOSE);
    BIO_set_data(bio, NULL);
    return 1;
}

static int zap_tls_bio_destroy(BIO *bio) {
    if (!bio) {
        return 0;
    }
    BIO_set_init(bio, 0);
    BIO_set_data(bio, NULL);
    return 1;
}

static int zap_tls_bio_read(BIO *bio, char *data, int count) {
    BIO_clear_retry_flags(bio);
    if (!data || count <= 0 || !BIO_get_init(bio)) {
        return 0;
    }
    zap_fd_t fd = (zap_fd_t)(intptr_t)BIO_get_data(bio);
    for (;;) {
        int n = (int)recv(fd, data, count, 0);
        if (n >= 0) {
            return n;
        }
        int e = ZAP_SOCK_ERR();
        if (ZAP_SOCK_EINTR(e)) {
            continue;
        }
        if (ZAP_SOCK_WOULDBLOCK(e)) {
            BIO_set_retry_read(bio);
        }
        return -1;
    }
}

static int zap_tls_bio_write(BIO *bio, const char *data, int count) {
    BIO_clear_retry_flags(bio);
    if (!data || count <= 0 || !BIO_get_init(bio)) {
        return 0;
    }
    zap_fd_t fd = (zap_fd_t)(intptr_t)BIO_get_data(bio);
    for (;;) {
        int n = (int)send(fd, data, count, MSG_NOSIGNAL);
        if (n >= 0) {
            return n;
        }
        int e = ZAP_SOCK_ERR();
        if (ZAP_SOCK_EINTR(e)) {
            continue;
        }
        if (ZAP_SOCK_WOULDBLOCK(e)) {
            BIO_set_retry_write(bio);
        }
        return -1;
    }
}

static long zap_tls_bio_ctrl(BIO *bio, int command, long value, void *out) {
    (void)value;
    switch (command) {
    case BIO_CTRL_FLUSH:
    case BIO_CTRL_SET_CLOSE:
        return 1;
    case BIO_CTRL_GET_CLOSE:
        return BIO_NOCLOSE;
    case BIO_C_GET_FD: {
        int fd = BIO_get_init(bio) ? (int)(intptr_t)BIO_get_data(bio) : -1;
        if (out) {
            *(int *)out = fd;
        }
        return fd;
    }
    default:
        return 0;
    }
}

static void zap_tls_bio_init_once(void) {
    BIO_METHOD *method = BIO_meth_new(BIO_get_new_index() | BIO_TYPE_SOURCE_SINK, "Zap nonblocking socket");
    if (!method) {
        return;
    }
    if (!BIO_meth_set_create(method, zap_tls_bio_create) ||
        !BIO_meth_set_destroy(method, zap_tls_bio_destroy) ||
        !BIO_meth_set_read(method, zap_tls_bio_read) ||
        !BIO_meth_set_write(method, zap_tls_bio_write) ||
        !BIO_meth_set_ctrl(method, zap_tls_bio_ctrl)) {
        BIO_meth_free(method);
        return;
    }
    g_tls_bio_method = method; /* immutable for process lifetime */
}

static int zap_tls_set_fd(SSL *ssl, int fd) {
#if defined(ZAP_PLATFORM_POSIX) && defined(SO_NOSIGPIPE)
    int enabled = 1;
    if (setsockopt(fd, SOL_SOCKET, SO_NOSIGPIPE, &enabled, sizeof(enabled)) != 0) {
        return 0;
    }
#endif
    pthread_once(&g_tls_bio_once, zap_tls_bio_init_once);
    if (!g_tls_bio_method) {
        return 0;
    }
    BIO *bio = BIO_new(g_tls_bio_method);
    if (!bio) {
        return 0;
    }
    BIO_set_data(bio, (void *)(intptr_t)fd);
    BIO_set_init(bio, 1);
    SSL_set_bio(ssl, bio, bio); /* SSL owns the BIO, never the socket */
    return 1;
}

/* A TLS connection: an owned fd (+ netpoller desc) and its OpenSSL session. The
 * leading `kind` tag (ZAP_CONN_TLS) lets the HTTP server transport seam tell it
 * apart from a plaintext `ZapSock` (I#556); `read_timeout_ms` mirrors `ZapSock`
 * so `net.set_read_timeout` + `http.read_request`'s deadline apply over TLS. */
typedef struct {
    int kind; /* ZAP_CONN_TLS; shared leading tag with ZapSock (I#556). */
    int fd;
    void *pd;
    int64_t read_timeout_ms;  /* I#556: per-park TLS read deadline (0 = none). */
    int64_t read_deadline_ms; /* I#567: whole-op TLS read budget (0 = none). */
    int64_t timeout_ms;       /* #1984: unified net.set_timeout budget (0 = none). */
    SSL *ssl;
    SSL_CTX *ctx;
    /* #2010: a server conn from tls.accept is returned BEFORE its handshake runs
     * (lazy handshake) so one stalled peer never blocks accept. `pending_accept`
     * is 1 until the first send/recv/reader drives SSL_do_handshake (in
     * accept-state); `handshake_timeout_ms` bounds that deferred handshake
     * (0 = the safe default). A client conn is fully handshaked by the dial, so
     * `pending_accept` is 0. */
    int pending_accept;
    int64_t handshake_timeout_ms;
} ZapTls;

/* ATOMIC: fd is a scalar; pd/ssl/ctx are non-GC heap (netpoller + OpenSSL), so
 * nothing is traced. Freed explicitly by `tls.close_conn` (the net contract). */
static const ZapTypeDesc zap_desc_tls = {(int64_t)sizeof(ZapTls), ZAP_TD_ATOMIC, 0, NULL};
#endif /* !ZAP_NO_OPENSSL — end crypto + TLS-setup region (#853); the shared
        * connection helpers below serve BOTH transports and so stay compiled,
        * with only their TLS branches guarded. */

/* Store a read deadline on either flavor of connection handle, dispatching on the
 * transport tag (I#556). Backs `net.set_read_timeout`, which is declared above
 * the TLS section but must reach `ZapTls.read_timeout_ms` for a TLS conn. */
static void zap_conn_set_read_timeout(void *c_, int64_t ms) {
#if !defined(ZAP_NO_OPENSSL)
    if (((ZapConnHdr *)c_)->kind == ZAP_CONN_TLS) {
        ((ZapTls *)c_)->read_timeout_ms = ms;
        return;
    }
#endif
    ((ZapSock *)c_)->read_timeout_ms = ms;
}

/* Store / read the whole-operation read budget on either connection flavor
 * (I#567), dispatching on the same transport tag. Backs `net.set_read_deadline`
 * and lets `http.read_request` pull the budget for whichever transport it is. */
static void zap_conn_set_read_deadline(void *c_, int64_t ms) {
#if !defined(ZAP_NO_OPENSSL)
    if (((ZapConnHdr *)c_)->kind == ZAP_CONN_TLS) {
        ((ZapTls *)c_)->read_deadline_ms = ms;
        return;
    }
#endif
    ((ZapSock *)c_)->read_deadline_ms = ms;
}

static int64_t zap_conn_read_deadline_ms(void *c_) {
#if !defined(ZAP_NO_OPENSSL)
    if (((ZapConnHdr *)c_)->kind == ZAP_CONN_TLS) {
        return ((ZapTls *)c_)->read_deadline_ms;
    }
#endif
    return ((ZapSock *)c_)->read_deadline_ms;
}

/* #1986: the OS descriptor of either connection flavor. Defined here, where
 * `ZapTls` is in scope, because `ZapSock.fd` (zap_fd_t) and `ZapTls.fd` (int)
 * differ in width on Windows and cannot share a struct-header read. */
static zap_fd_t zap_conn_fd(void *c_) {
#if !defined(ZAP_NO_OPENSSL)
    if (((ZapConnHdr *)c_)->kind == ZAP_CONN_TLS) {
        return (zap_fd_t)((ZapTls *)c_)->fd;
    }
#endif
    return ((ZapSock *)c_)->fd;
}

/* #1984: store / read the unified operation timeout on either transport. */
static void zap_conn_set_timeout(void *c_, int64_t ms) {
#if !defined(ZAP_NO_OPENSSL)
    if (((ZapConnHdr *)c_)->kind == ZAP_CONN_TLS) {
        ((ZapTls *)c_)->timeout_ms = ms;
        return;
    }
#endif
    ((ZapSock *)c_)->timeout_ms = ms;
}

static int64_t zap_conn_timeout(void *c_) {
#if !defined(ZAP_NO_OPENSSL)
    if (((ZapConnHdr *)c_)->kind == ZAP_CONN_TLS) {
        return ((ZapTls *)c_)->timeout_ms;
    }
#endif
    return ((ZapSock *)c_)->timeout_ms;
}

/* Persistent absolute monotonic deadline shared by reads and writes. A zero
 * value clears it. It does not start a new budget for each chunk or operation. */
void zap_net_set_deadline_ns(void *c_, int64_t deadline_ns) {
    if (deadline_ns < 0) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new("net: deadline must be non-negative", sizeof("net: deadline must be non-negative") - 1));
        return;
    }
#if !defined(ZAP_NO_OPENSSL)
    void *pd_ = ((ZapConnHdr *)c_)->kind == ZAP_CONN_TLS ? ((ZapTls *)c_)->pd : ((ZapSock *)c_)->pd;
#else
    void *pd_ = ((ZapSock *)c_)->pd;
#endif
    if (!pd_) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new("net: deadline requires an open netpoller socket", sizeof("net: deadline requires an open netpoller socket") - 1));
        return;
    }
    PollDesc *pd = pd_;
    zap_np_lock(&pd->mu);
    pd->io_deadline_ns = deadline_ns;
    if (deadline_ns) {
        if (pd->rg && (!pd->r_deadline || deadline_ns < pd->r_deadline)) pd->r_deadline = deadline_ns;
        if (pd->wg && (!pd->w_deadline || deadline_ns < pd->w_deadline)) pd->w_deadline = deadline_ns;
    }
    zap_np_unlock(&pd->mu);
    np_backend_kick();
}

/* OpenSSL TLS transport + the http client/server (#853): compiled only when the
 * program reaches a TLS/crypto/http seam (the shared connection helpers above
 * stay compiled for the plaintext path; everything from here is OpenSSL-only or
 * http, and http embeds the inline `https://` path — see `program_backend_use`).
 * When `-DZAP_NO_OPENSSL`, all of this is absent and no OpenSSL symbol is left. */
#if !defined(ZAP_NO_OPENSSL)
/* Classify a non-positive SSL_* return into an action:
 *    0 -> parked and now ready; retry the SSL_* call
 *   -1 -> the descriptor was closed under us (treat as EOF)
 *   -2 -> a real protocol / certificate-verification error (caller raises)
 *   -3 -> clean peer shutdown via close_notify (treat as EOF). */
static int zap_tls_want2(SSL *ssl, int ret, int fd, void *pd, int64_t deadline_ns) {
    int e = SSL_get_error(ssl, ret);
    if (e == SSL_ERROR_ZERO_RETURN) return -3;
    if (e != SSL_ERROR_WANT_READ && e != SSL_ERROR_WANT_WRITE) return -2;
    int p = zap_sock_park2(fd, pd, e == SSL_ERROR_WANT_READ ? ZAP_POLL_READ : ZAP_POLL_WRITE, 0, deadline_ns);
    if (p == -3) return -4; /* cancellation */
    if (p == -2) return -5; /* deadline */
    return p;
}
static int zap_tls_want(SSL *ssl, int ret, int fd, void *pd) {
    return zap_tls_want2(ssl, ret, fd, pd, 0);
}

/* #2014 (epic #2031): raise a handshake / protocol failure as the right typed
 * `tls` exception, CPython's ssl model. `verify_result` is the caller-captured
 * `SSL_get_verify_result(ssl)` read BEFORE the `SSL *` was freed (it needs the
 * live handle); a value other than `X509_V_OK` means a certificate chain or
 * hostname/IP verification failure and raises `tls.SSLCertVerificationError`
 * (⊂ SSLError ⊂ OSError), carrying the verify code in the `os_errno` slot
 * (`e.verify_code`) and `X509_verify_cert_error_string` in the `os_strerror`
 * slot (`e.verify_message` / `e.reason`). Otherwise it raises a generic
 * `tls.SSLError` carrying the top OpenSSL error-queue string as the reason.
 * `host` (may be NULL — e.g. a server-side client-cert rejection) is woven into
 * a verification message so a hostname/IP mismatch names the peer. The ERR queue
 * is thread-local, so `ERR_get_error` here is still valid after `SSL_free`. */
__attribute__((noreturn)) static void zap_tls_handshake_fail(long verify_result,
                                                             const char *host) {
    unsigned long e = ERR_get_error();
    char b[256];
    b[0] = 0;
    if (e) {
        ERR_error_string_n(e, b, sizeof b);
    }
    if (verify_result != X509_V_OK) {
        const char *vs = X509_verify_cert_error_string(verify_result);
        if (!vs) {
            vs = "certificate verify failed";
        }
        char msg[512];
        if (host && host[0]) {
            snprintf(msg, sizeof msg,
                     "tls: certificate verify failed for '%s': %s", host, vs);
        } else {
            snprintf(msg, sizeof msg, "tls: certificate verify failed: %s", vs);
        }
        void *description = zap_str_new(vs, (int64_t)strlen(vs));
        ZapException *exc = (ZapException *)zap_exception_new(
            ZAP_EXC_SSL_CERT_VERIFICATION_ERROR,
            zap_str_new(msg, (int64_t)strlen(msg)));
        exc->os_errno = (int64_t)verify_result;
        exc->os_strerror = description;
        zap_raise(exc);
    }
    char msg[384];
    void *description = NULL;
    if (e) {
        snprintf(msg, sizeof msg, "tls: handshake failed: %s", b);
        description = zap_str_new(b, (int64_t)strlen(b));
    } else {
        snprintf(msg, sizeof msg, "tls: handshake failed");
    }
    ZapException *exc = (ZapException *)zap_exception_new(
        ZAP_EXC_SSL_ERROR, zap_str_new(msg, (int64_t)strlen(msg)));
    exc->os_strerror = description;
    zap_raise(exc);
    abort(); /* unreachable: zap_raise unwinds */
}

/* #2012: GC finalizer for a ZapTls that was never closed (an exception path, a
 * handle dropped without tls.close_conn). Mirrors net's zap_net_sock_finalize
 * (#2397): idempotent with the explicit close via the fd/ssl guards, so a
 * handle closed by hand is a no-op here while a leaked one still releases its
 * descriptor and OpenSSL state instead of pinning them for the life of the
 * process. Runs on the collector post-mark, so it does NOT SSL_shutdown (no
 * close_notify round trip — a finalizer must never park / do blocking I/O);
 * SSL_free over the BIO_NOCLOSE BIO leaves the fd for zap_sock_shutdown. */
static void zap_tls_conn_finalize(void *obj, void *cd) {
    (void)cd;
    ZapTls *t = (ZapTls *)obj;
    if (t->ssl) {
        SSL_free(t->ssl);
        t->ssl = NULL;
    }
    if (t->ctx) {
        SSL_CTX_free(t->ctx);
        t->ctx = NULL;
    }
    if (t->fd >= 0) {
        zap_sock_shutdown(t->fd, t->pd);
        t->pd = NULL;
        t->fd = -1;
    }
}

/* #2012: a closed TLS connection (its fd was shut and the SSL* freed by
 * tls.close_conn) must raise on any further send / recv / etc. rather than hand
 * SSL_read / SSL_write a NULL SSL* (a segfault on OpenSSL 1.1.1 / 3.0.x). CPython
 * raises OSError(EBADF) on a closed socket; mirror that, carrying errno=EBADF so
 * `except OSError as e: e.errno` sees it. */
static void zap_tls_require_open(const ZapTls *t, const char *op) {
    if (!t->ssl || t->fd < 0) {
        char msg[128];
        snprintf(msg, sizeof msg, "tls: %s on a closed connection", op);
        ZapException *exc = (ZapException *)zap_exception_new(
            ZAP_EXC_OS_ERROR, zap_str_new(msg, (int64_t)strlen(msg)));
        exc->os_errno = EBADF;
        zap_raise(exc);
    }
}

/* #2010: a safe default bound for a deferred server handshake when the caller
 * passes no tls.accept(handshake_timeout=) (ms). */
#define ZAP_TLS_DEFAULT_HANDSHAKE_TIMEOUT_MS 30000

/* #2010: drive a server connection's DEFERRED handshake before its first I/O.
 * tls.accept returns the conn immediately with its SSL in accept-state
 * (pending_accept == 1); the first send / recv / reader runs SSL_do_handshake
 * here, parking on WANT_* (so a slow peer frees the worker) and bounded by
 * `handshake_timeout_ms` (0 => the safe default). A client connection
 * (pending_accept == 0) is a no-op — its handshake already ran in the dial.
 * Raises tls.SSLCertVerificationError / tls.SSLError on a failed or rejected
 * handshake and TimeoutError when the budget elapses, so the handler coroutine
 * observes the handshake result (unlike the old inline accept loop, which
 * silently skipped a bad peer). */
static void zap_tls_require_handshake(ZapTls *t) {
    if (!t->pending_accept) {
        return;
    }
    int fd = t->fd;
    void *pd = t->pd;
    SSL *ssl = t->ssl;
    int64_t budget = t->handshake_timeout_ms > 0 ? t->handshake_timeout_ms
                                                 : ZAP_TLS_DEFAULT_HANDSHAKE_TIMEOUT_MS;
    int64_t deadline_ns = zap_deadline_after_ms(budget);
    for (;;) {
        int status = zap_io_status(pd, deadline_ns);
        if (status) {
            zap_io_panic(status, "tls: handshake failed");
            return;
        }
        ERR_clear_error(); /* #2009: empty the error queue before the op */
        int r = SSL_do_handshake(ssl);
        if (r == 1) {
            t->pending_accept = 0;
            return;
        }
        int w = zap_tls_want2(ssl, r, fd, pd, deadline_ns);
        if (w == 0) {
            continue; /* parked -> ready, retry */
        }
        if (w == -4 || w == -5) {
            /* cancellation (-4) or the handshake deadline elapsed (-5). */
            zap_io_panic(w == -4 ? -3 : -2, "tls: handshake failed");
            return;
        }
        /* -1 closed, -2 protocol / client-cert verification error, -3 shutdown:
         * raise the typed ssl exception (server side has no SNI host). */
        long vr = SSL_get_verify_result(ssl);
        zap_tls_handshake_fail(vr, NULL); /* noreturn */
    }
}

/* #2015: adopt CPython 3.13's stricter default verification flags on a client
 * context — X509_STRICT (reject a leaf without an Authority Key Identifier) and
 * PARTIAL_CHAIN (accept an intermediate loaded as a trust anchor). Applied to
 * tls.create_default_context and the 2-argument verified connect; a bare
 * tls.SSLContext() deliberately keeps OpenSSL's defaults. */
static void zap_tls_ctx_strict_verify(SSL_CTX *ctx) {
    X509_VERIFY_PARAM *p = SSL_CTX_get0_param(ctx);
    if (p) {
        X509_VERIFY_PARAM_set_flags(p,
                                    X509_V_FLAG_X509_STRICT | X509_V_FLAG_PARTIAL_CHAIN);
    }
}

/* #2015: configure SNI + peer-identity verification for a client dial to `hz`.
 * RFC 6066 forbids an IP literal in SNI, so SNI (SSL_set_tlsext_host_name) is
 * sent ONLY for a DNS name; an IPv4 / IPv6 literal is verified against the
 * certificate's IP SANs with X509_VERIFY_PARAM_set1_ip_asc instead of
 * SSL_set1_host (which matches DNS names, not IPs, on OpenSSL 1.1.1). The
 * set1_host / set1_ip return values are CHECKED — a discarded failure would
 * silently leave identity checking OFF — and a failure returns 0 so the caller
 * aborts the handshake rather than proceeding unverified. */
static int zap_tls_set_identity(SSL *ssl, const char *hz, int verify) {
    unsigned char ipbuf[16];
    int is_ip = (inet_pton(AF_INET, hz, ipbuf) == 1) ||
                (inet_pton(AF_INET6, hz, ipbuf) == 1);
    if (!is_ip) {
        (void)SSL_set_tlsext_host_name(ssl, hz); /* SNI: DNS names only */
    }
    if (verify) {
        if (is_ip) {
            if (X509_VERIFY_PARAM_set1_ip_asc(SSL_get0_param(ssl), hz) != 1) {
                return 0;
            }
        } else {
            SSL_set_hostflags(ssl, X509_CHECK_FLAG_NO_PARTIAL_WILDCARDS);
            if (SSL_set1_host(ssl, hz) != 1) {
                return 0;
            }
        }
    }
    return 1;
}

/* Internal client dial WITHOUT a GC handle: TCP-connect to host:port (raises on
 * failure via zap_net_connect), then run the TLS handshake with SNI = host. When
 * `verify`, the chain is checked against the system trust store and the hostname
 * against `host`; an invalid/expired/mismatched/self-signed cert raises. On
 * success returns the SSL session and writes the owning SSL_CTX, fd and poller
 * desc through the out-params. The caller owns the lifetime (the http transport
 * holds the raw session like the plaintext path holds fd/pd; the module wraps it
 * in a `ZapTls`).
 *
 * When `ext_ctx` is non-NULL the caller supplies an already-configured client
 * `SSL_CTX` (a `tls` client context, #560) that it merely borrows (it is one of
 * the context handle's references, NOT pre-up-ref'd). This function does NOT
 * create or mutate that context: once the TCP socket is up it takes exactly one
 * SSL_CTX_up_ref for the connection, `SSL_new`s from it, and on EVERY failure
 * path from that point frees that one ref via the same SSL_CTX_free the
 * own-context path uses — so the caller's context survives for reuse with no
 * leak, and a raise from the TCP connect (before the up-ref) touches no ref at
 * all. The hostname identity check still applies at the SSL level (`verify`
 * controls `SSL_set1_host`), never mutating the shared context. When `ext_ctx`
 * is NULL the legacy behavior holds: a fresh per-dial SSL_CTX is created and
 * configured for system-root (or no) verify. */
/* `bind_host`/`bind_port` (zaplang-io/zap#2378): an optional numeric local
 * address bound before the TCP connect (the https `source_address` path);
 * `bind_host == NULL` is the pre-#2378 dial, byte-for-byte unchanged. */
/* #2406: offer this context's cached client session (if resumption is on) on a
 * dial for an abbreviated handshake. Defined with the config state further down
 * (it needs the complete ZapTlsCfg), forward-declared here. No-op when `ext_ctx`
 * is NULL or carries no resumption config. */
static void zap_tls_maybe_reuse_session(SSL *ssl, SSL_CTX *ext_ctx);
static SSL *zap_tls_dial_raw_impl(void *host_, void *ip_, int64_t port, int verify, int64_t deadline_ns, SSL_CTX *ext_ctx, SSL_CTX **out_ctx, int *out_fd, void **out_pd, const char *bind_host, long bind_port) {
    const ZapStr *hostname = host_;
    char hz[256];
    if (hostname->len <= 0 || hostname->len >= (int64_t)sizeof(hz) ||
        memchr(hostname->data, '\0', (size_t)hostname->len)) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new("tls: invalid hostname", sizeof("tls: invalid hostname") - 1));
        return NULL;
    }
    memcpy(hz, hostname->data, (size_t)hostname->len); hz[hostname->len] = '\0';
    /* The TCP connect can raise; do it BEFORE taking any ctx ref so an ext_ctx
     * ref is never leaked by an unwinding connect failure. A `bind_host` routes
     * through the bind-capable connect for both the numeric-IP and hostname forms
     * (#2378); with none set the exact pre-#2378 calls are preserved. */
    ZapSock *sock;
    if (bind_host) {
        sock = (ZapSock *)zap_net_connect_bind_impl(ip_ ? ip_ : host_, port, deadline_ns,
                                                    ip_ ? 1 : 0, bind_host, bind_port);
    } else {
        sock = ip_ ? zap_net_connect_impl(ip_, port, deadline_ns, 1) : zap_net_connect(host_, port);
    }
    int fd = sock->fd;
    void *pd = sock->pd;
    /* #2397: the ZapTls built below owns fd+pd now; drop the GC ZapSock's claim so
     * its finalizer never closes this live fd once `sock` goes unrooted. */
    zap_sock_detach(sock);

    SSL_CTX *ctx;
    if (ext_ctx) {
        SSL_CTX_up_ref(ext_ctx); /* the connection's own ref; freed on failure below
                                    or handed to the ZapTls on success. */
        ctx = ext_ctx;           /* already configured (verify mode + trust roots). */
    } else {
        ctx = SSL_CTX_new(TLS_client_method());
        if (!ctx) {
            zap_sock_shutdown(fd, pd);
            zap_net_panic("tls: SSL_CTX_new failed");
            return NULL;
        }
        (void)SSL_CTX_set_min_proto_version(ctx, TLS1_2_VERSION);
        if (verify) {
            SSL_CTX_set_default_verify_paths(ctx); /* system trust store */
            SSL_CTX_set_verify(ctx, SSL_VERIFY_PEER, NULL);
            zap_tls_ctx_strict_verify(ctx); /* #2015: 2-arg connect = strict defaults */
        } else {
            SSL_CTX_set_verify(ctx, SSL_VERIFY_NONE, NULL);
        }
    }
    SSL *ssl = SSL_new(ctx);
    if (!ssl) {
        SSL_CTX_free(ctx);
        zap_sock_shutdown(fd, pd);
        zap_net_panic("tls: SSL_new failed");
        return NULL;
    }
    if (!zap_tls_set_fd(ssl, fd)) {
        SSL_free(ssl);
        SSL_CTX_free(ctx);
        zap_sock_shutdown(fd, pd);
        zap_net_panic("tls: socket BIO initialization failed");
        return NULL;
    }
    /* #2015: SNI (DNS only) + checked hostname/IP verification; a failed
     * set1_host/set1_ip aborts rather than dialing with identity checking off. */
    if (!zap_tls_set_identity(ssl, hz, verify)) {
        SSL_free(ssl);
        SSL_CTX_free(ctx);
        zap_sock_shutdown(fd, pd);
        zap_net_panic("tls: failed to set certificate identity check");
        return NULL;
    }
    SSL_set_connect_state(ssl);
    zap_tls_maybe_reuse_session(ssl, ext_ctx); /* #2406 */
    for (;;) {
        int status = zap_io_status(pd, deadline_ns);
        if (status) {
            SSL_free(ssl); SSL_CTX_free(ctx); zap_sock_shutdown(fd, pd);
            zap_io_panic(status, "tls: handshake failed"); return NULL;
        }
        ERR_clear_error(); /* #2009: empty the error queue before the op */
        int r = SSL_connect(ssl);
        if (r == 1) {
            break;
        }
        int w = zap_tls_want2(ssl, r, fd, pd, deadline_ns);
        if (w == 0) {
            continue; /* parked -> ready, retry */
        }
        if (w == -4 || w == -5) {
            SSL_free(ssl); SSL_CTX_free(ctx); zap_sock_shutdown(fd, pd);
            zap_io_panic(w == -4 ? -3 : -2, "tls: handshake failed"); return NULL;
        }
        /* -1 closed, -2 protocol/verification error, -3 early shutdown */
        if (w == -2) {
            /* #2014: capture the verify result while the SSL* is still live, then
             * free and raise the typed ssl exception (SSLCertVerificationError on
             * a verify failure, else SSLError). `hz` is the SNI/verify hostname. */
            long vr = SSL_get_verify_result(ssl);
            SSL_free(ssl);
            SSL_CTX_free(ctx);
            zap_sock_shutdown(fd, pd);
            zap_tls_handshake_fail(vr, hz);
        }
        SSL_free(ssl);
        SSL_CTX_free(ctx);
        zap_sock_shutdown(fd, pd);
        zap_net_panic("tls: connection closed during handshake");
        return NULL;
    }
    *out_ctx = ctx;
    *out_fd = fd;
    *out_pd = pd;
    return ssl;
}

static SSL *zap_tls_dial_raw(void *host_, int64_t port, int verify, int64_t deadline_ns,
                             SSL_CTX **out_ctx, int *out_fd, void **out_pd) {
    return zap_tls_dial_raw_impl(host_, NULL, port, verify, deadline_ns, NULL, out_ctx, out_fd,
                                 out_pd, NULL, 0);
}

/* Run a client TLS handshake over an ALREADY-CONNECTED fd/pd (#2367): the second
 * half of zap_tls_dial_raw_impl, used after an HTTP proxy CONNECT tunnel is open
 * to the target. `hz` is the target hostname (SNI + verification). On success
 * returns the SSL* and sets *out_ctx; on failure it closes fd/pd and raises. */
static SSL *zap_tls_handshake_over_fd(const char *hz, int fd, void *pd, int verify,
                                      int64_t deadline_ns, SSL_CTX *ext_ctx, SSL_CTX **out_ctx) {
    SSL_CTX *ctx;
    if (ext_ctx) {
        SSL_CTX_up_ref(ext_ctx); /* own ref; freed on failure or at conn close */
        ctx = ext_ctx;
    } else {
        ctx = SSL_CTX_new(TLS_client_method());
        if (!ctx) {
            zap_sock_shutdown(fd, pd);
            zap_net_panic("tls: SSL_CTX_new failed");
            return NULL;
        }
        (void)SSL_CTX_set_min_proto_version(ctx, TLS1_2_VERSION);
        if (verify) {
            SSL_CTX_set_default_verify_paths(ctx);
            SSL_CTX_set_verify(ctx, SSL_VERIFY_PEER, NULL);
            zap_tls_ctx_strict_verify(ctx); /* #2015 */
        } else {
            SSL_CTX_set_verify(ctx, SSL_VERIFY_NONE, NULL);
        }
    }
    SSL *ssl = SSL_new(ctx);
    if (!ssl) {
        SSL_CTX_free(ctx);
        zap_sock_shutdown(fd, pd);
        zap_net_panic("tls: SSL_new failed");
        return NULL;
    }
    if (!zap_tls_set_fd(ssl, fd)) {
        SSL_free(ssl);
        SSL_CTX_free(ctx);
        zap_sock_shutdown(fd, pd);
        zap_net_panic("tls: socket BIO initialization failed");
        return NULL;
    }
    /* #2015: SNI (DNS only) + checked hostname/IP verification over the tunnel. */
    if (!zap_tls_set_identity(ssl, hz, verify)) {
        SSL_free(ssl);
        SSL_CTX_free(ctx);
        zap_sock_shutdown(fd, pd);
        zap_net_panic("tls: failed to set certificate identity check");
        return NULL;
    }
    SSL_set_connect_state(ssl);
    for (;;) {
        int status = zap_io_status(pd, deadline_ns);
        if (status) {
            SSL_free(ssl);
            SSL_CTX_free(ctx);
            zap_sock_shutdown(fd, pd);
            zap_io_panic(status, "tls: handshake failed");
            return NULL;
        }
        ERR_clear_error(); /* #2009: empty the error queue before the op */
        int r = SSL_connect(ssl);
        if (r == 1) {
            break;
        }
        int w = zap_tls_want2(ssl, r, fd, pd, deadline_ns);
        if (w == 0) {
            continue;
        }
        if (w == -4 || w == -5) {
            SSL_free(ssl);
            SSL_CTX_free(ctx);
            zap_sock_shutdown(fd, pd);
            zap_io_panic(w == -4 ? -3 : -2, "tls: handshake failed");
            return NULL;
        }
        /* #2014: a protocol / certificate-verification error over the proxy
         * tunnel raises the same typed ssl exception as a direct dial. */
        long vr = SSL_get_verify_result(ssl);
        SSL_free(ssl);
        SSL_CTX_free(ctx);
        zap_sock_shutdown(fd, pd);
        zap_tls_handshake_fail(vr, hz);
    }
    *out_ctx = ctx;
    return ssl;
}

/* Shared body of tls.connect / tls.connect_insecure: dial and wrap in a GC
 * handle built only after the handshake's last park. */
static void *zap_tls_dial(void *host_, int64_t port, int verify, int64_t deadline_ns) {
    SSL_CTX *ctx = NULL;
    int fd = -1;
    void *pd = NULL;
    SSL *ssl = zap_tls_dial_raw(host_, port, verify, deadline_ns, &ctx, &fd, &pd);
    ZapTls *t = (ZapTls *)zap_obj(&zap_desc_tls);
    t->kind = ZAP_CONN_TLS;  /* ATOMIC objects are not zeroed; init explicitly. */
    t->fd = fd;
    t->pd = pd;
    t->read_timeout_ms = 0;  /* ATOMIC objects are not zeroed. */
    t->read_deadline_ms = 0; /* ATOMIC objects are not zeroed. */
    t->timeout_ms = 0;
    t->ssl = ssl;
    t->ctx = ctx;
    t->pending_accept = 0; /* client dial: handshake already ran */
    t->handshake_timeout_ms = 0;
    zap_gc_register_finalizer(t, zap_tls_conn_finalize, NULL); /* #2012 */
    return t;
}

/* tls.connect(host, port, timeout_ms) -> handle. Chain + hostname verification
 * ON. #2010: timeout_ms (0 = none) bounds the TCP connect + TLS handshake. */
void *zap_tls_connect(void *host_, int64_t port, int64_t timeout_ms) {
    int64_t deadline_ns = timeout_ms > 0 ? zap_deadline_after_ms(timeout_ms) : 0;
    return zap_tls_dial(host_, port, 1, deadline_ns);
}
/* Verified bounded dial: DNS/SNI identity and already-resolved numeric IP are
 * separate. The same absolute budget covers TCP connect and TLS handshake. */
void *zap_tls_connect_resolved(void *host_, void *ip_, int64_t port, int64_t deadline_ns) {
    SSL_CTX *ctx = NULL; int fd = -1; void *pd = NULL;
    SSL *ssl = zap_tls_dial_raw_impl(host_, ip_, port, 1, deadline_ns, NULL, &ctx, &fd, &pd, NULL, 0);
    ZapTls *t = (ZapTls *)zap_obj(&zap_desc_tls);
    t->kind = ZAP_CONN_TLS; t->fd = fd; t->pd = pd;
    t->read_timeout_ms = 0; t->read_deadline_ms = 0; t->timeout_ms = 0; t->ssl = ssl; t->ctx = ctx;
    t->pending_accept = 0; t->handshake_timeout_ms = 0; /* client dial */
    zap_gc_register_finalizer(t, zap_tls_conn_finalize, NULL); /* #2012 */
    return t;
}

/* tls.connect_insecure(host, port) -> handle. Verification OFF (explicit opt-in;
 * never the default). Documented as unsafe. */
void *zap_tls_connect_insecure(void *host_, int64_t port) {
    return zap_tls_dial(host_, port, 0, 0);
}

/* ---- TLS client contexts (ticket #560, D-0144) ---------------------------- *
 * A per-connection, isolated TLS client configuration mirroring Python's
 * `ssl.SSLContext`. Each context owns its OWN `SSL_CTX` (and thus its own
 * `X509_STORE` of trust anchors), so two contexts loading different private CAs
 * never share trust — no process-global `SSL_CERT_FILE`/`SSL_CERT_DIR` mutation,
 * so concurrent dials with different CAs cannot bleed into one another.
 *
 *   tls.create_default_context()  (≈ ssl.create_default_context()) — PRELOADS the
 *       system trust store; verify + hostname checking ON. The "augment" path:
 *       load_verify_locations ADDS a private CA on top of the system roots.
 *   tls.SSLContext()              (≈ ssl.SSLContext(PROTOCOL_TLS_CLIENT)) — starts
 *       with an EMPTY trust store (trusts ONLY what is later loaded); verify +
 *       hostname checking still ON. The "replace" path.
 *   tls.load_verify_locations(ctx, cafile, capath) — ADDITIVELY add CA trust from
 *       a PEM bundle file and/or a hashed-cert directory (like Python; either may
 *       be "" to mean "omitted", but at least one must be given).
 *   tls.load_cert_chain(ctx, certfile, keyfile) — a client certificate(-chain)
 *       and its private key (mutual TLS). `keyfile` "" means the key is in
 *       `certfile` (Python's keyfile-defaults-to-certfile behavior).
 *   tls.connect(host, port, ctx) — dial host:port using the context (SNI +
 *       hostname identity against `host`), taking a ref on the context's SSL_CTX
 *       for the connection (released by tls.close_conn). The 2-arg
 *       tls.connect(host, port) is unchanged (fresh system-roots context).
 *
 * Hostname verification is applied per-connection (SSL_set1_host against `host`
 * in the dial path), so a context is reusable across many hosts and never has a
 * host baked into it. The SSL_CTX is reference counted exactly as the server
 * listener's is: the context handle holds one ref (released by a GC finalizer,
 * matching Python's no-explicit-close contexts) and each connection takes its
 * own, so a conn safely outlives the context. */
typedef struct {
    SSL_CTX *ctx;
} ZapTlsCtx;

/* ATOMIC: the sole field is a non-GC OpenSSL pointer. A finalizer releases the
 * context's own SSL_CTX ref when the handle becomes unreachable. */
static const ZapTypeDesc zap_desc_tls_ctx = {(int64_t)sizeof(ZapTlsCtx), ZAP_TD_ATOMIC, 0, NULL};

/* GC finalizer: drop the context's own ref (connections hold their own). */
static void zap_tls_ctx_finalize(void *obj, void *cd) {
    (void)cd;
    ZapTlsCtx *c = (ZapTlsCtx *)obj;
    if (c->ctx) {
        SSL_CTX_free(c->ctx);
        c->ctx = NULL;
    }
}

/* ---- Context configuration state (#2020/#2022/#2024, epic #2031) ----
 *
 * The per-context policy a `tls.Context` carries beyond its SSL_CTX — the
 * client/server role, the check_hostname toggle, a server ALPN list and the SNI
 * certificate table — is hung off the SSL_CTX itself via OpenSSL ex_data, NOT off
 * the ZapTlsCtx GC wrapper. An SSL_CTX is reference counted, and a listener or
 * connection takes its own ref, so the policy must live as long as any ref does;
 * the GC wrapper can be collected the moment it is unreachable (right after
 * tls.listen takes its ref, say), which would leave an SNI / ALPN callback arg
 * dangling. ex_data is released by its registered free function when the SSL_CTX's
 * last ref drops, so the lifetime is exactly right. */
typedef struct {
    char *name;    /* NUL-terminated SNI servername, malloc'd */
    SSL_CTX *ctx;  /* the child server context presenting this name's cert */
} ZapSniEntry;

typedef struct {
    int role;            /* 0 = client (SERVER_AUTH), 1 = server (CLIENT_AUTH) */
    int check_hostname;  /* 1 = verify the peer hostname on a client dial */
    unsigned char *alpn; /* wire-format ALPN list (len-prefixed names), or NULL */
    size_t alpn_len;
    ZapSniEntry *sni;    /* per-name server cert table, or NULL */
    int sni_len;
    int sni_cap;
    /* #2406 client session resumption: when `session_reuse` is on, the most
     * recent client SSL_SESSION dialed through this context is cached here (the
     * new_session_cb captures it, including the TLS 1.3 post-handshake ticket),
     * and a later dial reuses it (SSL_set_session) for an abbreviated handshake.
     * Per-context, not keyed by host (v1). Guarded by g_tls_session_mu. */
    int session_reuse;
    SSL_SESSION *saved_session;
} ZapTlsCfg;

static int g_tls_cfg_ex_idx = -1;
static pthread_once_t g_tls_cfg_once = PTHREAD_ONCE_INIT;
/* #2406: one process-wide lock guarding every context's saved_session slot. The
 * save (new_session_cb, on an SSL_read thread) and the reuse (SSL_set_session,
 * on a dial) can run on different OS threads for one context. Contention is
 * negligible (resumption events are rare), so a shared lock beats a per-context
 * mutex that every context would have to init/destroy. */
static pthread_mutex_t g_tls_session_mu = PTHREAD_MUTEX_INITIALIZER;

/* ex_data free hook: release the config blob when the SSL_CTX's last ref drops. */
static void zap_tls_cfg_ex_free(void *parent, void *ptr, CRYPTO_EX_DATA *ad, int idx, long argl,
                                void *argp) {
    (void)parent;
    (void)ad;
    (void)idx;
    (void)argl;
    (void)argp;
    ZapTlsCfg *cfg = (ZapTlsCfg *)ptr;
    if (!cfg) {
        return;
    }
    free(cfg->alpn);
    for (int i = 0; i < cfg->sni_len; i++) {
        free(cfg->sni[i].name);
        if (cfg->sni[i].ctx) {
            SSL_CTX_free(cfg->sni[i].ctx);
        }
    }
    free(cfg->sni);
    if (cfg->saved_session) {
        SSL_SESSION_free(cfg->saved_session); /* #2406 */
    }
    free(cfg);
}

static void zap_tls_cfg_init_once(void) {
    g_tls_cfg_ex_idx = SSL_CTX_get_ex_new_index(0, NULL, NULL, NULL, zap_tls_cfg_ex_free);
}

/* Get-or-create the config attached to `ctx`, or NULL on an ex_data / OOM
 * failure (a caller treats that as a context-init failure). The index is
 * registered exactly once (pthread_once, like g_tls_bio_once). A fresh config
 * defaults check_hostname on, matching Python. */
static ZapTlsCfg *zap_tls_cfg(SSL_CTX *ctx) {
    pthread_once(&g_tls_cfg_once, zap_tls_cfg_init_once);
    if (g_tls_cfg_ex_idx < 0) {
        return NULL;
    }
    ZapTlsCfg *cfg = (ZapTlsCfg *)SSL_CTX_get_ex_data(ctx, g_tls_cfg_ex_idx);
    if (cfg) {
        return cfg;
    }
    cfg = (ZapTlsCfg *)calloc(1, sizeof(*cfg));
    if (!cfg) {
        return NULL;
    }
    cfg->check_hostname = 1;
    if (SSL_CTX_set_ex_data(ctx, g_tls_cfg_ex_idx, cfg) != 1) {
        free(cfg);
        return NULL;
    }
    return cfg;
}

/* Validate a tls.Context handle and return its SSL_CTX, raising ValueError when
 * the handle is uninitialized. The shared entry for every config setter. */
static SSL_CTX *zap_tls_ctx_ssl(void *ctx_, const char *what) {
    ZapTlsCtx *c = (ZapTlsCtx *)ctx_;
    if (!c || !c->ctx) {
        char msg[128];
        snprintf(msg, sizeof msg, "tls: %s: context is not initialized", what);
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(msg, (int64_t)strlen(msg)));
        return NULL;
    }
    return c->ctx;
}

/* Raise a ValueError carrying a fixed message — the common config-misuse path. */
static void zap_tls_value_error(const char *msg) {
    zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(msg, (int64_t)strlen(msg)));
}

/* Build an SSL_CTX for `role` (0 client, 1 server) floored at TLS 1.2. A client
 * context turns peer verification on (and, when `load_system`, preloads the
 * system trust store + CPython 3.13's stricter flags, #2015); a server context
 * starts with verification off (the caller opts into client-cert checking via
 * set_verify_mode + load_verify_locations). Returns NULL on OpenSSL failure with
 * the error queue populated for the caller's raise. */
static SSL_CTX *zap_tls_new_ctx_for(int role, int load_system) {
    SSL_CTX *ctx = SSL_CTX_new(role ? TLS_server_method() : TLS_client_method());
    if (!ctx) {
        return NULL;
    }
    (void)SSL_CTX_set_min_proto_version(ctx, TLS1_2_VERSION);
    if (role == 0) {
        if (load_system && SSL_CTX_set_default_verify_paths(ctx) != 1) {
            SSL_CTX_free(ctx);
            return NULL;
        }
        SSL_CTX_set_verify(ctx, SSL_VERIFY_PEER, NULL);
        if (load_system) {
            zap_tls_ctx_strict_verify(ctx);
        }
    } else {
        SSL_CTX_set_verify(ctx, SSL_VERIFY_NONE, NULL);
    }
    return ctx;
}

/* Wrap a freshly built SSL_CTX in a GC handle with a finalizer. */
static void *zap_tls_wrap_ctx(SSL_CTX *ctx) {
    ZapTlsCtx *c = (ZapTlsCtx *)zap_obj(&zap_desc_tls_ctx);
    c->ctx = ctx; /* ATOMIC objects are not zeroed; init explicitly. */
    zap_gc_register_finalizer(c, zap_tls_ctx_finalize, NULL);
    return c;
}

/* Load in-memory PEM CA certificates (`cadata`, #2022) into the context's trust
 * store. Returns the number of certificates added, or -1 on a parse error (the
 * error queue is populated). An empty / absent `cadata` adds nothing and returns
 * 0. CRLs are not read here (load them via a cafile); mixed PEM would stop the
 * certificate scan. */
static int zap_tls_add_cadata(SSL_CTX *ctx, const ZapStr *cad) {
    if (!cad || cad->len <= 0) {
        return 0;
    }
    BIO *bio = BIO_new_mem_buf(cad->data, (int)cad->len);
    if (!bio) {
        return -1;
    }
    X509_STORE *store = SSL_CTX_get_cert_store(ctx);
    int n = 0;
    for (;;) {
        X509 *x = PEM_read_bio_X509(bio, NULL, NULL, NULL);
        if (!x) {
            break;
        }
        if (store && X509_STORE_add_cert(store, x) == 1) {
            n++;
        }
        X509_free(x);
    }
    BIO_free(bio);
    ERR_clear_error(); /* the terminating PEM_read_bio_X509 leaves a benign EOF error */
    return n > 0 ? n : -1;
}

/* Forward declarations: the context constructors below raise via zap_tls_ssl_panic
 * and probe paths via zap_tls_require_file, both defined further down (after the
 * loaders they were originally written for). */
static void zap_tls_ssl_panic(const char *what);
static void zap_tls_require_file(const ZapStr *s, const char *label);

/* tls.create_default_context(purpose, cafile, capath, cadata) -> ctx (#2022/
 * #2024). `purpose` picks the role (PURPOSE_SERVER_AUTH = client dialing a
 * server, the default; PURPOSE_CLIENT_AUTH = server verifying clients). System
 * roots are preloaded; the trailing sources add CA trust at construction (a PEM
 * file, a hashed dir, and/or in-memory PEM). verify + hostname on for a client. */
void *zap_tls_create_default_context(int64_t purpose, void *cafile_, void *capath_,
                                     void *cadata_) {
    int role = (purpose == 1) ? 1 : 0;
    SSL_CTX *ctx = zap_tls_new_ctx_for(role, 1);
    if (!ctx) {
        zap_net_panic("tls: create_default_context: SSL_CTX init failed");
        return NULL;
    }
    ZapTlsCfg *cfg = zap_tls_cfg(ctx);
    if (!cfg) {
        SSL_CTX_free(ctx);
        zap_net_panic("tls: create_default_context: out of memory");
        return NULL;
    }
    cfg->role = role;
    void *h = zap_tls_wrap_ctx(ctx);
    /* Additional trust sources (checked for existence before OpenSSL sees them). */
    const ZapStr *caf = (const ZapStr *)cafile_;
    const ZapStr *cap = (const ZapStr *)capath_;
    const ZapStr *cad = (const ZapStr *)cadata_;
    zap_tls_require_file(caf, "create_default_context cafile");
    zap_tls_require_file(cap, "create_default_context capath");
    int have_file = caf && caf->len > 0;
    int have_path = cap && cap->len > 0;
    if (have_file || have_path) {
        char *cafile = have_file ? zap_net_dupz(caf) : NULL;
        char *capath = have_path ? zap_net_dupz(cap) : NULL;
        int ok = SSL_CTX_load_verify_locations(ctx, cafile, capath) == 1;
        free(cafile);
        free(capath);
        if (!ok) {
            zap_tls_ssl_panic("tls: create_default_context: loading CA locations failed");
            return NULL;
        }
    }
    if (cad && cad->len > 0 && zap_tls_add_cadata(ctx, cad) < 0) {
        zap_tls_ssl_panic("tls: create_default_context: cadata is not valid PEM");
        return NULL;
    }
    return h;
}

/* tls.SSLContext(purpose) -> ctx. Empty trust store (trusts only what is loaded);
 * `purpose` picks the role as above. A client context keeps verify + hostname on. */
void *zap_tls_ssl_context(int64_t purpose) {
    int role = (purpose == 1) ? 1 : 0;
    SSL_CTX *ctx = zap_tls_new_ctx_for(role, 0);
    if (!ctx) {
        zap_net_panic("tls: SSLContext: SSL_CTX init failed");
        return NULL;
    }
    ZapTlsCfg *cfg = zap_tls_cfg(ctx);
    if (!cfg) {
        SSL_CTX_free(ctx);
        zap_net_panic("tls: SSLContext: out of memory");
        return NULL;
    }
    cfg->role = role;
    return zap_tls_wrap_ctx(ctx);
}

/* #2014 (epic #2031): raise a tls error carrying the top OpenSSL error-queue
 * string, prefixed with `what`, as a catchable `tls.SSLError` (⊂ OSError). Used
 * by the context loaders so a bad PEM / mismatched key is a clear, typed failure
 * (CPython's ssl.SSLError) rather than a silent misconfiguration or a bare
 * Exception. The OpenSSL reason string is attached in the `os_strerror` slot
 * (surfaced as `e.reason`). */
static void zap_tls_ssl_panic(const char *what) {
    char msg[384];
    void *description = NULL;
    unsigned long e = ERR_get_error();
    if (e) {
        char b[256];
        ERR_error_string_n(e, b, sizeof b);
        snprintf(msg, sizeof msg, "%s: %s", what, b);
        description = zap_str_new(b, (int64_t)strlen(b));
    } else {
        snprintf(msg, sizeof msg, "%s", what);
    }
    ZapException *exc = (ZapException *)zap_exception_new(
        ZAP_EXC_SSL_ERROR, zap_str_new(msg, (int64_t)strlen(msg)));
    exc->os_strerror = description;
    zap_raise(exc);
}

/* #2014: a certificate / key / CA path that does not exist raises
 * `FileNotFoundError` (CPython parity: a missing file is a FileNotFoundError, not
 * an SSLError), carrying the OS errno. Called by the loaders before handing the
 * path to OpenSSL, which would otherwise report a generic PEM error. `label`
 * names the argument in the message; an empty / absent argument is skipped. The
 * temporary C string is freed BEFORE the raise (the raise longjmps), so no
 * allocation leaks on the error path. Existence is probed with `fopen` (portable
 * and always in scope, unlike `access`/`F_OK` in an isolated test harness): a
 * hashed-cert *directory* (capath) opens non-NULL on POSIX, so only a genuine
 * ENOENT is treated as missing. */
static void zap_tls_require_file(const ZapStr *s, const char *label) {
    if (!s || s->len <= 0) {
        return;
    }
    char *path = zap_net_dupz(s);
    if (!path) {
        return; /* OOM is reported by the real load that follows */
    }
    errno = 0;
    FILE *probe = fopen(path, "rb");
    int missing = (probe == NULL && errno == ENOENT);
    if (probe) {
        fclose(probe);
    }
    if (missing) {
        char msg[512];
        snprintf(msg, sizeof msg, "tls: %s: no such file: %.400s", label, path);
        free(path);
        ZapException *exc = (ZapException *)zap_exception_new(
            ZAP_EXC_FILE_NOT_FOUND_ERROR, zap_str_new(msg, (int64_t)strlen(msg)));
        exc->os_errno = ENOENT;
        zap_raise(exc);
    }
    free(path);
}

/* tls.load_verify_locations(ctx, cafile, capath). Additively add CA trust to the
 * context's store from a PEM bundle file and/or a hashed-cert directory. Either
 * argument may be "" (omitted), but at least one must be given. A nonexistent or
 * malformed path raises (with the OpenSSL reason) and leaves the context's prior
 * trust untouched. */
void zap_tls_load_verify_locations(void *ctx_, void *cafile_, void *capath_, void *cadata_) {
    ZapTlsCtx *c = (ZapTlsCtx *)ctx_;
    const ZapStr *caf = (const ZapStr *)cafile_;
    const ZapStr *cap = (const ZapStr *)capath_;
    const ZapStr *cad = (const ZapStr *)cadata_;
    int have_file = caf && caf->len > 0;
    int have_path = cap && cap->len > 0;
    int have_data = cad && cad->len > 0; /* #2022: in-memory PEM */
    if (!have_file && !have_path && !have_data) {
        zap_tls_value_error("tls: load_verify_locations requires cafile, capath or cadata");
        return;
    }
    /* #2014: a missing CA file / directory is a FileNotFoundError, not an
     * SSLError (checked before OpenSSL sees the path). */
    zap_tls_require_file(caf, "load_verify_locations cafile");
    zap_tls_require_file(cap, "load_verify_locations capath");
    if (have_file || have_path) {
        char *cafile = have_file ? zap_net_dupz(caf) : NULL;
        char *capath = have_path ? zap_net_dupz(cap) : NULL;
        if ((have_file && !cafile) || (have_path && !capath)) {
            free(cafile);
            free(capath);
            zap_net_panic("tls: out of memory");
            return;
        }
        int ok = SSL_CTX_load_verify_locations(c->ctx, cafile, capath) == 1;
        free(cafile);
        free(capath);
        if (!ok) {
            zap_tls_ssl_panic("tls: load_verify_locations failed");
            return;
        }
    }
    /* #2022: in-memory CA certificates (a secret manager / env var) with no
     * temp file. Malformed data raises, leaving any file/dir trust just added. */
    if (have_data && zap_tls_add_cadata(c->ctx, cad) < 0) {
        zap_tls_ssl_panic("tls: load_verify_locations: cadata is not valid PEM");
    }
}

/* tls.load_cert_chain(ctx, certfile, keyfile). Load a client certificate(-chain)
 * and its private key (mutual TLS). `keyfile` "" means the key is in `certfile`.
 * A bad cert path, bad key path, or a key that does not match the certificate
 * each raise a clear, catchable error. */
/* #2022: the PEM passphrase callback. OpenSSL calls it to decrypt an encrypted
 * private key; `userdata` is the caller's password (a malloc'd C string) or NULL.
 * With NO password it returns 0 — OpenSSL then FAILS the decryption and the load
 * raises, rather than falling back to its built-in terminal prompt (which would
 * print `Enter PEM pass phrase:` and block a worker thread, #2022). Never prompts. */
static int zap_tls_pem_passwd_cb(char *buf, int size, int rwflag, void *userdata) {
    (void)rwflag;
    const char *pw = (const char *)userdata;
    if (!pw) {
        return 0;
    }
    int n = (int)strlen(pw);
    if (n > size) {
        n = size;
    }
    memcpy(buf, pw, (size_t)n);
    return n;
}

void zap_tls_load_cert_chain(void *ctx_, void *certfile_, void *keyfile_, void *password_) {
    ZapTlsCtx *c = (ZapTlsCtx *)ctx_;
    const ZapStr *cf = (const ZapStr *)certfile_;
    const ZapStr *kf = (const ZapStr *)keyfile_;
    const ZapStr *pw = (const ZapStr *)password_;
    if (!cf || cf->len <= 0) {
        zap_tls_value_error("tls: load_cert_chain requires a certfile");
        return;
    }
    /* #2014: a missing cert / key file is a FileNotFoundError, not an SSLError. */
    zap_tls_require_file(cf, "load_cert_chain certfile");
    zap_tls_require_file(kf, "load_cert_chain keyfile");
    char *certfile = zap_net_dupz(cf);
    char *keyfile = (kf && kf->len > 0) ? zap_net_dupz(kf) : NULL;
    char *passwd = (pw && pw->len > 0) ? zap_net_dupz(pw) : NULL;
    if (!certfile || ((kf && kf->len > 0) && !keyfile) || ((pw && pw->len > 0) && !passwd)) {
        free(certfile);
        free(keyfile);
        free(passwd);
        zap_net_panic("tls: out of memory");
        return;
    }
    const char *key_path = keyfile ? keyfile : certfile; /* Python: key defaults to cert. */
    /* #2022: route key decryption through our callback (suppresses the terminal
     * prompt); `passwd` NULL => an encrypted key fails to load and raises. */
    SSL_CTX_set_default_passwd_cb(c->ctx, zap_tls_pem_passwd_cb);
    SSL_CTX_set_default_passwd_cb_userdata(c->ctx, passwd);
    int ok_cert = SSL_CTX_use_certificate_chain_file(c->ctx, certfile) == 1;
    int ok_key = ok_cert && SSL_CTX_use_PrivateKey_file(c->ctx, key_path, SSL_FILETYPE_PEM) == 1;
    int ok_match = ok_key && SSL_CTX_check_private_key(c->ctx) == 1;
    /* Clear the callback + password BEFORE any raise (a longjmp would otherwise
     * leak `passwd` and leave the context pointing at freed memory). */
    SSL_CTX_set_default_passwd_cb_userdata(c->ctx, NULL);
    SSL_CTX_set_default_passwd_cb(c->ctx, NULL);
    free(certfile);
    free(keyfile);
    if (passwd) {
        /* Best-effort scrub of the plaintext password before freeing. */
        memset(passwd, 0, strlen(passwd));
        free(passwd);
    }
    if (!ok_cert) {
        zap_tls_ssl_panic("tls: load_cert_chain: certificate load failed");
        return;
    }
    if (!ok_key) {
        /* An encrypted key with a wrong / missing password lands here (no prompt). */
        zap_tls_ssl_panic("tls: load_cert_chain: private key load failed (wrong or missing password?)");
        return;
    }
    if (!ok_match) {
        zap_tls_ssl_panic("tls: load_cert_chain: key does not match certificate");
        return;
    }
}

/* tls.connect(host, port, ctx) -> handle. Dial host:port and run the TLS
 * handshake over the supplied client context (SNI + hostname identity against
 * `host`, the context's trust roots + any client cert). The connection takes its
 * own ref on the context's SSL_CTX (balanced by tls.close_conn), so it outlives
 * the context. On any failure the borrowed ref is released and the socket torn
 * down inside the shared dial path. */
void *zap_tls_connect_ctx(void *ctx_, void *host_, int64_t port, int64_t timeout_ms) {
    ZapTlsCtx *c = (ZapTlsCtx *)ctx_;
    if (!c->ctx) {
        zap_net_panic("tls: connect: context is not initialized");
        return NULL;
    }
    /* #2024: a server context must not be dialed as a client (its SSL_CTX uses
     * TLS_server_method and never completes a client handshake). Raise early. */
    ZapTlsCfg *cfg = zap_tls_cfg(c->ctx);
    if (cfg && cfg->role == 1) {
        zap_tls_value_error("tls: connect requires a client context (got a server context)");
        return NULL;
    }
    SSL_CTX *ectx = NULL;
    int fd = -1;
    void *pd = NULL;
    /* #2020: the context's check_hostname toggle drives the per-connection
     * SSL_set1_host peer-identity check; the chain verify mode stays on the
     * context (SSL_CTX_set_verify), so a client can keep CA checking while
     * turning hostname matching off. The dial takes exactly one up_ref on c->ctx
     * after the socket is up and frees it on any failure. #2010: timeout_ms
     * (0 = none) bounds the TCP connect + handshake. */
    int check_host = cfg ? cfg->check_hostname : 1;
    int64_t deadline_ns = timeout_ms > 0 ? zap_deadline_after_ms(timeout_ms) : 0;
    SSL *ssl = zap_tls_dial_raw_impl(host_, NULL, port, check_host, deadline_ns, c->ctx, &ectx, &fd,
                                     &pd, NULL, 0);
    ZapTls *t = (ZapTls *)zap_obj(&zap_desc_tls);
    t->kind = ZAP_CONN_TLS; /* ATOMIC objects are not zeroed; init explicitly. */
    t->fd = fd;
    t->pd = pd;
    t->read_timeout_ms = 0;
    t->read_deadline_ms = 0;
    t->timeout_ms = 0;
    t->ssl = ssl;
    t->ctx = ectx; /* the connection's own up-ref; close_conn's SSL_CTX_free balances it. */
    t->pending_accept = 0; t->handshake_timeout_ms = 0; /* client dial */
    zap_gc_register_finalizer(t, zap_tls_conn_finalize, NULL); /* #2012 */
    return t;
}

/* ================= Context configuration surface (epic #2031) =================
 * #2020 version / cipher / ALPN / verify-mode / options knobs on a tls.Context,
 * plus #2022 default-trust + introspection. Each takes a tls.Context (validated
 * by zap_tls_ctx_ssl) and raises on misuse, so the lowering emits them as
 * throwing calls. The policy constants are Zap's own stable ints, translated to
 * OpenSSL values here, so the ABI never depends on version-variable macros. */

/* #2024 server-side ALPN: pick the first server-preferred protocol that the
 * client also offered. cfg->alpn is this server context's wire-format preference
 * list; `in`/`inlen` is the client's offer. No overlap fails the handshake
 * (CPython raises on the client), rather than silently continuing unprotected. */
static int zap_tls_alpn_select_cb(SSL *ssl, const unsigned char **out, unsigned char *outlen,
                                  const unsigned char *in, unsigned int inlen, void *arg) {
    (void)ssl;
    ZapTlsCfg *cfg = (ZapTlsCfg *)arg;
    if (!cfg || !cfg->alpn || cfg->alpn_len == 0) {
        return SSL_TLSEXT_ERR_NOACK;
    }
    if (SSL_select_next_proto((unsigned char **)out, outlen, cfg->alpn,
                              (unsigned int)cfg->alpn_len, in, inlen) == OPENSSL_NPN_NEGOTIATED) {
        return SSL_TLSEXT_ERR_OK;
    }
    return SSL_TLSEXT_ERR_ALERT_FATAL;
}

/* tls.set_minimum_version / set_maximum_version (#2020): clamp the negotiated
 * protocol. The argument is a tls.TLS1_2 / TLS1_3 constant, whose value equals
 * the OpenSSL version macro, so it is passed straight through. */
void zap_tls_set_min_version(void *ctx_, int64_t version) {
    SSL_CTX *ctx = zap_tls_ctx_ssl(ctx_, "set_minimum_version");
    if (SSL_CTX_set_min_proto_version(ctx, (int)version) != 1) {
        zap_tls_ssl_panic("tls: set_minimum_version failed");
    }
}
void zap_tls_set_max_version(void *ctx_, int64_t version) {
    SSL_CTX *ctx = zap_tls_ctx_ssl(ctx_, "set_maximum_version");
    if (SSL_CTX_set_max_proto_version(ctx, (int)version) != 1) {
        zap_tls_ssl_panic("tls: set_maximum_version failed");
    }
}

/* tls.set_ciphers(ctx, spec) (#2020): restrict the TLS 1.2-and-earlier cipher
 * list (OpenSSL cipher string). An empty match set raises. */
void zap_tls_set_ciphers(void *ctx_, void *spec_) {
    SSL_CTX *ctx = zap_tls_ctx_ssl(ctx_, "set_ciphers");
    char *spec = zap_net_dupz((const ZapStr *)spec_);
    if (!spec) {
        zap_net_panic("tls: out of memory");
        return;
    }
    int ok = SSL_CTX_set_cipher_list(ctx, spec) == 1;
    free(spec);
    if (!ok) {
        zap_tls_ssl_panic("tls: set_ciphers: no cipher in the list is available");
    }
}

/* tls.set_ciphersuites(ctx, spec) (#2020): the TLS 1.3 ciphersuite list. */
void zap_tls_set_ciphersuites(void *ctx_, void *spec_) {
    SSL_CTX *ctx = zap_tls_ctx_ssl(ctx_, "set_ciphersuites");
    char *spec = zap_net_dupz((const ZapStr *)spec_);
    if (!spec) {
        zap_net_panic("tls: out of memory");
        return;
    }
    int ok = SSL_CTX_set_ciphersuites(ctx, spec) == 1;
    free(spec);
    if (!ok) {
        zap_tls_ssl_panic("tls: set_ciphersuites: invalid TLS 1.3 ciphersuite list");
    }
}

/* tls.get_ciphers(ctx) -> list[str] (#2020): the enabled cipher names. A
 * throwaway SSL is created only to enumerate the context's effective list. */
void *zap_tls_get_ciphers(void *ctx_) {
    SSL_CTX *ctx = zap_tls_ctx_ssl(ctx_, "get_ciphers");
    void *out = zap_list_new();
    SSL *ssl = SSL_new(ctx);
    if (ssl) {
        STACK_OF(SSL_CIPHER) *cs = SSL_get_ciphers(ssl);
        int n = cs ? sk_SSL_CIPHER_num(cs) : 0;
        for (int i = 0; i < n; i++) {
            const SSL_CIPHER *ci = sk_SSL_CIPHER_value(cs, i);
            const char *nm = ci ? SSL_CIPHER_get_name(ci) : NULL;
            if (nm) {
                zap_list_push_ptr(out, zap_str_new(nm, (int64_t)strlen(nm)));
            }
        }
        SSL_free(ssl);
    }
    return out;
}

/* tls.set_alpn_protocols(ctx, ["h2", "http/1.1"]) (#2020/#2024): offer (client)
 * or prefer (server) these ALPN protocols IN ORDER. The list is converted to the
 * length-prefixed wire format and stored on the context config (a server reads it
 * in the select callback; a client hands a copy to OpenSSL). An empty list clears
 * any prior setting. */
void zap_tls_set_alpn_protocols(void *ctx_, void *list_) {
    SSL_CTX *ctx = zap_tls_ctx_ssl(ctx_, "set_alpn_protocols");
    ZapTlsCfg *cfg = zap_tls_cfg(ctx);
    if (!cfg) {
        zap_net_panic("tls: set_alpn_protocols: out of memory");
        return;
    }
    int64_t n = list_ ? zap_list_len(list_) : 0;
    size_t total = 0;
    for (int64_t i = 0; i < n; i++) {
        const ZapStr *p = (const ZapStr *)zap_list_get_ptr(list_, i);
        if (!p || p->len <= 0 || p->len > 255) {
            zap_tls_value_error("tls: set_alpn_protocols: each protocol name must be 1..255 bytes");
            return;
        }
        total += 1 + (size_t)p->len;
    }
    unsigned char *wire = NULL;
    if (total) {
        wire = (unsigned char *)malloc(total);
        if (!wire) {
            zap_net_panic("tls: out of memory");
            return;
        }
        size_t off = 0;
        for (int64_t i = 0; i < n; i++) {
            const ZapStr *p = (const ZapStr *)zap_list_get_ptr(list_, i);
            wire[off++] = (unsigned char)p->len;
            memcpy(wire + off, p->data, (size_t)p->len);
            off += (size_t)p->len;
        }
    }
    free(cfg->alpn);
    cfg->alpn = wire;
    cfg->alpn_len = total;
    if (cfg->role == 0) {
        /* Client: offer the list directly (OpenSSL copies the buffer). 0 = OK. */
        if (wire && SSL_CTX_set_alpn_protos(ctx, wire, (unsigned int)total) != 0) {
            zap_tls_ssl_panic("tls: set_alpn_protocols failed");
        }
    } else {
        /* Server: select from the client's offer against cfg->alpn. */
        SSL_CTX_set_alpn_select_cb(ctx, zap_tls_alpn_select_cb, cfg);
    }
}

/* tls.set_check_hostname(ctx, on) (#2020). Python's guard: hostname checking
 * cannot be enabled while verify_mode is CERT_NONE. */
void zap_tls_set_check_hostname(void *ctx_, int64_t on) {
    SSL_CTX *ctx = zap_tls_ctx_ssl(ctx_, "set_check_hostname");
    ZapTlsCfg *cfg = zap_tls_cfg(ctx);
    if (!cfg) {
        zap_net_panic("tls: set_check_hostname: out of memory");
        return;
    }
    if (on && SSL_CTX_get_verify_mode(ctx) == SSL_VERIFY_NONE) {
        zap_tls_value_error(
            "tls: cannot enable check_hostname while verify_mode is CERT_NONE");
        return;
    }
    cfg->check_hostname = on ? 1 : 0;
}

/* tls.set_verify_mode(ctx, tls.CERT_*) (#2020). CERT_NONE cannot be set while
 * check_hostname is on (Python's guard). On a server, CERT_REQUIRED requests AND
 * requires a client certificate (mutual TLS). */
void zap_tls_set_verify_mode(void *ctx_, int64_t mode) {
    SSL_CTX *ctx = zap_tls_ctx_ssl(ctx_, "set_verify_mode");
    ZapTlsCfg *cfg = zap_tls_cfg(ctx);
    int vm;
    switch (mode) {
    case 0: /* CERT_NONE */
        if (cfg && cfg->check_hostname) {
            zap_tls_value_error(
                "tls: cannot set CERT_NONE while check_hostname is enabled");
            return;
        }
        vm = SSL_VERIFY_NONE;
        break;
    case 1: /* CERT_OPTIONAL: request + check if presented */
        vm = SSL_VERIFY_PEER;
        break;
    case 2: /* CERT_REQUIRED: a peer certificate is mandatory */
        vm = SSL_VERIFY_PEER | SSL_VERIFY_FAIL_IF_NO_PEER_CERT;
        break;
    default:
        zap_tls_value_error("tls: invalid verify mode (use tls.CERT_NONE/OPTIONAL/REQUIRED)");
        return;
    }
    SSL_CTX_set_verify(ctx, vm, NULL);
}

/* tls.get_verify_mode(ctx) -> int (#2020): CERT_NONE / OPTIONAL / REQUIRED. */
int64_t zap_tls_get_verify_mode(void *ctx_) {
    SSL_CTX *ctx = zap_tls_ctx_ssl(ctx_, "get_verify_mode");
    int vm = SSL_CTX_get_verify_mode(ctx);
    if (vm == SSL_VERIFY_NONE) {
        return 0;
    }
    return (vm & SSL_VERIFY_FAIL_IF_NO_PEER_CERT) ? 2 : 1;
}

/* tls.set_verify_flags(ctx, bits) (#2020/#2022): extra X.509 verification flags,
 * including CRL checking. Assigning (Python-style) — the CRL + strict bits are
 * cleared first, then the requested set applied. The CRLs themselves load via
 * load_verify_locations / cadata. */
void zap_tls_set_verify_flags(void *ctx_, int64_t flags) {
    SSL_CTX *ctx = zap_tls_ctx_ssl(ctx_, "set_verify_flags");
    X509_VERIFY_PARAM *param = SSL_CTX_get0_param(ctx);
    if (!param) {
        zap_tls_ssl_panic("tls: set_verify_flags: no verify parameters");
        return;
    }
    X509_VERIFY_PARAM_clear_flags(
        param, X509_V_FLAG_CRL_CHECK | X509_V_FLAG_CRL_CHECK_ALL | X509_V_FLAG_X509_STRICT);
    unsigned long f = 0;
    if (flags & 1) { /* VERIFY_CRL_CHECK_LEAF */
        f |= X509_V_FLAG_CRL_CHECK;
    }
    if (flags & 2) { /* VERIFY_CRL_CHECK_CHAIN */
        f |= X509_V_FLAG_CRL_CHECK | X509_V_FLAG_CRL_CHECK_ALL;
    }
    if (flags & 4) { /* VERIFY_X509_STRICT */
        f |= X509_V_FLAG_X509_STRICT;
    }
    if (f) {
        X509_VERIFY_PARAM_set_flags(param, f);
    }
}

/* tls.set_options(ctx, bits) (#2020): OR protocol-option bits into the context.
 * Each Zap bit maps to its SSL_OP_* macro (whose value varies by version). */
void zap_tls_set_options(void *ctx_, int64_t opts) {
    SSL_CTX *ctx = zap_tls_ctx_ssl(ctx_, "set_options");
    long o = 0;
    if (opts & 1) {
        o |= SSL_OP_ALL;
    }
    if (opts & 2) {
        o |= SSL_OP_NO_COMPRESSION;
    }
    if (opts & 4) {
        o |= SSL_OP_CIPHER_SERVER_PREFERENCE;
    }
    if (opts & 8) {
        o |= SSL_OP_SINGLE_DH_USE;
    }
    if (opts & 16) {
        o |= SSL_OP_SINGLE_ECDH_USE;
    }
    if (opts & 32) {
        o |= SSL_OP_NO_TICKET;
    }
    if (opts & 64) {
        o |= SSL_OP_NO_RENEGOTIATION;
    }
    (void)SSL_CTX_set_options(ctx, o);
}

/* tls.selected_alpn_protocol(conn) -> str (#2020): the ALPN protocol negotiated
 * on this connection, or "" if none. Drives the lazy handshake first (#2010) so
 * the result is available, and rejects a closed connection. */
void *zap_tls_selected_alpn_protocol(void *conn_) {
    ZapTls *t = (ZapTls *)conn_;
    zap_tls_require_open(t, "selected_alpn_protocol");
    zap_tls_require_handshake(t);
    const unsigned char *data = NULL;
    unsigned int len = 0;
    SSL_get0_alpn_selected(t->ssl, &data, &len);
    if (!data || len == 0) {
        return zap_str_new("", 0);
    }
    return zap_str_new((const char *)data, (int64_t)len);
}

/* tls.set_default_verify_paths(ctx) / load_default_certs(ctx) (#2022): load the
 * system default trust store (useful on a bare tls.SSLContext()). */
void zap_tls_set_default_verify_paths(void *ctx_) {
    SSL_CTX *ctx = zap_tls_ctx_ssl(ctx_, "set_default_verify_paths");
    if (SSL_CTX_set_default_verify_paths(ctx) != 1) {
        zap_tls_ssl_panic("tls: set_default_verify_paths failed");
    }
}

/* tls.get_ca_certs(ctx) -> list[str] (#2022): the trusted CA certificates, each
 * as PEM text (Zap returns PEM strings rather than CPython's decoded dicts / DER
 * bytes — recorded in PYTHON_DIFFERENCES). */
void *zap_tls_get_ca_certs(void *ctx_) {
    SSL_CTX *ctx = zap_tls_ctx_ssl(ctx_, "get_ca_certs");
    void *out = zap_list_new();
    X509_STORE *store = SSL_CTX_get_cert_store(ctx);
    STACK_OF(X509_OBJECT) *objs = store ? X509_STORE_get0_objects(store) : NULL;
    int n = objs ? sk_X509_OBJECT_num(objs) : 0;
    for (int i = 0; i < n; i++) {
        X509_OBJECT *o = sk_X509_OBJECT_value(objs, i);
        if (!o || X509_OBJECT_get_type(o) != X509_LU_X509) {
            continue;
        }
        X509 *x = X509_OBJECT_get0_X509(o);
        BIO *bio = BIO_new(BIO_s_mem());
        if (!bio) {
            continue;
        }
        if (x && PEM_write_bio_X509(bio, x) == 1) {
            char *data = NULL;
            long len = BIO_get_mem_data(bio, &data);
            if (data && len > 0) {
                zap_list_push_ptr(out, zap_str_new(data, (int64_t)len));
            }
        }
        BIO_free(bio);
    }
    return out;
}

/* tls.cert_store_stats(ctx) -> dict[str, int] (#2022): "x509" / "x509_ca" / "crl"
 * counts of the context's trust store (CPython parity). */
void *zap_tls_cert_store_stats(void *ctx_) {
    SSL_CTX *ctx = zap_tls_ctx_ssl(ctx_, "cert_store_stats");
    int64_t x509 = 0, x509_ca = 0, crl = 0;
    X509_STORE *store = SSL_CTX_get_cert_store(ctx);
    STACK_OF(X509_OBJECT) *objs = store ? X509_STORE_get0_objects(store) : NULL;
    int n = objs ? sk_X509_OBJECT_num(objs) : 0;
    for (int i = 0; i < n; i++) {
        X509_OBJECT *o = sk_X509_OBJECT_value(objs, i);
        if (!o) {
            continue;
        }
        int ty = X509_OBJECT_get_type(o);
        if (ty == X509_LU_X509) {
            x509++;
            X509 *x = X509_OBJECT_get0_X509(o);
            if (x && X509_check_ca(x) > 0) {
                x509_ca++;
            }
        } else if (ty == X509_LU_CRL) {
            crl++;
        }
    }
    void *d = zap_dict_new();
    zap_dict_set_str_i64(d, zap_str_new("x509", 4), x509);
    zap_dict_set_str_i64(d, zap_str_new("x509_ca", 7), x509_ca);
    zap_dict_set_str_i64(d, zap_str_new("crl", 3), crl);
    return d;
}

/* ===================== #2406 client session resumption ===================== */

/* The new-session capture callback: OpenSSL calls it when a client session
 * becomes cacheable (TLS 1.2 at the handshake, TLS 1.3 when the post-handshake
 * NewSessionTicket arrives on the first read). It stores the session into the
 * dialing context's cfg so a later dial can resume. Returning 1 tells OpenSSL
 * the application keeps the reference (it is not freed under us). */
static int zap_tls_new_session_cb(SSL *ssl, SSL_SESSION *sess) {
    SSL_CTX *ctx = SSL_get_SSL_CTX(ssl);
    if (g_tls_cfg_ex_idx < 0) {
        return 0;
    }
    ZapTlsCfg *cfg = (ZapTlsCfg *)SSL_CTX_get_ex_data(ctx, g_tls_cfg_ex_idx);
    if (!cfg || !cfg->session_reuse) {
        return 0; /* not retained: OpenSSL frees its reference */
    }
    pthread_mutex_lock(&g_tls_session_mu);
    if (cfg->saved_session) {
        SSL_SESSION_free(cfg->saved_session);
    }
    cfg->saved_session = sess; /* take the reference OpenSSL handed us */
    pthread_mutex_unlock(&g_tls_session_mu);
    return 1;
}

/* The defined-late half of the dial-time forward declaration: offer the cached
 * session (if any) for an abbreviated handshake. SSL_set_session up-refs, so a
 * concurrent cache replacement can't pull it out from under the handshake. */
static void zap_tls_maybe_reuse_session(SSL *ssl, SSL_CTX *ext_ctx) {
    if (!ext_ctx || g_tls_cfg_ex_idx < 0) {
        return;
    }
    ZapTlsCfg *cfg = (ZapTlsCfg *)SSL_CTX_get_ex_data(ext_ctx, g_tls_cfg_ex_idx);
    if (!cfg || !cfg->session_reuse) {
        return;
    }
    pthread_mutex_lock(&g_tls_session_mu);
    if (cfg->saved_session) {
        SSL_set_session(ssl, cfg->saved_session);
    }
    pthread_mutex_unlock(&g_tls_session_mu);
}

/* tls.set_session_reuse(ctx, on) (#2406): enable / disable per-context client
 * session resumption. On: switch the SSL_CTX client session cache on and
 * install the capture callback. Off: switch it off, drop the callback, and free
 * any cached session. A client feature — harmless on a server context (the
 * cache mode simply goes unused). */
void zap_tls_set_session_reuse(void *ctx_, int64_t on) {
    SSL_CTX *ctx = zap_tls_ctx_ssl(ctx_, "set_session_reuse");
    ZapTlsCfg *cfg = zap_tls_cfg(ctx);
    if (!cfg) {
        zap_tls_value_error("tls: set_session_reuse: context initialization failed");
        return;
    }
    pthread_mutex_lock(&g_tls_session_mu);
    cfg->session_reuse = on ? 1 : 0;
    if (on) {
        SSL_CTX_set_session_cache_mode(ctx, SSL_SESS_CACHE_CLIENT);
        SSL_CTX_sess_set_new_cb(ctx, zap_tls_new_session_cb);
    } else {
        SSL_CTX_set_session_cache_mode(ctx, SSL_SESS_CACHE_OFF);
        SSL_CTX_sess_set_new_cb(ctx, NULL);
        if (cfg->saved_session) {
            SSL_SESSION_free(cfg->saved_session);
            cfg->saved_session = NULL;
        }
    }
    pthread_mutex_unlock(&g_tls_session_mu);
}

/* Forward decl: the #1978 reverse guard (a plaintext net handle reaching a
 * tls.* entry point RAISES) is defined with the I/O entry points further down,
 * but the inspection calls below are emitted earlier. */
static void zap_tls_require_tls(const void *c_);

/* ===================== #2019 peer / connection inspection ===================
 * Live-connection inspection of the negotiated peer certificate, protocol
 * version and cipher, plus the module-level PEM/DER helpers. This is NOT a
 * general X.509 parser (#773 keeps that out of `crypto`): every certificate
 * accessor here reads what the TLS handshake already validated for THIS
 * connection. The aggregate returns (getpeercert's 7-tuple, cipher's 3-tuple)
 * follow net's intermediate-handle discipline — a PRECISE GC struct whose
 * fields the lowerer reads back into a tuple via infallible getters, built last
 * with no park after (precise-Immix safety, the ZapDatagram pattern). */

/* SSL_get1_peer_certificate is the OpenSSL 3.0 canonical name (up-refs the
 * cert; the caller X509_free's). On 1.1.1 only the deprecated
 * SSL_get_peer_certificate exists — same contract. */
#if OPENSSL_VERSION_NUMBER < 0x30000000L
#define SSL_get1_peer_certificate SSL_get_peer_certificate
#endif

/* Render an X509_NAME as an RFC 2253 / RFC 4514 distinguished-name string
 * ("CN=example.com,O=Example,C=US"). Zap flattens CPython's nested RDN tuples
 * to one canonical string (recorded in PYTHON_DIFFERENCES). "" on any failure. */
static void *zap_tls_name_str(X509_NAME *name) {
    if (!name) {
        return zap_str_new("", 0);
    }
    BIO *bio = BIO_new(BIO_s_mem());
    if (!bio) {
        return zap_str_new("", 0);
    }
    void *out;
    if (X509_NAME_print_ex(bio, name, 0, XN_FLAG_RFC2253) < 0) {
        out = zap_str_new("", 0);
    } else {
        char *data = NULL;
        long len = BIO_get_mem_data(bio, &data);
        out = (data && len > 0) ? zap_str_new(data, (int64_t)len) : zap_str_new("", 0);
    }
    BIO_free(bio);
    return out;
}

/* Render an ASN1_TIME as its OpenSSL text form ("Jan  1 00:00:00 2025 GMT"),
 * the notBefore / notAfter representation CPython also surfaces. The input is
 * `const` across OpenSSL versions; cast is unnecessary. "" on failure. */
static void *zap_tls_asn1_time_str(const ASN1_TIME *t) {
    if (!t) {
        return zap_str_new("", 0);
    }
    BIO *bio = BIO_new(BIO_s_mem());
    if (!bio) {
        return zap_str_new("", 0);
    }
    void *out;
    if (ASN1_TIME_print(bio, t) != 1) {
        out = zap_str_new("", 0);
    } else {
        char *data = NULL;
        long len = BIO_get_mem_data(bio, &data);
        out = (data && len > 0) ? zap_str_new(data, (int64_t)len) : zap_str_new("", 0);
    }
    BIO_free(bio);
    return out;
}

/* Render a certificate's serial number as an uppercase hex string (CPython's
 * serialNumber field). "" on failure. */
static void *zap_tls_serial_str(X509 *cert) {
    ASN1_INTEGER *ser = X509_get_serialNumber(cert);
    if (!ser) {
        return zap_str_new("", 0);
    }
    BIGNUM *bn = ASN1_INTEGER_to_BN(ser, NULL);
    if (!bn) {
        return zap_str_new("", 0);
    }
    char *hex = BN_bn2hex(bn);
    BN_free(bn);
    if (!hex) {
        return zap_str_new("", 0);
    }
    void *out = zap_str_new(hex, (int64_t)strlen(hex));
    OPENSSL_free(hex);
    return out;
}

/* Build the ORDERED list[str] of subject alternative names, each tagged with
 * its kind: "DNS:example.com" / "IP:1.2.3.4" / "IP:::1". An ordered list (not a
 * dict/set) preserves the certificate's SAN order (#1066). Kinds other than DNS
 * and IP are skipped (the two the hostname/IP identity check uses). */
static void *zap_tls_san_list(X509 *cert) {
    void *out = zap_list_new();
    GENERAL_NAMES *sans =
        (GENERAL_NAMES *)X509_get_ext_d2i(cert, NID_subject_alt_name, NULL, NULL);
    if (!sans) {
        return out;
    }
    int n = sk_GENERAL_NAME_num(sans);
    for (int i = 0; i < n; i++) {
        GENERAL_NAME *gn = sk_GENERAL_NAME_value(sans, i);
        if (!gn) {
            continue;
        }
        if (gn->type == GEN_DNS) {
            const unsigned char *d = ASN1_STRING_get0_data(gn->d.dNSName);
            int l = ASN1_STRING_length(gn->d.dNSName);
            /* Skip an embedded NUL (a classic SAN spoofing vector) and names
             * that overflow the fixed entry buffer (RFC caps DNS at 253). */
            if (d && l > 0 && l < 254 && !memchr(d, '\0', (size_t)l)) {
                char e[260];
                memcpy(e, "DNS:", 4);
                memcpy(e + 4, d, (size_t)l);
                zap_list_push_ptr(out, zap_str_new(e, (int64_t)(l + 4)));
            }
        } else if (gn->type == GEN_IPADD) {
            const unsigned char *ip = ASN1_STRING_get0_data(gn->d.iPAddress);
            int l = ASN1_STRING_length(gn->d.iPAddress);
            char addr[INET6_ADDRSTRLEN];
            addr[0] = '\0';
            if (ip && l == 4) {
                inet_ntop(AF_INET, ip, addr, sizeof addr);
            } else if (ip && l == 16) {
                inet_ntop(AF_INET6, ip, addr, sizeof addr);
            }
            if (addr[0]) {
                char e[INET6_ADDRSTRLEN + 4];
                int al = snprintf(e, sizeof e, "IP:%s", addr);
                if (al > 0 && al < (int)sizeof e) {
                    zap_list_push_ptr(out, zap_str_new(e, (int64_t)al));
                }
            }
        }
    }
    GENERAL_NAMES_free(sans);
    return out;
}

/* The getpeercert 7-tuple intermediate (#2019): six traced string/list pointer
 * fields plus the scalar version, read back into
 * (subject, issuer, subject_alt_name, not_before, not_after, serial_number,
 *  version) by the lowerer. PRECISE over the six pointer offsets. */
typedef struct {
    ZapStr *subject;
    ZapStr *issuer;
    void *san; /* ZapList of str */
    ZapStr *not_before;
    ZapStr *not_after;
    ZapStr *serial;
    int64_t version;
} ZapPeerCert;

static const int32_t zap_off_peercert[] = {
    (int32_t)offsetof(ZapPeerCert, subject),    (int32_t)offsetof(ZapPeerCert, issuer),
    (int32_t)offsetof(ZapPeerCert, san),        (int32_t)offsetof(ZapPeerCert, not_before),
    (int32_t)offsetof(ZapPeerCert, not_after),  (int32_t)offsetof(ZapPeerCert, serial),
};
static const ZapTypeDesc zap_desc_peercert = {(int64_t)sizeof(ZapPeerCert), ZAP_TD_PRECISE, 6,
                                              zap_off_peercert};

/* tls.getpeercert(conn) -> (subject, issuer, subject_alt_name, not_before,
 * not_after, serial_number, version) (#2019). Drives the lazy handshake first
 * (#2010), rejects a plaintext/closed handle, and RAISES ValueError when the
 * peer presented no certificate (a server that requested none, or an anonymous
 * cipher) — CPython returns {} there, but a Zap tuple has no empty form, so the
 * caller must guard (recorded in PYTHON_DIFFERENCES). */
void *zap_tls_getpeercert(void *conn_) {
    ZapTls *t = (ZapTls *)conn_;
    zap_tls_require_tls(conn_);
    zap_tls_require_open(t, "getpeercert");
    zap_tls_require_handshake(t);
    X509 *cert = SSL_get1_peer_certificate(t->ssl);
    if (!cert) {
        zap_tls_value_error("tls: getpeercert: no peer certificate");
        return NULL;
    }
    /* Build the container first, NULL the traced fields, then fill each from a
     * fresh allocation stored immediately — no park after (the ZapDatagram
     * precise-Immix discipline). `cert` stays live until the last field. */
    ZapPeerCert *pc = (ZapPeerCert *)zap_obj(&zap_desc_peercert);
    pc->subject = NULL;
    pc->issuer = NULL;
    pc->san = NULL;
    pc->not_before = NULL;
    pc->not_after = NULL;
    pc->serial = NULL;
    pc->version = (int64_t)X509_get_version(cert) + 1; /* 0-based -> v1/v2/v3 */
    pc->subject = (ZapStr *)zap_tls_name_str(X509_get_subject_name(cert));
    pc->issuer = (ZapStr *)zap_tls_name_str(X509_get_issuer_name(cert));
    pc->san = zap_tls_san_list(cert);
    pc->not_before = (ZapStr *)zap_tls_asn1_time_str(X509_get0_notBefore(cert));
    pc->not_after = (ZapStr *)zap_tls_asn1_time_str(X509_get0_notAfter(cert));
    pc->serial = (ZapStr *)zap_tls_serial_str(cert);
    X509_free(cert);
    return pc;
}
void *zap_tls_pc_subject(void *p_) { return ((ZapPeerCert *)p_)->subject; }
void *zap_tls_pc_issuer(void *p_) { return ((ZapPeerCert *)p_)->issuer; }
void *zap_tls_pc_san(void *p_) { return ((ZapPeerCert *)p_)->san; }
void *zap_tls_pc_not_before(void *p_) { return ((ZapPeerCert *)p_)->not_before; }
void *zap_tls_pc_not_after(void *p_) { return ((ZapPeerCert *)p_)->not_after; }
void *zap_tls_pc_serial(void *p_) { return ((ZapPeerCert *)p_)->serial; }
int64_t zap_tls_pc_version(void *p_) { return ((ZapPeerCert *)p_)->version; }

/* tls.getpeercert_der(conn) -> bytes (#2019, CPython binary_form=True): the
 * peer certificate in DER. Empty bytes when the peer presented none (CPython
 * returns None; Zap bytes has no None form — recorded). */
void *zap_tls_getpeercert_der(void *conn_) {
    ZapTls *t = (ZapTls *)conn_;
    zap_tls_require_tls(conn_);
    zap_tls_require_open(t, "getpeercert_der");
    zap_tls_require_handshake(t);
    X509 *cert = SSL_get1_peer_certificate(t->ssl);
    if (!cert) {
        return zap_str_new("", 0);
    }
    unsigned char *der = NULL;
    int len = i2d_X509(cert, &der);
    X509_free(cert);
    if (len <= 0 || !der) {
        if (der) {
            OPENSSL_free(der);
        }
        zap_tls_ssl_panic("tls: getpeercert_der: DER encoding failed");
        return NULL;
    }
    void *out = zap_str_new((const char *)der, (int64_t)len);
    OPENSSL_free(der);
    return out;
}

/* tls.version(conn) -> str (#2019): the negotiated protocol ("TLSv1.3"), or ""
 * if no handshake has completed. */
void *zap_tls_version(void *conn_) {
    ZapTls *t = (ZapTls *)conn_;
    zap_tls_require_tls(conn_);
    zap_tls_require_open(t, "version");
    zap_tls_require_handshake(t);
    const char *v = SSL_get_version(t->ssl);
    return zap_str_new(v ? v : "", v ? (int64_t)strlen(v) : 0);
}

/* tls.cipher(conn) -> (name, protocol, bits) (#2019). The cipher intermediate:
 * two traced string fields + the scalar bit count. */
typedef struct {
    ZapStr *name;
    ZapStr *protocol;
    int64_t bits;
} ZapCipher;
static const int32_t zap_off_cipher[] = {
    (int32_t)offsetof(ZapCipher, name),
    (int32_t)offsetof(ZapCipher, protocol),
};
static const ZapTypeDesc zap_desc_cipher = {(int64_t)sizeof(ZapCipher), ZAP_TD_PRECISE, 2,
                                            zap_off_cipher};
void *zap_tls_cipher(void *conn_) {
    ZapTls *t = (ZapTls *)conn_;
    zap_tls_require_tls(conn_);
    zap_tls_require_open(t, "cipher");
    zap_tls_require_handshake(t);
    const SSL_CIPHER *c = SSL_get_current_cipher(t->ssl);
    const char *nm = c ? SSL_CIPHER_get_name(c) : "";
    const char *pv = c ? SSL_CIPHER_get_version(c) : "";
    int bits = 0;
    if (c) {
        (void)SSL_CIPHER_get_bits(c, &bits);
    }
    ZapCipher *out = (ZapCipher *)zap_obj(&zap_desc_cipher);
    out->name = NULL;
    out->protocol = NULL;
    out->bits = (int64_t)bits;
    out->name = (ZapStr *)zap_str_new(nm, (int64_t)strlen(nm));
    out->protocol = (ZapStr *)zap_str_new(pv, (int64_t)strlen(pv));
    return out;
}
void *zap_tls_cipher_name(void *c_) { return ((ZapCipher *)c_)->name; }
void *zap_tls_cipher_protocol(void *c_) { return ((ZapCipher *)c_)->protocol; }
int64_t zap_tls_cipher_bits(void *c_) { return ((ZapCipher *)c_)->bits; }

/* tls.session_reused(conn) -> bool (#2019/#2406): whether this handshake reused
 * a cached TLS session (an abbreviated handshake) rather than a full one. */
int64_t zap_tls_session_reused(void *conn_) {
    ZapTls *t = (ZapTls *)conn_;
    zap_tls_require_tls(conn_);
    zap_tls_require_open(t, "session_reused");
    zap_tls_require_handshake(t);
    return SSL_session_reused(t->ssl) ? 1 : 0;
}

/* tls.server_hostname(conn) -> str (#2019): the SNI name — on a client conn the
 * name sent in the dial, on a server conn the name the client requested. ""
 * when none (an IP-literal dial sends no SNI, or the client offered none). */
void *zap_tls_server_hostname(void *conn_) {
    ZapTls *t = (ZapTls *)conn_;
    zap_tls_require_tls(conn_);
    zap_tls_require_open(t, "server_hostname");
    zap_tls_require_handshake(t);
    const char *h = SSL_get_servername(t->ssl, TLSEXT_NAMETYPE_host_name);
    return zap_str_new(h ? h : "", h ? (int64_t)strlen(h) : 0);
}

/* tls.get_verified_chain(conn) -> list[str] (#2019): the verified peer
 * certificate chain as PEM strings, leaf first. Empty list on a connection
 * where verification was off / no chain is retained. Mirrors get_ca_certs'
 * PEM-list build. */
void *zap_tls_get_verified_chain(void *conn_) {
    ZapTls *t = (ZapTls *)conn_;
    zap_tls_require_tls(conn_);
    zap_tls_require_open(t, "get_verified_chain");
    zap_tls_require_handshake(t);
    void *out = zap_list_new();
    STACK_OF(X509) *chain = SSL_get0_verified_chain(t->ssl);
    int n = chain ? sk_X509_num(chain) : 0;
    for (int i = 0; i < n; i++) {
        X509 *x = sk_X509_value(chain, i);
        BIO *bio = BIO_new(BIO_s_mem());
        if (!bio) {
            continue;
        }
        if (x && PEM_write_bio_X509(bio, x) == 1) {
            char *data = NULL;
            long len = BIO_get_mem_data(bio, &data);
            if (data && len > 0) {
                zap_list_push_ptr(out, zap_str_new(data, (int64_t)len));
            }
        }
        BIO_free(bio);
    }
    return out;
}

/* tls.DER_cert_to_PEM_cert(der) -> str (#2019): one DER certificate re-encoded
 * as PEM text. ValueError on malformed DER. */
void *zap_tls_der_to_pem(void *der_) {
    const ZapStr *der = (const ZapStr *)der_;
    const unsigned char *p = (const unsigned char *)der->data;
    X509 *cert = d2i_X509(NULL, &p, (long)der->len);
    if (!cert) {
        zap_tls_value_error("tls: DER_cert_to_PEM_cert: invalid DER certificate");
        return NULL;
    }
    BIO *bio = BIO_new(BIO_s_mem());
    if (!bio || PEM_write_bio_X509(bio, cert) != 1) {
        if (bio) {
            BIO_free(bio);
        }
        X509_free(cert);
        zap_tls_ssl_panic("tls: DER_cert_to_PEM_cert: PEM encoding failed");
        return NULL;
    }
    char *data = NULL;
    long len = BIO_get_mem_data(bio, &data);
    void *out = (data && len > 0) ? zap_str_new(data, (int64_t)len) : zap_str_new("", 0);
    BIO_free(bio);
    X509_free(cert);
    return out;
}

/* tls.PEM_cert_to_DER_cert(pem) -> bytes (#2019): the first certificate in a
 * PEM string as DER. ValueError on a malformed/absent PEM certificate. */
void *zap_tls_pem_to_der(void *pem_) {
    const ZapStr *pem = (const ZapStr *)pem_;
    BIO *bio = BIO_new_mem_buf(pem->data, (int)pem->len);
    if (!bio) {
        zap_net_panic("tls: out of memory");
        return NULL;
    }
    X509 *cert = PEM_read_bio_X509(bio, NULL, NULL, NULL);
    BIO_free(bio);
    if (!cert) {
        zap_tls_value_error("tls: PEM_cert_to_DER_cert: invalid PEM certificate");
        return NULL;
    }
    unsigned char *der = NULL;
    int len = i2d_X509(cert, &der);
    X509_free(cert);
    if (len <= 0 || !der) {
        if (der) {
            OPENSSL_free(der);
        }
        zap_tls_ssl_panic("tls: PEM_cert_to_DER_cert: DER encoding failed");
        return NULL;
    }
    void *out = zap_str_new((const char *)der, (int64_t)len);
    OPENSSL_free(der);
    return out;
}

/* Days from the civil date to 1970-01-01 (Howard Hinnant's algorithm). Portable
 * and timezone-free, so tls.cert_time_to_seconds needs no timegm (absent on
 * Windows) / strptime. `m` is 1..12. */
static int64_t zap_tls_days_from_civil(int64_t y, unsigned m, unsigned d) {
    y -= (m <= 2);
    int64_t era = (y >= 0 ? y : y - 399) / 400;
    unsigned yoe = (unsigned)(y - era * 400);
    unsigned doy = (153u * (m + (m > 2 ? -3u : 9u)) + 2u) / 5u + d - 1u;
    unsigned doe = yoe * 365u + yoe / 4u - yoe / 100u + doy;
    return era * 146097 + (int64_t)doe - 719468;
}

/* tls.cert_time_to_seconds(s) -> int (#2019): parse a certificate time string
 * ("Jan  1 00:00:00 2025 GMT", the getpeercert notBefore/notAfter form) to Unix
 * seconds (UTC). ValueError on an unparseable string. */
int64_t zap_tls_cert_time_to_seconds(void *s_) {
    const ZapStr *s = (const ZapStr *)s_;
    char buf[64];
    if (s->len <= 0 || s->len >= (int64_t)sizeof buf) {
        zap_tls_value_error("tls: cert_time_to_seconds: invalid time string");
        return 0;
    }
    memcpy(buf, s->data, (size_t)s->len);
    buf[s->len] = '\0';
    char mon[8] = {0};
    int day = 0, hh = 0, mm = 0, ss = 0, year = 0;
    /* %3s %d absorbs the two-space single-digit-day padding OpenSSL emits. */
    if (sscanf(buf, "%3s %d %d:%d:%d %d", mon, &day, &hh, &mm, &ss, &year) != 6) {
        zap_tls_value_error("tls: cert_time_to_seconds: unparseable time string");
        return 0;
    }
    static const char *months = "JanFebMarAprMayJunJulAugSepOctNovDec";
    const char *pos = strstr(months, mon);
    if (!pos || ((pos - months) % 3) != 0 || strlen(mon) != 3) {
        zap_tls_value_error("tls: cert_time_to_seconds: unrecognized month");
        return 0;
    }
    if (day < 1 || day > 31 || hh < 0 || hh > 23 || mm < 0 || mm > 59 || ss < 0 || ss > 60) {
        zap_tls_value_error("tls: cert_time_to_seconds: time field out of range");
        return 0;
    }
    unsigned month = (unsigned)((pos - months) / 3) + 1u;
    int64_t days = zap_tls_days_from_civil(year, month, (unsigned)day);
    return days * 86400 + (int64_t)hh * 3600 + (int64_t)mm * 60 + ss;
}

/* tls.get_server_certificate(host, port, timeout) -> str (#2019): dial
 * host:port WITHOUT verification (this is a probe — like CPython's
 * ssl.get_server_certificate, which does not verify) and return the server's
 * leaf certificate as PEM. `timeout` ms (0 = none) bounds the connect +
 * handshake. No GC handle is built across the dial's parks; the PEM string is
 * the last allocation. */
void *zap_tls_get_server_certificate(void *host_, int64_t port, int64_t timeout_ms) {
    int64_t deadline_ns = timeout_ms > 0 ? zap_deadline_after_ms(timeout_ms) : 0;
    SSL_CTX *ctx = NULL;
    int fd = -1;
    void *pd = NULL;
    SSL *ssl = zap_tls_dial_raw(host_, port, 0, deadline_ns, &ctx, &fd, &pd);
    X509 *cert = SSL_get1_peer_certificate(ssl);
    if (!cert) {
        SSL_free(ssl);
        SSL_CTX_free(ctx);
        zap_sock_shutdown(fd, pd);
        zap_tls_ssl_panic("tls: get_server_certificate: server presented no certificate");
        return NULL;
    }
    BIO *bio = BIO_new(BIO_s_mem());
    if (!bio || PEM_write_bio_X509(bio, cert) != 1) {
        if (bio) {
            BIO_free(bio);
        }
        X509_free(cert);
        SSL_free(ssl);
        SSL_CTX_free(ctx);
        zap_sock_shutdown(fd, pd);
        zap_tls_ssl_panic("tls: get_server_certificate: PEM encoding failed");
        return NULL;
    }
    char *data = NULL;
    long len = BIO_get_mem_data(bio, &data);
    void *out = (data && len > 0) ? zap_str_new(data, (int64_t)len) : zap_str_new("", 0);
    BIO_free(bio);
    X509_free(cert);
    SSL_free(ssl);
    SSL_CTX_free(ctx);
    zap_sock_shutdown(fd, pd);
    return out;
}

/* Write all `len` bytes of `data` over `ssl`, parking on WANT_*. `data` is
 * caller-owned (GC-free) scratch that survives the parks. Returns 0 on success,
 * -1 on error. Shared by tls.send and the https client transport. */
static int zap_tls_write_all(SSL *ssl, int fd, void *pd, const char *data, size_t len) {
    size_t off = 0;
    int initial = zap_io_status(pd, 0);
    if (initial) return initial == -3 ? -4 : -5;
    while (off < len) {
        int status = zap_io_status(pd, 0);
        if (status) return status == -3 ? -4 : -5;
        size_t chunk = len - off;
        if (chunk > (1u << 20)) {
            chunk = 1u << 20; /* keep within SSL_write's int count */
        }
        ERR_clear_error(); /* #2009: empty the error queue before the op */
        int r = SSL_write(ssl, data + off, (int)chunk);
        if (r > 0) {
            off += (size_t)r;
            continue;
        }
        int action = zap_tls_want(ssl, r, fd, pd);
        if (action != 0) return action;
    }
    return 0;
}

/* #1978 (reverse guard): the `tls.*` I/O entry points must REFUSE a plaintext
 * net handle. `ZapSock` and `ZapTls` share the leading `kind` tag, so a plain
 * handle reaching `tls.send` / `tls.recv` / `tls.close_conn` would be cast to
 * `ZapTls` and read an `SSL *` from beyond the `ZapSock` fields (OOB) — then
 * drive OpenSSL on garbage. The typed handles (#1977) already make
 * `tls.send(net_handle)` a compile error for statically-typed code; this is the
 * runtime guard for the erased paths. The plaintext path is `net.send` / etc. */
static void zap_tls_require_tls(const void *c_) {
    if (((const ZapConnHdr *)c_)->kind != ZAP_CONN_TLS) {
        zap_panic_typed(
            ZAP_EXC_VALUE_ERROR,
            zap_str_new("tls: this call requires a TLS connection; use net.*",
                        sizeof("tls: this call requires a TLS connection; use net.*") - 1));
    }
}

/* #2017: after SSL_read returns <= 0 with a non-WANT error, decide whether it is
 * END OF STREAM to report as an empty read (CPython's default
 * suppress_ragged_eofs=True) or a genuine failure to RAISE. A clean close
 * (SSL_ERROR_ZERO_RETURN = close_notify) and an UNCLEAN close (the peer shut TCP
 * without close_notify) are end of stream; a received fatal TLS alert or any
 * other protocol error is NOT — so e.g. a server rejecting the client
 * certificate (a certificate_required alert that, in TLS 1.3, surfaces on the
 * first read after a client-side handshake success) raises rather than looking
 * like an empty read. On OpenSSL 3.0 an unclean EOF is SSL_ERROR_SSL with reason
 * SSL_R_UNEXPECTED_EOF_WHILE_READING; on 1.1.1 it is SSL_ERROR_SYSCALL with no
 * TLS alert queued. The caller clears the error queue before the op (#2009), so
 * ERR_peek_error reflects only this op. Returns 1 for end of stream, 0 to raise.
 * NOTE: `SSL_read` returning 0 is deliberately NOT treated as EOF on its own — a
 * fatal alert can also return 0, and conflating them swallowed an mTLS rejection
 * (collector/timing-dependent, caught on the gc-boehm leg). */
static int zap_tls_read_is_eof(int ssl_err) {
    if (ssl_err == SSL_ERROR_ZERO_RETURN) {
        return 1;
    }
    if (ssl_err == SSL_ERROR_SYSCALL) {
        return ERR_peek_error() == 0; /* transport EOF with no TLS alert (1.1.1) */
    }
#ifdef SSL_R_UNEXPECTED_EOF_WHILE_READING
    if (ssl_err == SSL_ERROR_SSL &&
        ERR_GET_REASON(ERR_peek_error()) == SSL_R_UNEXPECTED_EOF_WHILE_READING) {
        return 1; /* OpenSSL 3.0 unclean EOF */
    }
#endif
    return 0; /* fatal alert / protocol error -> raise */
}

/* tls.send(conn, data) -> int64 plaintext bytes written. Payload copied to
 * malloc scratch first so no GC pointer is held across the write parks. */
int64_t zap_tls_send(void *t_, void *data_) {
    zap_tls_require_tls(t_); /* #1978: refuse a plain net handle (would read SSL* OOB) */
    ZapTls *t = (ZapTls *)t_;
    zap_tls_require_open(t, "send"); /* #2012: closed conn -> OSError(EBADF), not SSL_write(NULL) */
    zap_tls_require_handshake(t); /* #2010: run a deferred server handshake first */
    int fd = t->fd;
    void *pd = t->pd;
    SSL *ssl = t->ssl;
    int status = zap_io_status(pd, 0);
    if (status) { zap_io_panic(status, "net: send failed"); return 0; }
    const ZapStr *data = (const ZapStr *)data_;
    size_t len = (size_t)(data->len < 0 ? 0 : data->len);
    char *scratch = (char *)malloc(len + 1);
    if (!scratch) {
        zap_net_panic("tls: out of memory");
        return 0;
    }
    if (len > 0) {
        memcpy(scratch, data->data, len);
    }
    int rc = zap_tls_write_all(ssl, fd, pd, scratch, len);
    free(scratch);
    if (rc < 0) {
        zap_io_panic(rc == -4 ? -3 : rc == -5 ? -2 : -1, "tls: send failed");
        return 0;
    }
    return (int64_t)len;
}

/* tls.recv(conn, n) -> str: up to `n` decrypted bytes (one readiness-gated
 * read); an empty str on a clean peer shutdown or close. Scratch is malloc (it
 * lives across the parks); the result is copied into a GC str at the end. */
void *zap_tls_recv(void *t_, int64_t n) {
    zap_tls_require_tls(t_); /* #1978: refuse a plain net handle (would read SSL* OOB) */
    ZapTls *t = (ZapTls *)t_;
    zap_tls_require_open(t, "recv"); /* #2012: closed conn -> OSError(EBADF), not SSL_read(NULL) */
    zap_tls_require_handshake(t); /* #2010: run a deferred server handshake first */
    int fd = t->fd;
    void *pd = t->pd;
    SSL *ssl = t->ssl;
    /* Honor the per-conn read deadline on the raw TLS read path (I#566): the
     * per-park timeout (set_read_timeout) and the whole-op deadline
     * (set_read_deadline, I#567) both bound the parks here, exactly as they do for
     * plaintext `net.recv` and `http.read_request`. The WANT_* handling is inlined
     * (rather than via `zap_tls_want`, which hardcodes an unbounded park and whose
     * -2 return means a protocol error) so a timed-out park is told apart from a
     * protocol error and turned into a catchable TimeoutError. */
    /* #1984: compose the read-specific timeout with the unified net.set_timeout
     * (nearer nonzero wins), exactly as plaintext net.recv does. */
    int64_t timeout_ms = zap_net_timeout_min(t->read_timeout_ms, t->timeout_ms);
    int64_t whole_deadline_ns =
        (t->read_deadline_ms > 0) ? zap_deadline_after_ms(t->read_deadline_ms) : 0;
    if (n < 0) {
        /* #2017: a negative size is a ValueError (CPython recv(-1)), not a silent
         * empty read. recv(c, 0) returns an empty str, as CPython's recv(0). */
        zap_panic_typed(
            ZAP_EXC_VALUE_ERROR,
            zap_str_new("tls: recv size must be non-negative",
                        sizeof("tls: recv size must be non-negative") - 1));
        return NULL;
    }
    if (n == 0) {
        return zap_str_new("", 0);
    }
    if (n > (1 << 30)) {
        n = 1 << 30; /* SSL_read's count is an int; keep it positive */
    }
    int initial = zap_io_status(pd, whole_deadline_ns);
    if (initial) { zap_io_panic(initial, "net: recv failed"); return NULL; }
    char *buf = (char *)malloc((size_t)n + 1);
    if (!buf) {
        zap_net_panic("tls: out of memory");
        return NULL;
    }
    ssize_t got = 0;
    for (;;) {
        int status = zap_io_status(pd, whole_deadline_ns);
        if (status) { free(buf); zap_io_panic(status, "tls: recv failed"); return NULL; }
        ERR_clear_error(); /* #2009: empty the error queue before the op */
        int r = SSL_read(ssl, buf, (int)n);
        if (r > 0) {
            got = r;
            break;
        }
        int e = SSL_get_error(ssl, r);
        if (e == SSL_ERROR_WANT_READ || e == SSL_ERROR_WANT_WRITE) {
            int mode = (e == SSL_ERROR_WANT_WRITE) ? ZAP_POLL_WRITE : ZAP_POLL_READ;
            int p = zap_sock_park2(fd, pd, mode, timeout_ms, whole_deadline_ns);
            if (p == -2 || p == -3) {
                free(buf);
                zap_io_panic(p, "tls: recv failed"); /* read deadline elapsed -> TimeoutError */
                return NULL;
            }
            if (p < 0) {
                got = 0; /* closed under us -> EOF */
                break;
            }
            continue; /* parked -> ready, retry SSL_read */
        }
        /* #2017: a clean close (close_notify) or an unclean TCP EOF reads as ""
         * (suppress_ragged_eofs); a fatal TLS alert / protocol error raises. */
        if (zap_tls_read_is_eof(e)) {
            got = 0;
            break;
        }
        free(buf);
        zap_io_panic(-1, "tls: recv failed");
        return NULL;
    }
    void *out = zap_str_new(buf, (int64_t)got);
    free(buf);
    zap_check_cancel();
    return out;
}

/* #2017: the TLS fill behind the unified net.Reader. One readiness-gated
 * SSL_read of up to `cap` decrypted bytes into `dst`, parking on WANT_* with the
 * conn's own read-timeout / deadline budget (as zap_tls_recv). Returns bytes
 * read (>0), 0 at end of stream — a clean close_notify OR an unclean TCP close
 * (the suppress_ragged_eofs default) — and raises on a genuine protocol /
 * syscall error. `conn` is a ZapTls (the reader only reaches here when the
 * shared kind tag is ZAP_CONN_TLS). Called from zap_net_reader_pull. */
int64_t zap_tls_reader_fill(void *conn, char *dst, int64_t cap) {
    ZapTls *t = (ZapTls *)conn;
    zap_tls_require_open(t, "read");
    zap_tls_require_handshake(t); /* #2010: run a deferred server handshake first */
    int fd = t->fd;
    void *pd = t->pd;
    SSL *ssl = t->ssl;
    int64_t timeout_ms = zap_net_timeout_min(t->read_timeout_ms, t->timeout_ms);
    int64_t whole_deadline_ns =
        (t->read_deadline_ms > 0) ? zap_deadline_after_ms(t->read_deadline_ms) : 0;
    if (cap <= 0) {
        return 0;
    }
    if (cap > (1 << 30)) {
        cap = 1 << 30;
    }
    for (;;) {
        int status = zap_io_status(pd, whole_deadline_ns);
        if (status) {
            zap_io_panic(status, "tls: read failed");
            return 0;
        }
        ERR_clear_error(); /* #2009: empty the error queue before the op */
        int r = SSL_read(ssl, dst, (int)cap);
        if (r > 0) {
            return (int64_t)r;
        }
        int e = SSL_get_error(ssl, r);
        if (e == SSL_ERROR_WANT_READ || e == SSL_ERROR_WANT_WRITE) {
            int mode = (e == SSL_ERROR_WANT_WRITE) ? ZAP_POLL_WRITE : ZAP_POLL_READ;
            int p = zap_sock_park2(fd, pd, mode, timeout_ms, whole_deadline_ns);
            if (p == -2 || p == -3) {
                zap_io_panic(p, "tls: read failed"); /* deadline -> TimeoutError */
                return 0;
            }
            if (p < 0) {
                return 0; /* closed under us -> EOF */
            }
            continue;
        }
        if (zap_tls_read_is_eof(e)) {
            return 0; /* end of stream (clean or unclean EOF), #2017 */
        }
        zap_io_panic(-1, "tls: read failed");
        return 0;
    }
}

/* tls.reader(conn) -> net.Reader (#2017): a buffered reader over a TLS
 * connection, consumed by net.readline / net.read_exact exactly as a plaintext
 * net.reader (the "same reader as net"). The reader is the SAME ZapNetReader
 * (defined in net_http.inc.c); its pull dispatches on the conn kind, so this
 * just type-checks the handle and builds the reader over the TLS conn. */
void *zap_tls_reader(void *conn) {
    zap_tls_require_tls(conn);
    zap_tls_require_open((const ZapTls *)conn, "reader");
    ZapNetReader *r = (ZapNetReader *)zap_obj(&zap_desc_reader);
    r->sock = NULL; /* PRECISE: init the traced field before any GC-triggering call */
    r->buf = NULL;
    r->cap = 0;
    r->start = 0;
    r->end = 0;
    r->eof = 0;
    r->sock = (ZapSock *)conn; /* a ZapTls*, read back via the shared kind tag */
    zap_gc_register_finalizer(r, zap_net_reader_finalize, NULL);
    return r;
}

/* tls.close_conn(conn). Sends a close_notify (best-effort, single pass — does
 * not park for the peer's), frees the OpenSSL session + context and the socket.
 * Idempotent: a second close is a no-op. */
void zap_tls_close(void *t_) {
    zap_tls_require_tls(t_); /* #1978: refuse a plain net handle (use net.close_conn) */
    ZapTls *t = (ZapTls *)t_;
    if (t->ssl) {
        ERR_clear_error(); /* #2009: empty the error queue before the op */
        SSL_shutdown(t->ssl);
        SSL_free(t->ssl); /* BIO_NOCLOSE: does not close the fd */
        t->ssl = NULL;
    }
    if (t->ctx) {
        SSL_CTX_free(t->ctx);
        t->ctx = NULL;
    }
    if (t->fd >= 0) {
        zap_sock_shutdown(t->fd, t->pd);
        t->pd = NULL;
        t->fd = -1;
    }
}

/* Forward decl: the server-side handshake helper is defined with the TLS
 * server surface further down, but wrap_socket (a server upgrade) is emitted
 * here. */
static SSL *zap_tls_server_handshake(int cfd, void *cpd, SSL_CTX *ctx);

/* ================== #2026 connection upgrade (wrap_socket / unwrap) =========
 * Upgrade an already-connected plaintext net.Socket to a tls.Conn in place (the
 * STARTTLS / proxy-CONNECT / connect-one-name-verify-another pattern), and the
 * reverse. The socket's fd/pd are pulled into the TLS handle and the old
 * net.Socket is POISONED — its kind is flipped to ZAP_CONN_TLS so any later
 * net.* use raises via the #1978 guard (zap_net_require_plain), and its fd is
 * invalidated so the #2397 finalizer never closes the live descriptor. The
 * socket's read/write timeouts carry over. wrap_socket takes a RAW net.Socket
 * (no buffered net.reader), so there is no Zap-level plaintext buffer to carry
 * into the TLS session; any bytes a net.reader already consumed off this socket
 * would be stranded — do not wrap a socket whose reader buffered data. */

/* Shared body of the client/server socket upgrade. Validates first (so a bad
 * request leaves the socket untouched), THEN poisons the old handle and runs
 * the handshake over the fd. `ext_ctx` is the caller's SSL_CTX (NULL only on
 * the default client path); the new conn takes its own ref. `server_side`
 * selects the server handshake (ext_ctx required). On a handshake failure the
 * fd is torn down inside the helpers / here and the error raised. */
static void *zap_tls_wrap_impl(void *sock_, SSL_CTX *ext_ctx, void *host_, int server_side,
                               int64_t timeout_ms) {
    zap_net_require_plain(sock_); /* must be a plaintext net.Socket, not a tls handle */
    ZapSock *s = (ZapSock *)sock_;
    if (!ZAP_FD_VALID(s->fd)) {
        ZapException *exc = (ZapException *)zap_exception_new(
            ZAP_EXC_OS_ERROR, zap_str_new("tls: wrap_socket on a closed socket",
                                          sizeof("tls: wrap_socket on a closed socket") - 1));
        exc->os_errno = EBADF;
        zap_raise(exc);
        return NULL;
    }
    /* Validate the request against the socket BEFORE consuming it. */
    char hz[256];
    int verify = 0;
    if (server_side) {
        if (!ext_ctx) {
            zap_tls_value_error("tls: wrap_socket: a server upgrade requires a server context");
            return NULL;
        }
        ZapTlsCfg *cfg = zap_tls_cfg(ext_ctx);
        if (cfg && cfg->role != 1) {
            zap_tls_value_error(
                "tls: wrap_socket: server_side=True requires a server context "
                "(build it with create_default_context(tls.PURPOSE_CLIENT_AUTH))");
            return NULL;
        }
    } else {
        const ZapStr *host = (const ZapStr *)host_;
        if (ext_ctx) {
            ZapTlsCfg *cfg = zap_tls_cfg(ext_ctx);
            if (cfg && cfg->role == 1) {
                zap_tls_value_error(
                    "tls: wrap_socket: a client upgrade requires a client context "
                    "(got a server context)");
                return NULL;
            }
            /* Identity check applies only when a hostname is supplied; the chain
             * verify mode lives on the context. */
            verify = (cfg ? cfg->check_hostname : 1) && host->len > 0;
        } else {
            if (host->len <= 0) {
                zap_tls_value_error(
                    "tls: wrap_socket: a client upgrade needs server_hostname or ctx");
                return NULL;
            }
            verify = 1; /* default client path: chain + hostname against server_hostname */
        }
        if (host->len > 0) {
            if (host->len >= (int64_t)sizeof(hz) || memchr(host->data, '\0', (size_t)host->len)) {
                zap_tls_value_error("tls: wrap_socket: invalid server_hostname");
                return NULL;
            }
            memcpy(hz, host->data, (size_t)host->len);
            hz[host->len] = '\0';
        } else {
            hz[0] = '\0';
        }
    }

    int fd = (int)s->fd;
    void *pd = s->pd;
    int64_t rt = s->read_timeout_ms;
    int64_t rd = s->read_deadline_ms;
    int64_t tt = s->timeout_ms;
    int64_t deadline_ns = timeout_ms > 0 ? zap_deadline_after_ms(timeout_ms) : 0;
    /* Poison the old handle up front: the ZapTls below owns fd/pd now, and any
     * net.* on the stale socket must raise rather than touch the raw TLS stream
     * (#1978). Done before the handshake can park/raise so a failure path still
     * leaves it poisoned (its fd handed on, never double-closed). */
    s->kind = ZAP_CONN_TLS;
    zap_sock_detach(s);

    SSL *ssl;
    SSL_CTX *conn_ctx;
    if (server_side) {
        SSL_CTX_up_ref(ext_ctx); /* the conn's own ref, released by tls.close_conn */
        ssl = zap_tls_server_handshake(fd, pd, ext_ctx);
        if (!ssl) {
            SSL_CTX_free(ext_ctx); /* undo the up-ref for this failed conn */
            zap_sock_shutdown(fd, pd);
            zap_tls_ssl_panic("tls: wrap_socket: server handshake failed");
            return NULL;
        }
        conn_ctx = ext_ctx;
    } else {
        /* Client handshake over the already-open fd, SNI/verify host = hz
         * (reuses the proxy-tunnel path). Frees fd/pd + the ctx ref and raises
         * on failure. */
        conn_ctx = NULL;
        ssl = zap_tls_handshake_over_fd(hz, fd, pd, verify, deadline_ns, ext_ctx, &conn_ctx);
    }
    ZapTls *t = (ZapTls *)zap_obj(&zap_desc_tls);
    t->kind = ZAP_CONN_TLS; /* ATOMIC objects are not zeroed; init explicitly. */
    t->fd = fd;
    t->pd = pd;
    t->read_timeout_ms = rt; /* #2026: carry the socket's timeouts across the upgrade */
    t->read_deadline_ms = rd;
    t->timeout_ms = tt;
    t->ssl = ssl;
    t->ctx = conn_ctx;
    t->pending_accept = 0; /* wrap_socket handshakes eagerly (both sides) */
    t->handshake_timeout_ms = 0;
    zap_gc_register_finalizer(t, zap_tls_conn_finalize, NULL); /* #2012 */
    return t;
}

/* tls.wrap_socket(sock, server_hostname, server_side, timeout) -> tls.Conn
 * (#2026): the default-context upgrade (no caller context). A client upgrade
 * verifies against the system trust store + `server_hostname`; `server_side` is
 * rejected (a server upgrade needs a context). */
void *zap_tls_wrap_socket(void *sock_, void *host_, int64_t server_side, int64_t timeout_ms) {
    return zap_tls_wrap_impl(sock_, NULL, host_, (int)server_side, timeout_ms);
}

/* tls.wrap_socket(sock, ctx=, server_hostname=, server_side=, timeout=) ->
 * tls.Conn (#2026): the upgrade over a caller-supplied context. A client
 * context dials with its trust config; a server context (server_side=True)
 * presents its cert/key. */
void *zap_tls_wrap_socket_ctx(void *sock_, void *ctx_, void *host_, int64_t server_side,
                              int64_t timeout_ms) {
    ZapTlsCtx *c = (ZapTlsCtx *)ctx_;
    if (!c->ctx) {
        zap_net_panic("tls: wrap_socket: context is not initialized");
        return NULL;
    }
    return zap_tls_wrap_impl(sock_, c->ctx, host_, (int)server_side, timeout_ms);
}

/* tls.unwrap(conn) -> net.Socket (#2026): the reverse of wrap_socket. Sends a
 * best-effort close_notify (non-parking — a single attempt, WANT ignored), then
 * hands the SAME fd + netpoller desc back as a plaintext net.Socket, carrying
 * the timeouts. The tls.Conn is POISONED (fd invalidated, SSL freed) so any
 * later tls.* raises OSError(EBADF) via the closed-handle guard and its
 * finalizer skips the handed-off fd. A deferred server handshake is completed
 * first (so the TLS session is well-formed before teardown). */
void *zap_tls_unwrap(void *conn_) {
    zap_tls_require_tls(conn_); /* #1978: refuse a plain net handle */
    ZapTls *t = (ZapTls *)conn_;
    zap_tls_require_open(t, "unwrap");
    zap_tls_require_handshake(t); /* #2010: finish a deferred handshake first */
    int fd = t->fd;
    void *pd = t->pd;
    int64_t rt = t->read_timeout_ms;
    int64_t rd = t->read_deadline_ms;
    int64_t tt = t->timeout_ms;
    if (t->ssl) {
        ERR_clear_error(); /* #2009: empty the error queue before the op */
        SSL_shutdown(t->ssl); /* best-effort close_notify; does not wait for the peer's */
        SSL_free(t->ssl);     /* BIO_NOCLOSE: leaves the fd open for the net.Socket */
        t->ssl = NULL;
    }
    if (t->ctx) {
        SSL_CTX_free(t->ctx);
        t->ctx = NULL;
    }
    /* Poison the tls handle: the fd is handed to the new ZapSock, so the #2012
     * closed-handle guard raises on any later tls.* and the conn finalizer skips
     * the now-invalid fd. */
    t->fd = -1;
    t->pd = NULL;
    /* Build the plaintext socket over the SAME fd/pd (reuse the poller desc — do
     * NOT re-register, which would open a second desc for one fd). */
    ZapSock *sock = (ZapSock *)zap_obj(&zap_desc_sock);
    sock->kind = ZAP_CONN_PLAIN; /* ATOMIC objects are not zeroed; init explicitly. */
    sock->fd = (zap_fd_t)fd;
    sock->pd = pd;
    sock->read_timeout_ms = rt;
    sock->read_deadline_ms = rd;
    sock->family = AF_UNSPEC;
    sock->ka_idle_ms = 0;
    sock->ka_intvl_ms = 0;
    sock->timeout_ms = tt;
    zap_gc_register_finalizer(sock, zap_net_sock_finalize, NULL); /* #2397 */
    return sock;
}

/* ================ #2026 wrap_bio / SSLObject (memory transport) =============
 * TLS over a caller-driven transport instead of a socket fd: two in-memory BIOs
 * carry the ciphertext (incoming = peer->us, outgoing = us->peer) and an SSL
 * engine runs the handshake / records over them. The caller pumps the BIOs
 * (membio_write the bytes it received off its transport, membio_read the bytes
 * to send) and retries on tls.SSLWantReadError / tls.SSLWantWriteError. Mirrors
 * CPython's ssl.MemoryBIO + SSLObject. There is no fd and no netpoller park: the
 * engine never blocks, it signals "need more incoming / drain outgoing" by
 * raising, so the caller drives the I/O. */

/* A memory BIO buffer (tls.MemBio): a GC wrapper over an OpenSSL mem BIO. */
typedef struct {
    BIO *bio;
} ZapMemBio;
static void zap_tls_membio_finalize(void *obj, void *cd) {
    (void)cd;
    ZapMemBio *b = (ZapMemBio *)obj;
    if (b->bio) {
        BIO_free(b->bio); /* drops the wrapper's ref; SSL_set_bio up_ref'd its own */
        b->bio = NULL;
    }
}
static const ZapTypeDesc zap_desc_membio = {(int64_t)sizeof(ZapMemBio), ZAP_TD_ATOMIC, 0, NULL};

/* A TLS engine over two memory BIOs (tls.SSLObject). */
typedef struct {
    SSL *ssl;
    SSL_CTX *ctx;
} ZapSSLObject;
static void zap_tls_sslobject_finalize(void *obj, void *cd) {
    (void)cd;
    ZapSSLObject *o = (ZapSSLObject *)obj;
    if (o->ssl) {
        SSL_free(o->ssl); /* drops the SSL's ref on each BIO (the wrappers keep theirs) */
        o->ssl = NULL;
    }
    if (o->ctx) {
        SSL_CTX_free(o->ctx);
        o->ctx = NULL;
    }
}
static const ZapTypeDesc zap_desc_sslobject = {(int64_t)sizeof(ZapSSLObject), ZAP_TD_ATOMIC, 0,
                                               NULL};

/* The want-more signals: raised when the memory-BIO engine cannot progress
 * until the caller feeds incoming ciphertext (read) or drains the outgoing
 * ciphertext (write). Both ⊂ tls.SSLError. */
static void zap_tls_want_read_raise(void) {
    zap_raise((ZapException *)zap_exception_new(
        ZAP_EXC_SSL_WANT_READ_ERROR,
        zap_str_new("tls: want read (feed more incoming ciphertext, then retry)",
                    sizeof("tls: want read (feed more incoming ciphertext, then retry)") - 1)));
}
static void zap_tls_want_write_raise(void) {
    zap_raise((ZapException *)zap_exception_new(
        ZAP_EXC_SSL_WANT_WRITE_ERROR,
        zap_str_new("tls: want write (drain outgoing ciphertext, then retry)",
                    sizeof("tls: want write (drain outgoing ciphertext, then retry)") - 1)));
}

/* A sane cap on a single membio_read / obj_read request so the `int` count
 * passed to BIO_read / SSL_read never overflows. */
#define ZAP_TLS_MEM_READ_CAP (1 << 30)

/* tls.membio() -> tls.MemBio (#2026): a fresh in-memory BIO. Its empty-read
 * behavior starts as "retry" (-1), so a read before any write signals want; a
 * later membio_write_eof flips it to report EOF. */
void *zap_tls_membio(void) {
    BIO *bio = BIO_new(BIO_s_mem());
    if (!bio) {
        zap_net_panic("tls: membio: out of memory");
        return NULL;
    }
    BIO_set_mem_eof_return(bio, -1); /* empty read => retry, not EOF, until write_eof */
    ZapMemBio *b = (ZapMemBio *)zap_obj(&zap_desc_membio);
    b->bio = bio;
    zap_gc_register_finalizer(b, zap_tls_membio_finalize, NULL);
    return b;
}

/* tls.membio_write(bio, data) -> int (#2026): append ciphertext/plaintext bytes
 * to the BIO, returning the count written. */
int64_t zap_tls_membio_write(void *b_, void *data_) {
    ZapMemBio *b = (ZapMemBio *)b_;
    if (!b->bio) {
        zap_tls_value_error("tls: membio_write on a freed memory BIO");
        return 0;
    }
    const ZapStr *data = (const ZapStr *)data_;
    if (data->len <= 0) {
        return 0;
    }
    if (data->len > ZAP_TLS_MEM_READ_CAP) {
        zap_tls_value_error("tls: membio_write: chunk too large");
        return 0;
    }
    int r = BIO_write(b->bio, data->data, (int)data->len);
    if (r < 0) {
        zap_tls_ssl_panic("tls: membio_write failed");
        return 0;
    }
    return (int64_t)r;
}

/* tls.membio_read(bio, n) -> bytes (#2026): pull up to `n` bytes out of the BIO;
 * empty bytes when it holds none. */
void *zap_tls_membio_read(void *b_, int64_t n) {
    ZapMemBio *b = (ZapMemBio *)b_;
    if (!b->bio) {
        zap_tls_value_error("tls: membio_read on a freed memory BIO");
        return NULL;
    }
    if (n < 0) {
        zap_tls_value_error("tls: membio_read: size must be non-negative");
        return NULL;
    }
    if (n == 0) {
        return zap_str_new("", 0);
    }
    if (n > ZAP_TLS_MEM_READ_CAP) {
        n = ZAP_TLS_MEM_READ_CAP;
    }
    char *buf = (char *)malloc((size_t)n);
    if (!buf) {
        zap_net_panic("tls: out of memory");
        return NULL;
    }
    int r = BIO_read(b->bio, buf, (int)n);
    void *out = (r > 0) ? zap_str_new(buf, (int64_t)r) : zap_str_new("", 0);
    free(buf);
    return out;
}

/* tls.membio_pending(bio) -> int (#2026): bytes currently buffered. */
int64_t zap_tls_membio_pending(void *b_) {
    ZapMemBio *b = (ZapMemBio *)b_;
    if (!b->bio) {
        return 0;
    }
    return (int64_t)BIO_ctrl_pending(b->bio);
}

/* tls.membio_write_eof(bio) (#2026): signal no more data will be written, so a
 * subsequent empty read reports EOF (0) rather than want-read. */
void zap_tls_membio_write_eof(void *b_) {
    ZapMemBio *b = (ZapMemBio *)b_;
    if (!b->bio) {
        return;
    }
    BIO_set_mem_eof_return(b->bio, 0);
}

/* tls.wrap_bio(incoming, outgoing, server_side, server_hostname, ctx) ->
 * tls.SSLObject (#2026). Build a TLS engine whose read BIO is `incoming` and
 * write BIO is `outgoing`. `ctx` (may be NULL) supplies the trust config; a
 * server engine (server_side) requires a server context. A client engine with
 * a server_hostname sends SNI and checks the peer identity. */
void *zap_tls_wrap_bio(void *incoming_, void *outgoing_, void *ctx_, int64_t server_side,
                       void *host_) {
    ZapMemBio *incoming = (ZapMemBio *)incoming_;
    ZapMemBio *outgoing = (ZapMemBio *)outgoing_;
    if (!incoming->bio || !outgoing->bio) {
        zap_tls_value_error("tls: wrap_bio: a memory BIO was already freed");
        return NULL;
    }
    const ZapStr *host = (const ZapStr *)host_;
    int check_host = 1; /* client hostname-identity toggle (default on) */
    SSL_CTX *conn_ctx;
    if (ctx_) {
        ZapTlsCtx *c = (ZapTlsCtx *)ctx_;
        if (!c->ctx) {
            zap_net_panic("tls: wrap_bio: context is not initialized");
            return NULL;
        }
        ZapTlsCfg *cfg = zap_tls_cfg(c->ctx);
        if (server_side) {
            if (cfg && cfg->role != 1) {
                zap_tls_value_error(
                    "tls: wrap_bio: server_side=True requires a server context");
                return NULL;
            }
        } else if (cfg && cfg->role == 1) {
            zap_tls_value_error("tls: wrap_bio: a client engine requires a client context");
            return NULL;
        }
        check_host = cfg ? cfg->check_hostname : 1;
        SSL_CTX_up_ref(c->ctx);
        conn_ctx = c->ctx;
    } else {
        if (server_side) {
            zap_tls_value_error("tls: wrap_bio: a server engine requires a context");
            return NULL;
        }
        conn_ctx = SSL_CTX_new(TLS_client_method());
        if (!conn_ctx) {
            zap_net_panic("tls: SSL_CTX_new failed");
            return NULL;
        }
        (void)SSL_CTX_set_min_proto_version(conn_ctx, TLS1_2_VERSION);
        if (host->len > 0) {
            SSL_CTX_set_default_verify_paths(conn_ctx);
            SSL_CTX_set_verify(conn_ctx, SSL_VERIFY_PEER, NULL);
            zap_tls_ctx_strict_verify(conn_ctx); /* #2015 strict defaults */
        } else {
            SSL_CTX_set_verify(conn_ctx, SSL_VERIFY_NONE, NULL);
        }
    }
    SSL *ssl = SSL_new(conn_ctx);
    if (!ssl) {
        SSL_CTX_free(conn_ctx);
        zap_net_panic("tls: SSL_new failed");
        return NULL;
    }
    /* Both BIOs are shared with their MemBio wrappers, so up_ref before
     * SSL_set_bio takes ownership — otherwise SSL_free and the wrapper finalizer
     * would double-free them. */
    BIO_up_ref(incoming->bio);
    BIO_up_ref(outgoing->bio);
    SSL_set_bio(ssl, incoming->bio, outgoing->bio); /* rbio = incoming, wbio = outgoing */
    if (server_side) {
        SSL_set_accept_state(ssl);
    } else {
        if (host->len > 0) {
            char hz[256];
            if (host->len >= (int64_t)sizeof(hz) ||
                memchr(host->data, '\0', (size_t)host->len)) {
                SSL_free(ssl);
                SSL_CTX_free(conn_ctx);
                zap_tls_value_error("tls: wrap_bio: invalid server_hostname");
                return NULL;
            }
            memcpy(hz, host->data, (size_t)host->len);
            hz[host->len] = '\0';
            if (!zap_tls_set_identity(ssl, hz, check_host)) {
                SSL_free(ssl);
                SSL_CTX_free(conn_ctx);
                zap_tls_value_error("tls: wrap_bio: failed to set certificate identity check");
                return NULL;
            }
        }
        SSL_set_connect_state(ssl);
    }
    ZapSSLObject *o = (ZapSSLObject *)zap_obj(&zap_desc_sslobject);
    o->ssl = ssl;
    o->ctx = conn_ctx;
    zap_gc_register_finalizer(o, zap_tls_sslobject_finalize, NULL);
    return o;
}

/* The no-context form the lowerer emits when wrap_bio is called without a ctx
 * (avoids a null-pointer IR constant): a default client engine. */
void *zap_tls_wrap_bio_default(void *incoming_, void *outgoing_, int64_t server_side,
                               void *host_) {
    return zap_tls_wrap_bio(incoming_, outgoing_, NULL, server_side, host_);
}

/* tls.obj_do_handshake(o) (#2026): drive the handshake one step. Raises
 * SSLWantReadError / SSLWantWriteError until the caller has pumped enough
 * ciphertext, SSLCertVerificationError on a verify failure, else SSLError. */
void zap_tls_obj_do_handshake(void *o_) {
    ZapSSLObject *o = (ZapSSLObject *)o_;
    if (!o->ssl) {
        zap_tls_value_error("tls: obj_do_handshake on a freed SSLObject");
        return;
    }
    ERR_clear_error(); /* #2009 */
    int r = SSL_do_handshake(o->ssl);
    if (r == 1) {
        return;
    }
    int e = SSL_get_error(o->ssl, r);
    if (e == SSL_ERROR_WANT_READ) {
        zap_tls_want_read_raise();
        return;
    }
    if (e == SSL_ERROR_WANT_WRITE) {
        zap_tls_want_write_raise();
        return;
    }
    long vr = SSL_get_verify_result(o->ssl);
    zap_tls_handshake_fail(vr, NULL); /* noreturn: CertVerification if vr != OK else SSLError */
}

/* tls.obj_read(o, n) -> bytes (#2026): up to `n` decrypted bytes. Empty bytes on
 * a clean TLS close (ZERO_RETURN). Raises the want signals when more incoming
 * ciphertext is needed / the outgoing side must be drained first. */
void *zap_tls_obj_read(void *o_, int64_t n) {
    ZapSSLObject *o = (ZapSSLObject *)o_;
    if (!o->ssl) {
        zap_tls_value_error("tls: obj_read on a freed SSLObject");
        return NULL;
    }
    if (n < 0) {
        zap_tls_value_error("tls: obj_read: size must be non-negative");
        return NULL;
    }
    if (n == 0) {
        return zap_str_new("", 0);
    }
    if (n > ZAP_TLS_MEM_READ_CAP) {
        n = ZAP_TLS_MEM_READ_CAP;
    }
    char *buf = (char *)malloc((size_t)n);
    if (!buf) {
        zap_net_panic("tls: out of memory");
        return NULL;
    }
    ERR_clear_error(); /* #2009 */
    int r = SSL_read(o->ssl, buf, (int)n);
    if (r > 0) {
        void *out = zap_str_new(buf, (int64_t)r);
        free(buf);
        return out;
    }
    free(buf);
    int e = SSL_get_error(o->ssl, r);
    if (e == SSL_ERROR_ZERO_RETURN) {
        return zap_str_new("", 0); /* peer sent close_notify: clean EOF */
    }
    if (e == SSL_ERROR_WANT_READ) {
        zap_tls_want_read_raise();
        return NULL;
    }
    if (e == SSL_ERROR_WANT_WRITE) {
        zap_tls_want_write_raise();
        return NULL;
    }
    zap_tls_ssl_panic("tls: obj_read failed");
    return NULL;
}

/* tls.obj_write(o, data) -> int (#2026): encrypt `data`, returning the count
 * accepted. Raises the want signals when the engine must first drain / be fed. */
int64_t zap_tls_obj_write(void *o_, void *data_) {
    ZapSSLObject *o = (ZapSSLObject *)o_;
    if (!o->ssl) {
        zap_tls_value_error("tls: obj_write on a freed SSLObject");
        return 0;
    }
    const ZapStr *data = (const ZapStr *)data_;
    if (data->len <= 0) {
        return 0;
    }
    size_t len = (size_t)data->len;
    if (len > ZAP_TLS_MEM_READ_CAP) {
        len = ZAP_TLS_MEM_READ_CAP; /* one SSL_write call; caller loops for the rest */
    }
    ERR_clear_error(); /* #2009 */
    int r = SSL_write(o->ssl, data->data, (int)len);
    if (r > 0) {
        return (int64_t)r;
    }
    int e = SSL_get_error(o->ssl, r);
    if (e == SSL_ERROR_WANT_READ) {
        zap_tls_want_read_raise();
        return 0;
    }
    if (e == SSL_ERROR_WANT_WRITE) {
        zap_tls_want_write_raise();
        return 0;
    }
    zap_tls_ssl_panic("tls: obj_write failed");
    return 0;
}

/* tls.obj_unwrap(o) (#2026): begin / continue the TLS shutdown. Returns once the
 * bidirectional close_notify exchange is complete; raises SSLWantReadError while
 * the peer's close_notify is still outstanding (the caller pumps and retries). */
void zap_tls_obj_unwrap(void *o_) {
    ZapSSLObject *o = (ZapSSLObject *)o_;
    if (!o->ssl) {
        zap_tls_value_error("tls: obj_unwrap on a freed SSLObject");
        return;
    }
    ERR_clear_error(); /* #2009 */
    int r = SSL_shutdown(o->ssl);
    if (r == 1) {
        return; /* bidirectional shutdown complete */
    }
    if (r == 0) {
        /* our close_notify is queued in the outgoing BIO; the peer's has not
         * been seen yet — drain + feed, then retry. */
        zap_tls_want_read_raise();
        return;
    }
    int e = SSL_get_error(o->ssl, r);
    if (e == SSL_ERROR_WANT_READ) {
        zap_tls_want_read_raise();
        return;
    }
    if (e == SSL_ERROR_WANT_WRITE) {
        zap_tls_want_write_raise();
        return;
    }
    zap_tls_ssl_panic("tls: obj_unwrap failed");
}

/* ---- public TLS server (ticket #488, D-0093) ------------------------------ *
 * The server half of D-0062, generalized from the `_test_server` scaffold into a
 * caller-driven surface: `tls.listen` loads a cert+key from PEM files on disk
 * into a server SSL_CTX and binds host:port; `tls.accept` accepts a socket and
 * runs the SERVER-side handshake over the netpoller (WANT_READ/WANT_WRITE park
 * the coroutine), returning the SAME `ZapTls` handle the client produces — so
 * `tls.send`/`recv`/`close_conn` drive it directly, and `http.read_request` /
 * `http.respond` accept it through their transport seam (I#556; the handle's
 * `kind` tag selects the TLS fill/send path). Closing the listener wakes a coroutine parked in
 * `tls.accept` with CLOSED so it RAISES, exactly as `net.close_listener`
 * unblocks `net.accept` (the staged graceful-shutdown contract #488 needs).
 *
 * The shared server SSL_CTX is reference-counted: the listener holds one ref
 * (released by `tls.close_listener`) and each accepted conn takes its own via
 * SSL_CTX_up_ref (released by the existing SSL_CTX_free in `tls.close_conn`), so
 * a conn safely outlives its listener. Same unified post-1.1.0 OpenSSL API as
 * the client (TLS_server_method, SSL_CTX_set_min_proto_version) — no new crypto.
 *
 * A TLS listener handle: an owned listening fd (+ netpoller desc) and the shared
 * server SSL_CTX every accepted connection is cloned from. ATOMIC like
 * ZapSock/ZapTls (fd is a scalar; pd/ctx are non-GC infra). Freed explicitly by
 * `tls.close_listener`. */
typedef struct {
    int fd;
    void *pd;
    SSL_CTX *ctx;
} ZapTlsListener;

static const ZapTypeDesc zap_desc_tls_listener = {(int64_t)sizeof(ZapTlsListener), ZAP_TD_ATOMIC, 0,
                                                  NULL};

/* #2012: GC finalizer for a ZapTlsListener that was never closed. Idempotent
 * with tls.close_listener via the fd guard (a listener closed by hand is a no-op
 * here), so a dropped listener still releases its fd and server-ctx ref. The
 * underlying GC ZapSock was detached (#2397), so this is the sole owner of fd. */
static void zap_tls_listener_finalize(void *obj, void *cd) {
    (void)cd;
    ZapTlsListener *l = (ZapTlsListener *)obj;
    if (l->fd >= 0) {
        zap_sock_shutdown(l->fd, l->pd);
        l->pd = NULL;
        l->fd = -1;
    }
    if (l->ctx) {
        SSL_CTX_free(l->ctx);
        l->ctx = NULL;
    }
}

/* Build a server SSL_CTX from a PEM certificate(-chain) file and a PEM private
 * key file, both on disk. Floors at TLS 1.2, as the client. Returns NULL on any
 * failure (bad path, malformed PEM, key/cert mismatch); the OpenSSL error queue
 * carries the reason for the caller's raise. */
static SSL_CTX *zap_tls_make_server_ctx(const char *cert_path, const char *key_path) {
    SSL_CTX *ctx = SSL_CTX_new(TLS_server_method());
    if (!ctx) {
        return NULL;
    }
    (void)SSL_CTX_set_min_proto_version(ctx, TLS1_2_VERSION);
    if (SSL_CTX_use_certificate_chain_file(ctx, cert_path) != 1 ||
        SSL_CTX_use_PrivateKey_file(ctx, key_path, SSL_FILETYPE_PEM) != 1 ||
        SSL_CTX_check_private_key(ctx) != 1) {
        SSL_CTX_free(ctx);
        return NULL;
    }
    return ctx;
}

/* Run the SERVER-side TLS handshake on an already-accepted, non-blocking client
 * fd `cfd` (+ netpoller desc `cpd`) using `ctx` (whose ref the caller already
 * holds). Parks on WANT_READ/WANT_WRITE. On success returns the SSL session, now
 * owned by the caller; on failure returns NULL having freed its own SSL but
 * leaving cfd/cpd and the ctx ref for the caller to clean up. Shared by
 * `tls.accept` and the `_test_server` scaffold. */
static SSL *zap_tls_server_handshake(int cfd, void *cpd, SSL_CTX *ctx) {
    SSL *ssl = SSL_new(ctx);
    if (!ssl) {
        return NULL;
    }
    if (!zap_tls_set_fd(ssl, cfd)) {
        SSL_free(ssl);
        return NULL;
    }
    SSL_set_accept_state(ssl);
    for (;;) {
        ERR_clear_error(); /* #2009: empty the error queue before the op */
        int r = SSL_accept(ssl);
        if (r == 1) {
            return ssl;
        }
        if (zap_tls_want(ssl, r, cfd, cpd) != 0) {
            SSL_free(ssl); /* BIO_NOCLOSE: leaves cfd for the caller */
            return NULL;
        }
    }
}

/* tls.listen(host, port, cert_path, key_path) -> listener handle. Loads the
 * cert+key into a server SSL_CTX, then binds+listens via the shared net path
 * (SO_REUSEADDR; port 0 => OS-assigned ephemeral, read back with tls.port). */
void *zap_tls_listen(void *host_, int64_t port, void *cert_, void *key_) {
    /* #2014: a missing server cert / key file is a FileNotFoundError (checked
     * before the dup / OpenSSL load). */
    zap_tls_require_file((const ZapStr *)cert_, "listen cert_path");
    zap_tls_require_file((const ZapStr *)key_, "listen key_path");
    char *cert = zap_net_dupz((const ZapStr *)cert_);
    char *key = zap_net_dupz((const ZapStr *)key_);
    if (!cert || !key) {
        free(cert);
        free(key);
        zap_net_panic("tls: out of memory");
        return NULL;
    }
    SSL_CTX *ctx = zap_tls_make_server_ctx(cert, key);
    if (!ctx) {
        /* #2014: a bad / mismatched server cert or key is an SSLError (the PEM
         * reason is attached as e.reason), not a bare Exception. */
        char saved[384];
        void *description = NULL;
        unsigned long e = ERR_get_error();
        if (e) {
            char b[256];
            ERR_error_string_n(e, b, sizeof b);
            snprintf(saved, sizeof saved, "tls: listen: loading cert/key failed: %s", b);
            description = zap_str_new(b, (int64_t)strlen(b));
        } else {
            snprintf(saved, sizeof saved, "tls: listen: loading cert/key failed");
        }
        free(cert);
        free(key);
        ZapException *exc = (ZapException *)zap_exception_new(
            ZAP_EXC_SSL_ERROR, zap_str_new(saved, (int64_t)strlen(saved)));
        exc->os_strerror = description;
        zap_raise(exc);
        return NULL;
    }
    free(cert);
    free(key);
    /* Bind+listen (raises on failure). Pull fd/pd out of the GC ZapSock; the
     * listener is a distinct ATOMIC handle that also owns the shared server ctx. */
    void *l_v = zap_net_listen(host_, port);
    ZapSock *s = (ZapSock *)l_v;
    int fd = s->fd;
    void *pd = s->pd;
    /* #2397: the ZapTlsListener owns fd+pd now; drop the GC ZapSock's claim so its
     * finalizer never closes this live listener fd once `s` goes unrooted. */
    zap_sock_detach(s);
    ZapTlsListener *l = (ZapTlsListener *)zap_obj(&zap_desc_tls_listener);
    l->fd = fd;
    l->pd = pd;
    l->ctx = ctx;
    zap_gc_register_finalizer(l, zap_tls_listener_finalize, NULL); /* #2012 */
    return l;
}

/* SNI servername callback (#2024): at the start of a server handshake, look the
 * client's requested servername up in the context's per-name certificate table
 * and, on a hit, switch the connection to that name's child context (its cert +
 * key). An unknown name keeps the listener's default certificate. The callback
 * arg is the context config, which lives on the SSL_CTX via ex_data, so it
 * survives as long as any accepted connection's handshake runs. */
static int zap_tls_sni_servername_cb(SSL *ssl, int *al, void *arg) {
    (void)al;
    ZapTlsCfg *cfg = (ZapTlsCfg *)arg;
    const char *name = SSL_get_servername(ssl, TLSEXT_NAMETYPE_host_name);
    if (name && cfg) {
        for (int i = 0; i < cfg->sni_len; i++) {
            if (cfg->sni[i].name && strcmp(cfg->sni[i].name, name) == 0) {
                SSL_set_SSL_CTX(ssl, cfg->sni[i].ctx);
                break;
            }
        }
    }
    return SSL_TLSEXT_ERR_OK;
}

/* tls.set_sni_cert(ctx, servername, certfile, keyfile) (#2024): register a
 * per-name server certificate so a server context presents different certificates
 * by SNI name (a per-name TABLE rather than a user callback for the first cut).
 * Each name gets its own child server context (cert + key); the servername
 * callback is installed on first use. keyfile "" means the key is in certfile. */
void zap_tls_set_sni_cert(void *ctx_, void *name_, void *certfile_, void *keyfile_) {
    SSL_CTX *ctx = zap_tls_ctx_ssl(ctx_, "set_sni_cert");
    ZapTlsCfg *cfg = zap_tls_cfg(ctx);
    if (!cfg) {
        zap_net_panic("tls: set_sni_cert: out of memory");
        return;
    }
    const ZapStr *nm = (const ZapStr *)name_;
    const ZapStr *cf = (const ZapStr *)certfile_;
    const ZapStr *kf = (const ZapStr *)keyfile_;
    if (!nm || nm->len <= 0) {
        zap_tls_value_error("tls: set_sni_cert requires a servername");
        return;
    }
    if (!cf || cf->len <= 0) {
        zap_tls_value_error("tls: set_sni_cert requires a certfile");
        return;
    }
    /* #2014: a missing cert / key file is a FileNotFoundError. */
    zap_tls_require_file(cf, "set_sni_cert certfile");
    zap_tls_require_file(kf, "set_sni_cert keyfile");
    char *certp = zap_net_dupz(cf);
    char *keyp = (kf && kf->len > 0) ? zap_net_dupz(kf) : NULL;
    if (!certp || ((kf && kf->len > 0) && !keyp)) {
        free(certp);
        free(keyp);
        zap_net_panic("tls: out of memory");
        return;
    }
    SSL_CTX *child = zap_tls_make_server_ctx(certp, keyp ? keyp : certp);
    free(certp);
    free(keyp);
    if (!child) {
        zap_tls_ssl_panic("tls: set_sni_cert: loading cert/key failed");
        return;
    }
    if (cfg->sni_len == cfg->sni_cap) {
        int ncap = cfg->sni_cap ? cfg->sni_cap * 2 : 4;
        ZapSniEntry *ns = (ZapSniEntry *)realloc(cfg->sni, (size_t)ncap * sizeof(ZapSniEntry));
        if (!ns) {
            SSL_CTX_free(child);
            zap_net_panic("tls: out of memory");
            return;
        }
        cfg->sni = ns;
        cfg->sni_cap = ncap;
    }
    char *namez = (char *)malloc((size_t)nm->len + 1);
    if (!namez) {
        SSL_CTX_free(child);
        zap_net_panic("tls: out of memory");
        return;
    }
    memcpy(namez, nm->data, (size_t)nm->len);
    namez[nm->len] = '\0';
    cfg->sni[cfg->sni_len].name = namez;
    cfg->sni[cfg->sni_len].ctx = child;
    cfg->sni_len++;
    SSL_CTX_set_tlsext_servername_callback(ctx, zap_tls_sni_servername_cb);
    SSL_CTX_set_tlsext_servername_arg(ctx, cfg);
}

/* tls.listen(host, port, ctx) -> listener (#2024): bind + listen using a prebuilt
 * SERVER context (its cert/key, client-cert verify mode, SNI table and ALPN). The
 * context must have the server role (create_default_context(tls.PURPOSE_CLIENT_AUTH)
 * or SSLContext(tls.PURPOSE_CLIENT_AUTH)); a client context is rejected. The
 * listener takes its own ref on the server SSL_CTX (released by close_listener /
 * the finalizer), so it outlives the context handle. */
void *zap_tls_listen_ctx(void *host_, int64_t port, void *ctx_) {
    ZapTlsCtx *c = (ZapTlsCtx *)ctx_;
    if (!c || !c->ctx) {
        zap_tls_value_error("tls: listen: context is not initialized");
        return NULL;
    }
    ZapTlsCfg *cfg = zap_tls_cfg(c->ctx);
    if (!cfg || cfg->role != 1) {
        zap_tls_value_error(
            "tls: listen requires a server context (build it with "
            "create_default_context(tls.PURPOSE_CLIENT_AUTH))");
        return NULL;
    }
    /* Bind+listen (raises on failure), then adopt fd/pd into the listener handle
     * and take the server context's own ref. Mirrors the 4-arg listen's #2397
     * detach so the GC ZapSock never closes this live fd. */
    void *l_v = zap_net_listen(host_, port);
    ZapSock *s = (ZapSock *)l_v;
    int fd = s->fd;
    void *pd = s->pd;
    zap_sock_detach(s);
    SSL_CTX_up_ref(c->ctx);
    ZapTlsListener *l = (ZapTlsListener *)zap_obj(&zap_desc_tls_listener);
    l->fd = fd;
    l->pd = pd;
    l->ctx = c->ctx;
    zap_gc_register_finalizer(l, zap_tls_listener_finalize, NULL); /* #2012 */
    return l;
}

/* tls.accept(listener) -> conn handle. Accepts a socket (parking on the listener
 * until a peer connects) and runs the server-side handshake over the netpoller,
 * looping past any client whose handshake fails so one bad peer never kills the
 * accept loop. Callable repeatedly — one wrapped conn per accepted socket.
 * Closing the listener wakes the parked accept with CLOSED, which RAISES (the
 * net contract). fd/pd/ctx are pulled into C locals up front (the GC listener is
 * never touched across a park), and the GC ZapTls is built only after the last
 * handshake park. */
void *zap_tls_accept(void *l_, int64_t handshake_timeout_ms) {
    ZapTlsListener *l = (ZapTlsListener *)l_;
    zap_fd_t lfd = l->fd;
    void *lpd = l->pd;
    SSL_CTX *ctx = l->ctx;
    for (;;) {
        /* SSL_set_fd takes an int fd on every platform; a Windows socket handle
         * fits (INVALID_SOCKET truncates to -1, so the `< 0` check holds). */
        int cfd = (int)accept(lfd, NULL, NULL);
        if (cfd < 0) {
            int e = ZAP_SOCK_ERR();
            if (ZAP_SOCK_EINTR(e)) {
                continue;
            }
            if (ZAP_SOCK_WOULDBLOCK(e)) {
                int status = zap_sock_park(lfd, lpd, ZAP_POLL_READ, 0);
                if (status < 0) {
                    zap_io_panic(status, "tls: accept on a closed listener");
                    return NULL;
                }
                continue;
            }
            zap_net_panic("tls: accept failed");
            return NULL;
        }
        /* #2010: LAZY handshake. Build the server SSL in accept-state but do NOT
         * run SSL_accept here — the handshake is deferred to the accepted conn's
         * first send/recv/reader (zap_tls_require_handshake), so one stalled or
         * silent peer can never block this accept loop or delay other peers. The
         * handshake result (including a client-cert verification failure) surfaces
         * to the handler coroutine on first I/O rather than being silently skipped
         * here, which is also how a server observes handshake failures. */
        zap_sock_make_nonblocking(cfd);
        void *cpd = zap_netpoll_open((int64_t)cfd);
        SSL_CTX_up_ref(ctx); /* the conn's own ref, released by tls.close_conn */
        SSL *ssl = SSL_new(ctx);
        if (!ssl || !zap_tls_set_fd(ssl, cfd)) {
            if (ssl) {
                SSL_free(ssl);
            }
            SSL_CTX_free(ctx); /* undo the up-ref for this failed conn */
            zap_sock_shutdown(cfd, cpd);
            zap_net_panic("tls: accept: SSL setup failed");
            return NULL;
        }
        SSL_set_accept_state(ssl);
        ZapTls *t = (ZapTls *)zap_obj(&zap_desc_tls);
        t->kind = ZAP_CONN_TLS; /* ATOMIC objects are not zeroed; init explicitly. */
        t->fd = cfd;
        t->pd = cpd;
        t->read_timeout_ms = 0;  /* ATOMIC objects are not zeroed. */
        t->read_deadline_ms = 0; /* ATOMIC objects are not zeroed. */
        t->timeout_ms = 0;
        t->ssl = ssl;
        t->ctx = ctx; /* up-ref'd above; close_conn's SSL_CTX_free balances it */
        t->pending_accept = 1; /* #2010: handshake runs on first I/O */
        t->handshake_timeout_ms = handshake_timeout_ms;
        zap_gc_register_finalizer(t, zap_tls_conn_finalize, NULL); /* #2012 */
        return t;
    }
}

/* tls.port(listener) -> int64 bound local port (resolves an ephemeral 0), so a
 * `tls.listen(host, 0, ...)` can be discovered. Mirrors net.port. */
int64_t zap_tls_port(void *l_) {
    ZapTlsListener *l = (ZapTlsListener *)l_;
    /* #2012: a closed listener raises OSError(EBADF) rather than silently
     * returning 0 (which a caller cannot tell from a real ephemeral-port race). */
    if (l->fd < 0) {
        ZapException *exc = (ZapException *)zap_exception_new(
            ZAP_EXC_OS_ERROR,
            zap_str_new("tls: port on a closed listener",
                        sizeof("tls: port on a closed listener") - 1));
        exc->os_errno = EBADF;
        zap_raise(exc);
    }
    struct sockaddr_storage ss;
    socklen_t sl = sizeof ss;
    if (getsockname(l->fd, (struct sockaddr *)&ss, &sl) != 0) {
        int e = errno;
        ZapException *exc = (ZapException *)zap_exception_new(
            ZAP_EXC_OS_ERROR,
            zap_str_new("tls: port: getsockname failed",
                        sizeof("tls: port: getsockname failed") - 1));
        exc->os_errno = e;
        zap_raise(exc);
    }
    if (ss.ss_family == AF_INET6) {
        return (int64_t)ntohs(((struct sockaddr_in6 *)&ss)->sin6_port);
    }
    return (int64_t)ntohs(((struct sockaddr_in *)&ss)->sin_port);
}

/* tls.close_listener(listener). Deregisters the listening fd from the netpoller
 * — waking any coroutine parked in tls.accept with CLOSED so it RAISES, the
 * graceful-shutdown contract (#488) — closes the fd and releases the listener's
 * server-ctx ref. Accepted conns hold their own ctx refs, so they survive.
 * Idempotent: a second close is a no-op. */
void zap_tls_close_listener(void *l_) {
    ZapTlsListener *l = (ZapTlsListener *)l_;
    if (l->fd < 0) {
        return;
    }
    zap_sock_shutdown(l->fd, l->pd);
    l->pd = NULL;
    l->fd = -1;
    if (l->ctx) {
        SSL_CTX_free(l->ctx);
        l->ctx = NULL;
    }
}

/* ---- internal self-signed loopback echo server (test scaffold) ------------ *
 * Behind `tls._test_server()`. Predates the public server above (#488); this
 * exists only so the golden suite can drive the real client end to end against a
 * server-generated self-signed cert with no outbound network. It generates an
 * ephemeral RSA key + self-signed X509 (CN=localhost), binds 127.0.0.1:0, and
 * spawns a coroutine that accepts ONE connection, handshakes, echoes one record
 * and tears down. A client that verifies (the default) rejects the self-signed
 * cert mid-handshake — the server side then just cleans up, never crashing. */
typedef struct {
    int fd;  /* listener fd */
    void *pd; /* listener netpoller desc */
    SSL_CTX *ctx;
} ZapTlsTestSrv;

/* Build a server SSL_CTX holding a fresh self-signed localhost cert, or NULL. */
static SSL_CTX *zap_tls_test_make_ctx(void) {
    EVP_PKEY *pkey = EVP_RSA_gen(2048);
    if (!pkey) {
        return NULL;
    }
    X509 *x = X509_new();
    if (!x) {
        EVP_PKEY_free(pkey);
        return NULL;
    }
    ASN1_INTEGER_set(X509_get_serialNumber(x), 1);
    X509_gmtime_adj(X509_getm_notBefore(x), 0);
    X509_gmtime_adj(X509_getm_notAfter(x), 60L * 60L * 24L * 365L);
    X509_set_pubkey(x, pkey);
    X509_NAME *nm = X509_get_subject_name(x);
    X509_NAME_add_entry_by_txt(nm, "CN", MBSTRING_ASC, (const unsigned char *)"localhost", -1, -1,
                               0);
    X509_set_issuer_name(x, nm); /* self-signed: issuer == subject */
    SSL_CTX *ctx = NULL;
    if (X509_sign(x, pkey, EVP_sha256()) && (ctx = SSL_CTX_new(TLS_server_method())) != NULL) {
        (void)SSL_CTX_set_min_proto_version(ctx, TLS1_2_VERSION);
        if (SSL_CTX_use_certificate(ctx, x) != 1 || SSL_CTX_use_PrivateKey(ctx, pkey) != 1) {
            SSL_CTX_free(ctx);
            ctx = NULL;
        }
    }
    X509_free(x);        /* SSL_CTX_use_certificate up-refs on success */
    EVP_PKEY_free(pkey); /* SSL_CTX_use_PrivateKey up-refs on success */
    return ctx;
}

/* Coroutine body: accept one conn, server-handshake, echo one record, clean up.
 * Any failure just tears down — it must never abort the process. */
static void *zap_tls_test_serve(void *arg) {
    ZapTlsTestSrv *s = (ZapTlsTestSrv *)arg;
    int lfd = s->fd;
    void *lpd = s->pd;
    SSL_CTX *ctx = s->ctx;
    int cfd = -1;
    for (;;) {
        /* OpenSSL's SSL_set_fd takes an int fd on every platform; a Windows socket
         * handle fits (INVALID_SOCKET truncates to -1, so the `< 0` check holds). */
        cfd = (int)accept(lfd, NULL, NULL);
        if (cfd >= 0) {
            break;
        }
        int e = ZAP_SOCK_ERR();
        if (ZAP_SOCK_EINTR(e)) {
            continue;
        }
        if (ZAP_SOCK_WOULDBLOCK(e)) {
            if (zap_sock_park(lfd, lpd, ZAP_POLL_READ, 0) < 0) {
                goto done;
            }
            continue;
        }
        goto done;
    }
    {
        zap_sock_make_nonblocking(cfd);
        void *cpd = zap_netpoll_open((int64_t)cfd);
        SSL *ssl = zap_tls_server_handshake(cfd, cpd, ctx); /* shared with tls.accept */
        if (ssl) {
            char rb[4096];
            for (;;) {
                ERR_clear_error(); /* #2009: empty the error queue before the op */
                int r = SSL_read(ssl, rb, (int)sizeof rb);
                if (r > 0) {
                    (void)zap_tls_write_all(ssl, cfd, cpd, rb, (size_t)r);
                    break; /* echo one record, done */
                }
                if (zap_tls_want(ssl, r, cfd, cpd) != 0) {
                    break;
                }
            }
            ERR_clear_error(); /* #2009: empty the error queue before the op */
            SSL_shutdown(ssl);
            SSL_free(ssl);
        }
        zap_sock_shutdown(cfd, cpd);
    }
done:
    SSL_CTX_free(ctx);
    zap_sock_shutdown(lfd, lpd);
    free(s);
    return NULL;
}

/* tls._test_server() -> int64 bound port. Starts the background echo server. */
int64_t zap_tls_test_server(void) {
    SSL_CTX *ctx = zap_tls_test_make_ctx();
    if (!ctx) {
        zap_net_panic("tls: test server certificate generation failed");
        return 0;
    }
    ZAP_STACK_STR(loop, "127.0.0.1", 9);
    void *l_v = zap_net_listen(loop, 0); /* raises on failure */
    ZapSock *l = (ZapSock *)l_v;
    int lfd = l->fd;
    void *lpd = l->pd;
    int64_t port = zap_net_port(l_v);
    ZapTlsTestSrv *s = (ZapTlsTestSrv *)malloc(sizeof(ZapTlsTestSrv));
    if (!s) {
        SSL_CTX_free(ctx);
        zap_sock_shutdown(lfd, lpd);
        zap_net_panic("tls: out of memory");
        return 0;
    }
    s->fd = lfd;
    s->pd = lpd;
    s->ctx = ctx;
    zap_spawn(zap_tls_test_serve, s);
    return port;
}

/* ---- internal mutual-TLS test server (test scaffold, ticket #560) --------- *
 * Behind `tls._test_mtls_server(cert_path, key_path, client_ca_path)`. A client
 * certificate is REQUIRED and verified against `client_ca_path`
 * (SSL_VERIFY_PEER | SSL_VERIFY_FAIL_IF_NO_PEER_CERT), so a client that presents
 * no certificate or one not signed by that CA fails the handshake. This exists
 * ONLY so the golden suite can exercise the public CLIENT context's
 * `load_cert_chain` (mutual TLS) end to end against a real client-auth-requiring
 * server with no outbound network — it is NOT stable public API, and #560 adds
 * no public TLS *server* client-auth surface (that is the client half only). The
 * coroutine loops past failed handshakes (so the rejected probes never kill it)
 * and serves exactly ONE successful connection — one echoed record — then tears
 * down, like `_test_server`. */
typedef struct {
    int fd;
    void *pd;
    SSL_CTX *ctx;
} ZapTlsMtlsSrv;

/* Server coroutine: accept, server-handshake (client cert required+verified);
 * skip any peer whose handshake fails, echo one record for the first that
 * succeeds, then clean up. Never aborts the process. */
static void *zap_tls_test_serve_mtls(void *arg) {
    ZapTlsMtlsSrv *s = (ZapTlsMtlsSrv *)arg;
    int lfd = s->fd;
    void *lpd = s->pd;
    SSL_CTX *ctx = s->ctx;
    for (;;) {
        int cfd = (int)accept(lfd, NULL, NULL);
        if (cfd < 0) {
            int e = ZAP_SOCK_ERR();
            if (ZAP_SOCK_EINTR(e)) {
                continue;
            }
            if (ZAP_SOCK_WOULDBLOCK(e)) {
                if (zap_sock_park(lfd, lpd, ZAP_POLL_READ, 0) < 0) {
                    break;
                }
                continue;
            }
            break;
        }
        zap_sock_make_nonblocking(cfd);
        void *cpd = zap_netpoll_open((int64_t)cfd);
        SSL *ssl = zap_tls_server_handshake(cfd, cpd, ctx); /* shared with tls.accept */
        if (!ssl) {
            zap_sock_shutdown(cfd, cpd);
            zap_check_cancel();
            continue; /* rejected client (no/invalid cert) — keep serving */
        }
        char rb[4096];
        for (;;) {
            ERR_clear_error(); /* #2009: empty the error queue before the op */
            int r = SSL_read(ssl, rb, (int)sizeof rb);
            if (r > 0) {
                (void)zap_tls_write_all(ssl, cfd, cpd, rb, (size_t)r);
                break; /* echo one record, done */
            }
            if (zap_tls_want(ssl, r, cfd, cpd) != 0) {
                break;
            }
        }
        ERR_clear_error(); /* #2009: empty the error queue before the op */
        SSL_shutdown(ssl);
        SSL_free(ssl);
        zap_sock_shutdown(cfd, cpd);
        break; /* served one successful connection */
    }
    SSL_CTX_free(ctx);
    zap_sock_shutdown(lfd, lpd);
    free(s);
    return NULL;
}

/* tls._test_mtls_server(cert_path, key_path, client_ca_path) -> int64 port. */
int64_t zap_tls_test_mtls_server(void *cert_, void *key_, void *client_ca_) {
    char *cert = zap_net_dupz((const ZapStr *)cert_);
    char *key = zap_net_dupz((const ZapStr *)key_);
    char *cca = zap_net_dupz((const ZapStr *)client_ca_);
    if (!cert || !key || !cca) {
        free(cert);
        free(key);
        free(cca);
        zap_net_panic("tls: out of memory");
        return 0;
    }
    SSL_CTX *ctx = zap_tls_make_server_ctx(cert, key);
    if (ctx) {
        /* Require + verify the client certificate against the given CA bundle. */
        if (SSL_CTX_load_verify_locations(ctx, cca, NULL) != 1) {
            SSL_CTX_free(ctx);
            ctx = NULL;
        } else {
            SSL_CTX_set_verify(ctx, SSL_VERIFY_PEER | SSL_VERIFY_FAIL_IF_NO_PEER_CERT, NULL);
        }
    }
    free(cert);
    free(key);
    free(cca);
    if (!ctx) {
        zap_tls_ssl_panic("tls: _test_mtls_server: context setup failed");
        return 0;
    }
    ZAP_STACK_STR(loop, "127.0.0.1", 9);
    void *l_v = zap_net_listen(loop, 0); /* raises on failure */
    ZapSock *l = (ZapSock *)l_v;
    int lfd = l->fd;
    void *lpd = l->pd;
    int64_t port = zap_net_port(l_v);
    ZapTlsMtlsSrv *s = (ZapTlsMtlsSrv *)malloc(sizeof(ZapTlsMtlsSrv));
    if (!s) {
        SSL_CTX_free(ctx);
        zap_sock_shutdown(lfd, lpd);
        zap_net_panic("tls: out of memory");
        return 0;
    }
    s->fd = lfd;
    s->pd = lpd;
    s->ctx = ctx;
    zap_spawn(zap_tls_test_serve_mtls, s);
    return port;
}

/* ---- HTTP/1.1 ------------------------------------------------------------- *
 * A growable malloc byte buffer used to accumulate a message off a socket. It is
 * NUL-terminated after every append (one spare byte) so the textual header
 * scan can use memmem/strstr safely; the body may still contain NULs (length is
 * tracked separately). Never GC — it lives across recv parks. */
typedef struct {
    char *buf;
    size_t len;
    size_t cap;
} ZapDynBuf;

/* Robustness bounds against a hostile peer (zaplang-io/zap#1974), mirroring
 * CPython's http.client limits: the status/header section and any single
 * chunk-size or trailer line are capped so one connection cannot drive unbounded
 * allocation. */
#define ZAP_HTTP_MAX_HEADER_BYTES (64 * 1024)
#define ZAP_HTTP_MAX_LINE_BYTES (16 * 1024)
/* Default server request-body ceiling (#1994): bounds memory a single client can
 * drive via a huge Content-Length or an unbounded chunked body. Generous so
 * ordinary uploads are unaffected; a body past it is a catchable error the server
 * maps to 413. */
#define ZAP_HTTP_MAX_BODY_BYTES (64 * 1024 * 1024)

static int zap_dyn_reserve(ZapDynBuf *b, size_t extra) {
    /* Overflow-safe (#1974): a hostile Content-Length / chunk size must fail
     * allocation, never wrap `len + extra + 1` to a tiny value that then reports
     * success and is followed by an out-of-bounds memcpy. The capacity doubling
     * must not wrap to 0 either. A genuinely huge but non-wrapping request falls
     * through to realloc, which returns NULL -> -1 (a graceful OOM). */
    if (extra > SIZE_MAX - 1 - b->len) {
        return -1;
    }
    size_t need = b->len + extra + 1;
    if (need <= b->cap) {
        return 0;
    }
    size_t cap = b->cap ? b->cap : 256;
    while (cap < need) {
        if (cap > SIZE_MAX / 2) {
            cap = need; /* doubling would wrap: use the exact need */
            break;
        }
        cap *= 2;
    }
    char *nb = (char *)realloc(b->buf, cap);
    if (!nb) {
        return -1;
    }
    b->buf = nb;
    b->cap = cap;
    return 0;
}

static void zap_dyn_free(ZapDynBuf *b) {
    free(b->buf);
    b->buf = NULL;
    b->len = b->cap = 0;
}

/* Parse a chunk-size line [p, p+line): a non-empty run of hex digits optionally
 * followed by a chunk-extension (`;...`) or trailing whitespace. On success
 * returns 1 and writes the overflow-checked 64-bit value to *out. Returns 0 for
 * an empty, non-hex, or 64-bit-overflowing size — a malformed framing the caller
 * must reject rather than silently treat as the terminating zero chunk, and
 * never a wrapped size fed to memcpy (zaplang-io/zap#1974). A genuine final chunk
 * is literally "0", which parses to 1 with *out == 0, distinct from junk. */
static int zap_http_parse_chunk_size(const char *p, size_t line, uint64_t *out) {
    uint64_t v = 0;
    size_t i = 0;
    int any = 0;
    for (; i < line; i++) {
        char c = p[i];
        int d;
        if (c >= '0' && c <= '9') {
            d = c - '0';
        } else if (c >= 'a' && c <= 'f') {
            d = c - 'a' + 10;
        } else if (c >= 'A' && c <= 'F') {
            d = c - 'A' + 10;
        } else {
            break; /* end of the size token */
        }
        if (v > (UINT64_MAX >> 4)) {
            return 0; /* a 17th+ significant hex digit would overflow 64 bits */
        }
        v = (v << 4) | (uint64_t)d;
        any = 1;
    }
    if (!any) {
        return 0; /* empty size line */
    }
    if (i < line && p[i] != ';' && p[i] != ' ' && p[i] != '\t') {
        return 0; /* stray junk after the size (e.g. "zz", "3x") */
    }
    *out = v;
    return 1;
}

/* Read one chunk from the socket into `b`. Returns bytes read (0 = EOF), -1 on
 * error, or -2 when a read deadline elapses — a sentinel the caller turns into a
 * catchable TimeoutError rather than a silent EOF. `timeout_ms` is the per-park
 * deadline (I#485); `whole_deadline_ns` is the absolute whole-operation deadline
 * (I#567, computed once by the caller, 0 = none) — each park waits the nearer. */
static ssize_t zap_dyn_fill(ZapDynBuf *b, int fd, void *pd, int64_t timeout_ms,
                            int64_t whole_deadline_ns) {
    if (zap_dyn_reserve(b, 4096) != 0) {
        return -1;
    }
    for (;;) {
        int status = zap_io_status(pd, whole_deadline_ns);
        if (status) return status;
        ssize_t r = recv(fd, b->buf + b->len, b->cap - b->len - 1, 0);
        if (r > 0) {
            b->len += (size_t)r;
            b->buf[b->len] = '\0';
            return r;
        }
        if (r == 0) {
            b->buf[b->len] = '\0';
            return 0;
        }
        if (errno == EINTR) {
            continue;
        }
        if (errno == EAGAIN || errno == EWOULDBLOCK) {
            int p = zap_sock_park2(fd, pd, ZAP_POLL_READ, timeout_ms, whole_deadline_ns);
            if (p == -2 || p == -3) return p;
            if (p < 0) {
                return 0; /* closed: treat as EOF */
            }
            continue;
        }
        return -1;
    }
}

/* Case-insensitive lookup of header `name` in the raw header block [hbuf,hlen)
 * (the bytes between the request/status line and the blank line). Writes the
 * trimmed value into a fresh GC str via *out (empty str when absent). The header
 * block is malloc scratch, so this is called before any further park. */
static void *zap_http_header_value(const char *hbuf, size_t hlen, const char *name) {
    size_t nlen = strlen(name);
    size_t i = 0;
    while (i < hlen) {
        /* start of a header line */
        size_t line = i;
        while (i < hlen && hbuf[i] != '\n') {
            i++;
        }
        size_t end = i; /* points at '\n' or hlen */
        if (end > line && hbuf[end - 1] == '\r') {
            end--;
        }
        /* does this line start with "name:" (case-insensitive)? */
        if (end - line > nlen && hbuf[line + nlen] == ':') {
            int match = 1;
            for (size_t k = 0; k < nlen; k++) {
                char a = hbuf[line + k];
                char b = name[k];
                if (a >= 'A' && a <= 'Z') {
                    a = (char)(a - 'A' + 'a');
                }
                if (b >= 'A' && b <= 'Z') {
                    b = (char)(b - 'A' + 'a');
                }
                if (a != b) {
                    match = 0;
                    break;
                }
            }
            if (match) {
                size_t v = line + nlen + 1;
                while (v < end && (hbuf[v] == ' ' || hbuf[v] == '\t')) {
                    v++;
                }
                return zap_str_new(hbuf + v, (int64_t)(end - v));
            }
        }
        i++; /* skip the '\n' */
    }
    return zap_str_new("", 0);
}

/* Content-Length from a header block. Returns the non-negative length, -1 if the
 * header is absent, or -2 if present but invalid — a strict, overflow-checked
 * decimal per RFC 9110 §8.6 (digits only, no sign, only trailing whitespace, must
 * fit a `long`). A hostile `18446744073709551617` or `5abc` is -2, which the
 * caller rejects, not a wrapped or prefix-truncated length (zaplang-io/zap#1974). */
static long zap_http_content_length(const char *hbuf, size_t hlen) {
    void *v = zap_http_header_value(hbuf, hlen, "Content-Length");
    ZapStr *s = (ZapStr *)v;
    if (s->len <= 0) {
        return -1;
    }
    unsigned long long n = 0;
    int any = 0;
    int64_t k = 0;
    for (; k < s->len; k++) {
        char ch = s->data[k];
        if (ch < '0' || ch > '9') {
            break;
        }
        unsigned d = (unsigned)(ch - '0');
        if (n > (ULLONG_MAX - d) / 10ULL) {
            return -2; /* decimal overflow */
        }
        n = n * 10ULL + d;
        any = 1;
    }
    if (!any) {
        return -2; /* no leading digit: sign, letter, or other junk */
    }
    for (; k < s->len; k++) {
        char ch = s->data[k];
        if (ch != ' ' && ch != '\t') {
            return -2; /* trailing junk after the digits */
        }
    }
    if (n > (unsigned long long)LONG_MAX) {
        return -2; /* valid digits but too large to frame as a body length */
    }
    return (long)n;
}

/* ---- HTTP response handle (client) ---------------------------------------- */
typedef struct {
    int64_t status;
    const ZapStr *headers; /* raw header block */
    const ZapStr *body;
    const ZapStr *final_url; /* URL the final response came from (#987); after any
                              * redirects this is the last URL dialed, else the
                              * original request URL. */
    void *chain;             /* list[str] of redirect targets followed in order
                              * (#987); the empty list when nothing was followed.
                              * A ZapList; typed void* so the GC desc tracks the
                              * slot as a plain pointer. */
    int64_t stream;          /* streaming body backend (#2366): 0 for an eager
                              * response (body fully read into `body`), else the
                              * address of a malloc'd `ZapHttpStream` the
                              * `http.body_reader` composes an io reader over. NOT
                              * a GC pointer and deliberately absent from the
                              * descriptor's offset list, so the precise collector
                              * never traces it (the stream is non-GC malloc). */
} ZapHttpResp;

static const int32_t zap_off_httpresp[] = {
    (int32_t)offsetof(ZapHttpResp, headers),
    (int32_t)offsetof(ZapHttpResp, body),
    (int32_t)offsetof(ZapHttpResp, final_url),
    (int32_t)offsetof(ZapHttpResp, chain),
};
static const ZapTypeDesc zap_desc_httpresp = {(int64_t)sizeof(ZapHttpResp), ZAP_TD_PRECISE, 4,
                                              zap_off_httpresp};

/* ---- HTTP request handle (server) ----------------------------------------- */
typedef struct {
    const ZapStr *method;
    const ZapStr *path;
    const ZapStr *headers; /* raw header block */
    const ZapStr *body;
    const ZapStr *version; /* request-line HTTP version token, e.g. "HTTP/1.1" */
    int64_t stream;        /* streaming body backend (#2366): 0 for an eager
                            * request (body fully read into `body`), else a
                            * malloc'd `ZapHttpStream` address the
                            * `http.req_body_reader` composes an io reader over.
                            * Non-GC, absent from the descriptor's offset list. */
} ZapHttpReq;

static const int32_t zap_off_httpreq[] = {
    (int32_t)offsetof(ZapHttpReq, method),  (int32_t)offsetof(ZapHttpReq, path),
    (int32_t)offsetof(ZapHttpReq, headers), (int32_t)offsetof(ZapHttpReq, body),
    (int32_t)offsetof(ZapHttpReq, version),
};
static const ZapTypeDesc zap_desc_httpreq = {(int64_t)sizeof(ZapHttpReq), ZAP_TD_PRECISE, 5,
                                             zap_off_httpreq};

/* Split a message in `b` at the blank line into header-block length and body
 * offset. Returns 0 and sets *hlen (bytes up to, excluding, the blank line) and
 * *body_off (first body byte) on success; -1 if no header terminator is present. */
static int zap_http_split(const ZapDynBuf *b, size_t *hlen, size_t *body_off) {
    const char *p = zap_memfind(b->buf, b->len, "\r\n\r\n", 4);
    size_t sep = 4;
    if (!p) {
        p = zap_memfind(b->buf, b->len, "\n\n", 2);
        sep = 2;
    }
    if (!p) {
        return -1;
    }
    *hlen = (size_t)(p - b->buf);
    *body_off = *hlen + sep;
    return 0;
}

/* ---- client transport (plaintext or TLS) ---------------------------------- *
 * The client is scheme-agnostic: `http://` dials via `net` and `https://` via
 * `tls` (ticket #147, default port 443, certificate + hostname verification ON).
 * A `ZapHttpConn` holds the raw transport (fd/pd, plus the OpenSSL session when
 * TLS) so the request/response code below is written once over these helpers.
 * The TLS session is held raw — never a GC `ZapTls` handle — so nothing GC is
 * carried across the recv parks, exactly as the plaintext path holds fd/pd. */
typedef struct {
    int tls;
    int fd;
    void *pd;
    SSL *ssl;     /* NULL unless tls */
    SSL_CTX *ctx; /* NULL unless tls */
    int64_t deadline_ns; /* absolute monotonic whole-request deadline (#986), 0 =
                          * unbounded (today's behavior). Bounds every read park
                          * on this connection via the fill seam below. */
    int proxied_plain;   /* 1 when this is a PLAINTEXT connection to an HTTP proxy
                          * (#2367): the request line then carries the absolute-form
                          * target (http://host/path) instead of origin-form. An
                          * https proxy uses a CONNECT tunnel and is NOT set here
                          * (the request is origin-form inside the tunnel). 0 for a
                          * direct connection — the default, so non-proxy dials and
                          * every existing path are byte-for-byte unchanged. */
} ZapHttpConn;

/* Per-dial options threaded from an `http.Client` through `zap_http_dial`
 * (zaplang-io/zap#2378 source address, #2379 explicit proxy). A NULL `opts`
 * pointer — the one-shot verbs and the streaming client — means every field at
 * its default, so the dial is byte-for-byte the pre-#2378/#2379 behavior. */
enum { ZAP_HTTP_PROXY_ENV = 0, ZAP_HTTP_PROXY_EXPLICIT = 1, ZAP_HTTP_PROXY_DIRECT = 2 };
typedef struct {
    const char *src_host; /* #2378: numeric local address to bind before connect,
                           * or NULL for no bind (the default). */
    long src_port;        /* local port for the bind (0 = OS-chosen). */
    int proxy_mode;       /* #2379: ZAP_HTTP_PROXY_ENV (honour the environment, the
                           * default), _EXPLICIT (use proxy_host/port, ignore env)
                           * or _DIRECT (force a direct dial, ignore env). */
    const char *proxy_host; /* explicit proxy host (proxy_mode == EXPLICIT). */
    long proxy_port;        /* explicit proxy port. */
} ZapHttpDialOpts;

/* Streaming body backend (zaplang-io/zap#2366); the io CB-reader composes over
 * it. Defined here (ahead of the server streaming request reader that builds
 * one) but driven by the decoder/helpers near the end of this file. Carries no
 * GC pointer, so parks inside its fill are safe (same discipline as the one-shot
 * client: fd/pd/ssl in a C struct, bytes in a malloc'd buffer). */
enum { ZAP_HSTREAM_CL = 0, ZAP_HSTREAM_CHUNKED = 1, ZAP_HSTREAM_EOF = 2, ZAP_HSTREAM_DONE = 3 };
typedef struct {
    ZapHttpConn hc;    /* transport, copied by value (fd/pd/ssl/ctx/deadline). For
                        * an in-memory body hc.fd == -1 and hc.tls == 0. */
    int owns_conn;     /* 1 = this stream owns the connection and closes it at EOF
                        * (the client); 0 = it borrows a server/in-memory conn. */
    int closed;        /* 1 once the transport has been closed (fin or a fault). */
    ZapDynBuf raw;     /* raw transport bytes read but not yet framed out. */
    size_t raw_pos;    /* consumed prefix of raw (compacted away on refill). */
    int mode;          /* ZAP_HSTREAM_CL / _CHUNKED / _EOF / _DONE */
    uint64_t cl_remain;    /* CL mode: decoded body bytes still owed. */
    uint64_t chunk_remain; /* chunked mode: bytes left in the current chunk. */
    int phase;             /* chunked sub-state: 0 size line, 1 data, 2 trailing CRLF */
    int64_t read_timeout_ms;   /* per-park read timeout (server; 0 for the client). */
    int64_t whole_deadline_ns; /* absolute whole-stream deadline (0 = none). */
} ZapHttpStream;

/* Read one chunk over an established SSL into `b`. Returns bytes read (0 = clean
 * EOF / closed), -1 on error, or -2 when a `timeout_ms > 0` read deadline elapses
 * (I#485 over TLS, I#556) — the sentinel the caller turns into a catchable
 * TimeoutError. The TLS twin of `zap_dyn_fill`. `timeout_ms` is the per-park
 * deadline (0 = park forever — the client always passes 0/0, so its behavior is
 * unchanged); `whole_deadline_ns` is the absolute whole-operation deadline (I#567,
 * computed once by the caller, 0 = none). The server read path threads the
 * connection's `net.set_read_timeout` / `net.set_read_deadline` through. */
static ssize_t zap_http_tls_fill(ZapDynBuf *b, SSL *ssl, int fd, void *pd, int64_t timeout_ms,
                                 int64_t whole_deadline_ns) {
    if (zap_dyn_reserve(b, 4096) != 0) {
        return -1;
    }
    size_t avail = b->cap - b->len - 1;
    if (avail > (1u << 20)) {
        avail = 1u << 20; /* SSL_read's count is an int; bound it */
    }
    for (;;) {
        int status = zap_io_status(pd, whole_deadline_ns);
        if (status) return status;
        ERR_clear_error(); /* #2009: empty the error queue before the op */
        int r = SSL_read(ssl, b->buf + b->len, (int)avail);
        if (r > 0) {
            b->len += (size_t)r;
            b->buf[b->len] = '\0';
            return r;
        }
        /* Classify the non-positive return. WANT_READ/WANT_WRITE park (bounded by
         * the per-park timeout AND the whole-op deadline); a read-deadline timeout
         * is the -2 sentinel; a closed fd or a clean close_notify is EOF; anything
         * else is a hard error. This mirrors `zap_tls_want` but threads the
         * deadlines so the park can time out (that helper hardcodes an unbounded
         * park). */
        int e = SSL_get_error(ssl, r);
        if (e == SSL_ERROR_WANT_READ || e == SSL_ERROR_WANT_WRITE) {
            int mode = (e == SSL_ERROR_WANT_WRITE) ? ZAP_POLL_WRITE : ZAP_POLL_READ;
            int p = zap_sock_park2(fd, pd, mode, timeout_ms, whole_deadline_ns);
            if (p == -2 || p == -3) {
                b->buf[b->len] = '\0';
                return p;
            }
            if (p < 0) {
                b->buf[b->len] = '\0';
                return 0; /* closed under us -> EOF */
            }
            continue; /* parked -> ready, retry SSL_read */
        }
        b->buf[b->len] = '\0';
        return (e == SSL_ERROR_ZERO_RETURN) ? 0 : -1; /* clean shutdown -> EOF */
    }
}

/* Send all `len` bytes over the connection. Returns 0 on success, -1 on error. */
static int zap_httpconn_send_all(ZapHttpConn *c, const char *data, size_t len) {
    if (c->tls) {
        int status = zap_tls_write_all(c->ssl, c->fd, c->pd, data, len);
        return status == -4 ? -3 : status == -5 ? -2 : status < 0 ? -1 : 0;
    }
    ssize_t status = zap_sock_send_all(c->fd, c->pd, data, len);
    return status < 0 ? (int)status : 0;
}

/* Read one chunk into `b`. Returns bytes read (0 = EOF), -1 on error, or -2 when
 * the whole-request deadline (#986) elapses — the sentinel the caller turns into
 * a catchable TimeoutError. The per-park timeout stays 0 (the client has no
 * between-byte read-timeout surface); `c->deadline_ns` is the absolute
 * whole-request deadline shared by connect + every read across redirect hops
 * (0 = unbounded, the pre-#986 behavior). */
static ssize_t zap_httpconn_fill(ZapHttpConn *c, ZapDynBuf *b) {
    if (c->tls) {
        return zap_http_tls_fill(b, c->ssl, c->fd, c->pd, 0, c->deadline_ns);
    }
    return zap_dyn_fill(b, c->fd, c->pd, 0, c->deadline_ns);
}

/* Shut down and close the connection (the TLS session + context when present). */
static void zap_httpconn_close(ZapHttpConn *c) {
    if (c->tls && c->ssl) {
        ERR_clear_error(); /* #2009: empty the error queue before the op */
        SSL_shutdown(c->ssl);
        SSL_free(c->ssl);
        c->ssl = NULL;
    }
    if (c->tls && c->ctx) {
        SSL_CTX_free(c->ctx);
        c->ctx = NULL;
    }
    zap_sock_shutdown(c->fd, c->pd);
    c->fd = -1;
    c->pd = NULL;
}

/* ---- server transport seam (I#556) ---------------------------------------- *
 * `http.read_request` and `http.respond` take a connection as the opaque `bytes`
 * handle, which is EITHER a plaintext `ZapSock` (net.accept) or a TLS `ZapTls`
 * (tls.accept). These two helpers are the only transport-aware code in the
 * server request/response path: they dispatch on the handle's leading `kind` tag
 * so the ONE request parser and the ONE response writer below serve both
 * transports — plaintext through recv()/send() + the netpoller park, TLS through
 * SSL_read/SSL_write + the WANT_READ/WANT_WRITE park. The per-connection read
 * deadline (net.set_read_timeout, I#485) is read from whichever handle it is and
 * threaded into the fill, so a read timeout fires uniformly over TLS too; the
 * whole-operation deadline (net.set_read_deadline, I#567) is computed once by the
 * caller and passed in, so it bounds a whole multi-chunk read over both. */

/* Read one chunk from a server connection into `b`. Returns bytes read (0 = EOF),
 * -1 on error, -2 when a read deadline elapses (caller raises TimeoutError).
 * `whole_deadline_ns` is the absolute whole-op deadline (0 = none), fixed for the
 * duration of one `http.read_request`; the per-park timeout is read per-handle. */
static ssize_t zap_http_srv_fill(void *c_, ZapDynBuf *b, int64_t whole_deadline_ns) {
    if (((ZapConnHdr *)c_)->kind == ZAP_CONN_TLS) {
        ZapTls *t = (ZapTls *)c_;
        return zap_http_tls_fill(b, t->ssl, t->fd, t->pd, t->read_timeout_ms, whole_deadline_ns);
    }
    ZapSock *s = (ZapSock *)c_;
    return zap_dyn_fill(b, s->fd, s->pd, s->read_timeout_ms, whole_deadline_ns);
}

/* Write all `len` bytes over a server connection. Returns 0 on success, -1 on
 * error. The response-write twin of `zap_http_srv_fill`. */
static int zap_http_srv_send_all(void *c_, const char *data, size_t len) {
    if (((ZapConnHdr *)c_)->kind == ZAP_CONN_TLS) {
        ZapTls *t = (ZapTls *)c_;
        int status = zap_tls_write_all(t->ssl, t->fd, t->pd, data, len);
        return status == -4 ? -3 : status == -5 ? -2 : status < 0 ? -1 : 0;
    }
    ZapSock *s = (ZapSock *)c_;
    ssize_t status = zap_sock_send_all(s->fd, s->pd, data, len);
    return status < 0 ? (int)status : 0;
}

/* http.request(method, url, body) -> response handle. Opens a connection (plain
 * `http://` via net, or `https://` via TLS with verification on — ticket #147),
 * sends a Connection: close request, reads the whole response to EOF, parses it. */
/* Case-insensitive compare of a ZapStr header name against a NUL-terminated
 * ASCII name. Used to spot transport-managed / defaulted headers in a
 * caller-supplied header map so we don't emit duplicates. */
static int zap_http_name_eq(const ZapStr *name, const char *lit) {
    size_t llen = strlen(lit);
    if (name->len != (int64_t)llen) {
        return 0;
    }
    for (size_t k = 0; k < llen; k++) {
        char a = name->data[k];
        char b = lit[k];
        if (a >= 'A' && a <= 'Z') {
            a = (char)(a - 'A' + 'a');
        }
        if (b >= 'A' && b <= 'Z') {
            b = (char)(b - 'A' + 'a');
        }
        if (a != b) {
            return 0;
        }
    }
    return 1;
}

/* Is `name` a header the transport computes itself (Host / Content-Length /
 * Connection)? Such a header from a caller-supplied map is dropped so the wire
 * request carries exactly one. Content-Type is NOT here: callers may override
 * the default (that is the whole point of #280 for JSON/SigV4 clients). */
static int zap_http_hdr_managed(const ZapStr *name) {
    return zap_http_name_eq(name, "Host") || zap_http_name_eq(name, "Content-Length") ||
           zap_http_name_eq(name, "Connection");
}

/* ---- request/response header & line validation (#1973) ------------------- *
 * CR/LF/NUL and other illegal characters in the method, URL or any header
 * name/value would otherwise be copied verbatim onto the wire, letting
 * attacker-influenced input inject extra header lines or a whole second
 * request/response (CWE-93 / CWE-113). Every client and server write path
 * validates its inputs BEFORE emitting a byte and raises a catchable
 * `ValueError` on a violation, mirroring CPython's `http.client` pre-send
 * checks. Because validation runs on the `ZapStr` (length-carrying) inputs, an
 * embedded NUL is caught too, rather than silently truncating the C string.
 * See decisions/stdlib/1973-http-wire-char-validation.md. */

/* RFC 9110 §5.6.2 token character (the field-name and method grammar). */
static int zap_http_is_tchar(unsigned char c) {
    if ((c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9')) {
        return 1;
    }
    switch (c) {
    case '!':
    case '#':
    case '$':
    case '%':
    case '&':
    case '\'':
    case '*':
    case '+':
    case '-':
    case '.':
    case '^':
    case '_':
    case '`':
    case '|':
    case '~':
        return 1;
    default:
        return 0;
    }
}

/* Each returns NULL when the input is clean, else a static error message. */
static const char *zap_http_bad_method(const char *d, int64_t n) {
    if (n <= 0) {
        return "http: method must not be empty";
    }
    for (int64_t i = 0; i < n; i++) {
        if (!zap_http_is_tchar((unsigned char)d[i])) {
            return "http: method contains an invalid character";
        }
    }
    return NULL;
}

static const char *zap_http_bad_url(const char *d, int64_t n) {
    if (n <= 0) {
        return "http: url must not be empty";
    }
    for (int64_t i = 0; i < n; i++) {
        unsigned char c = (unsigned char)d[i];
        if (c == ' ') {
            return "http: url must not contain a space";
        }
        if (c < 0x20 || c == 0x7f) {
            return "http: url must not contain a control character";
        }
    }
    return NULL;
}

static const char *zap_http_bad_header_name(const char *d, int64_t n) {
    if (n <= 0) {
        return "http: header name must not be empty";
    }
    for (int64_t i = 0; i < n; i++) {
        if (!zap_http_is_tchar((unsigned char)d[i])) {
            return "http: header name contains an invalid character";
        }
    }
    return NULL;
}

static const char *zap_http_bad_header_value(const char *d, int64_t n) {
    for (int64_t i = 0; i < n; i++) {
        unsigned char c = (unsigned char)d[i];
        if (c == '\r' || c == '\n' || c == '\0') {
            return "http: header value must not contain CR, LF or NUL";
        }
    }
    return NULL;
}

/* Validate every live entry of a caller header map (names and values). Managed
 * names are validated too: a bad character is rejected even when the header is
 * later dropped/recomputed, so nothing attacker-influenced reaches the
 * sizing/copy loops. Returns NULL or a static error message. */
static const char *zap_http_bad_headers(const ZapDict *hdrs) {
    if (!hdrs) {
        return NULL;
    }
    for (int64_t e = 0; e < hdrs->cap; e++) {
        if (zap_d_tags(hdrs)[e] < 2) { /* skip empty / tombstone slots (#840) */
            continue;
        }
        const ZapStr *name = (const ZapStr *)(intptr_t)zap_d_keys(hdrs)[e];
        const ZapStr *val = (const ZapStr *)(intptr_t)zap_d_vals(hdrs)[e];
        const char *err = zap_http_bad_header_name(name->data, name->len);
        if (err) {
            return err;
        }
        err = zap_http_bad_header_value(val->data, val->len);
        if (err) {
            return err;
        }
    }
    return NULL;
}

/* One flat (name, value) header pair. The representation the client request
 * builder (`zap_http_send_req`) and the server response writer
 * (`zap_http_respond_core` / `zap_http_begin_response_core`) both work over,
 * regardless of whether the caller passed a `dict[str, str]` or a
 * `list[(str, str)]` of pairs — the pair form carries order + duplicates, so a
 * repeated header (two `Set-Cookie`, two `Accept`) survives onto the wire
 * (zaplang-io/zap#1998 responses, #2375 requests). */
typedef struct {
    const ZapStr *name;
    const ZapStr *val;
} ZapHdrKV;

/* Validate every caller header pair (names + values) before a byte is written,
 * so a CR/LF/NUL cannot inject a header or split the message (#1973). Returns
 * NULL when clean, else a static message. */
static const char *zap_http_bad_kv(const ZapHdrKV *kv, size_t n) {
    for (size_t i = 0; i < n; i++) {
        const char *err = zap_http_bad_header_name(kv[i].name->data, kv[i].name->len);
        if (err) {
            return err;
        }
        err = zap_http_bad_header_value(kv[i].val->data, kv[i].val->len);
        if (err) {
            return err;
        }
    }
    return NULL;
}

/* Flatten a caller headers object into a malloc'd flat (name, value) array:
 * a `dict[str, str]` (is_list == 0) in slot order, or a `list[(str, str)]` of
 * pairs (is_list != 0) in list order with duplicates preserved (#2375). *n_out
 * is the entry count; returns NULL (and *n_out == 0) for an empty/absent map.
 * The entries point at the live GC `ZapStr` key/value objects, so the result
 * must be consumed before any safepoint that could move them (the caller builds
 * the whole request/response buffer from it with no intervening park, the same
 * discipline the dict path already used). Caller frees the array. */
static ZapHdrKV *zap_http_kv_flatten(void *headers, int is_list, size_t *n_out) {
    *n_out = 0;
    if (!headers) {
        return NULL;
    }
    if (is_list) {
        size_t n = (size_t)zap_list_len(headers);
        if (!n) {
            return NULL;
        }
        ZapHdrKV *kv = (ZapHdrKV *)malloc(n * sizeof *kv);
        if (!kv) {
            zap_net_panic("http: out of memory");
            return NULL;
        }
        for (size_t i = 0; i < n; i++) {
            void *tup = zap_list_get_ptr(headers, (int64_t)i);
            const ZapStr *const *f = (const ZapStr *const *)tup;
            kv[i].name = f[0];
            kv[i].val = f[1];
        }
        *n_out = n;
        return kv;
    }
    const ZapDict *d = (const ZapDict *)headers;
    size_t n = 0;
    for (int64_t e = 0; e < d->cap; e++) {
        if (zap_d_tags(d)[e] >= 2) {
            n++;
        }
    }
    if (!n) {
        return NULL;
    }
    ZapHdrKV *kv = (ZapHdrKV *)malloc(n * sizeof *kv);
    if (!kv) {
        zap_net_panic("http: out of memory");
        return NULL;
    }
    size_t k = 0;
    for (int64_t e = 0; e < d->cap && k < n; e++) {
        if (zap_d_tags(d)[e] < 2) {
            continue;
        }
        kv[k].name = (const ZapStr *)(intptr_t)zap_d_keys(d)[e];
        kv[k].val = (const ZapStr *)(intptr_t)zap_d_vals(d)[e];
        k++;
    }
    *n_out = n;
    return kv;
}

/* Validate a caller headers object (dict or list-of-pairs) for injection (#1973,
 * #2375), the shared check for the client request builder's two header shapes. */
static const char *zap_http_bad_headers_any(void *headers, int is_list) {
    size_t n = 0;
    ZapHdrKV *kv = zap_http_kv_flatten(headers, is_list, &n);
    const char *err = zap_http_bad_kv(kv, n);
    free(kv);
    return err;
}

/* Raise a catchable ValueError carrying a static message (#1973). */
static void zap_http_value_error(const char *m) {
    zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(m, (int64_t)strlen(m)));
}

/* ---- redirect credential scoping (#1976) --------------------------------- *
 * On a cross-origin redirect (a change of scheme, host or effective port) the
 * sensitive request headers Authorization / Proxy-Authorization / Cookie are
 * dropped for the rest of the chain, matching requests/urllib3, so a caller's
 * credentials never reach a host they were not addressed to. See
 * decisions/stdlib/1976-redirect-credential-scoping.md. */
static int zap_http_sensitive(const ZapStr *name) {
    return zap_http_name_eq(name, "Authorization") ||
           zap_http_name_eq(name, "Proxy-Authorization") || zap_http_name_eq(name, "Cookie");
}

/* Defined after zap_http_url_parse (origin = scheme/host/port). Returns 1 when
 * the two absolute URLs share an origin; 0 otherwise, or when either URL fails
 * to parse (fail-closed: an unparseable target is treated as cross-origin). */
static int zap_http_same_origin(const char *a, const char *b);

/* The one-shot verbs (zap_http_do_once) share the pooled client's URL parser,
 * dial, request builder and response framer (#1979/#1982/#1985/#1987), all
 * defined further down; forward-declared here, with the URL struct they pass. */
typedef struct {
    int tls;
    char *host;       /* malloc'd, NUL-terminated, no port, no brackets */
    long port;
    int is_ipv6;      /* host was an IPv6 literal ([..]) — bracket it in Host */
    int default_port; /* port == the scheme default (omit it from Host) */
    char *target;     /* malloc'd request-target: path[?query], no fragment, never empty */
} ZapHttpUrl;
static void zap_http_url_free(ZapHttpUrl *u);
static int zap_http_url_parse(const char *url_cstr, ZapHttpUrl *u);
static void zap_http_proto_panic(const char *msg);
static void zap_http_dial(const ZapHttpUrl *u, int64_t deadline_ns, SSL_CTX *ext_ctx, int verify,
                          const ZapHttpDialOpts *opts, ZapHttpConn *hc);
static int zap_http_send_req(ZapHttpConn *hc, const char *method, const ZapHttpUrl *u,
                             const ZapStr *body, void *headers, int headers_is_list,
                             int suppress_ctype, int strip_sensitive, int add_close);
static int zap_http_read_one(ZapHttpConn *hc, const char *method, int64_t max_response_bytes,
                             long *status_out, char **headers_out, size_t *headers_len_out,
                             char **body_out, size_t *body_len_out, int *reusable_out);

/* HTTP/1.1 client core (ticket #104; request headers #280). One request/response
 * round-trip: `zap_http_do` (below) layers redirect-following over this. `url_cstr`
 * is a NUL-terminated absolute URL owned by the caller (never freed here).
 * `headers_` is an optional `dict[str,str]` (NULL for the no-header forms): each
 * live entry is emitted as a `Name: Value` header line, except the
 * transport-managed ones (zap_http_hdr_managed). A caller-supplied Content-Type
 * suppresses the default text/plain, unless `suppress_ctype` is set — the
 * redirect path sets it when a method-downgrading redirect has dropped the body,
 * so a stale Content-Type is not carried onto the follow-up GET. Keys and values
 * are copied into the malloc request buffer before any send, so the GC dict is
 * only touched while it is still rooted by the caller's frame. */
static void *zap_http_do_once(const ZapStr *method, const char *url_cstr,
                              const ZapStr *body, void *hdrs, int hdrs_is_list,
                              int suppress_ctype, int strip_sensitive, int64_t deadline_ns) {
    char *mz = zap_net_dupz(method);
    if (!mz) {
        zap_net_panic("http: out of memory");
        return NULL;
    }

    /* Parse + validate the URL (#1985) before any dial: an invalid URL is a
     * ValueError, out of memory is raised as such. */
    ZapHttpUrl u;
    int pr = zap_http_url_parse(url_cstr, &u);
    if (pr != 0) {
        free(mz);
        if (pr == -2) {
            zap_http_value_error("http: invalid URL");
        } else {
            zap_net_panic("http: out of memory");
        }
        return NULL;
    }

    /* Dial a fresh (non-pooled) connection, then send + read ONE response through
     * the SAME request builder and response framer as the pooled client
     * (zaplang-io/zap#1979/#1982/#1985/#1987): correct Host/Content-Length, proper
     * chunked / Content-Length / EOF framing, bodiless HEAD/204/304, interim 1xx
     * skipped, and status-line / truncation validation. `add_close = 1` asks the
     * server to close after the one response (the one-shot verbs do not pool). */
    ZapHttpConn hc;
    /* The one-shot verbs use the default per-dial TLS context with verification
     * on; a custom context / disabled verification is a property of http.Client
     * (#2002), the connection-reusing path below. */
    zap_http_dial(&u, deadline_ns, NULL, 1, NULL, &hc); /* raises on connect / DNS failure */

    int sent =
        zap_http_send_req(&hc, mz, &u, body, hdrs, hdrs_is_list, suppress_ctype, strip_sensitive, 1);
    if (sent < 0) {
        zap_httpconn_close(&hc);
        zap_http_url_free(&u);
        free(mz);
        zap_io_panic(sent, "http: send failed");
        return NULL;
    }

    long status = 0;
    char *rhdr = NULL, *rbody = NULL;
    size_t rhdr_len = 0, rbody_len = 0;
    int reusable = 0;
    int rc = zap_http_read_one(&hc, mz, 0 /* no response cap on the one-shot verbs */, &status,
                               &rhdr, &rhdr_len, &rbody, &rbody_len, &reusable);
    /* read_one closes hc on every raising path; close it here on the success and
     * stale paths (this connection is never pooled). */
    zap_httpconn_close(&hc);
    zap_http_url_free(&u);
    free(mz);
    if (rc == 1) {
        /* peer closed before sending any byte: an empty reply (#1979). */
        free(rhdr);
        free(rbody);
        zap_http_proto_panic("http: remote closed before sending a response");
        return NULL;
    }
    if (g_is_cancelled()) {
        free(rhdr);
        free(rbody);
        zap_raise(cancelled_exc());
        return NULL;
    }

    /* Build the GC result at the end (no park after this point). */
    void *headers = zap_str_new(rhdr ? rhdr : "", (int64_t)rhdr_len);
    void *bodyobj = zap_str_new(rbody ? rbody : "", (int64_t)rbody_len);
    free(rhdr);
    free(rbody);

    ZapHttpResp *resp = (ZapHttpResp *)zap_obj(&zap_desc_httpresp);
    resp->status = (int64_t)status;
    resp->headers = (const ZapStr *)headers;
    resp->body = (const ZapStr *)bodyobj;
    resp->final_url = NULL; /* filled by the zap_http_do redirect wrapper */
    resp->chain = NULL;
    resp->stream = 0; /* eager body: not a streaming response (#2366) */
    return resp;
}

/* ---- redirect following (#987, D-0222) ------------------------------------ *
 * `zap_http_do` wraps the single-shot core in a redirect loop: it follows 3xx
 * responses that carry a `Location`, resolving each (possibly relative) target
 * against the current URL with `zap_url_join` (the same RFC-3986 resolution as
 * `url.join`), up to ZAP_HTTP_MAX_REDIRECTS hops. Method/body across a hop follow
 * the browser/`requests` rules: 303 -> GET (body dropped); 301/302 downgrade only
 * a POST to GET (body dropped), other methods preserved; 307/308 preserve method
 * and body. The chain of resolved targets and the final URL are recorded on the
 * response (`http.redirects` / `http.final_url`).
 *
 * GC: every URL followed is accumulated in malloc'd C strings, never a GC object
 * held across a network park — the GC `chain` list and `final_url` are built only
 * at the very end, after the last response, where no further park occurs. */
#define ZAP_HTTP_MAX_REDIRECTS 10

/* malloc NUL-terminated copy of a C string (chain bookkeeping); NULL on OOM. */
static char *zap_http_cstr_dup(const char *s) {
    size_t n = strlen(s);
    char *o = (char *)malloc(n + 1);
    if (o) {
        memcpy(o, s, n + 1);
    }
    return o;
}

/* Full case-insensitive compare of a NUL-terminated method against a literal. */
static int zap_http_method_is(const char *m, const char *lit) {
    size_t i = 0;
    for (;;) {
        char a = m[i];
        char b = lit[i];
        if (a >= 'A' && a <= 'Z') {
            a = (char)(a - 'A' + 'a');
        }
        if (b >= 'A' && b <= 'Z') {
            b = (char)(b - 'A' + 'a');
        }
        if (a != b) {
            return 0;
        }
        if (!a) {
            return 1;
        }
        i++;
    }
}

/* RFC 9110 §9.2.2 idempotent methods — safe to transparently re-send on a stale
 * pooled connection. POST/PATCH are not, so a stale pooled connection is NOT
 * silently retried for them (#1975), which would risk a double-processed request
 * when the server acted on the first send before dropping the connection. */
static int zap_http_method_idempotent(const char *m) {
    return zap_http_method_is(m, "GET") || zap_http_method_is(m, "HEAD") ||
           zap_http_method_is(m, "PUT") || zap_http_method_is(m, "DELETE") ||
           zap_http_method_is(m, "OPTIONS") || zap_http_method_is(m, "TRACE");
}

/* Methods that carry a body often enough that an empty one still sends
 * Content-Length: 0 (so a server does not answer 411 Length Required) (#1987). */
static int zap_http_body_method(const char *m) {
    return zap_http_method_is(m, "POST") || zap_http_method_is(m, "PUT") ||
           zap_http_method_is(m, "PATCH");
}

/* Is `status` a redirect this client follows? */
static int zap_http_is_redirect(long status) {
    return status == 301 || status == 302 || status == 303 || status == 307 ||
           status == 308;
}

/* malloc'd NUL-terminated copy of response header `name`, or NULL when absent or
 * empty. The transient GC string from zap_http_header_value is copied out before
 * any park, so nothing GC is carried into the next request. */
static char *zap_http_resp_header_cstr(ZapHttpResp *resp, const char *name) {
    const ZapStr *s = (const ZapStr *)zap_http_header_value(
        resp->headers->data, (size_t)resp->headers->len, name);
    if (!s || s->len <= 0) {
        return NULL;
    }
    char *out = (char *)malloc((size_t)s->len + 1);
    if (!out) {
        return NULL;
    }
    memcpy(out, s->data, (size_t)s->len);
    out[s->len] = '\0';
    return out;
}

/* HTTP/1.1 client with redirect following. See the block comment above.
 * `timeout_ms` is the per-request TOTAL deadline (#986): 0 = unbounded (the
 * pre-#986 behavior), a positive value bounds connect + every read across ALL
 * redirect hops by one absolute monotonic deadline computed here once, and a
 * negative value is a ValueError (mirrors `net.set_read_timeout`). On expiry any
 * blocked connect/read raises a catchable TimeoutError. */
void *zap_http_do(void *method_, void *url_, void *body_, void *headers_, int headers_is_list,
                  int64_t timeout_ms) {
    const ZapStr *body = (const ZapStr *)body_;
    void *hdrs = headers_; /* a dict[str,str] or (headers_is_list) a list[(str,str)] (#2375) */

    if (timeout_ms < 0) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_str_new("http: timeout must be non-negative",
                                    (int64_t)sizeof("http: timeout must be non-negative") - 1));
        return NULL;
    }
    /* Reject injection vectors before any byte is dialed/sent (#1973): the
     * method, the URL and every caller header (names + values). Validated on
     * the length-carrying ZapStr inputs, so an embedded NUL is caught too. */
    {
        const ZapStr *m0 = (const ZapStr *)method_;
        const ZapStr *u0 = (const ZapStr *)url_;
        const char *err = zap_http_bad_method(m0->data, m0->len);
        if (!err) {
            err = zap_http_bad_url(u0->data, u0->len);
        }
        if (!err) {
            err = zap_http_bad_headers_any(hdrs, headers_is_list);
        }
        if (err) {
            zap_http_value_error(err);
            return NULL;
        }
    }

    /* One absolute monotonic deadline shared by every hop, so the budget spans
     * the whole exchange (connect + reads + redirects), not each hop afresh. */
    int64_t deadline_ns = (timeout_ms > 0) ? zap_deadline_after_ms(timeout_ms) : 0;

    char *cur = zap_net_dupz((const ZapStr *)url_);   /* current absolute URL */
    char *curm = zap_net_dupz((const ZapStr *)method_); /* current method */
    if (!cur || !curm) {
        free(cur);
        free(curm);
        zap_net_panic("http: out of memory");
        return NULL;
    }

    char **chain = NULL; /* resolved redirect targets, in order */
    size_t nchain = 0;
    int drop_body = 0;     /* this hop sends an empty body */
    int suppress_ctype = 0; /* and no caller Content-Type */
    int strip_sensitive = 0; /* drop Authorization/Cookie after a cross-origin hop (#1976) */
    ZAP_STACK_STR(empty, "", 0);
    ZapHttpResp *resp = NULL;

    for (int hop = 0;; hop++) {
        /* Method as a one-shot GC string; the body is either the caller's
         * original (still rooted by its frame) or the stack empty. Both are
         * consumed into the malloc request buffer before do_once's first park. */
        ZapStr *mZ = (ZapStr *)zap_str_new(curm, (int64_t)strlen(curm));
        const ZapStr *bodyArg = drop_body ? (const ZapStr *)empty : body;
        resp = (ZapHttpResp *)zap_http_do_once(mZ, cur, bodyArg, hdrs, headers_is_list,
                                               suppress_ctype, strip_sensitive, deadline_ns);
        long st = resp->status; /* captured before any later allocation */

        if (!zap_http_is_redirect(st)) {
            break; /* terminal response */
        }
        char *loc = zap_http_resp_header_cstr(resp, "Location");
        if (!loc) {
            break; /* 3xx without a usable Location — return it as-is */
        }
        if (hop >= ZAP_HTTP_MAX_REDIRECTS) {
            free(loc);
            for (size_t k = 0; k < nchain; k++) {
                free(chain[k]);
            }
            free(chain);
            free(cur);
            free(curm);
            zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                            zap_str_new("http: too many redirects",
                                        (int64_t)sizeof("http: too many redirects") - 1));
            return NULL;
        }

        /* Resolve Location against the current URL (RFC-3986 §5.2). The transient
         * ZapStrs and the join result are pure-CPU work with no park, copied to a
         * malloc string before the next request. */
        ZapStr *baseZ = (ZapStr *)zap_str_new(cur, (int64_t)strlen(cur));
        ZapStr *refZ = (ZapStr *)zap_str_new(loc, (int64_t)strlen(loc));
        ZapStr *joined = (ZapStr *)zap_url_join(baseZ, refZ);
        char *newurl = zap_net_dupz(joined);
        free(loc);
        if (!newurl) {
            for (size_t k = 0; k < nchain; k++) {
                free(chain[k]);
            }
            free(chain);
            free(cur);
            free(curm);
            zap_net_panic("http: out of memory");
            return NULL;
        }

        /* The redirect target comes from an untrusted Location header; reject a
         * resolved URL carrying a space/control char before it is dialed (#1973). */
        {
            const char *uerr = zap_http_bad_url(newurl, (int64_t)strlen(newurl));
            if (uerr) {
                free(newurl);
                for (size_t k = 0; k < nchain; k++) {
                    free(chain[k]);
                }
                free(chain);
                free(cur);
                free(curm);
                zap_http_value_error(uerr);
                return NULL;
            }
        }

        /* Record the hop. */
        char **grown = (char **)realloc(chain, (nchain + 1) * sizeof(char *));
        if (!grown) {
            free(newurl);
            for (size_t k = 0; k < nchain; k++) {
                free(chain[k]);
            }
            free(chain);
            free(cur);
            free(curm);
            zap_net_panic("http: out of memory");
            return NULL;
        }
        chain = grown;
        chain[nchain] = zap_http_cstr_dup(newurl);
        nchain++;

        /* A redirect that leaves the current origin drops the sensitive headers
         * for the rest of the chain (#1976); once set the flag stays set. */
        if (!strip_sensitive && !zap_http_same_origin(cur, newurl)) {
            strip_sensitive = 1;
        }

        /* Method/body across the hop (see the block comment). */
        if (st == 303) {
            if (!zap_http_method_is(curm, "HEAD")) {
                free(curm);
                curm = zap_http_cstr_dup("GET");
                drop_body = 1;
            }
        } else if (st == 301 || st == 302) {
            if (zap_http_method_is(curm, "POST")) {
                free(curm);
                curm = zap_http_cstr_dup("GET");
                drop_body = 1;
            }
        } /* 307 / 308: preserve method and body */
        suppress_ctype = drop_body;

        free(cur);
        cur = newurl;
    }

    /* Terminal response in hand: no further park, so build the GC results now. */
    resp->final_url = (const ZapStr *)zap_str_new(cur, (int64_t)strlen(cur));
    void *chainlist = zap_list_new();
    for (size_t k = 0; k < nchain; k++) {
        zap_list_push_ptr(chainlist, zap_str_new(chain[k], (int64_t)strlen(chain[k])));
        free(chain[k]);
    }
    free(chain);
    free(cur);
    free(curm);
    resp->chain = chainlist;
    return resp;
}

/* http.final_url(resp) -> str. The URL the returned response came from: the last
 * URL dialed after any redirects, or the original request URL (#987). */
void *zap_http_final_url(void *resp_) { return (void *)((ZapHttpResp *)resp_)->final_url; }

/* http.redirects(resp) -> list[str]. The redirect targets followed, in order;
 * the empty list when none were (#987). A response that never went through the
 * redirect wrapper (a raw parse) has no chain: it followed no redirects, so it
 * reads as an empty list (#2638). */
void *zap_http_redirects(void *resp_) {
    void *chain = ((ZapHttpResp *)resp_)->chain;
    return chain ? chain : zap_list_new();
}

/* http.request(method, url, body) — no caller headers. */
void *zap_http_request(void *method_, void *url_, void *body_) {
    return zap_http_do(method_, url_, body_, NULL, 0, 0);
}

/* http.request(method, url, body, headers) — with a `dict[str,str]` (#280). */
void *zap_http_request_h(void *method_, void *url_, void *body_, void *headers_) {
    return zap_http_do(method_, url_, body_, headers_, 0, 0);
}

/* http.request(method, url, body, headers, timeout_ms) — with a total deadline
 * (#986). `headers` is always present (the seam binder defaults it to `{}` when a
 * caller supplies only `timeout`). */
void *zap_http_request_ht(void *method_, void *url_, void *body_, void *headers_,
                          int64_t timeout_ms) {
    return zap_http_do(method_, url_, body_, headers_, 0, timeout_ms);
}

void *zap_http_get(void *url_) {
    ZAP_STACK_STR(g, "GET", 3);
    ZAP_STACK_STR(empty, "", 0);
    return zap_http_do(g, url_, empty, NULL, 0, 0);
}

void *zap_http_get_h(void *url_, void *headers_) {
    ZAP_STACK_STR(g, "GET", 3);
    ZAP_STACK_STR(empty, "", 0);
    return zap_http_do(g, url_, empty, headers_, 0, 0);
}

/* http.get(url[, headers], timeout_ms) — total deadline (#986). */
void *zap_http_get_ht(void *url_, void *headers_, int64_t timeout_ms) {
    ZAP_STACK_STR(g, "GET", 3);
    ZAP_STACK_STR(empty, "", 0);
    return zap_http_do(g, url_, empty, headers_, 0, timeout_ms);
}

void *zap_http_post(void *url_, void *body_) {
    ZAP_STACK_STR(p, "POST", 4);
    return zap_http_do(p, url_, body_, NULL, 0, 0);
}

void *zap_http_post_h(void *url_, void *body_, void *headers_) {
    ZAP_STACK_STR(p, "POST", 4);
    return zap_http_do(p, url_, body_, headers_, 0, 0);
}

/* http.post(url, body[, headers], timeout_ms) — total deadline (#986). */
void *zap_http_post_ht(void *url_, void *body_, void *headers_, int64_t timeout_ms) {
    ZAP_STACK_STR(p, "POST", 4);
    return zap_http_do(p, url_, body_, headers_, 0, timeout_ms);
}

/* ---- repeatable request headers (zaplang-io/zap#2375) -------------------- *
 * The `_hl` / `_htl` entries take the `headers` argument as a `list[(str, str)]`
 * of pairs (order + duplicates preserved on the wire) instead of a dict, so a
 * client can send a repeated request header (two `Accept`). They route through
 * the SAME `zap_http_do` with `headers_is_list = 1`; the request builder's flat
 * (name, value) chokepoint (`zap_http_send_req`) emits either shape. The dict
 * forms above are unchanged. */
void *zap_http_request_hl(void *method_, void *url_, void *body_, void *pairs_) {
    return zap_http_do(method_, url_, body_, pairs_, 1, 0);
}
void *zap_http_request_htl(void *method_, void *url_, void *body_, void *pairs_,
                           int64_t timeout_ms) {
    return zap_http_do(method_, url_, body_, pairs_, 1, timeout_ms);
}
void *zap_http_get_hl(void *url_, void *pairs_) {
    ZAP_STACK_STR(g, "GET", 3);
    ZAP_STACK_STR(empty, "", 0);
    return zap_http_do(g, url_, empty, pairs_, 1, 0);
}
void *zap_http_get_htl(void *url_, void *pairs_, int64_t timeout_ms) {
    ZAP_STACK_STR(g, "GET", 3);
    ZAP_STACK_STR(empty, "", 0);
    return zap_http_do(g, url_, empty, pairs_, 1, timeout_ms);
}
void *zap_http_post_hl(void *url_, void *body_, void *pairs_) {
    ZAP_STACK_STR(p, "POST", 4);
    return zap_http_do(p, url_, body_, pairs_, 1, 0);
}
void *zap_http_post_htl(void *url_, void *body_, void *pairs_, int64_t timeout_ms) {
    ZAP_STACK_STR(p, "POST", 4);
    return zap_http_do(p, url_, body_, pairs_, 1, timeout_ms);
}

/* ===== keep-alive connection pool + single-response framing (#990/#1049) =====
 *
 * `http.Client` (a prelude struct) owns a `ZapHttpPool` addressed by an int64
 * handle. The pool is NON-GC malloc memory — a stable address never moved by the
 * precise-Immix collector — so the C code may hold it across network parks
 * safely; it owns only non-GC resources (the idle-connection list and the live
 * fd/pd/SSL in each), freed by `http.Client.close()`. The GC `ZapHttpResp` is
 * built only at the very end, after the last park, exactly as `zap_http_do_once`.
 *
 * Reuse requires reading EXACTLY one response (so the socket is left at a clean
 * message boundary): `zap_http_read_one` frames the body by `Content-Length` or
 * decodes `Transfer-Encoding: chunked`. A connection is returned to the pool only
 * when the response was fully framed AND keep-alive applies (HTTP/1.1 without
 * `Connection: close`, or HTTP/1.0 with `Connection: keep-alive`). A pooled
 * connection the peer has since closed is detected (EOF before any response
 * byte) and retried once on a fresh dial. */

static void zap_http_url_free(ZapHttpUrl *u) {
    free(u->host);
    free(u->target);
    u->host = NULL;
    u->target = NULL;
}

/* Case-insensitive compare of [s, s+len) to the whole of `lit`. */
static int zap_http_ci_eq(const char *s, size_t len, const char *lit) {
    if (strlen(lit) != len) {
        return 0;
    }
    for (size_t i = 0; i < len; i++) {
        char a = s[i];
        char b = lit[i];
        if (a >= 'A' && a <= 'Z') {
            a = (char)(a - 'A' + 'a');
        }
        if (b >= 'A' && b <= 'Z') {
            b = (char)(b - 'A' + 'a');
        }
        if (a != b) {
            return 0;
        }
    }
    return 1;
}

/* Parse an absolute http(s) URL into scheme/host/port/request-target, strictly
 * (zaplang-io/zap#1985): the scheme is case-insensitive and must be http or
 * https (a missing or unknown scheme is rejected); userinfo is accepted and
 * dropped; an IPv6 literal host keeps its inner address and is bracketed in the
 * Host header; the port is range-checked; the query is preserved in the target
 * and the fragment is dropped; a query with no path yields "/?...". Returns 0 on
 * success (host + target malloc'd, freed via zap_http_url_free), -1 on OOM, or -2
 * on an invalid URL (the caller raises ValueError before any DNS lookup / dial). */
static int zap_http_url_parse(const char *url_cstr, ZapHttpUrl *u) {
    u->tls = 0;
    u->host = NULL;
    u->target = NULL;
    u->is_ipv6 = 0;
    u->default_port = 0;

    /* scheme (case-insensitive), required, http or https only */
    const char *sep = strstr(url_cstr, "://");
    if (!sep) {
        return -2; /* missing scheme */
    }
    size_t scheme_len = (size_t)(sep - url_cstr);
    if (zap_http_ci_eq(url_cstr, scheme_len, "https")) {
        u->tls = 1;
    } else if (zap_http_ci_eq(url_cstr, scheme_len, "http")) {
        u->tls = 0;
    } else {
        return -2; /* unknown scheme */
    }
    const char *rest = sep + 3;

    /* authority ends at the first '/', '?' or '#' */
    size_t ae = 0;
    while (rest[ae] && rest[ae] != '/' && rest[ae] != '?' && rest[ae] != '#') {
        ae++;
    }
    const char *authority = rest;
    size_t authlen = ae;

    /* drop userinfo "user[:pass]@" */
    for (size_t k = 0; k < authlen; k++) {
        if (authority[k] == '@') {
            authority += k + 1;
            authlen -= k + 1;
            break;
        }
    }

    /* host: "[ipv6]" or reg-name/IPv4, then optional ":port" */
    long port = u->tls ? 443 : 80;
    u->default_port = 1;
    size_t hstart = 0, hlen2 = 0, p = 0;
    if (authlen > 0 && authority[0] == '[') {
        size_t close = 1;
        while (close < authlen && authority[close] != ']') {
            close++;
        }
        if (close >= authlen) {
            return -2; /* unterminated '[' */
        }
        u->is_ipv6 = 1;
        hstart = 1;
        hlen2 = close - 1;
        p = close + 1; /* just past ']' */
    } else {
        size_t h = 0;
        while (h < authlen && authority[h] != ':') {
            h++;
        }
        hstart = 0;
        hlen2 = h;
        p = h;
    }
    if (hlen2 == 0) {
        return -2; /* empty host */
    }
    if (p < authlen) {
        if (authority[p] != ':') {
            return -2; /* junk after host (e.g. "[::1]x") */
        }
        p++;
        if (p >= authlen) {
            return -2; /* ':' with no digits */
        }
        long pv = 0;
        for (; p < authlen; p++) {
            char c = authority[p];
            if (c < '0' || c > '9') {
                return -2; /* non-digit in port (e.g. "80abc") */
            }
            pv = pv * 10 + (c - '0');
            if (pv > 65535) {
                return -2; /* port out of range */
            }
        }
        port = pv;
        u->default_port = (port == (u->tls ? 443 : 80));
    }
    u->port = port;

    u->host = (char *)malloc(hlen2 + 1);
    if (!u->host) {
        return -1;
    }
    memcpy(u->host, authority + hstart, hlen2);
    u->host[hlen2] = '\0';

    /* request-target: path + query, fragment dropped. `rest + ae` is the first
     * byte after the authority (a '/', '?', '#' or '\0'). */
    const char *t = rest + ae;
    size_t tlen = 0;
    while (t[tlen] && t[tlen] != '#') {
        tlen++;
    }
    if (tlen == 0 || t[0] == '?') {
        /* empty, or a query with no path: synthesize a leading '/'. */
        u->target = (char *)malloc(tlen + 2);
        if (!u->target) {
            free(u->host);
            u->host = NULL;
            return -1;
        }
        u->target[0] = '/';
        memcpy(u->target + 1, t, tlen);
        u->target[tlen + 1] = '\0';
    } else {
        u->target = (char *)malloc(tlen + 1);
        if (!u->target) {
            free(u->host);
            u->host = NULL;
            return -1;
        }
        memcpy(u->target, t, tlen);
        u->target[tlen] = '\0';
    }
    return 0;
}

/* Same-origin test for redirect credential scoping (#1976). Scheme (http vs
 * https), effective port and host (ASCII case-insensitive) must all match.
 * Fail-closed: a parse failure of either URL returns 0 (cross-origin), so the
 * sensitive headers are dropped rather than forwarded to an unknown target. */
static int zap_http_same_origin(const char *a, const char *b) {
    ZapHttpUrl ua, ub;
    if (zap_http_url_parse(a, &ua) != 0) {
        return 0;
    }
    if (zap_http_url_parse(b, &ub) != 0) {
        zap_http_url_free(&ua);
        return 0;
    }
    int same = (ua.tls == ub.tls) && (ua.port == ub.port);
    if (same) {
        const char *x = ua.host;
        const char *y = ub.host;
        for (;;) {
            char cx = *x++;
            char cy = *y++;
            if (cx >= 'A' && cx <= 'Z') {
                cx = (char)(cx - 'A' + 'a');
            }
            if (cy >= 'A' && cy <= 'Z') {
                cy = (char)(cy - 'A' + 'a');
            }
            if (cx != cy) {
                same = 0;
                break;
            }
            if (!cx) {
                break;
            }
        }
    }
    zap_http_url_free(&ua);
    zap_http_url_free(&ub);
    return same;
}

/* ---- HTTP proxy support (zaplang-io/zap#2367) ----------------------------- *
 * A client honours HTTP_PROXY / HTTPS_PROXY (and the lowercase curl spellings)
 * with a NO_PROXY exclusion list, matching CPython's urllib ProxyHandler. A
 * plaintext target is reached by connecting to the proxy and sending an
 * absolute-form request-target (`GET http://host/path`); an https target is
 * reached by opening a CONNECT tunnel through the proxy and running TLS over it.
 * All of this is gated on an env var being set: with none set, resolve_proxy
 * reports "no proxy" and the dial path is byte-for-byte the pre-#2367 one. */

/* ASCII case-insensitive compare of two byte ranges (no locale / header dep). */
static int zap_http_ci_eqn(const char *a, const char *b, size_t n) {
    for (size_t k = 0; k < n; k++) {
        char x = a[k], y = b[k];
        if (x >= 'A' && x <= 'Z') {
            x = (char)(x - 'A' + 'a');
        }
        if (y >= 'A' && y <= 'Z') {
            y = (char)(y - 'A' + 'a');
        }
        if (x != y) {
            return 0;
        }
    }
    return 1;
}

/* Case-insensitive test whether `host` matches a single NO_PROXY entry. An entry
 * matches the host itself or any sub-domain of it; a leading '.' on the entry is
 * ignored; "*" matches everything. */
static int zap_http_noproxy_entry(const char *host, const char *ent, size_t elen) {
    while (elen > 0 && (*ent == ' ' || *ent == '\t')) {
        ent++;
        elen--;
    }
    while (elen > 0 && (ent[elen - 1] == ' ' || ent[elen - 1] == '\t')) {
        elen--;
    }
    if (elen == 1 && ent[0] == '*') {
        return 1;
    }
    if (elen > 0 && ent[0] == '.') {
        ent++;
        elen--;
    }
    if (elen == 0) {
        return 0;
    }
    size_t hlen = strlen(host);
    /* exact match */
    if (hlen == elen && zap_http_ci_eqn(host, ent, elen)) {
        return 1;
    }
    /* sub-domain: host ends with ".<entry>" */
    if (hlen > elen + 1 && host[hlen - elen - 1] == '.' &&
        zap_http_ci_eqn(host + hlen - elen, ent, elen)) {
        return 1;
    }
    return 0;
}

/* Is `host` excluded from proxying by `list` (comma/space-separated)? */
static int zap_http_noproxy_match(const char *list, const char *host) {
    size_t i = 0, n = strlen(list);
    while (i < n) {
        while (i < n && (list[i] == ',' || list[i] == ' ' || list[i] == '\t')) {
            i++;
        }
        size_t s = i;
        while (i < n && list[i] != ',') {
            i++;
        }
        if (i > s && zap_http_noproxy_entry(host, list + s, i - s)) {
            return 1;
        }
    }
    return 0;
}

/* Parse a proxy env value "[scheme://][user[:pass]@]host[:port][/...]" into a
 * malloc'd host and a port (default 80). Returns 0 on success, -1 on a malformed
 * or empty value (the caller then dials directly). */
static int zap_http_parse_proxy(const char *var, char **host_out, long *port_out) {
    const char *p = var;
    const char *scheme = strstr(p, "://");
    if (scheme) {
        p = scheme + 3;
    }
    /* drop userinfo up to '@' within the authority (before the first '/'). */
    const char *authend = p;
    while (*authend && *authend != '/') {
        authend++;
    }
    const char *at = NULL;
    for (const char *q = p; q < authend; q++) {
        if (*q == '@') {
            at = q;
        }
    }
    if (at) {
        p = at + 1;
    }
    /* host[:port] */
    const char *hstart = p;
    size_t hlen;
    long port = 80;
    if (*p == '[') {
        const char *close = strchr(p, ']');
        if (!close || close >= authend) {
            return -1;
        }
        hstart = p + 1;
        hlen = (size_t)(close - hstart);
        p = close + 1;
    } else {
        const char *colon = p;
        while (colon < authend && *colon != ':') {
            colon++;
        }
        hlen = (size_t)(colon - p);
        p = colon;
    }
    if (hlen == 0) {
        return -1;
    }
    if (p < authend && *p == ':') {
        p++;
        long pv = 0;
        int any = 0;
        while (p < authend && *p >= '0' && *p <= '9') {
            pv = pv * 10 + (*p - '0');
            if (pv > 65535) {
                return -1;
            }
            p++;
            any = 1;
        }
        if (!any || (p < authend && *p != '/')) {
            return -1;
        }
        port = pv;
    }
    char *h = (char *)malloc(hlen + 1);
    if (!h) {
        return -1;
    }
    memcpy(h, hstart, hlen);
    h[hlen] = '\0';
    *host_out = h;
    *port_out = port;
    return 0;
}

/* Resolve the proxy for `u`. Sets *use_proxy and, when set, a malloc'd
 * *proxy_host and *proxy_port. `opts` (nullable) carries a per-Client override
 * (#2379): ZAP_HTTP_PROXY_DIRECT forces a direct dial (ignore env);
 * ZAP_HTTP_PROXY_EXPLICIT uses the Client's proxy host/port (ignore env);
 * ZAP_HTTP_PROXY_ENV (and a NULL `opts`) falls back to the environment (#2367). */
static void zap_http_resolve_proxy(const ZapHttpUrl *u, const ZapHttpDialOpts *opts, int *use_proxy,
                                   char **proxy_host, long *proxy_port) {
    *use_proxy = 0;
    *proxy_host = NULL;
    *proxy_port = 0;
    int mode = opts ? opts->proxy_mode : ZAP_HTTP_PROXY_ENV;
    if (mode == ZAP_HTTP_PROXY_DIRECT) {
        return; /* explicit force-direct: never consult the environment. */
    }
    if (mode == ZAP_HTTP_PROXY_EXPLICIT) {
        /* Explicit per-Client proxy: still honour NO_PROXY so a direct host can
         * be excluded, matching the env path and CPython's bypass handling. */
        const char *np = getenv("NO_PROXY");
        if (!np) {
            np = getenv("no_proxy");
        }
        if (np && *np && zap_http_noproxy_match(np, u->host)) {
            return;
        }
        char *h = (char *)malloc(strlen(opts->proxy_host) + 1);
        if (!h) {
            return; /* OOM: dial directly rather than fail the request on proxy setup */
        }
        memcpy(h, opts->proxy_host, strlen(opts->proxy_host) + 1);
        *use_proxy = 1;
        *proxy_host = h;
        *proxy_port = opts->proxy_port;
        return;
    }
    const char *var = getenv(u->tls ? "HTTPS_PROXY" : "HTTP_PROXY");
    if (!var || !*var) {
        var = getenv(u->tls ? "https_proxy" : "http_proxy");
    }
    if (!var || !*var) {
        return;
    }
    const char *np = getenv("NO_PROXY");
    if (!np) {
        np = getenv("no_proxy");
    }
    if (np && *np && zap_http_noproxy_match(np, u->host)) {
        return;
    }
    char *h = NULL;
    long port = 80;
    if (zap_http_parse_proxy(var, &h, &port) != 0) {
        return; /* malformed proxy value: dial directly */
    }
    *use_proxy = 1;
    *proxy_host = h;
    *proxy_port = port;
}

/* Open a CONNECT tunnel through a plaintext proxy to `target_host:target_port`,
 * returning the tunnelled fd/pd on success. Raises on a transport failure or a
 * non-2xx CONNECT response (closing the socket first). */
static void zap_http_connect_tunnel(const char *proxy_host, long proxy_port,
                                    const char *target_host, long target_port,
                                    int64_t deadline_ns, const char *bind_host, long bind_port,
                                    int *out_fd, void **out_pd) {
    ZapStr *ph = (ZapStr *)zap_str_new(proxy_host, (int64_t)strlen(proxy_host));
    ZapSock *conn =
        (ZapSock *)zap_net_connect_bind_impl((void *)ph, proxy_port, deadline_ns, 0, bind_host,
                                             bind_port);
    int fd = conn->fd;
    void *pd = conn->pd;
    /* #2397: the tunnel owns fd+pd now; detach the GC ZapSock so its finalizer
     * never closes this live fd once `conn` goes unrooted across the parks below. */
    zap_sock_detach(conn);
    char req[600];
    int n = snprintf(req, sizeof req, "CONNECT %s:%ld HTTP/1.1\r\nHost: %s:%ld\r\n\r\n", target_host,
                     target_port, target_host, target_port);
    if (n <= 0 || (size_t)n >= sizeof req || zap_sock_send_all(fd, pd, req, (size_t)n) < 0) {
        zap_sock_shutdown(fd, pd);
        zap_net_panic("http: proxy CONNECT send failed");
        return;
    }
    ZapDynBuf b = {NULL, 0, 0};
    for (;;) {
        if (b.len > 0 && zap_memfind(b.buf, b.len, "\r\n\r\n", 4)) {
            break;
        }
        if (b.len > ZAP_HTTP_MAX_HEADER_BYTES) {
            zap_dyn_free(&b);
            zap_sock_shutdown(fd, pd);
            zap_http_proto_panic("http: proxy CONNECT response too large");
            return;
        }
        ssize_t r = zap_dyn_fill(&b, fd, pd, 0, deadline_ns);
        if (r == -2 || r == -3) {
            zap_dyn_free(&b);
            zap_sock_shutdown(fd, pd);
            zap_io_panic((int)r, "http: proxy CONNECT timed out");
            return;
        }
        if (r <= 0) {
            zap_dyn_free(&b);
            zap_sock_shutdown(fd, pd);
            zap_http_proto_panic("http: proxy closed during CONNECT");
            return;
        }
    }
    /* status line: "HTTP/1.x SSS ..." — require a 2xx. */
    long status = 0;
    size_t sp = 0;
    while (sp < b.len && b.buf[sp] != ' ') {
        sp++;
    }
    sp++;
    while (sp < b.len && b.buf[sp] >= '0' && b.buf[sp] <= '9') {
        status = status * 10 + (b.buf[sp] - '0');
        sp++;
    }
    zap_dyn_free(&b);
    if (status < 200 || status > 299) {
        zap_sock_shutdown(fd, pd);
        zap_http_proto_panic("http: proxy refused CONNECT tunnel");
        return;
    }
    *out_fd = fd;
    *out_pd = pd;
}

/* Dial a fresh transport for `u`, bounded by the absolute `deadline_ns`. Honours
 * an HTTP/HTTPS proxy from the environment (#2367) or a per-Client override
 * (#2379) via `opts`; with neither this is the pre-#2367 direct dial.
 * `ext_ctx`/`verify` (#2002) thread the client's TLS context and verify mode
 * through to the TLS handshake (direct or over a CONNECT tunnel). `opts` (NULL
 * for the one-shot verbs and the streaming client) also carries the
 * source-address bind (#2378). Raises (net/TLS) on failure. */
static void zap_http_dial(const ZapHttpUrl *u, int64_t deadline_ns, SSL_CTX *ext_ctx, int verify,
                          const ZapHttpDialOpts *opts, ZapHttpConn *hc) {
    memset(hc, 0, sizeof *hc);
    hc->deadline_ns = deadline_ns;
    const char *src_host = opts ? opts->src_host : NULL;
    long src_port = opts ? opts->src_port : 0;
    int use_proxy = 0;
    char *px_host = NULL;
    long px_port = 0;
    zap_http_resolve_proxy(u, opts, &use_proxy, &px_host, &px_port);
    if (!use_proxy) {
        ZapStr *hostz = (ZapStr *)zap_str_new(u->host, (int64_t)strlen(u->host));
        if (u->tls) {
            SSL_CTX *ctx = NULL;
            int fd = -1;
            void *pd = NULL;
            SSL *ssl = zap_tls_dial_raw_impl(hostz, NULL, u->port, verify, deadline_ns, ext_ctx,
                                             &ctx, &fd, &pd, src_host, src_port);
            hc->tls = 1;
            hc->ssl = ssl;
            hc->ctx = ctx;
            hc->fd = fd;
            hc->pd = pd;
        } else {
            ZapSock *conn = (ZapSock *)zap_net_connect_bind_impl((void *)hostz, u->port,
                                                                 deadline_ns, 0, src_host, src_port);
            hc->fd = conn->fd;
            hc->pd = conn->pd;
            zap_sock_detach(conn); /* #2397: the ZapHttpConn owns fd+pd now */
        }
        return;
    }
    if (!u->tls) {
        /* plaintext target via proxy: dial the proxy, use absolute-form target. */
        ZapStr *ph = (ZapStr *)zap_str_new(px_host, (int64_t)strlen(px_host));
        free(px_host);
        ZapSock *conn = (ZapSock *)zap_net_connect_bind_impl((void *)ph, px_port, deadline_ns, 0,
                                                             src_host, src_port);
        hc->fd = conn->fd;
        hc->pd = conn->pd;
        zap_sock_detach(conn); /* #2397: the ZapHttpConn owns fd+pd now */
        hc->proxied_plain = 1;
        return;
    }
    /* https target via proxy: CONNECT tunnel, then TLS over the tunnel (threading
     * the client's ext_ctx / verify mode). */
    int fd = -1;
    void *pd = NULL;
    zap_http_connect_tunnel(px_host, px_port, u->host, u->port, deadline_ns, src_host, src_port, &fd,
                            &pd);
    free(px_host);
    char hz[256];
    size_t hl = strlen(u->host);
    if (hl >= sizeof hz) {
        zap_sock_shutdown(fd, pd);
        zap_http_value_error("http: host too long");
        return;
    }
    memcpy(hz, u->host, hl);
    hz[hl] = '\0';
    SSL_CTX *ctx = NULL;
    SSL *ssl = zap_tls_handshake_over_fd(hz, fd, pd, verify, deadline_ns, ext_ctx, &ctx);
    hc->tls = 1;
    hc->ssl = ssl;
    hc->ctx = ctx;
    hc->fd = fd;
    hc->pd = pd;
}

/* Find header `name` (case-insensitive) in a header block, returning its value
 * range [*vp, *vp+*vlen) within `hbuf` (no allocation). Returns 1 if found. */
static int zap_http_hdr_raw(const char *hbuf, size_t hlen, const char *name, const char **vp,
                            size_t *vlen) {
    size_t nlen = strlen(name);
    size_t i = 0;
    while (i < hlen) {
        size_t ls = i;
        while (i < hlen && hbuf[i] != '\n') {
            i++;
        }
        size_t le = i; /* line [ls, le) (may include trailing '\r') */
        if (i < hlen) {
            i++;
        }
        size_t llen = (le > ls && hbuf[le - 1] == '\r') ? (le - 1 - ls) : (le - ls);
        if (llen > nlen && hbuf[ls + nlen] == ':') {
            int eq = 1;
            for (size_t k = 0; k < nlen; k++) {
                char a = hbuf[ls + k];
                char b = name[k];
                if (a >= 'A' && a <= 'Z') {
                    a = (char)(a - 'A' + 'a');
                }
                if (b >= 'A' && b <= 'Z') {
                    b = (char)(b - 'A' + 'a');
                }
                if (a != b) {
                    eq = 0;
                    break;
                }
            }
            if (eq) {
                size_t vs = ls + nlen + 1;
                size_t ve = ls + llen;
                while (vs < ve && (hbuf[vs] == ' ' || hbuf[vs] == '\t')) {
                    vs++;
                }
                *vp = hbuf + vs;
                *vlen = ve - vs;
                return 1;
            }
        }
    }
    return 0;
}

/* Does header `name` carry `token` (case-insensitive, comma/space tolerant)? */
static int zap_http_hdr_has_token(const char *hbuf, size_t hlen, const char *name,
                                  const char *token) {
    const char *vp;
    size_t vlen;
    if (!zap_http_hdr_raw(hbuf, hlen, name, &vp, &vlen)) {
        return 0;
    }
    size_t tlen = strlen(token);
    for (size_t i = 0; i + tlen <= vlen; i++) {
        int eq = 1;
        for (size_t k = 0; k < tlen; k++) {
            char a = vp[i + k];
            char b = token[k];
            if (a >= 'A' && a <= 'Z') {
                a = (char)(a - 'A' + 'a');
            }
            if (b >= 'A' && b <= 'Z') {
                b = (char)(b - 'A' + 'a');
            }
            if (a != b) {
                eq = 0;
                break;
            }
        }
        if (eq) {
            return 1;
        }
    }
    return 0;
}

/* Build and send a request on `hc`, keep-alive (no `Connection: close`). The
 * buffer building mirrors `zap_http_do_once` minus the close header. Returns 0,
 * or a negative transport status (caller maps to an exception). */
static int zap_http_send_req(ZapHttpConn *hc, const char *method, const ZapHttpUrl *u,
                             const ZapStr *body, void *headers, int headers_is_list,
                             int suppress_ctype, int strip_sensitive, int add_close) {
    size_t blen = (size_t)(body->len < 0 ? 0 : body->len);
    size_t hdrbytes = 0;
    int caller_content_type = 0;
    const ZapStr *caller_host = NULL; /* #1987: a caller Host overrides the derived one */
    /* Flatten the caller headers (a dict OR a list[(str, str)] of pairs, #2375)
     * to a single flat array, then emit from it — order + duplicates preserved,
     * so a repeated request header (two `Accept`) reaches the wire. The whole
     * request buffer is built below with no intervening park, so the array's
     * live-ZapStr pointers stay valid (the discipline the dict path used). */
    size_t nkv = 0;
    ZapHdrKV *kv = zap_http_kv_flatten(headers, headers_is_list, &nkv);
    for (size_t e = 0; e < nkv; e++) {
        const ZapStr *name = kv[e].name;
        const ZapStr *val = kv[e].val;
        if (zap_http_name_eq(name, "Host")) {
            caller_host = val;
        }
        if (zap_http_hdr_managed(name)) {
            continue;
        }
        if (strip_sensitive && zap_http_sensitive(name)) {
            continue; /* dropped for the rest of a cross-origin redirect chain (#1976) */
        }
        if (zap_http_name_eq(name, "Content-Type")) {
            caller_content_type = 1;
        }
        size_t nl = (size_t)(name->len < 0 ? 0 : name->len);
        size_t vl = (size_t)(val->len < 0 ? 0 : val->len);
        hdrbytes += nl + vl + 4;
    }
    size_t caller_host_len =
        caller_host ? (size_t)(caller_host->len < 0 ? 0 : caller_host->len) : 0;
    size_t reqcap = strlen(method) + strlen(u->target) + strlen(u->host) + caller_host_len + blen +
                    hdrbytes + 512;
    char *req = (char *)malloc(reqcap);
    if (!req) {
        free(kv);
        zap_net_panic("http: out of memory");
        return -1;
    }
    int hdr;
    if (hc->proxied_plain) {
        /* absolute-form request-target through a plaintext proxy (#2367). */
        if (u->is_ipv6) {
            hdr = u->default_port
                      ? snprintf(req, reqcap, "%s http://[%s]%s HTTP/1.1\r\n", method, u->host,
                                 u->target)
                      : snprintf(req, reqcap, "%s http://[%s]:%ld%s HTTP/1.1\r\n", method, u->host,
                                 u->port, u->target);
        } else {
            hdr = u->default_port
                      ? snprintf(req, reqcap, "%s http://%s%s HTTP/1.1\r\n", method, u->host,
                                 u->target)
                      : snprintf(req, reqcap, "%s http://%s:%ld%s HTTP/1.1\r\n", method, u->host,
                                 u->port, u->target);
        }
    } else {
        hdr = snprintf(req, reqcap, "%s %s HTTP/1.1\r\n", method, u->target);
    }
    /* Host: a caller-supplied Host wins; else derive host[:port], bracketing an
     * IPv6 literal and omitting a default port (#1987). */
    if (caller_host) {
        hdr += snprintf(req + hdr, reqcap - (size_t)hdr, "Host: %.*s\r\n", (int)caller_host_len,
                        caller_host->data);
    } else if (u->is_ipv6) {
        hdr += u->default_port
                   ? snprintf(req + hdr, reqcap - (size_t)hdr, "Host: [%s]\r\n", u->host)
                   : snprintf(req + hdr, reqcap - (size_t)hdr, "Host: [%s]:%ld\r\n", u->host,
                              u->port);
    } else {
        hdr += u->default_port
                   ? snprintf(req + hdr, reqcap - (size_t)hdr, "Host: %s\r\n", u->host)
                   : snprintf(req + hdr, reqcap - (size_t)hdr, "Host: %s:%ld\r\n", u->host,
                              u->port);
    }
    if (add_close) {
        hdr += snprintf(req + hdr, reqcap - (size_t)hdr, "Connection: close\r\n");
    }
    if (blen > 0) {
        hdr += snprintf(req + hdr, reqcap - (size_t)hdr, "Content-Length: %zu\r\n", blen);
        if (!caller_content_type) {
            hdr += snprintf(req + hdr, reqcap - (size_t)hdr,
                            "Content-Type: text/plain; charset=utf-8\r\n");
        }
    } else if (zap_http_body_method(method)) {
        hdr += snprintf(req + hdr, reqcap - (size_t)hdr, "Content-Length: 0\r\n");
    }
    for (size_t e = 0; e < nkv; e++) {
        const ZapStr *name = kv[e].name;
        const ZapStr *val = kv[e].val;
        if (zap_http_hdr_managed(name)) {
            continue;
        }
        if (strip_sensitive && zap_http_sensitive(name)) {
            continue; /* dropped for the rest of a cross-origin redirect chain (#1976) */
        }
        if (suppress_ctype && zap_http_name_eq(name, "Content-Type")) {
            continue;
        }
        size_t nl = (size_t)(name->len < 0 ? 0 : name->len);
        size_t vl = (size_t)(val->len < 0 ? 0 : val->len);
        hdr += snprintf(req + hdr, reqcap - (size_t)hdr, "%.*s: %.*s\r\n", (int)nl, name->data,
                        (int)vl, val->data);
    }
    free(kv);
    hdr += snprintf(req + hdr, reqcap - (size_t)hdr, "\r\n");
    if (blen > 0) {
        memcpy(req + hdr, body->data, blen);
        hdr += (int)blen;
    }
    int sent = zap_httpconn_send_all(hc, req, (size_t)hdr);
    free(req);
    return sent;
}

/* Raise the catchable response-too-large error (#1448): a response body would
 * exceed the client's `max_response_bytes` cap. `ResponseTooLargeError` ⊂
 * `OSError` ⊂ `Exception` (zaprt.c), thrown via the typed-panic/invoke path so
 * it is caught inside a `try` rather than aborting. The caller closes the
 * connection before this fires, so a partial over-limit response never returns
 * to the keep-alive pool. */
/* Raise the catchable HTTP protocol error (#1992): a bad status line, empty
 * reply, truncated body, malformed chunked body, or invalid/over-long framing
 * header — a fault in the HTTP layer rather than the socket. `HTTPError` ⊂
 * `OSError` ⊂ `Exception`, so `except HTTPError` selects just these while `except
 * OSError` (which also catches the socket-level failures) and `except Exception`
 * still catch them. */
static void zap_http_proto_panic(const char *msg) {
    zap_panic_typed(ZAP_EXC_HTTP_ERROR, zap_str_new(msg, (int64_t)strlen(msg)));
}

static void zap_http_too_large_panic(void) {
    const char *m = "http: response body exceeds max_response_bytes";
    zap_panic_typed(ZAP_EXC_RESPONSE_TOO_LARGE_ERROR, zap_str_new(m, (int64_t)strlen(m)));
}

/* Read exactly one response off `hc`. On success returns 0 and sets the out
 * params: `status`, a malloc'd first-line-stripped header block
 * (`headers`/`headers_len`, like `ZapHttpResp.headers`), a malloc'd decoded body
 * (`body`/`body_len`), and `reusable` (the connection may be pooled). Returns 1
 * — "stale" — when the peer closed before sending any byte (a dead pooled
 * connection the caller retries once). Raises on a read deadline / cancellation /
 * malformed response. The buffer lives across parks (never GC).
 *
 * `max_response_bytes` (#1448) caps the received body: `0` is unlimited;
 * otherwise a body of exactly the limit succeeds and the first byte over it
 * raises `ResponseTooLargeError`. The cap is enforced during the receive in all
 * three framing modes — a `Content-Length` over the cap is rejected before any
 * body byte is read, and a `chunked` / EOF-framed body is cut off the moment its
 * running decoded/buffered size crosses the cap. On an over-limit raise this
 * closes `hc` before unwinding, so the socket is neither released to the pool nor
 * reused. */
static int zap_http_read_one(ZapHttpConn *hc, const char *method, int64_t max_response_bytes,
                             long *status_out, char **headers_out, size_t *headers_len_out,
                             char **body_out, size_t *body_len_out, int *reusable_out) {
    ZapDynBuf b = {NULL, 0, 0};
    ZapDynBuf out = {NULL, 0, 0}; /* decoded chunked body; freed by the fail epilogue */
    size_t hlen = 0, body_off = 0;
    int have_headers = 0;
    /* A raising read path must close `hc` before unwinding or the socket leaks
     * (zaplang-io/zap#1975): every error below jumps to `fail:`, which frees both
     * buffers and closes the connection. The "stale" early return (peer closed
     * before any byte) is NOT a failure — the caller retries and closes hc. */
    int fail_kind = 0; /* 1 = io_panic(code,msg), 2 = net_panic(msg), 3 = too_large */
    int fail_code = 0;
    const char *fail_msg = NULL;
restart:
    hlen = 0;
    body_off = 0;
    have_headers = 0;
    for (;;) {
        if (b.len > 0 && zap_http_split(&b, &hlen, &body_off) == 0) {
            have_headers = 1;
            break;
        }
        if (b.len > ZAP_HTTP_MAX_HEADER_BYTES) {
            /* No end-of-headers within the bound: a hostile peer streaming an
             * unbounded header section must not exhaust memory (#1974). */
            fail_kind = 4;
            fail_code = -1;
            fail_msg = "http: response header section too large";
            goto fail;
        }
        ssize_t r = zap_httpconn_fill(hc, &b);
        if (r == -2 || r == -3) {
            fail_kind = 1;
            fail_code = (int)r;
            fail_msg = "http: read timed out";
            goto fail;
        }
        if (r == 0) {
            if (b.len == 0) {
                zap_dyn_free(&b);
                return 1; /* stale: peer closed before any byte (caller closes hc) */
            }
            fail_kind = 4;
            fail_code = -1;
            fail_msg = "http: incomplete response";
            goto fail;
        }
        if (r < 0) {
            fail_kind = 1;
            fail_code = (int)r;
            fail_msg = "http: read failed";
            goto fail;
        }
    }
    (void)have_headers;

    /* status code: first space, then the digits */
    long status = 0;
    size_t sp = 0;
    while (sp < hlen && b.buf[sp] != ' ') {
        sp++;
    }
    sp++;
    while (sp < hlen && b.buf[sp] >= '0' && b.buf[sp] <= '9') {
        status = status * 10 + (b.buf[sp] - '0');
        sp++;
    }
    int http11 = (hlen >= 8 && memcmp(b.buf, "HTTP/1.1", 8) == 0);

    /* header block for lookups starts after the status line */
    size_t hstart = 0;
    while (hstart < hlen && b.buf[hstart] != '\n') {
        hstart++;
    }
    if (hstart < hlen) {
        hstart++;
    }
    const char *hblk = b.buf + hstart;
    size_t hblk_len = hlen > hstart ? hlen - hstart : 0;

    /* A valid status line is "HTTP/x.y SSS ...": reject a non-HTTP reply or a
     * missing/out-of-range code rather than returning status 0 (#1979). */
    if (!(hlen >= 5 && memcmp(b.buf, "HTTP/", 5) == 0) || status < 100 || status > 999) {
        fail_kind = 4;
        fail_code = -1;
        fail_msg = "http: invalid status line";
        goto fail;
    }
    /* Interim 1xx (except 101 Switching Protocols) carry no body: discard it and
     * read the next response on the same connection (#1982); 100 Continue is the
     * typical case. */
    if (status >= 100 && status < 200 && status != 101) {
        if (body_off > 0 && body_off <= b.len) {
            memmove(b.buf, b.buf + body_off, b.len - body_off);
            b.len -= body_off;
            if (b.buf) {
                b.buf[b.len] = '\0';
            }
        }
        goto restart;
    }
    /* HEAD, 204 and 304 have no body regardless of any Content-Length / chunked
     * header (#1982); read nothing and leave the connection reusable. */
    int bodiless = zap_http_method_is(method, "HEAD") || status == 204 || status == 304;

    int chunked = zap_http_hdr_has_token(hblk, hblk_len, "Transfer-Encoding", "chunked");
    int conn_close = zap_http_hdr_has_token(hblk, hblk_len, "Connection", "close");
    int conn_ka = zap_http_hdr_has_token(hblk, hblk_len, "Connection", "keep-alive");
    long clen = chunked ? -1 : zap_http_content_length(hblk, hblk_len);
    if (!bodiless && clen == -2) {
        /* Content-Length present but not a valid, in-range, non-negative decimal
         * (sign, trailing junk, or overflow): reject rather than mis-frame the
         * body off a wrapped or truncated length (#1974). */
        fail_kind = 4;
        fail_code = -1;
        fail_msg = "http: invalid Content-Length";
        goto fail;
    }

    char *body = NULL;
    size_t blen = 0;
    int framed = 0;

    if (bodiless) {
        /* no body (HEAD / 204 / 304): return empty, connection stays reusable. */
        body = (char *)malloc(1);
        if (!body) {
            fail_kind = 2;
            fail_msg = "http: out of memory";
            goto fail;
        }
        blen = 0;
        framed = 1;
    } else if (chunked) {
        size_t pos = body_off;
        int ok = 1;
        for (;;) {
            const char *crlf;
            while (!(crlf = zap_memfind(b.buf + pos, b.len - pos, "\r\n", 2))) {
                if (b.len - pos > ZAP_HTTP_MAX_LINE_BYTES) {
                    /* no CRLF terminating the chunk-size line within the bound: a
                     * slow-loris / unbounded size line must not exhaust memory. */
                    fail_kind = 4;
                    fail_code = -1;
                    fail_msg = "http: chunk size line too large";
                    goto fail;
                }
                ssize_t r = zap_httpconn_fill(hc, &b);
                if (r == -2 || r == -3) {
                    fail_kind = 1;
                    fail_code = (int)r;
                    fail_msg = "http: read timed out";
                    goto fail;
                }
                if (r <= 0) {
                    ok = 0;
                    break;
                }
            }
            if (!ok) {
                break;
            }
            size_t line = (size_t)(crlf - (b.buf + pos));
            uint64_t csize = 0;
            if (!zap_http_parse_chunk_size(b.buf + pos, line, &csize)) {
                /* empty, non-hex, or 64-bit-overflowing chunk size: malformed
                 * framing — never the old parser's silent "0 == last chunk" (which
                 * turned `zz` or an overflow into a truncated success) nor a
                 * wrapped size handed to memcpy (#1974). */
                fail_kind = 4;
                fail_code = -1;
                fail_msg = "http: malformed chunked response";
                goto fail;
            }
            if (csize == 0) {
                /* final chunk: consume through the terminating blank line so the
                 * socket is left clean for reuse (handles optional trailers). */
                while (!zap_memfind(b.buf + pos, b.len - pos, "\r\n\r\n", 4)) {
                    if (b.len - pos > ZAP_HTTP_MAX_LINE_BYTES) {
                        fail_kind = 4;
                        fail_code = -1;
                        fail_msg = "http: chunk trailer too large";
                        goto fail;
                    }
                    ssize_t r = zap_httpconn_fill(hc, &b);
                    if (r == -2 || r == -3) {
                        fail_kind = 1;
                        fail_code = (int)r;
                        fail_msg = "http: read timed out";
                        goto fail;
                    }
                    if (r <= 0) {
                        break; /* tolerate a missing final CRLF at EOF */
                    }
                }
                framed = 1;
                break;
            }
            if (csize > (uint64_t)(SIZE_MAX / 2)) {
                /* absurd declared chunk: reject off the size line rather than let
                 * the data-fill / position arithmetic below wrap (#1974). */
                fail_kind = 4;
                fail_code = -1;
                fail_msg = "http: chunk size too large";
                goto fail;
            }
            if (max_response_bytes > 0 &&
                (uint64_t)out.len + csize > (uint64_t)max_response_bytes) {
                /* Reject a declared chunk that would carry the decoded body past
                 * the cap BEFORE buffering a single byte of it — a server
                 * declaring one huge chunk must not make the client buffer it
                 * (#1974 repro 3). Evict the socket; never pool it. */
                fail_kind = 3;
                goto fail;
            }
            size_t data_start = pos + line + 2;
            while (b.len < data_start + (size_t)csize + 2) {
                ssize_t r = zap_httpconn_fill(hc, &b);
                if (r == -2 || r == -3) {
                    fail_kind = 1;
                    fail_code = (int)r;
                    fail_msg = "http: read timed out";
                    goto fail;
                }
                if (r <= 0) {
                    ok = 0;
                    break;
                }
            }
            if (!ok) {
                break;
            }
            if (zap_dyn_reserve(&out, (size_t)csize) != 0) {
                fail_kind = 2;
                fail_msg = "http: out of memory";
                goto fail;
            }
            memcpy(out.buf + out.len, b.buf + data_start, (size_t)csize);
            out.len += (size_t)csize;
            pos = data_start + (size_t)csize + 2; /* data + trailing CRLF */
        }
        if (!framed) {
            fail_kind = 4;
            fail_code = -1;
            fail_msg = "http: malformed chunked response";
            goto fail;
        }
        blen = out.len;
        if (out.buf) {
            body = out.buf; /* transfer ownership; detach so `fail` cannot double-free */
            out.buf = NULL;
            out.len = out.cap = 0;
        } else {
            body = (char *)malloc(1);
        }
    } else if (clen >= 0) {
        if (max_response_bytes > 0 && clen > max_response_bytes) {
            /* Declared length already over the cap: reject off the header alone,
             * before reading a single body byte. Evict the socket. */
            fail_kind = 3;
            goto fail;
        }
        while ((long)(b.len - body_off) < clen) {
            ssize_t r = zap_httpconn_fill(hc, &b);
            if (r == -2 || r == -3) {
                fail_kind = 1;
                fail_code = (int)r;
                fail_msg = "http: read timed out";
                goto fail;
            }
            if (r <= 0) {
                fail_kind = 4;
                fail_code = -1;
                fail_msg = "http: truncated response body";
                goto fail;
            }
        }
        blen = (size_t)clen;
        body = (char *)malloc(blen ? blen : 1);
        if (!body) {
            fail_kind = 2;
            fail_msg = "http: out of memory";
            goto fail;
        }
        memcpy(body, b.buf + body_off, blen);
        framed = 1;
    } else {
        /* no framing: read to EOF (never reusable) */
        for (;;) {
            /* Check the buffered body at the TOP of the loop, before filling, so
             * the cap catches a body that already arrived whole alongside the
             * headers (the common loopback case, where the next fill is an
             * immediate EOF) as well as one that streams in over several fills.
             * Exactly the limit is fine; this fires only past it. */
            if (max_response_bytes > 0 && (b.len - body_off) > (size_t)max_response_bytes) {
                fail_kind = 3;
                goto fail;
            }
            ssize_t r = zap_httpconn_fill(hc, &b);
            if (r == -2 || r == -3) {
                fail_kind = 1;
                fail_code = (int)r;
                fail_msg = "http: read timed out";
                goto fail;
            }
            if (r <= 0) {
                break;
            }
        }
        blen = b.len > body_off ? b.len - body_off : 0;
        body = (char *)malloc(blen ? blen : 1);
        if (!body) {
            fail_kind = 2;
            fail_msg = "http: out of memory";
            goto fail;
        }
        memcpy(body, b.buf + body_off, blen);
        framed = 0;
    }

    char *headers = (char *)malloc(hblk_len ? hblk_len : 1);
    if (!headers) {
        free(body);
        fail_kind = 2;
        fail_msg = "http: out of memory";
        goto fail;
    }
    /* Read the header bytes by OFFSET, not a pointer cached before the body
     * read: a multi-fill body `realloc`s b.buf, so a cached `b.buf + hstart`
     * would be stale (a latent use-after-realloc). */
    memcpy(headers, b.buf + hstart, hblk_len);

    *status_out = status;
    *headers_out = headers;
    *headers_len_out = hblk_len;
    *body_out = body;
    *body_len_out = blen;
    *reusable_out = framed && !conn_close && (http11 || conn_ka);
    zap_dyn_free(&b);
    return 0;

fail:
    /* Close hc so a raising read path never leaks the socket (#1975), free both
     * buffers, then raise the recorded fault. `out` is NULL on the non-chunked
     * paths and detached on the chunked success path, so this never double-frees. */
    zap_dyn_free(&out);
    zap_dyn_free(&b);
    zap_httpconn_close(hc);
    if (fail_kind == 2) {
        zap_net_panic(fail_msg);
    } else if (fail_kind == 3) {
        zap_http_too_large_panic();
    } else if (fail_kind == 4) {
        zap_http_proto_panic(fail_msg);
    } else {
        zap_io_panic(fail_code, fail_msg);
    }
    return -1;
}

/* ---- the pool ------------------------------------------------------------- */
typedef struct ZapHttpIdle {
    char *key; /* "p|host|port" or "t|host|port" */
    ZapHttpConn hc;
    struct ZapHttpIdle *next;
} ZapHttpIdle;

typedef struct {
    ZapHttpIdle *idle; /* LIFO */
    int64_t n_idle;
    int64_t max_idle;
    int closed; /* set by shutdown(); the struct is then kept alive so a second
                 * shutdown or a request after it is a clean check, not a UAF. */
    SSL_CTX *user_ctx; /* #2002: the client's TLS context (shared with the `tls`
                        * module), or NULL for the default per-dial context. The
                        * pool holds one up-ref, released in pool_close; every
                        * https dial takes its own ref on top. */
    int verify;        /* #2002: 1 = verify the peer (chain + hostname), 0 =
                        * disable verification (http.Client(verify=False)). When
                        * user_ctx is set the context governs and this stays 1. */
    /* #2378: source address bound before each dial (http.Client(source_address=
     * ...)). `src_host` is a malloc'd numeric string, or NULL for no bind (the
     * default). Set once via `_pool_set_source`, freed in pool_close. */
    char *src_host;
    long src_port;
    /* #2379: per-Client proxy override. `proxy_mode` is ZAP_HTTP_PROXY_ENV (the
     * default — honour the environment, #2367), _EXPLICIT (use proxy_host/port)
     * or _DIRECT (force a direct dial). `proxy_host` is malloc'd for _EXPLICIT,
     * NULL otherwise. Set once via `_pool_set_proxy`, freed in pool_close. */
    int proxy_mode;
    char *proxy_host;
    long proxy_port;
    pthread_mutex_t mu;
} ZapHttpPool;

static char *zap_http_pool_key(const ZapHttpUrl *u) {
    char *k = (char *)malloc(strlen(u->host) + 32);
    if (k) {
        snprintf(k, strlen(u->host) + 32, "%c|%s|%ld", u->tls ? 't' : 'p', u->host, u->port);
    }
    return k;
}

/* Pop an idle connection for `key`, or return 0. */
static int zap_http_pool_acquire(ZapHttpPool *p, const char *key, ZapHttpConn *hc) {
    int got = 0;
    pthread_mutex_lock(&p->mu);
    ZapHttpIdle **pp = &p->idle;
    while (*pp) {
        if (strcmp((*pp)->key, key) == 0) {
            ZapHttpIdle *n = *pp;
            *pp = n->next;
            p->n_idle--;
            *hc = n->hc;
            free(n->key);
            free(n);
            got = 1;
            break;
        }
        pp = &(*pp)->next;
    }
    pthread_mutex_unlock(&p->mu);
    return got;
}

/* Return a connection to the pool, or close it if the pool is full / OOM. */
static void zap_http_pool_release(ZapHttpPool *p, const char *key, const ZapHttpConn *hc) {
    pthread_mutex_lock(&p->mu);
    int room = p->n_idle < p->max_idle;
    pthread_mutex_unlock(&p->mu);
    if (!room) {
        ZapHttpConn tmp = *hc;
        zap_httpconn_close(&tmp);
        return;
    }
    ZapHttpIdle *n = (ZapHttpIdle *)malloc(sizeof *n);
    char *k = (char *)malloc(strlen(key) + 1);
    if (!n || !k) {
        free(n);
        free(k);
        ZapHttpConn tmp = *hc;
        zap_httpconn_close(&tmp);
        return;
    }
    memcpy(k, key, strlen(key) + 1);
    n->key = k;
    n->hc = *hc;
    pthread_mutex_lock(&p->mu);
    n->next = p->idle;
    p->idle = n;
    p->n_idle++;
    pthread_mutex_unlock(&p->mu);
}

/* http.Client pool constructor. Returns the pool as an int64 handle (a stable
 * non-GC pointer), or raises on OOM. `max_idle <= 0` uses the default (8). */
/* Allocate and initialize a pool with the given TLS policy. `user_ctx` (may be
 * NULL) is stored as-is: the caller has already taken the pool's up-ref. */
static int64_t zap_http_pool_new_impl(int64_t max_idle, SSL_CTX *user_ctx, int verify) {
    ZapHttpPool *p = (ZapHttpPool *)malloc(sizeof *p);
    if (!p) {
        if (user_ctx) {
            SSL_CTX_free(user_ctx);
        }
        zap_net_panic("http: out of memory");
        return 0;
    }
    p->idle = NULL;
    p->n_idle = 0;
    p->max_idle = max_idle > 0 ? max_idle : 8;
    p->closed = 0;
    p->user_ctx = user_ctx;
    p->verify = verify;
    p->src_host = NULL; /* #2378: no source-address bind until _pool_set_source */
    p->src_port = 0;
    p->proxy_mode = ZAP_HTTP_PROXY_ENV; /* #2379: environment proxy until overridden */
    p->proxy_host = NULL;
    p->proxy_port = 0;
    pthread_mutex_init(&p->mu, NULL);
    return (int64_t)(intptr_t)p;
}

int64_t zap_http_pool_new(int64_t max_idle) {
    return zap_http_pool_new_impl(max_idle, NULL, 1);
}

/* http.Client(verify=False): a pool whose https dials skip peer verification
 * (#2002). No TLS context; the default per-dial context is built with
 * SSL_VERIFY_NONE. Loudly opt-in, like tls.connect_insecure. */
int64_t zap_http_pool_new_insecure(int64_t max_idle) {
    return zap_http_pool_new_impl(max_idle, NULL, 0);
}

/* http.Client(tls_context=ctx): a pool whose https dials run over the supplied
 * `tls` client context (#2002) — its trust roots (custom CA via
 * load_verify_locations), its client certificate (load_cert_chain) and its
 * verify mode. `ctx_` is a `ZapTlsCtx` handle (opaque `bytes`). The pool takes
 * one up-ref on the context's SSL_CTX, released in pool_close; each dial takes
 * its own on top, so a live connection outlives both. */
int64_t zap_http_pool_new_tls(int64_t max_idle, void *ctx_) {
    ZapTlsCtx *c = (ZapTlsCtx *)ctx_;
    if (!c || !c->ctx) {
        zap_net_panic("http: Client: TLS context is not initialized");
        return 0;
    }
    SSL_CTX_up_ref(c->ctx);
    return zap_http_pool_new_impl(max_idle, c->ctx, 1);
}

/* http.Client(source_address=(host, port)) (#2378): record the local address to
 * bind before every dial on this pool. `src_` is the `(str, int64)` source-address
 * tuple passed whole (its two contiguous slots: a `str` host pointer then an
 * `int64` port), unpacked here rather than at the Zap level — the same
 * runtime-unpacks-a-tuple device `zap_http_respond_hl` uses for its `(str, str)`
 * pairs, and avoiding heterogeneous-tuple element access in the prelude. The host
 * is a numeric-IP `str`; port 0 lets the OS pick the local port. Prelude-only
 * (`http._pool_set_source`), set once at construction before the pool is shared. */
void zap_http_pool_set_source(int64_t handle, void *src_) {
    ZapHttpPool *p = (ZapHttpPool *)(intptr_t)handle;
    if (!p || !src_) {
        return;
    }
    const ZapStr *h = ((const ZapStr *const *)src_)[0]; /* slot 0: host str */
    int64_t port = ((const int64_t *)src_)[1];          /* slot 1: port int64 */
    size_t n = (size_t)(h && h->len > 0 ? h->len : 0);
    char *dup = (char *)malloc(n + 1);
    if (!dup) {
        zap_net_panic("http: out of memory");
        return;
    }
    if (n) {
        memcpy(dup, h->data, n);
    }
    dup[n] = '\0';
    pthread_mutex_lock(&p->mu);
    free(p->src_host);
    p->src_host = dup;
    p->src_port = (long)port;
    pthread_mutex_unlock(&p->mu);
}

/* http.Client(proxy=...) (#2379): record a per-Client proxy override. `mode` is
 * ZAP_HTTP_PROXY_EXPLICIT (use `url_`, ignore env) or ZAP_HTTP_PROXY_DIRECT
 * (force a direct dial, ignore env); for _EXPLICIT the proxy URL is parsed into
 * host/port (a malformed URL raises ValueError). Prelude-only
 * (`http._pool_set_proxy`), set once at construction. */
void zap_http_pool_set_proxy(int64_t handle, int64_t mode, void *url_) {
    ZapHttpPool *p = (ZapHttpPool *)(intptr_t)handle;
    if (!p) {
        return;
    }
    char *h = NULL;
    long port = 0;
    if (mode == ZAP_HTTP_PROXY_EXPLICIT) {
        const ZapStr *u = (const ZapStr *)url_;
        char *z = zap_net_dupz(u);
        if (!z) {
            zap_net_panic("http: out of memory");
            return;
        }
        int rc = zap_http_parse_proxy(z, &h, &port);
        free(z);
        if (rc != 0) {
            zap_http_value_error("http: Client: malformed proxy URL");
            return;
        }
    }
    pthread_mutex_lock(&p->mu);
    free(p->proxy_host);
    p->proxy_host = h;
    p->proxy_port = port;
    p->proxy_mode = (int)mode;
    pthread_mutex_unlock(&p->mu);
}

/* Drain and close every idle connection and mark the pool closed. Idempotent
 * (#1975): the pool struct and its mutex are deliberately NOT freed/destroyed, so
 * a second `shutdown()`, a request after shutdown, or a shutdown through a client
 * copy that shares the handle is a clean no-op / closed-check rather than a
 * use-after-free. The struct is a tiny per-client leak (clients are few). */
void zap_http_pool_close(int64_t handle) {
    ZapHttpPool *p = (ZapHttpPool *)(intptr_t)handle;
    if (!p) {
        return;
    }
    pthread_mutex_lock(&p->mu);
    ZapHttpIdle *n = p->idle;
    p->idle = NULL;
    p->n_idle = 0;
    p->closed = 1;
    SSL_CTX *uc = p->user_ctx; /* #2002: release the pool's TLS-context ref once
                                * (idempotent: NULL it so a second close is a
                                * no-op). Live connections hold their own refs. */
    p->user_ctx = NULL;
    char *src = p->src_host; /* #2378/#2379: free the per-Client dial config once
                              * (idempotent: NULL them so a second close is a no-op). */
    p->src_host = NULL;
    char *px = p->proxy_host;
    p->proxy_host = NULL;
    pthread_mutex_unlock(&p->mu);
    if (uc) {
        SSL_CTX_free(uc);
    }
    free(src);
    free(px);
    while (n) {
        ZapHttpIdle *next = n->next;
        zap_httpconn_close(&n->hc);
        free(n->key);
        free(n);
        n = next;
    }
}

/* One request over the pool, with redirect following honoring `follow` /
 * `max_redirects` (#1049) and connection reuse (#990). `timeout_ms` is the #986
 * total deadline. `headers_is_list` (#2375) selects the `headers_` shape — a
 * `dict[str,str]` (0) or a `list[(str,str)]` of pairs (1). Returns a
 * `ZapHttpResp`. */
static void *zap_http_pool_do_impl(int64_t handle, void *method_, void *url_, void *body_,
                                   void *headers_, int headers_is_list, int64_t timeout_ms,
                                   int64_t follow, int64_t max_redirects,
                                   int64_t max_response_bytes) {
    ZapHttpPool *p = (ZapHttpPool *)(intptr_t)handle;
    const ZapStr *body = (const ZapStr *)body_;
    void *hdrs = headers_; /* dict[str,str] or (headers_is_list) list[(str,str)] (#2375) */

    /* Reject a request after shutdown() rather than dereferencing a closed pool
     * (#1975). close() keeps the struct + mutex alive, so this is a clean check,
     * never a use-after-free — including through a client copy sharing the handle. */
    if (!p) {
        zap_http_value_error("http: client is closed");
        return NULL;
    }
    pthread_mutex_lock(&p->mu);
    int pool_closed = p->closed;
    pthread_mutex_unlock(&p->mu);
    if (pool_closed) {
        zap_http_value_error("http: client is closed");
        return NULL;
    }

    if (timeout_ms < 0) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_str_new("http: timeout must be non-negative",
                                    (int64_t)sizeof("http: timeout must be non-negative") - 1));
        return NULL;
    }
    if (max_redirects < 0) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_str_new("http: max_redirects must be non-negative",
                                    (int64_t)sizeof("http: max_redirects must be non-negative") - 1));
        return NULL;
    }
    if (max_response_bytes < 0) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_str_new("http: max_response_bytes must be non-negative",
                                    (int64_t)sizeof("http: max_response_bytes must be non-negative") - 1));
        return NULL;
    }

    /* Reject injection vectors before any byte is dialed/sent (#1973): the
     * method, the URL and every caller header (names + values). */
    {
        const ZapStr *m0 = (const ZapStr *)method_;
        const ZapStr *u0 = (const ZapStr *)url_;
        const char *err = zap_http_bad_method(m0->data, m0->len);
        if (!err) {
            err = zap_http_bad_url(u0->data, u0->len);
        }
        if (!err) {
            err = zap_http_bad_headers_any(hdrs, headers_is_list);
        }
        if (err) {
            zap_http_value_error(err);
            return NULL;
        }
    }

    char *cur = zap_net_dupz((const ZapStr *)url_);
    char *curm = zap_net_dupz((const ZapStr *)method_);
    if (!cur || !curm) {
        free(cur);
        free(curm);
        zap_net_panic("http: out of memory");
        return NULL;
    }

    char **chain = NULL;
    size_t nchain = 0;
    int drop_body = 0;
    int suppress_ctype = 0;
    int strip_sensitive = 0; /* drop Authorization/Cookie after a cross-origin hop (#1976) */
    ZAP_STACK_STR(empty, "", 0);

    long status = 0;
    char *resp_headers = NULL;
    size_t resp_headers_len = 0;
    char *resp_body = NULL;
    size_t resp_body_len = 0;

    /* ONE absolute deadline across connect + every read + all redirect hops
     * (D-0229, #1975): computing it per hop gave each hop the full timeout, so N
     * redirects took up to N*timeout instead of one bounded total. */
    int64_t deadline_ns = (timeout_ms > 0) ? zap_deadline_after_ms(timeout_ms) : 0;

    for (int hop = 0;; hop++) {
        /* `curm` is this hop's method (a redirect may downgrade it, e.g. 303 ->
         * GET), so idempotency is judged per hop. */
        int idempotent = zap_http_method_idempotent(curm);
        ZapHttpUrl u;
        if (zap_http_url_parse(cur, &u) != 0) {
            free(cur);
            free(curm);
            zap_net_panic("http: out of memory");
            return NULL;
        }
        char *key = zap_http_pool_key(&u);
        const ZapStr *bodyArg = drop_body ? (const ZapStr *)empty : body;

        /* Try a pooled connection; on a stale one (peer already closed) dial a
         * fresh connection and retry exactly once. */
        int rc = 1; /* 1 == stale, forces the first iteration to (re)send */
        for (int attempt = 0; attempt < 2 && rc == 1; attempt++) {
            ZapHttpConn hc;
            int from_pool = key && zap_http_pool_acquire(p, key, &hc);
            if (from_pool) {
                hc.deadline_ns = deadline_ns;
            } else {
                /* #2378/#2379: thread this Client's source address + proxy
                 * override into the dial. The fields are set once at construction
                 * (before the pool is shared), so this read needs no lock. */
                ZapHttpDialOpts opts = {p->src_host, p->src_port, p->proxy_mode, p->proxy_host,
                                        p->proxy_port};
                zap_http_dial(&u, deadline_ns, p->user_ctx, p->verify, &opts,
                              &hc); /* raises on failure */
            }
            int sent = zap_http_send_req(&hc, curm, &u, bodyArg, hdrs, headers_is_list,
                                         suppress_ctype, strip_sensitive,
                                         0 /* pooled keep-alive: no Connection: close */);
            if (sent < 0) {
                zap_httpconn_close(&hc);
                if (from_pool && attempt == 0 && idempotent) {
                    rc = 1; /* stale pooled conn: retry once on a fresh dial */
                    continue;
                }
                free(key);
                free(u.host);
                free(cur);
                free(curm);
                for (size_t k = 0; k < nchain; k++) {
                    free(chain[k]);
                }
                free(chain);
                free(resp_headers);
                free(resp_body);
                zap_io_panic(sent, "http: send failed");
                return NULL;
            }
            int reusable = 0;
            free(resp_headers);
            free(resp_body);
            resp_headers = NULL;
            resp_body = NULL;
            rc = zap_http_read_one(&hc, curm, max_response_bytes, &status, &resp_headers,
                                   &resp_headers_len, &resp_body, &resp_body_len, &reusable);
            if (rc == 1) {
                /* stale pooled connection (EOF before a byte). Retry on a fresh
                 * dial only for an idempotent method (#1975): re-sending a POST /
                 * PATCH could double-process it if the server acted on the first
                 * send before dropping the connection. */
                zap_httpconn_close(&hc);
                if (from_pool && attempt == 0 && idempotent) {
                    continue; /* retry fresh */
                }
                free(key);
                free(u.host);
                free(cur);
                free(curm);
                for (size_t k = 0; k < nchain; k++) {
                    free(chain[k]);
                }
                free(chain);
                zap_io_panic(-1, "http: incomplete response");
                return NULL;
            }
            if (reusable && key) {
                zap_http_pool_release(p, key, &hc);
            } else {
                zap_httpconn_close(&hc);
            }
        }
        free(key);

        if (g_is_cancelled()) {
            free(u.host);
            free(cur);
            free(curm);
            for (size_t k = 0; k < nchain; k++) {
                free(chain[k]);
            }
            free(chain);
            free(resp_headers);
            free(resp_body);
            zap_raise(cancelled_exc());
            return NULL;
        }

        int is_redirect = zap_http_is_redirect(status);
        char *loc = NULL;
        if (is_redirect && follow) {
            const char *vp;
            size_t vlen;
            if (zap_http_hdr_raw(resp_headers, resp_headers_len, "Location", &vp, &vlen) &&
                vlen > 0) {
                loc = (char *)malloc(vlen + 1);
                if (loc) {
                    memcpy(loc, vp, vlen);
                    loc[vlen] = '\0';
                }
            }
        }
        if (!loc) {
            free(u.host);
            break; /* terminal response (or follow disabled / no Location) */
        }
        if (hop >= max_redirects) {
            free(loc);
            free(u.host);
            free(cur);
            free(curm);
            for (size_t k = 0; k < nchain; k++) {
                free(chain[k]);
            }
            free(chain);
            free(resp_headers);
            free(resp_body);
            zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                            zap_str_new("http: too many redirects",
                                        (int64_t)sizeof("http: too many redirects") - 1));
            return NULL;
        }

        ZapStr *baseZ = (ZapStr *)zap_str_new(cur, (int64_t)strlen(cur));
        ZapStr *refZ = (ZapStr *)zap_str_new(loc, (int64_t)strlen(loc));
        ZapStr *joined = (ZapStr *)zap_url_join(baseZ, refZ);
        char *newurl = zap_net_dupz(joined);
        free(loc);
        free(u.host);
        if (!newurl) {
            free(cur);
            free(curm);
            for (size_t k = 0; k < nchain; k++) {
                free(chain[k]);
            }
            free(chain);
            free(resp_headers);
            free(resp_body);
            zap_net_panic("http: out of memory");
            return NULL;
        }

        /* The redirect target comes from an untrusted Location header; reject a
         * resolved URL carrying a space/control char before it is dialed (#1973). */
        {
            const char *uerr = zap_http_bad_url(newurl, (int64_t)strlen(newurl));
            if (uerr) {
                free(newurl);
                free(cur);
                free(curm);
                for (size_t k = 0; k < nchain; k++) {
                    free(chain[k]);
                }
                free(chain);
                free(resp_headers);
                free(resp_body);
                zap_http_value_error(uerr);
                return NULL;
            }
        }

        char **grown = (char **)realloc(chain, (nchain + 1) * sizeof(char *));
        if (!grown) {
            free(newurl);
            free(cur);
            free(curm);
            for (size_t k = 0; k < nchain; k++) {
                free(chain[k]);
            }
            free(chain);
            free(resp_headers);
            free(resp_body);
            zap_net_panic("http: out of memory");
            return NULL;
        }
        chain = grown;
        chain[nchain] = zap_http_cstr_dup(newurl);
        nchain++;

        if (status == 303) {
            if (!zap_http_method_is(curm, "HEAD")) {
                free(curm);
                curm = zap_http_cstr_dup("GET");
                drop_body = 1;
            }
        } else if (status == 301 || status == 302) {
            if (zap_http_method_is(curm, "POST")) {
                free(curm);
                curm = zap_http_cstr_dup("GET");
                drop_body = 1;
            }
        }
        suppress_ctype = drop_body;

        /* A redirect that leaves the current origin drops the sensitive headers
         * for the rest of the chain (#1976); once set the flag stays set. */
        if (!strip_sensitive && !zap_http_same_origin(cur, newurl)) {
            strip_sensitive = 1;
        }

        free(cur);
        cur = newurl;
    }

    /* Terminal response: build the GC results now (no further park). */
    ZapHttpResp *resp = (ZapHttpResp *)zap_obj(&zap_desc_httpresp);
    resp->status = (int64_t)status;
    resp->headers = (const ZapStr *)zap_str_new(resp_headers ? resp_headers : "",
                                                (int64_t)resp_headers_len);
    resp->body =
        (const ZapStr *)zap_str_new(resp_body ? resp_body : "", (int64_t)resp_body_len);
    resp->final_url = (const ZapStr *)zap_str_new(cur, (int64_t)strlen(cur));
    void *chainlist = zap_list_new();
    for (size_t k = 0; k < nchain; k++) {
        zap_list_push_ptr(chainlist, zap_str_new(chain[k], (int64_t)strlen(chain[k])));
        free(chain[k]);
    }
    free(chain);
    free(cur);
    free(curm);
    free(resp_headers);
    free(resp_body);
    resp->chain = chainlist;
    resp->stream = 0; /* eager body (#2366) */
    return resp;
}

/* http.Client request with a dict[str,str] of headers (the common form). */
void *zap_http_pool_do(int64_t handle, void *method_, void *url_, void *body_, void *headers_,
                       int64_t timeout_ms, int64_t follow, int64_t max_redirects,
                       int64_t max_response_bytes) {
    return zap_http_pool_do_impl(handle, method_, url_, body_, headers_, 0 /* dict */, timeout_ms,
                                 follow, max_redirects, max_response_bytes);
}

/* http.Client request with a list[(str,str)] of repeatable request headers
 * (#2375) — the `header_pairs=` keyword on the Client methods. */
void *zap_http_pool_do_l(int64_t handle, void *method_, void *url_, void *body_, void *pairs_,
                         int64_t timeout_ms, int64_t follow, int64_t max_redirects,
                         int64_t max_response_bytes) {
    return zap_http_pool_do_impl(handle, method_, url_, body_, pairs_, 1 /* list of pairs */,
                                 timeout_ms, follow, max_redirects, max_response_bytes);
}

int64_t zap_http_status(void *resp_) { return ((ZapHttpResp *)resp_)->status; }
void *zap_http_body(void *resp_) { return (void *)((ZapHttpResp *)resp_)->body; }

/* ---- multi-value / absent-vs-empty header access (zaplang-io/zap#1999) ---- *
 * `zap_http_header_value` above returns the FIRST value only and cannot tell an
 * absent header from an empty one. CPython `getheader` joins repeated fields of
 * one name with ", " and `get_all` lists them; absent is `None`, not "". These
 * helpers add that, and fold obsolete obs-fold continuation lines (a line
 * beginning with SP/HT) into the preceding field value as a single space (RFC
 * 7230 §3.2.4's permitted "replace obs-fold with SP" interpretation, matching
 * email.message). See decisions/stdlib/1999-http-header-access.md. All pointer
 * arithmetic is done over the caller's `hbuf` before the single `zap_str_new` /
 * list build, so no raw interior pointer is held across an allocation — safe
 * under the moving collector, like `zap_http_header_value`. */

/* If the field line [line,end) names `name` (case-insensitive, name then ':'),
 * return the offset just past the ':' (the value region start); else 0. A field
 * name is non-empty, so 0 is never a valid value start. A continuation line
 * (begins with SP/HT) never matches — its first byte is not a name char. */
static size_t zap_http_name_colon(const char *hbuf, size_t line, size_t end, const char *name) {
    size_t nlen = strlen(name);
    if (end - line <= nlen || hbuf[line + nlen] != ':') {
        return 0;
    }
    for (size_t k = 0; k < nlen; k++) {
        char a = hbuf[line + k], b = name[k];
        if (a >= 'A' && a <= 'Z') {
            a = (char)(a - 'A' + 'a');
        }
        if (b >= 'A' && b <= 'Z') {
            b = (char)(b - 'A' + 'a');
        }
        if (a != b) {
            return 0;
        }
    }
    return line + nlen + 1;
}

/* Join every value of `name` in [hbuf,hlen) with ", ", folding obs-fold
 * continuation lines into the current value as a single space. Sets *found (when
 * non-NULL) to 1 if at least one field line matched. Returns a GC str (possibly
 * ""). The scratch buffer is 2*hlen+16 so the ", "/fold separators can never
 * overrun; a pathological hlen that would overflow that falls back to "". */
static void *zap_http_header_join(const char *hbuf, size_t hlen, const char *name, int *found) {
    if (found) {
        *found = 0;
    }
    if (hlen > (SIZE_MAX / 2) - 16) {
        return zap_str_new("", 0);
    }
    size_t cap = hlen * 2 + 16;
    char *buf = (char *)malloc(cap);
    if (!buf) {
        return zap_str_new("", 0);
    }
    size_t out = 0;
    int any = 0, in_match = 0;
    size_t i = 0;
    while (i < hlen) {
        size_t line = i;
        while (i < hlen && hbuf[i] != '\n') {
            i++;
        }
        size_t end = i;
        if (end > line && hbuf[end - 1] == '\r') {
            end--;
        }
        int cont = (end > line) && (hbuf[line] == ' ' || hbuf[line] == '\t');
        if (cont) {
            if (in_match) {
                size_t v = line;
                while (v < end && (hbuf[v] == ' ' || hbuf[v] == '\t')) {
                    v++;
                }
                if (out < cap) {
                    buf[out++] = ' ';
                }
                size_t n = end - v;
                if (n > cap - out) {
                    n = cap - out;
                }
                memcpy(buf + out, hbuf + v, n);
                out += n;
            }
        } else {
            size_t vstart = zap_http_name_colon(hbuf, line, end, name);
            if (vstart) {
                in_match = 1;
                if (any && out + 2 <= cap) {
                    buf[out++] = ',';
                    buf[out++] = ' ';
                }
                any = 1;
                size_t v = vstart;
                while (v < end && (hbuf[v] == ' ' || hbuf[v] == '\t')) {
                    v++;
                }
                size_t n = end - v;
                if (n > cap - out) {
                    n = cap - out;
                }
                memcpy(buf + out, hbuf + v, n);
                out += n;
            } else {
                in_match = 0;
            }
        }
        if (i < hlen) {
            i++; /* step over '\n' */
        }
    }
    if (found) {
        *found = any;
    }
    void *s = zap_str_new(buf, (int64_t)out);
    free(buf);
    return s;
}

/* All values of `name` in [hbuf,hlen) as a `list[str]`, in wire order,
 * duplicates preserved, obs-fold continuation lines folded into their value
 * (get_all parity). The empty list when absent. */
static void *zap_http_header_values(const char *hbuf, size_t hlen, const char *name) {
    void *list = zap_list_new();
    size_t cap = (hlen > (SIZE_MAX / 2) - 16) ? 0 : hlen * 2 + 16;
    char *buf = cap ? (char *)malloc(cap) : NULL;
    if (!buf) {
        return list;
    }
    size_t blen = 0;
    int open = 0; /* building a current value */
    size_t i = 0;
    while (i < hlen) {
        size_t line = i;
        while (i < hlen && hbuf[i] != '\n') {
            i++;
        }
        size_t end = i;
        if (end > line && hbuf[end - 1] == '\r') {
            end--;
        }
        int cont = (end > line) && (hbuf[line] == ' ' || hbuf[line] == '\t');
        if (cont) {
            if (open) {
                size_t v = line;
                while (v < end && (hbuf[v] == ' ' || hbuf[v] == '\t')) {
                    v++;
                }
                if (blen < cap) {
                    buf[blen++] = ' ';
                }
                size_t n = end - v;
                if (n > cap - blen) {
                    n = cap - blen;
                }
                memcpy(buf + blen, hbuf + v, n);
                blen += n;
            }
        } else {
            size_t vstart = zap_http_name_colon(hbuf, line, end, name);
            if (vstart) {
                if (open) {
                    zap_list_push_ptr(list, zap_str_new(buf, (int64_t)blen));
                }
                open = 1;
                blen = 0;
                size_t v = vstart;
                while (v < end && (hbuf[v] == ' ' || hbuf[v] == '\t')) {
                    v++;
                }
                size_t n = end - v;
                if (n > cap - blen) {
                    n = cap - blen;
                }
                memcpy(buf + blen, hbuf + v, n);
                blen += n;
            } else if (open) {
                zap_list_push_ptr(list, zap_str_new(buf, (int64_t)blen));
                open = 0;
            }
        }
        if (i < hlen) {
            i++;
        }
    }
    if (open) {
        zap_list_push_ptr(list, zap_str_new(buf, (int64_t)blen));
    }
    free(buf);
    return list;
}

/* http.header(resp, name) -> str. Joins repeated fields with ", " and folds
 * obs-fold lines (zaplang-io/zap#1999); "" when absent. */
void *zap_http_header(void *resp_, void *name_) {
    ZapHttpResp *resp = (ZapHttpResp *)resp_;
    char *nz = zap_net_dupz((const ZapStr *)name_);
    if (!nz) {
        return zap_str_new("", 0);
    }
    void *v = zap_http_header_join(resp->headers->data, (size_t)resp->headers->len, nz, NULL);
    free(nz);
    return v;
}

/* http.header_opt(resp, name) -> Optional[str] (#1999). Returns NULL when the
 * header is absent and the joined value (a non-NULL ZapStr, possibly "") when
 * present, so lowering wraps it as a niche `Optional[str]` (None <- NULL,
 * Some <- pointer) exactly like `os.getenv`. This distinguishes an absent header
 * (None) from an empty one (Some("")). */
void *zap_http_header_opt(void *resp_, void *name_) {
    ZapHttpResp *resp = (ZapHttpResp *)resp_;
    char *nz = zap_net_dupz((const ZapStr *)name_);
    if (!nz) {
        return NULL;
    }
    int found = 0;
    void *v = zap_http_header_join(resp->headers->data, (size_t)resp->headers->len, nz, &found);
    free(nz);
    return found ? v : NULL;
}

/* http.header_all(resp, name) -> list[str] (#1999, get_all parity). */
void *zap_http_header_all(void *resp_, void *name_) {
    ZapHttpResp *resp = (ZapHttpResp *)resp_;
    char *nz = zap_net_dupz((const ZapStr *)name_);
    if (!nz) {
        return zap_list_new();
    }
    void *v = zap_http_header_values(resp->headers->data, (size_t)resp->headers->len, nz);
    free(nz);
    return v;
}

/* http.url(host, port, path) -> "http://host:port/path". A convenience for
 * dialing a server whose (ephemeral) port is only known at runtime; `path` gets
 * a leading '/' if it lacks one. No park, so the GC result is built directly. */
void *zap_http_url(void *host_, int64_t port, void *path_) {
    const ZapStr *host = (const ZapStr *)host_;
    const ZapStr *path = (const ZapStr *)path_;
    size_t hlen = (size_t)(host->len < 0 ? 0 : host->len);
    size_t plen = (size_t)(path->len < 0 ? 0 : path->len);
    size_t cap = hlen + plen + 48;
    char *out = (char *)malloc(cap);
    if (!out) {
        /* A bounded temp-buffer allocation failure is a recoverable
         * `MemoryError` (#1581, SPEC §10), caught by a `try`/`except MemoryError`
         * via the invoke edge the `http.url` lowering now carries — not the
         * generic `zap_net_panic` Exception. Distinct from GC heap-exhaustion
         * fail-stop (D-0119). */
        const char *m = "http: out of memory";
        zap_panic_typed(ZAP_EXC_MEMORY_ERROR, zap_str_new(m, (int64_t)strlen(m)));
        return NULL;
    }
    int n = snprintf(out, cap, "http://%.*s:%ld", (int)hlen, host->data, (long)port);
    if (plen == 0 || path->data[0] != '/') {
        n += snprintf(out + n, cap - (size_t)n, "/");
    }
    if (plen > 0) {
        memcpy(out + n, path->data, plen);
        n += (int)plen;
    }
    void *s = zap_str_new(out, (int64_t)n);
    free(out);
    return s;
}

/* http.read_request(conn) -> request handle. Reads headers up to the blank line,
 * then Content-Length body bytes (default 0). Parses the request line
 * "METHOD PATH HTTP/1.1". Keep-alive is not assumed; a client sending
 * Connection: close is handled the same way. Transport-agnostic (I#556): `c_` is
 * either a plaintext `net` conn or a TLS `tls.accept` conn, and every byte read
 * goes through the `zap_http_srv_fill` seam, so this single parser serves both.
 * The read deadline (I#485) is carried by the seam and fires over TLS too. The
 * whole-operation deadline (net.set_read_deadline, I#567) is computed ONCE here so
 * it bounds the ENTIRE request (headers + body) regardless of byte pacing — a
 * slow-dribble peer that keeps resetting the per-park clock is still cut off. */
/* Count the header lines in [hbuf,hlen) whose field name is `name`
 * (case-insensitive). Used to reject a duplicate Content-Length — a classic
 * request-smuggling vector (zaplang-io/zap#1994). */
static int zap_http_header_occurs(const char *hbuf, size_t hlen, const char *name) {
    size_t nlen = strlen(name);
    size_t i = 0;
    int count = 0;
    while (i < hlen) {
        size_t line = i;
        while (i < hlen && hbuf[i] != '\n') {
            i++;
        }
        size_t end = i;
        if (end > line && hbuf[end - 1] == '\r') {
            end--;
        }
        if (end - line > nlen && hbuf[line + nlen] == ':') {
            int match = 1;
            for (size_t k = 0; k < nlen; k++) {
                char a = hbuf[line + k];
                char bb = name[k];
                if (a >= 'A' && a <= 'Z') {
                    a = (char)(a - 'A' + 'a');
                }
                if (bb >= 'A' && bb <= 'Z') {
                    bb = (char)(bb - 'A' + 'a');
                }
                if (a != bb) {
                    match = 0;
                    break;
                }
            }
            if (match) {
                count++;
            }
        }
        i++;
    }
    return count;
}

void *zap_http_read_request(void *c_) {
    ZapDynBuf b = {NULL, 0, 0};
    size_t hlen = 0, body_off = 0;
    int have_headers = 0;
    int64_t rdl_ms = zap_conn_read_deadline_ms(c_);
    int64_t whole_deadline_ns = (rdl_ms > 0) ? zap_deadline_after_ms(rdl_ms) : 0;
    for (;;) {
        if (zap_http_split(&b, &hlen, &body_off) == 0) {
            have_headers = 1;
            break;
        }
        if (b.len > ZAP_HTTP_MAX_HEADER_BYTES) {
            /* No end-of-headers within the bound (request line included): one
             * client must not drive unbounded allocation (#1994). */
            zap_dyn_free(&b);
            zap_io_panic(-1, "http: request header section too large");
            return NULL;
        }
        ssize_t r = zap_http_srv_fill(c_, &b, whole_deadline_ns);
        if (r == -2 || r == -3) {
            zap_dyn_free(&b);
            zap_io_panic((int)r, "http: read failed");
            return NULL;
        }
        if (r <= 0) {
            break;
        }
    }
    if (!have_headers) {
        zap_dyn_free(&b);
        zap_io_panic(-1, "http: incomplete request");
        return NULL;
    }

    /* Request line = the FIRST line only. Parse exactly three space-separated
     * tokens (method, request-target, version) within it; a malformed line is a
     * catchable error the server maps to 400, not a mis-parse that scans on into
     * the header block (#1994). */
    size_t rl_end = 0;
    while (rl_end < hlen && b.buf[rl_end] != '\n') {
        rl_end++;
    }
    size_t rl = rl_end; /* request line is [0, rl), excluding CR/LF */
    if (rl > 0 && b.buf[rl - 1] == '\r') {
        rl--;
    }

    size_t i = 0;
    size_t mstart = 0;
    while (i < rl && b.buf[i] != ' ') {
        i++;
    }
    size_t mend = i;
    while (i < rl && b.buf[i] == ' ') {
        i++;
    }
    size_t pstart = i;
    while (i < rl && b.buf[i] != ' ') {
        i++;
    }
    size_t pend = i;
    while (i < rl && b.buf[i] == ' ') {
        i++;
    }
    size_t vstart = i;
    while (i < rl && b.buf[i] != ' ') {
        i++;
    }
    size_t vend = i;
    while (i < rl && b.buf[i] == ' ') {
        i++;
    }
    /* exactly three non-empty tokens, nothing trailing */
    if (mend == mstart || pend == pstart || vend == vstart || i < rl) {
        zap_dyn_free(&b);
        zap_http_value_error("http: malformed request line");
        return NULL;
    }
    {
        const char *merr = zap_http_bad_method(b.buf + mstart, (int64_t)(mend - mstart));
        if (merr) {
            zap_dyn_free(&b);
            zap_http_value_error(merr);
            return NULL;
        }
        const char *uerr = zap_http_bad_url(b.buf + pstart, (int64_t)(pend - pstart));
        if (uerr) {
            zap_dyn_free(&b);
            zap_http_value_error(uerr);
            return NULL;
        }
    }
    /* HTTP version: "HTTP/<major>.<minor>". An unrecognized form is a 400; a
     * recognized but unsupported major (>= 2) is a distinct 505 error. */
    int http11 = 0;
    {
        const char *v = b.buf + vstart;
        size_t vlen = vend - vstart;
        int form_ok = (vlen == 8 && memcmp(v, "HTTP/", 5) == 0 && v[5] >= '0' && v[5] <= '9' &&
                       v[6] == '.' && v[7] >= '0' && v[7] <= '9');
        if (!form_ok) {
            zap_dyn_free(&b);
            zap_http_value_error("http: malformed request line");
            return NULL;
        }
        if (v[5] != '0' && v[5] != '1') {
            zap_dyn_free(&b);
            zap_http_value_error("http: unsupported HTTP version");
            return NULL;
        }
        http11 = (v[5] == '1' && v[7] == '1');
    }

    /* header block begins after the request line */
    size_t hstart = (rl_end < hlen) ? rl_end + 1 : hlen;
    size_t hblk_len = hlen > hstart ? hlen - hstart : 0;

    int chunked = zap_http_hdr_has_token(b.buf + hstart, hblk_len, "Transfer-Encoding", "chunked");
    int cl_count = zap_http_header_occurs(b.buf + hstart, hblk_len, "Content-Length");
    if (cl_count > 1) {
        zap_dyn_free(&b);
        zap_http_value_error("http: multiple Content-Length headers");
        return NULL;
    }
    if (chunked && cl_count > 0) {
        /* Content-Length alongside Transfer-Encoding is a smuggling vector. */
        zap_dyn_free(&b);
        zap_http_value_error("http: Content-Length with Transfer-Encoding");
        return NULL;
    }

    /* Answer Expect: 100-continue before reading the body, so an HTTP/1.1 client
     * waiting for the go-ahead sends it (#1994). */
    if (http11 && zap_http_hdr_has_token(b.buf + hstart, hblk_len, "Expect", "100-continue")) {
        const char *cont = "HTTP/1.1 100 Continue\r\n\r\n";
        zap_http_srv_send_all(c_, cont, strlen(cont));
    }

    /* Body: Transfer-Encoding: chunked (decoded here, strictly) or a validated
     * Content-Length; anything else has no body. A truncated or malformed body is
     * a catchable error, never a silent short success (#1994). `hstart`/`body_off`
     * are offsets, stable across the `realloc`ing fills below. */
    void *bodyobj = NULL;
    if (chunked) {
        ZapDynBuf out = {NULL, 0, 0};
        size_t pos = body_off;
        int ok = 1, framed = 0;
        for (;;) {
            const char *crlf;
            while (!(crlf = zap_memfind(b.buf + pos, b.len - pos, "\r\n", 2))) {
                if (b.len - pos > ZAP_HTTP_MAX_LINE_BYTES) {
                    zap_dyn_free(&out);
                    zap_dyn_free(&b);
                    zap_http_value_error("http: chunk size line too large");
                    return NULL;
                }
                ssize_t r = zap_http_srv_fill(c_, &b, whole_deadline_ns);
                if (r == -2 || r == -3) {
                    zap_dyn_free(&out);
                    zap_dyn_free(&b);
                    zap_io_panic((int)r, "http: read failed");
                    return NULL;
                }
                if (r <= 0) {
                    ok = 0;
                    break;
                }
            }
            if (!ok) {
                break;
            }
            size_t line = (size_t)(crlf - (b.buf + pos));
            uint64_t csize = 0;
            if (!zap_http_parse_chunk_size(b.buf + pos, line, &csize)) {
                zap_dyn_free(&out);
                zap_dyn_free(&b);
                zap_http_value_error("http: malformed chunked request body");
                return NULL;
            }
            if (csize == 0) {
                while (!zap_memfind(b.buf + pos, b.len - pos, "\r\n\r\n", 4)) {
                    if (b.len - pos > ZAP_HTTP_MAX_LINE_BYTES) {
                        zap_dyn_free(&out);
                        zap_dyn_free(&b);
                        zap_http_value_error("http: chunk trailer too large");
                        return NULL;
                    }
                    ssize_t r = zap_http_srv_fill(c_, &b, whole_deadline_ns);
                    if (r == -2 || r == -3) {
                        zap_dyn_free(&out);
                        zap_dyn_free(&b);
                        zap_io_panic((int)r, "http: read failed");
                        return NULL;
                    }
                    if (r <= 0) {
                        break;
                    }
                }
                framed = 1;
                break;
            }
            if (csize > (uint64_t)(SIZE_MAX / 2) ||
                (uint64_t)out.len + csize > (uint64_t)ZAP_HTTP_MAX_BODY_BYTES) {
                zap_dyn_free(&out);
                zap_dyn_free(&b);
                zap_http_value_error("http: request body too large");
                return NULL;
            }
            size_t data_start = pos + line + 2;
            while (b.len < data_start + (size_t)csize + 2) {
                ssize_t r = zap_http_srv_fill(c_, &b, whole_deadline_ns);
                if (r == -2 || r == -3) {
                    zap_dyn_free(&out);
                    zap_dyn_free(&b);
                    zap_io_panic((int)r, "http: read failed");
                    return NULL;
                }
                if (r <= 0) {
                    ok = 0;
                    break;
                }
            }
            if (!ok) {
                break;
            }
            if (zap_dyn_reserve(&out, (size_t)csize) != 0) {
                zap_dyn_free(&out);
                zap_dyn_free(&b);
                zap_net_panic("http: out of memory");
                return NULL;
            }
            memcpy(out.buf + out.len, b.buf + data_start, (size_t)csize);
            out.len += (size_t)csize;
            pos = data_start + (size_t)csize + 2;
        }
        if (!framed) {
            zap_dyn_free(&out);
            zap_dyn_free(&b);
            zap_io_panic(-1, "http: incomplete chunked request body");
            return NULL;
        }
        bodyobj = zap_str_new(out.buf ? out.buf : "", (int64_t)out.len);
        zap_dyn_free(&out);
    } else {
        long clen = zap_http_content_length(b.buf + hstart, hblk_len);
        if (clen == -2) {
            zap_dyn_free(&b);
            zap_http_value_error("http: invalid Content-Length");
            return NULL;
        }
        if (clen < 0) {
            clen = 0;
        }
        if ((uint64_t)clen > (uint64_t)ZAP_HTTP_MAX_BODY_BYTES) {
            zap_dyn_free(&b);
            zap_http_value_error("http: request body too large");
            return NULL;
        }
        while ((size_t)(b.len - body_off) < (size_t)clen) {
            ssize_t r = zap_http_srv_fill(c_, &b, whole_deadline_ns);
            if (r == -2 || r == -3) {
                zap_dyn_free(&b);
                zap_io_panic((int)r, "http: read failed");
                return NULL;
            }
            if (r <= 0) {
                /* peer closed before the declared body arrived: truncated. */
                zap_dyn_free(&b);
                zap_io_panic(-1, "http: incomplete request body");
                return NULL;
            }
        }
        bodyobj = zap_str_new(b.buf + body_off, (int64_t)clen);
    }

    void *method = zap_str_new(b.buf + mstart, (int64_t)(mend - mstart));
    void *path = zap_str_new(b.buf + pstart, (int64_t)(pend - pstart));
    void *headers = zap_str_new(b.buf + hstart, (int64_t)hblk_len);
    void *version = zap_str_new(b.buf + vstart, (int64_t)(vend - vstart));
    zap_dyn_free(&b);
    zap_check_cancel();

    ZapHttpReq *req = (ZapHttpReq *)zap_obj(&zap_desc_httpreq);
    req->method = (const ZapStr *)method;
    req->path = (const ZapStr *)path;
    req->headers = (const ZapStr *)headers;
    req->body = (const ZapStr *)bodyobj;
    req->version = (const ZapStr *)version;
    req->stream = 0; /* eager body (#2366) */
    return req;
}

/* Copy a server connection handle's transport primitives into a `ZapHttpConn`
 * (no GC handle held across a park). `read_timeout_ms` / `read_deadline_ms` are
 * read from whichever of ZapSock / ZapTls it is. */
static void zap_http_conn_from_handle(void *c_, ZapHttpConn *hc, int64_t *rt_ms, int64_t *rd_ms) {
    memset(hc, 0, sizeof *hc);
    if (((ZapConnHdr *)c_)->kind == ZAP_CONN_TLS) {
        ZapTls *t = (ZapTls *)c_;
        hc->tls = 1;
        hc->fd = t->fd;
        hc->pd = t->pd;
        hc->ssl = t->ssl;
        hc->ctx = NULL; /* owned by the ZapTls; the stream never frees it */
        *rt_ms = t->read_timeout_ms;
        *rd_ms = t->read_deadline_ms;
    } else {
        ZapSock *sk = (ZapSock *)c_;
        hc->tls = 0;
        hc->fd = sk->fd;
        hc->pd = sk->pd;
        *rt_ms = sk->read_timeout_ms;
        *rd_ms = sk->read_deadline_ms;
    }
}

/* http.read_request_stream(conn) -> request handle whose body is read on demand
 * through `http.req_body_reader`, rather than buffered whole (#2366). Parses the
 * request line + headers exactly like `http.read_request`, but hands the body
 * (Content-Length or chunked) to a streaming backend borrowing the connection.
 * The server still writes its response on the same connection, so the backend
 * never closes it. */
void *zap_http_read_request_stream(void *c_) {
    ZapDynBuf b = {NULL, 0, 0};
    size_t hlen = 0, body_off = 0;
    int have_headers = 0;
    int64_t rdl_ms = zap_conn_read_deadline_ms(c_);
    int64_t whole_deadline_ns = (rdl_ms > 0) ? zap_deadline_after_ms(rdl_ms) : 0;
    for (;;) {
        if (zap_http_split(&b, &hlen, &body_off) == 0) {
            have_headers = 1;
            break;
        }
        if (b.len > ZAP_HTTP_MAX_HEADER_BYTES) {
            zap_dyn_free(&b);
            zap_io_panic(-1, "http: request header section too large");
        }
        ssize_t r = zap_http_srv_fill(c_, &b, whole_deadline_ns);
        if (r == -2 || r == -3) {
            zap_dyn_free(&b);
            zap_io_panic((int)r, "http: read failed");
        }
        if (r <= 0) {
            break;
        }
    }
    if (!have_headers) {
        zap_dyn_free(&b);
        zap_io_panic(-1, "http: incomplete request");
    }

    size_t rl_end = 0;
    while (rl_end < hlen && b.buf[rl_end] != '\n') {
        rl_end++;
    }
    size_t rl = rl_end;
    if (rl > 0 && b.buf[rl - 1] == '\r') {
        rl--;
    }
    size_t i = 0, mstart = 0;
    while (i < rl && b.buf[i] != ' ') {
        i++;
    }
    size_t mend = i;
    while (i < rl && b.buf[i] == ' ') {
        i++;
    }
    size_t pstart = i;
    while (i < rl && b.buf[i] != ' ') {
        i++;
    }
    size_t pend = i;
    while (i < rl && b.buf[i] == ' ') {
        i++;
    }
    size_t vstart = i;
    while (i < rl && b.buf[i] != ' ') {
        i++;
    }
    size_t vend = i;
    while (i < rl && b.buf[i] == ' ') {
        i++;
    }
    if (mend == mstart || pend == pstart || vend == vstart || i < rl) {
        zap_dyn_free(&b);
        zap_http_value_error("http: malformed request line");
    }
    {
        const char *merr = zap_http_bad_method(b.buf + mstart, (int64_t)(mend - mstart));
        if (merr) {
            zap_dyn_free(&b);
            zap_http_value_error(merr);
        }
        const char *uerr = zap_http_bad_url(b.buf + pstart, (int64_t)(pend - pstart));
        if (uerr) {
            zap_dyn_free(&b);
            zap_http_value_error(uerr);
        }
    }
    int http11 = 0;
    {
        const char *v = b.buf + vstart;
        size_t vlen = vend - vstart;
        int form_ok = (vlen == 8 && memcmp(v, "HTTP/", 5) == 0 && v[5] >= '0' && v[5] <= '9' &&
                       v[6] == '.' && v[7] >= '0' && v[7] <= '9');
        if (!form_ok) {
            zap_dyn_free(&b);
            zap_http_value_error("http: malformed request line");
        }
        if (v[5] != '0' && v[5] != '1') {
            zap_dyn_free(&b);
            zap_http_value_error("http: unsupported HTTP version");
        }
        http11 = (v[5] == '1' && v[7] == '1');
    }
    size_t hstart = (rl_end < hlen) ? rl_end + 1 : hlen;
    size_t hblk_len = hlen > hstart ? hlen - hstart : 0;
    int chunked = zap_http_hdr_has_token(b.buf + hstart, hblk_len, "Transfer-Encoding", "chunked");
    int cl_count = zap_http_header_occurs(b.buf + hstart, hblk_len, "Content-Length");
    if (cl_count > 1) {
        zap_dyn_free(&b);
        zap_http_value_error("http: multiple Content-Length headers");
    }
    if (chunked && cl_count > 0) {
        zap_dyn_free(&b);
        zap_http_value_error("http: Content-Length with Transfer-Encoding");
    }
    long clen = chunked ? -1 : zap_http_content_length(b.buf + hstart, hblk_len);
    if (clen == -2) {
        zap_dyn_free(&b);
        zap_http_value_error("http: invalid Content-Length");
    }
    if (http11 && zap_http_hdr_has_token(b.buf + hstart, hblk_len, "Expect", "100-continue")) {
        const char *cont = "HTTP/1.1 100 Continue\r\n\r\n";
        zap_http_srv_send_all(c_, cont, strlen(cont));
    }

    /* Build the streaming backend borrowing the server connection. */
    ZapHttpStream *s = (ZapHttpStream *)calloc(1, sizeof *s);
    if (!s) {
        zap_dyn_free(&b);
        zap_net_panic("http: out of memory");
    }
    int64_t rt_ms = 0, rd_ms = 0;
    zap_http_conn_from_handle(c_, &s->hc, &rt_ms, &rd_ms);
    s->owns_conn = 0;
    s->read_timeout_ms = rt_ms;
    s->whole_deadline_ns = whole_deadline_ns;
    if (chunked) {
        s->mode = ZAP_HSTREAM_CHUNKED;
        s->phase = 0;
    } else if (clen > 0) {
        s->mode = ZAP_HSTREAM_CL;
        s->cl_remain = (uint64_t)clen;
    } else {
        s->mode = ZAP_HSTREAM_DONE; /* no declared body */
    }
    size_t pre = (body_off < b.len) ? b.len - body_off : 0;
    if (pre > 0 && s->mode != ZAP_HSTREAM_DONE) {
        if (zap_dyn_reserve(&s->raw, pre) != 0) {
            free(s);
            zap_dyn_free(&b);
            zap_net_panic("http: out of memory");
        }
        memcpy(s->raw.buf, b.buf + body_off, pre);
        s->raw.len = pre;
        s->raw.buf[pre] = '\0';
    }

    void *method = zap_str_new(b.buf + mstart, (int64_t)(mend - mstart));
    void *path = zap_str_new(b.buf + pstart, (int64_t)(pend - pstart));
    void *headers = zap_str_new(b.buf + hstart, (int64_t)hblk_len);
    void *version = zap_str_new(b.buf + vstart, (int64_t)(vend - vstart));
    zap_dyn_free(&b);
    zap_check_cancel();

    ZapHttpReq *req = (ZapHttpReq *)zap_obj(&zap_desc_httpreq);
    req->method = (const ZapStr *)method;
    req->path = (const ZapStr *)path;
    req->headers = (const ZapStr *)headers;
    req->body = (const ZapStr *)zap_str_new("", 0);
    req->version = (const ZapStr *)version;
    req->stream = (int64_t)(intptr_t)s;
    return req;
}

void *zap_http_req_method(void *req_) { return (void *)((ZapHttpReq *)req_)->method; }
void *zap_http_req_path(void *req_) { return (void *)((ZapHttpReq *)req_)->path; }
void *zap_http_req_body(void *req_) { return (void *)((ZapHttpReq *)req_)->body; }
void *zap_http_req_version(void *req_) { return (void *)((ZapHttpReq *)req_)->version; }

/* http.req_header(req, name) -> str. The server twin of `zap_http_header`:
 * joins repeated request fields with ", " and folds obs-fold lines (#1999);
 * "" when absent. */
void *zap_http_req_header(void *req_, void *name_) {
    ZapHttpReq *req = (ZapHttpReq *)req_;
    char *nz = zap_net_dupz((const ZapStr *)name_);
    if (!nz) {
        return zap_str_new("", 0);
    }
    void *v = zap_http_header_join(req->headers->data, (size_t)req->headers->len, nz, NULL);
    free(nz);
    return v;
}

/* http.req_header_opt(req, name) -> Optional[str] (#1999), the server twin of
 * `zap_http_header_opt`: NULL when absent, the joined value when present. */
void *zap_http_req_header_opt(void *req_, void *name_) {
    ZapHttpReq *req = (ZapHttpReq *)req_;
    char *nz = zap_net_dupz((const ZapStr *)name_);
    if (!nz) {
        return NULL;
    }
    int found = 0;
    void *v = zap_http_header_join(req->headers->data, (size_t)req->headers->len, nz, &found);
    free(nz);
    return found ? v : NULL;
}

/* http.req_header_all(req, name) -> list[str] (#1999, get_all parity). */
void *zap_http_req_header_all(void *req_, void *name_) {
    ZapHttpReq *req = (ZapHttpReq *)req_;
    char *nz = zap_net_dupz((const ZapStr *)name_);
    if (!nz) {
        return zap_list_new();
    }
    void *v = zap_http_header_values(req->headers->data, (size_t)req->headers->len, nz);
    free(nz);
    return v;
}

/* http.req_headers(req) enumeration backing (#960, D-0197). The raw request
 * header block is a GC `ZapStr` of the bytes between the request line and the
 * blank line; each header is one CR?LF-terminated `Name: value` line. These
 * three infallible accessors drive the `list[(str, str)]` the lowering
 * assembles: the count of header lines, and the name / value of the idx-th one
 * (0-based, in received order, duplicate names preserved as separate pairs).
 *
 * A header line is a non-empty line whose first `:` is preceded by at least one
 * byte (a non-empty field name); a blank or colon-less line is skipped. The
 * value is the bytes after the first `:` with leading spaces/tabs trimmed —
 * exactly the trimming `zap_http_header_value` applies to the by-name lookup.
 * Names are returned verbatim (original case); case-insensitive discovery is the
 * separate by-name `zap_http_req_header`.
 *
 * GC note: like `zap_http_header_value`, each call does all of its pointer
 * arithmetic over `req->headers->data` BEFORE its single `zap_str_new`, and the
 * caller re-derives the block pointer on every call, so no raw interior pointer
 * is ever held across an allocation (safe under a moving collector). */
static int zap_http_next_header_line(const char *hbuf, size_t hlen, size_t *i,
                                     size_t *line, size_t *colon, size_t *end) {
    if (*i >= hlen) {
        return 0;
    }
    *line = *i;
    while (*i < hlen && hbuf[*i] != '\n') {
        (*i)++;
    }
    size_t e = *i;
    if (e > *line && hbuf[e - 1] == '\r') {
        e--;
    }
    *end = e;
    size_t c = *line;
    while (c < e && hbuf[c] != ':') {
        c++;
    }
    *colon = c;
    if (*i < hlen) {
        (*i)++; /* step over the '\n' */
    }
    return 1;
}

/* A field line is one with a non-empty name (colon strictly after the start)
 * and a colon within the line. */
static int zap_http_is_field_line(size_t line, size_t colon, size_t end) {
    return colon < end && colon > line;
}

int64_t zap_http_req_header_count(void *req_) {
    const ZapHttpReq *req = (const ZapHttpReq *)req_;
    const char *hbuf = req->headers->data;
    size_t hlen = (size_t)req->headers->len;
    int64_t n = 0;
    size_t i = 0, line, colon, end;
    while (zap_http_next_header_line(hbuf, hlen, &i, &line, &colon, &end)) {
        if (zap_http_is_field_line(line, colon, end)) {
            n++;
        }
    }
    return n;
}

void *zap_http_req_header_name(void *req_, int64_t idx) {
    const ZapHttpReq *req = (const ZapHttpReq *)req_;
    const char *hbuf = req->headers->data;
    size_t hlen = (size_t)req->headers->len;
    int64_t k = 0;
    size_t i = 0, line, colon, end;
    while (zap_http_next_header_line(hbuf, hlen, &i, &line, &colon, &end)) {
        if (!zap_http_is_field_line(line, colon, end)) {
            continue;
        }
        if (k == idx) {
            return zap_str_new(hbuf + line, (int64_t)(colon - line));
        }
        k++;
    }
    return zap_str_new("", 0);
}

void *zap_http_req_header_val(void *req_, int64_t idx) {
    const ZapHttpReq *req = (const ZapHttpReq *)req_;
    const char *hbuf = req->headers->data;
    size_t hlen = (size_t)req->headers->len;
    int64_t k = 0;
    size_t i = 0, line, colon, end;
    while (zap_http_next_header_line(hbuf, hlen, &i, &line, &colon, &end)) {
        if (!zap_http_is_field_line(line, colon, end)) {
            continue;
        }
        if (k == idx) {
            size_t v = colon + 1;
            while (v < end && (hbuf[v] == ' ' || hbuf[v] == '\t')) {
                v++;
            }
            return zap_str_new(hbuf + v, (int64_t)(end - v));
        }
        k++;
    }
    return zap_str_new("", 0);
}

/* ---- client response header enumeration (#989) --------------------------- *
 * The response twin of `zap_http_req_header_{count,name,val}`: enumerate the
 * response header block (`ZapHttpResp.headers`, first-line-stripped) as it
 * arrived, duplicates preserved — so multiple `Set-Cookie` lines are each
 * visible. Backs `http.headers(resp)`; the list[(str,str)] is assembled in
 * lowering (the `req_headers` pattern). */
int64_t zap_http_resp_header_count(void *resp_) {
    const ZapHttpResp *r = (const ZapHttpResp *)resp_;
    const char *hbuf = r->headers->data;
    size_t hlen = (size_t)r->headers->len;
    int64_t n = 0;
    size_t i = 0, line, colon, end;
    while (zap_http_next_header_line(hbuf, hlen, &i, &line, &colon, &end)) {
        if (zap_http_is_field_line(line, colon, end)) {
            n++;
        }
    }
    return n;
}

void *zap_http_resp_header_name(void *resp_, int64_t idx) {
    const ZapHttpResp *r = (const ZapHttpResp *)resp_;
    const char *hbuf = r->headers->data;
    size_t hlen = (size_t)r->headers->len;
    int64_t k = 0;
    size_t i = 0, line, colon, end;
    while (zap_http_next_header_line(hbuf, hlen, &i, &line, &colon, &end)) {
        if (!zap_http_is_field_line(line, colon, end)) {
            continue;
        }
        if (k == idx) {
            return zap_str_new(hbuf + line, (int64_t)(colon - line));
        }
        k++;
    }
    return zap_str_new("", 0);
}

void *zap_http_resp_header_val(void *resp_, int64_t idx) {
    const ZapHttpResp *r = (const ZapHttpResp *)resp_;
    const char *hbuf = r->headers->data;
    size_t hlen = (size_t)r->headers->len;
    int64_t k = 0;
    size_t i = 0, line, colon, end;
    while (zap_http_next_header_line(hbuf, hlen, &i, &line, &colon, &end)) {
        if (!zap_http_is_field_line(line, colon, end)) {
            continue;
        }
        if (k == idx) {
            size_t v = colon + 1;
            while (v < end && (hbuf[v] == ' ' || hbuf[v] == '\t')) {
                v++;
            }
            return zap_str_new(hbuf + v, (int64_t)(end - v));
        }
        k++;
    }
    return zap_str_new("", 0);
}

/* ---- Set-Cookie parsing (#989) ------------------------------------------- *
 * Parse ONE `Set-Cookie` header value into its components (the value as read
 * from `http.header(resp, "Set-Cookie")` or one entry of `http.headers(resp)`).
 * The first `name=value` pair is the cookie; the remaining `;`-separated
 * attributes set Domain / Path / Expires / Max-Age / SameSite (values) and
 * Secure / HttpOnly (flags). Everything indexes into the input (no allocation
 * until the per-field getters build the GC strings). Backs the prelude
 * `http.parse_set_cookie(value) -> Cookie`; lowering builds the struct with one
 * getter per field (the `url.split` / `UrlParts` pattern). */
typedef struct {
    const char *name;
    size_t name_len;
    const char *value;
    size_t value_len;
    const char *domain;
    size_t domain_len;
    const char *path;
    size_t path_len;
    const char *expires;
    size_t expires_len;
    const char *same_site;
    size_t same_site_len;
    long max_age;        /* parsed Max-Age seconds; meaningful only if present */
    int max_age_present; /* 1 = a valid Max-Age was parsed; 0 = absent OR
                          * malformed. #1524: a valid `Max-Age=-1` / `=0` is
                          * present (deletes the cookie, RFC 6265 §5.2.2),
                          * whereas an absent/garbage attribute is not — the two
                          * must be distinguishable by the caller. */
    int secure;
    int http_only;
} ZapCookieFields;

/* Trim leading/trailing spaces+tabs of [*p, *p+*n). */
static void zap_cookie_trim(const char **p, size_t *n) {
    const char *s = *p;
    size_t len = *n;
    while (len > 0 && (s[0] == ' ' || s[0] == '\t')) {
        s++;
        len--;
    }
    while (len > 0 && (s[len - 1] == ' ' || s[len - 1] == '\t')) {
        len--;
    }
    *p = s;
    *n = len;
}

/* Case-insensitive compare of [p,p+n) against a NUL-terminated ASCII literal. */
static int zap_cookie_ci_eq(const char *p, size_t n, const char *lit) {
    if (n != strlen(lit)) {
        return 0;
    }
    for (size_t k = 0; k < n; k++) {
        char a = p[k];
        char b = lit[k];
        if (a >= 'A' && a <= 'Z') {
            a = (char)(a - 'A' + 'a');
        }
        if (b >= 'A' && b <= 'Z') {
            b = (char)(b - 'A' + 'a');
        }
        if (a != b) {
            return 0;
        }
    }
    return 1;
}

static void zap_http_parse_cookie_fields(const ZapStr *s, ZapCookieFields *f) {
    memset(f, 0, sizeof *f);
    f->name = "";
    f->value = "";
    f->domain = "";
    f->path = "";
    f->expires = "";
    f->same_site = "";
    f->max_age = 0;         /* value is meaningful only when present */
    f->max_age_present = 0; /* absent until a well-formed Max-Age is seen */
    if (!s || s->len <= 0) {
        return;
    }
    const char *data = s->data;
    size_t len = (size_t)s->len;
    size_t pos = 0;
    int first = 1;
    while (pos < len) {
        size_t semi = pos;
        while (semi < len && data[semi] != ';') {
            semi++;
        }
        const char *seg = data + pos;
        size_t seglen = semi - pos;
        zap_cookie_trim(&seg, &seglen);
        /* split on the first '=' */
        size_t eq = 0;
        while (eq < seglen && seg[eq] != '=') {
            eq++;
        }
        const char *key = seg;
        size_t keylen = eq;
        const char *val = (eq < seglen) ? seg + eq + 1 : seg + seglen;
        size_t vallen = (eq < seglen) ? seglen - eq - 1 : 0;
        zap_cookie_trim(&key, &keylen);
        zap_cookie_trim(&val, &vallen);
        if (first) {
            f->name = key;
            f->name_len = keylen;
            f->value = val;
            f->value_len = vallen;
            first = 0;
        } else if (zap_cookie_ci_eq(key, keylen, "domain")) {
            f->domain = val;
            f->domain_len = vallen;
        } else if (zap_cookie_ci_eq(key, keylen, "path")) {
            f->path = val;
            f->path_len = vallen;
        } else if (zap_cookie_ci_eq(key, keylen, "expires")) {
            f->expires = val;
            f->expires_len = vallen;
        } else if (zap_cookie_ci_eq(key, keylen, "samesite")) {
            f->same_site = val;
            f->same_site_len = vallen;
        } else if (zap_cookie_ci_eq(key, keylen, "max-age")) {
            long m = 0;
            int any = 0, neg = 0;
            size_t k = 0;
            if (vallen > 0 && val[0] == '-') {
                neg = 1;
                k = 1;
            }
            for (; k < vallen; k++) {
                if (val[k] < '0' || val[k] > '9') {
                    any = 0;
                    break;
                }
                m = m * 10 + (val[k] - '0');
                any = 1;
            }
            /* A well-formed value (digits, optionally a leading '-') is present
             * regardless of sign or zero; anything else (empty, `-`, garbage)
             * leaves the field absent so the caller sees `None`, not a bogus
             * parsed value. #1524. */
            f->max_age = any ? (neg ? -m : m) : 0;
            f->max_age_present = any ? 1 : 0;
        } else if (zap_cookie_ci_eq(key, keylen, "secure")) {
            f->secure = 1;
        } else if (zap_cookie_ci_eq(key, keylen, "httponly")) {
            f->http_only = 1;
        }
        pos = (semi < len) ? semi + 1 : len;
    }
}

void *zap_http_cookie_name(void *v) {
    ZapCookieFields f;
    zap_http_parse_cookie_fields((const ZapStr *)v, &f);
    return zap_str_new(f.name, (int64_t)f.name_len);
}
void *zap_http_cookie_value(void *v) {
    ZapCookieFields f;
    zap_http_parse_cookie_fields((const ZapStr *)v, &f);
    return zap_str_new(f.value, (int64_t)f.value_len);
}
void *zap_http_cookie_domain(void *v) {
    ZapCookieFields f;
    zap_http_parse_cookie_fields((const ZapStr *)v, &f);
    return zap_str_new(f.domain, (int64_t)f.domain_len);
}
void *zap_http_cookie_path(void *v) {
    ZapCookieFields f;
    zap_http_parse_cookie_fields((const ZapStr *)v, &f);
    return zap_str_new(f.path, (int64_t)f.path_len);
}
void *zap_http_cookie_expires(void *v) {
    ZapCookieFields f;
    zap_http_parse_cookie_fields((const ZapStr *)v, &f);
    return zap_str_new(f.expires, (int64_t)f.expires_len);
}
void *zap_http_cookie_same_site(void *v) {
    ZapCookieFields f;
    zap_http_parse_cookie_fields((const ZapStr *)v, &f);
    return zap_str_new(f.same_site, (int64_t)f.same_site_len);
}
int64_t zap_http_cookie_max_age(void *v) {
    ZapCookieFields f;
    zap_http_parse_cookie_fields((const ZapStr *)v, &f);
    return (int64_t)f.max_age;
}
/* 1 if a well-formed Max-Age was parsed (any sign, including 0 and negatives),
 * 0 if the attribute was absent or malformed. Lowering uses this to build the
 * `Optional[int64] max_age` field: present -> Some(value), absent -> None
 * (#1524). */
int64_t zap_http_cookie_max_age_present(void *v) {
    ZapCookieFields f;
    zap_http_parse_cookie_fields((const ZapStr *)v, &f);
    return (int64_t)f.max_age_present;
}
int64_t zap_http_cookie_secure(void *v) {
    ZapCookieFields f;
    zap_http_parse_cookie_fields((const ZapStr *)v, &f);
    return (int64_t)f.secure;
}
int64_t zap_http_cookie_http_only(void *v) {
    ZapCookieFields f;
    zap_http_parse_cookie_fields((const ZapStr *)v, &f);
    return (int64_t)f.http_only;
}

/* ---- request Cookie-header parsing (zaplang-io/zap#1998) ------------------ *
 * A request `Cookie` header is an RFC 6265 §4.2 cookie-string: `name=value`
 * pairs separated by "; ". `http.parse_cookie(value) -> list[(str, str)]` splits
 * it into its name/value pairs, order preserved, duplicates kept (unlike a dict;
 * a site may send the same name twice). These three re-parsing accessors drive
 * the `list[(str, str)]` the lowering assembles (the `req_headers` pattern); the
 * `zap_cookie_trim` helper is shared with the Set-Cookie parser. A segment with
 * no '=' becomes a name with an empty value; empty segments are skipped. */
static int zap_http_cookie_pair_span(const ZapStr *s, int64_t idx, const char **np, size_t *nn,
                                     const char **vp, size_t *vn) {
    if (!s || s->len <= 0) {
        return 0;
    }
    const char *data = s->data;
    size_t len = (size_t)s->len;
    size_t pos = 0;
    int64_t k = 0;
    while (pos < len) {
        size_t semi = pos;
        while (semi < len && data[semi] != ';') {
            semi++;
        }
        const char *seg = data + pos;
        size_t seglen = semi - pos;
        zap_cookie_trim(&seg, &seglen);
        if (seglen > 0) {
            if (k == idx) {
                size_t eq = 0;
                while (eq < seglen && seg[eq] != '=') {
                    eq++;
                }
                const char *key = seg;
                size_t keylen = eq;
                const char *val = (eq < seglen) ? seg + eq + 1 : seg + seglen;
                size_t vallen = (eq < seglen) ? seglen - eq - 1 : 0;
                zap_cookie_trim(&key, &keylen);
                zap_cookie_trim(&val, &vallen);
                *np = key;
                *nn = keylen;
                *vp = val;
                *vn = vallen;
                return 1;
            }
            k++;
        }
        pos = (semi < len) ? semi + 1 : len;
    }
    return 0;
}

int64_t zap_http_cookie_pairs_count(void *v) {
    const ZapStr *s = (const ZapStr *)v;
    if (!s || s->len <= 0) {
        return 0;
    }
    const char *data = s->data;
    size_t len = (size_t)s->len;
    size_t pos = 0;
    int64_t n = 0;
    while (pos < len) {
        size_t semi = pos;
        while (semi < len && data[semi] != ';') {
            semi++;
        }
        const char *seg = data + pos;
        size_t seglen = semi - pos;
        zap_cookie_trim(&seg, &seglen);
        if (seglen > 0) {
            n++;
        }
        pos = (semi < len) ? semi + 1 : len;
    }
    return n;
}

void *zap_http_cookie_pairs_name(void *v, int64_t idx) {
    const char *np, *vp;
    size_t nn, vn;
    if (zap_http_cookie_pair_span((const ZapStr *)v, idx, &np, &nn, &vp, &vn)) {
        return zap_str_new(np, (int64_t)nn);
    }
    return zap_str_new("", 0);
}

void *zap_http_cookie_pairs_val(void *v, int64_t idx) {
    const char *np, *vp;
    size_t nn, vn;
    if (zap_http_cookie_pair_span((const ZapStr *)v, idx, &np, &nn, &vp, &vn)) {
        return zap_str_new(vp, (int64_t)vn);
    }
    return zap_str_new("", 0);
}

/* http.peer_address(conn) -> "<ip>:<port>" (IPv6 as "[<ip>]:<port>"), over a
 * plaintext or a TLS connection (zaplang-io/zap#2003, decisions/stdlib/
 * 2003-http-server-abstraction.md). `getpeername` on the handle's fd (dispatched
 * on the shared connection tag); raises on a socket with no connected peer. */
void *zap_http_peer_address(void *c_) {
    zap_fd_t fd;
    if (((ZapConnHdr *)c_)->kind == ZAP_CONN_TLS) {
        fd = ((ZapTls *)c_)->fd;
    } else {
        fd = ((ZapSock *)c_)->fd;
    }
    struct sockaddr_storage ss;
    socklen_t sl = (socklen_t)sizeof ss;
    if (getpeername(fd, (struct sockaddr *)&ss, &sl) != 0) {
        zap_net_panic("http: peer address unavailable");
        return NULL;
    }
    char ip[INET6_ADDRSTRLEN];
    ip[0] = '\0';
    char out[INET6_ADDRSTRLEN + 16];
    int n = 0;
    if (ss.ss_family == AF_INET6) {
        struct sockaddr_in6 *a6 = (struct sockaddr_in6 *)&ss;
        inet_ntop(AF_INET6, &a6->sin6_addr, ip, sizeof ip);
        n = snprintf(out, sizeof out, "[%s]:%d", ip, (int)ntohs(a6->sin6_port));
    } else if (ss.ss_family == AF_INET) {
        struct sockaddr_in *a4 = (struct sockaddr_in *)&ss;
        inet_ntop(AF_INET, &a4->sin_addr, ip, sizeof ip);
        n = snprintf(out, sizeof out, "%s:%d", ip, (int)ntohs(a4->sin_port));
    } else {
        zap_net_panic("http: unsupported peer address family");
        return NULL;
    }
    return zap_str_new(out, (int64_t)n);
}

/* Reason phrase for a status code (a small common set; "OK" otherwise). */
/* IANA HTTP status reason phrases (RFC 9110 + the IANA registry), matching
 * CPython 3.13's `http.HTTPStatus` phrases. An unregistered code returns "" —
 * never the old bogus "OK" for everything (zaplang-io/zap#1997). This is the one
 * phrase source shared by `respond` and (future) the received-reason lookup. */
static const char *zap_http_reason(int64_t status) {
    switch (status) {
    /* 1xx informational */
    case 100: return "Continue";
    case 101: return "Switching Protocols";
    case 102: return "Processing";
    case 103: return "Early Hints";
    /* 2xx success */
    case 200: return "OK";
    case 201: return "Created";
    case 202: return "Accepted";
    case 203: return "Non-Authoritative Information";
    case 204: return "No Content";
    case 205: return "Reset Content";
    case 206: return "Partial Content";
    case 207: return "Multi-Status";
    case 208: return "Already Reported";
    case 226: return "IM Used";
    /* 3xx redirection */
    case 300: return "Multiple Choices";
    case 301: return "Moved Permanently";
    case 302: return "Found";
    case 303: return "See Other";
    case 304: return "Not Modified";
    case 305: return "Use Proxy";
    case 307: return "Temporary Redirect";
    case 308: return "Permanent Redirect";
    /* 4xx client error */
    case 400: return "Bad Request";
    case 401: return "Unauthorized";
    case 402: return "Payment Required";
    case 403: return "Forbidden";
    case 404: return "Not Found";
    case 405: return "Method Not Allowed";
    case 406: return "Not Acceptable";
    case 407: return "Proxy Authentication Required";
    case 408: return "Request Timeout";
    case 409: return "Conflict";
    case 410: return "Gone";
    case 411: return "Length Required";
    case 412: return "Precondition Failed";
    case 413: return "Content Too Large";
    case 414: return "URI Too Long";
    case 415: return "Unsupported Media Type";
    case 416: return "Range Not Satisfiable";
    case 417: return "Expectation Failed";
    case 418: return "I'm a Teapot";
    case 421: return "Misdirected Request";
    case 422: return "Unprocessable Content";
    case 423: return "Locked";
    case 424: return "Failed Dependency";
    case 425: return "Too Early";
    case 426: return "Upgrade Required";
    case 428: return "Precondition Required";
    case 429: return "Too Many Requests";
    case 431: return "Request Header Fields Too Large";
    case 451: return "Unavailable For Legal Reasons";
    /* 5xx server error */
    case 500: return "Internal Server Error";
    case 501: return "Not Implemented";
    case 502: return "Bad Gateway";
    case 503: return "Service Unavailable";
    case 504: return "Gateway Timeout";
    case 505: return "HTTP Version Not Supported";
    case 506: return "Variant Also Negotiates";
    case 507: return "Insufficient Storage";
    case 508: return "Loop Detected";
    case 510: return "Not Extended";
    case 511: return "Network Authentication Required";
    default: return ""; /* unregistered code: empty phrase, never a bogus "OK" */
    }
}

/* ---- http.respond (zaplang-io/zap#1998) uses the flat (name, value) pair array
 * `ZapHdrKV` + `zap_http_bad_kv` defined earlier (ahead of the client request
 * builder, which shares them for repeatable request headers, #2375). */

/* RFC 7231 §7.1.1.1 IMF-fixdate for a given `t` (always GMT), e.g.
 * "Sun, 06 Nov 1994 08:49:37 GMT". Split from `zap_http_imfdate` so the
 * formatting is unit-testable at a fixed instant. */
static void zap_http_imfdate_at(char *buf, size_t cap, time_t t) {
    static const char *const days[] = {"Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"};
    static const char *const mons[] = {"Jan", "Feb", "Mar", "Apr", "May", "Jun",
                                       "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"};
    struct tm tmv;
#if defined(_WIN32)
    gmtime_s(&tmv, &t);
#else
    gmtime_r(&t, &tmv);
#endif
    int wday = (tmv.tm_wday >= 0 && tmv.tm_wday <= 6) ? tmv.tm_wday : 0;
    int mon = (tmv.tm_mon >= 0 && tmv.tm_mon <= 11) ? tmv.tm_mon : 0;
    snprintf(buf, cap, "%s, %02d %s %04d %02d:%02d:%02d GMT", days[wday], tmv.tm_mday, mons[mon],
             tmv.tm_year + 1900, tmv.tm_hour, tmv.tm_min, tmv.tm_sec);
}

/* The `Date` the server stamps on a response (RFC 7231): the current time. */
static void zap_http_imfdate(char *buf, size_t cap) { zap_http_imfdate_at(buf, cap, time(NULL)); }

/* Core of http.respond (#1998). Writes an HTTP/1.1 response from a flat header
 * array:
 *   - status line with the IANA reason phrase (#1997);
 *   - an automatic `Date` (#1998.6) unless the caller supplied one;
 *   - `Content-Length` computed from the body, UNLESS the status is bodiless
 *     (1xx/204/304 — no body, no length, #1998.2), the caller framed the body
 *     with `Transfer-Encoding` (#1998.5), or the body is empty and the caller
 *     set its own `Content-Length` (answering HEAD with the resource length,
 *     #1998.3). A caller `Content-Length` on a NON-empty body is dropped and the
 *     real length recomputed;
 *   - a default `Content-Type: text/plain` for a non-bodiless response unless
 *     overridden;
 *   - `Connection: close` unless the caller set `Connection` (keep-alive is
 *     opt-in, #1998.4);
 *   - then every caller header verbatim, order + duplicates preserved.
 * Setting BOTH `Transfer-Encoding` and `Content-Length` is a framing error
 * (#1998.5). Names/values are copied into the malloc buffer before any send, so
 * the GC strings are only touched while still rooted by the caller's frame. */
static void zap_http_respond_core(void *c_, int64_t status, const ZapStr *body, const ZapHdrKV *kv,
                                  size_t nkv) {
    size_t blen = (size_t)(body && body->len > 0 ? body->len : 0);

    if (status < 100 || status > 999) {
        zap_http_value_error("http: response status code must be in 100..999");
        return;
    }
    {
        const char *err = zap_http_bad_kv(kv, nkv);
        if (err) {
            zap_http_value_error(err);
            return;
        }
    }

    /* Scan the caller headers once for the framing-managed names. */
    int has_cl = 0, has_conn = 0, has_te = 0, has_date = 0, has_ct = 0;
    size_t hdrbytes = 0;
    for (size_t i = 0; i < nkv; i++) {
        const ZapStr *name = kv[i].name;
        if (zap_http_name_eq(name, "Content-Length")) {
            has_cl = 1;
        } else if (zap_http_name_eq(name, "Connection")) {
            has_conn = 1;
        } else if (zap_http_name_eq(name, "Transfer-Encoding")) {
            has_te = 1;
        } else if (zap_http_name_eq(name, "Date")) {
            has_date = 1;
        } else if (zap_http_name_eq(name, "Content-Type")) {
            has_ct = 1;
        }
        size_t nl = (size_t)(name->len < 0 ? 0 : name->len);
        size_t vl = (size_t)(kv[i].val->len < 0 ? 0 : kv[i].val->len);
        hdrbytes += nl + vl + 4; /* ": " + "\r\n" */
    }

    int bodiless = (status / 100 == 1) || status == 204 || status == 304;

    if (has_te && has_cl) {
        zap_http_value_error(
            "http: response must not set both Transfer-Encoding and Content-Length");
        return;
    }

    /* Auto Content-Length when the server owns framing: not bodiless, no caller
     * Transfer-Encoding, and either a real body (recompute, dropping any caller
     * CL) or an empty body with no caller CL (emit "0"). A caller CL on an empty
     * body is left to pass through verbatim (the HEAD case). */
    int emit_auto_cl = !bodiless && !has_te && (blen > 0 || !has_cl);
    /* A caller Content-Length is dropped only when we recompute it from a real
     * body; otherwise it is emitted verbatim (HEAD / 304). */
    int drop_caller_cl = !bodiless && blen > 0;

    size_t cap = (bodiless ? 0 : blen) + hdrbytes + 256;
    char *out = (char *)malloc(cap);
    if (!out) {
        zap_net_panic("http: out of memory");
        return;
    }
    int hdr = snprintf(out, cap, "HTTP/1.1 %ld %s\r\n", (long)status, zap_http_reason(status));
    if (!has_date) {
        char datebuf[48];
        zap_http_imfdate(datebuf, sizeof datebuf);
        hdr += snprintf(out + hdr, cap - (size_t)hdr, "Date: %s\r\n", datebuf);
    }
    if (emit_auto_cl) {
        hdr += snprintf(out + hdr, cap - (size_t)hdr, "Content-Length: %zu\r\n", blen);
    }
    if (!bodiless && !has_ct) {
        hdr += snprintf(out + hdr, cap - (size_t)hdr,
                        "Content-Type: text/plain; charset=utf-8\r\n");
    }
    if (!has_conn) {
        hdr += snprintf(out + hdr, cap - (size_t)hdr, "Connection: close\r\n");
    }
    /* Caller headers verbatim (order + duplicates preserved), minus a caller
     * Content-Length we have recomputed. */
    for (size_t i = 0; i < nkv; i++) {
        if (drop_caller_cl && zap_http_name_eq(kv[i].name, "Content-Length")) {
            continue;
        }
        const ZapStr *name = kv[i].name;
        const ZapStr *val = kv[i].val;
        size_t nl = (size_t)(name->len < 0 ? 0 : name->len);
        size_t vl = (size_t)(val->len < 0 ? 0 : val->len);
        hdr += snprintf(out + hdr, cap - (size_t)hdr, "%.*s: %.*s\r\n", (int)nl, name->data,
                        (int)vl, val->data);
    }
    hdr += snprintf(out + hdr, cap - (size_t)hdr, "\r\n");
    size_t sendlen = (size_t)hdr;
    if (!bodiless && blen > 0) {
        memcpy(out + hdr, body->data, blen);
        sendlen += blen;
    }
    /* I#556: dispatch the write over the transport seam so a response is emitted
     * over a TLS conn (SSL_write) just as over a plaintext one (send). */
    int w = zap_http_srv_send_all(c_, out, sendlen);
    free(out);
    if (w < 0) {
        zap_io_panic(w, "http: respond failed");
    }
}

/* http.respond(conn, status, body). A minimal HTTP/1.1 response: Date, a
 * computed Content-Length (bodiless statuses excepted), a text/plain
 * Content-Type and Connection: close. */
void zap_http_respond(void *c_, int64_t status, void *body_) {
    zap_http_respond_core(c_, status, (const ZapStr *)body_, NULL, 0);
}

/* http.respond(conn, status, body, headers) — the dict form (#279). Builds the
 * flat pair array from the live dict slots (order unspecified, but response
 * headers are read back by name), then delegates to the core. */
void zap_http_respond_h(void *c_, int64_t status, void *body_, void *headers_) {
    const ZapDict *hdrs = (const ZapDict *)headers_;
    size_t nkv = 0;
    if (hdrs) {
        for (int64_t e = 0; e < hdrs->cap; e++) {
            if (zap_d_tags(hdrs)[e] >= 2) {
                nkv++;
            }
        }
    }
    ZapHdrKV *kv = nkv ? (ZapHdrKV *)malloc(nkv * sizeof *kv) : NULL;
    if (nkv && !kv) {
        zap_net_panic("http: out of memory");
        return;
    }
    size_t k = 0;
    if (hdrs) {
        for (int64_t e = 0; e < hdrs->cap && k < nkv; e++) {
            if (zap_d_tags(hdrs)[e] < 2) {
                continue;
            }
            kv[k].name = (const ZapStr *)(intptr_t)zap_d_keys(hdrs)[e];
            kv[k].val = (const ZapStr *)(intptr_t)zap_d_vals(hdrs)[e];
            k++;
        }
    }
    zap_http_respond_core(c_, status, (const ZapStr *)body_, kv, nkv);
    free(kv);
}

/* http.respond(conn, status, body, headers) — the list-of-pairs form (#1998):
 * `headers` is a `list[(str, str)]`, so a response can repeat a header (e.g. two
 * `Set-Cookie` lines) in a defined order. Each element is a 2-field tuple whose
 * first/second fields are the name/value `str` pointers (the compiler's
 * `(str, str)` tuple = two contiguous pointer slots). */
void zap_http_respond_hl(void *c_, int64_t status, void *body_, void *pairs_) {
    size_t nkv = pairs_ ? (size_t)zap_list_len(pairs_) : 0;
    ZapHdrKV *kv = nkv ? (ZapHdrKV *)malloc(nkv * sizeof *kv) : NULL;
    if (nkv && !kv) {
        zap_net_panic("http: out of memory");
        return;
    }
    for (size_t i = 0; i < nkv; i++) {
        void *tup = zap_list_get_ptr(pairs_, (int64_t)i);
        const ZapStr *const *fields = (const ZapStr *const *)tup;
        kv[i].name = fields[0];
        kv[i].val = fields[1];
    }
    zap_http_respond_core(c_, status, (const ZapStr *)body_, kv, nkv);
    free(kv);
}

/* ---- http.set_cookie builder (zaplang-io/zap#2376) ----------------------- *
 * Format a single `Set-Cookie` value from a name/value pair and the optional
 * attributes, e.g.
 *   http.set_cookie("sid", "abc", path="/", http_only=True, secure=True,
 *                   max_age=3600, same_site="Lax")
 *     -> "sid=abc; Path=/; Max-Age=3600; Secure; HttpOnly; SameSite=Lax"
 * The result drops straight into a Set-Cookie header pair for the list form of
 * `http.respond` (so multiple cookies are several pairs). A pure formatter: it
 * does no I/O. The emitted attributes round-trip through `http.parse_set_cookie`
 * (#1524) — the canonical casing (`Path`, `Max-Age`, `Secure`, `HttpOnly`,
 * `SameSite`) matches the parser's case-insensitive keys. CR/LF/NUL/';' in the
 * name or any value is rejected (a catchable ValueError) before a byte is built,
 * so a cookie cannot inject a second header or split the Set-Cookie line (#1973
 * discipline). `max_age` carries the absent sentinel ZAP_HTTP_COOKIE_NO_MAXAGE
 * when the caller omitted it (so a real `Max-Age=0` / negative — delete now, RFC
 * 6265 §5.2.2, #1524 — is still expressible and distinct from "no Max-Age"). See
 * decisions/stdlib/2376-http-set-cookie-builder.md. */

/* The `max_age` value that means "no Max-Age attribute" (i64 min + 1; a caller
 * would never set a cookie's Max-Age to this). The seam default is this exact
 * lexeme, so an omitted `max_age` arrives here as the sentinel. */
#define ZAP_HTTP_COOKIE_NO_MAXAGE (-9223372036854775807LL)

/* Reject CR / LF / NUL / ';' anywhere in [d, d+n): any of them would let a
 * cookie attribute terminate the line or inject a second header. Returns NULL
 * when clean, else a static message naming `what`. */
static const char *zap_http_bad_cookie_octet(const char *d, int64_t n, const char *what) {
    for (int64_t i = 0; i < n; i++) {
        unsigned char c = (unsigned char)d[i];
        if (c == '\r' || c == '\n' || c == '\0' || c == ';') {
            (void)what;
            return "http: cookie name/value must not contain CR, LF, NUL or ';'";
        }
    }
    return NULL;
}

/* http.set_cookie(name, value, domain, path, expires, max_age, secure,
 * http_only, same_site) -> str. Argument order mirrors the seam signature; the
 * string attributes are empty ("") when omitted and are skipped, `max_age`
 * carries the absent sentinel when omitted, and `secure`/`http_only` are 0/1. */
void *zap_http_set_cookie(void *name_, void *value_, void *domain_, void *path_, void *expires_,
                          int64_t max_age, int64_t secure, int64_t http_only, void *same_site_) {
    const ZapStr *name = (const ZapStr *)name_;
    const ZapStr *value = (const ZapStr *)value_;
    const ZapStr *domain = (const ZapStr *)domain_;
    const ZapStr *path = (const ZapStr *)path_;
    const ZapStr *expires = (const ZapStr *)expires_;
    const ZapStr *same_site = (const ZapStr *)same_site_;

    /* Validate the name and every value-bearing attribute before building. The
     * name additionally must be non-empty and carry no '=' or whitespace (a
     * cookie-name is a token; a space or '=' there would misframe name=value). */
    if (!name || name->len <= 0) {
        zap_http_value_error("http: cookie name must not be empty");
        return NULL;
    }
    for (int64_t i = 0; i < name->len; i++) {
        unsigned char c = (unsigned char)name->data[i];
        if (c == '\r' || c == '\n' || c == '\0' || c == ';' || c == '=' || c == ' ' || c == '\t') {
            zap_http_value_error(
                "http: cookie name must not contain CR, LF, NUL, ';', '=' or whitespace");
            return NULL;
        }
    }
    {
        const char *err = zap_http_bad_cookie_octet(value->data, value->len, "value");
        if (!err && domain->len > 0) {
            err = zap_http_bad_cookie_octet(domain->data, domain->len, "Domain");
        }
        if (!err && path->len > 0) {
            err = zap_http_bad_cookie_octet(path->data, path->len, "Path");
        }
        if (!err && expires->len > 0) {
            err = zap_http_bad_cookie_octet(expires->data, expires->len, "Expires");
        }
        if (!err && same_site->len > 0) {
            err = zap_http_bad_cookie_octet(same_site->data, same_site->len, "SameSite");
        }
        if (err) {
            zap_http_value_error(err);
            return NULL;
        }
    }

    size_t nl = (size_t)name->len;
    size_t vl = (size_t)(value->len < 0 ? 0 : value->len);
    size_t dl = (size_t)(domain->len < 0 ? 0 : domain->len);
    size_t pl = (size_t)(path->len < 0 ? 0 : path->len);
    size_t el = (size_t)(expires->len < 0 ? 0 : expires->len);
    size_t sl = (size_t)(same_site->len < 0 ? 0 : same_site->len);
    /* name '=' value + each attribute ("; Name=" <= 16 + its value) + Max-Age
     * digits + the two flags + a NUL. 64 bytes of slack covers the fixed labels. */
    size_t cap = nl + vl + dl + pl + el + sl + 32 /*Max-Age digits*/ + 128;
    char *out = (char *)malloc(cap);
    if (!out) {
        zap_net_panic("http: out of memory");
        return NULL;
    }
    size_t k = 0;
    memcpy(out + k, name->data, nl);
    k += nl;
    out[k++] = '=';
    if (vl > 0) {
        memcpy(out + k, value->data, vl);
        k += vl;
    }
    if (dl > 0) {
        k += (size_t)snprintf(out + k, cap - k, "; Domain=%.*s", (int)dl, domain->data);
    }
    if (pl > 0) {
        k += (size_t)snprintf(out + k, cap - k, "; Path=%.*s", (int)pl, path->data);
    }
    if (el > 0) {
        k += (size_t)snprintf(out + k, cap - k, "; Expires=%.*s", (int)el, expires->data);
    }
    if (max_age != ZAP_HTTP_COOKIE_NO_MAXAGE) {
        k += (size_t)snprintf(out + k, cap - k, "; Max-Age=%lld", (long long)max_age);
    }
    if (secure) {
        k += (size_t)snprintf(out + k, cap - k, "; Secure");
    }
    if (http_only) {
        k += (size_t)snprintf(out + k, cap - k, "; HttpOnly");
    }
    if (sl > 0) {
        k += (size_t)snprintf(out + k, cap - k, "; SameSite=%.*s", (int)sl, same_site->data);
    }
    void *s = zap_str_new(out, (int64_t)k);
    free(out);
    return s;
}

/* http.send_error(conn, status[, message]) (zaplang-io/zap#2373): write a
 * correctly framed error reply over `conn` (plaintext or TLS) so a bare `net`
 * accept loop can answer an error without a web framework (CPython
 * BaseHTTPRequestHandler.send_error, minus the handler/logging coupling).
 *
 * The body is PLAIN TEXT, not HTML: lighter, and it has no markup-injection
 * surface (decisions/stdlib/2373-http-send-error.md records the choice). Its
 * shape is the status and IANA reason phrase, with the caller message appended
 * when supplied:
 *     send_error(c, 404)               -> body "404 Not Found\n"
 *     send_error(c, 404, "no such id") -> body "404 Not Found: no such id\n"
 * The message is length-framed in the body, so CR/LF in it cannot inject a
 * header (unlike a header value), and it is passed through verbatim.
 *
 * It composes over `zap_http_respond_core`, so it inherits that path's
 * invariants: the auto `Date`, the computed `Content-Length`, the default
 * `Content-Type: text/plain; charset=utf-8`, and `Connection: close` (an error
 * reply always closes — no caller Connection header is passed). A bodiless
 * status (1xx/204/304) carries no body or length there, so `send_error` with
 * such a status sends a bodiless reply (the reason-only framing still applies). */
void zap_http_send_error(void *c_, int64_t status, void *message_) {
    const ZapStr *msg = (const ZapStr *)message_;
    const char *reason = zap_http_reason(status);
    size_t mlen = (size_t)(msg && msg->len > 0 ? msg->len : 0);
    /* "<status> <reason>" + optional ": <message>" + "\n". status is 3 digits
     * for every real code; 32 bytes covers the number, spaces and separators. */
    size_t cap = strlen(reason) + mlen + 32;
    char *body = (char *)malloc(cap);
    if (!body) {
        zap_net_panic("http: out of memory");
        return;
    }
    int n;
    if (reason[0] != '\0') {
        n = snprintf(body, cap, "%ld %s", (long)status, reason);
    } else {
        n = snprintf(body, cap, "%ld", (long)status);
    }
    if (mlen > 0) {
        n += snprintf(body + n, cap - (size_t)n, ": %.*s", (int)mlen, msg->data);
    }
    n += snprintf(body + n, cap - (size_t)n, "\n");
    ZapStr *b = (ZapStr *)zap_str_new(body, (int64_t)n);
    free(body);
    zap_http_respond_core(c_, status, b, NULL, 0);
}

/* ===== incremental / streaming server responses + keep-alive (zaplang-io/zap#2374)
 *
 * `http.begin_response(conn, status[, headers])` writes the status line + headers
 * once and returns a writer handle; `http.write_chunk(w, piece)` streams body
 * pieces (repeatable); `http.end_response(w)` finishes the body. The body is
 * never buffered whole — the point of streaming (SSE, large files) — composing
 * with the server transport seam (`zap_http_srv_send_all`) so it works over both
 * plaintext and TLS. Framing is decided from the headers at `begin_response`:
 *   - a caller `Transfer-Encoding: chunked`   -> chunked framing;
 *   - a caller `Content-Length`               -> identity (the caller frames the
 *                                                length; pieces pass through);
 *   - neither                                 -> `Transfer-Encoding: chunked` is
 *                                                added and chunked framing used.
 * A caller `Connection` is honoured (default `close`), so a keep-alive accept
 * loop opts in with `Connection: keep-alive` and reuses the connection across
 * `http.read_request` calls, breaking when `http.keep_alive(req)` is false. The
 * larger lifecycle (serve_forever / dispatch / shutdown / logging) stays in
 * fastzap (D-0061). See decisions/stdlib/2374-http-streaming-server.md.
 *
 * GC discipline (the io-cbreader pattern, #2366): the writer's transport
 * (fd/pd/ssl) lives in a malloc'd `ZapHttpRespWriter`; the GC handle's atomic
 * data holds only a raw (non-GC) pointer to it, read once per call before any
 * send park, so a WANT_WRITE park never leaves a stale GC-interior pointer. */
typedef struct {
    int tls;
    int fd;
    void *pd;    /* non-GC netpoller descriptor */
    SSL *ssl;    /* non-GC OpenSSL session (TLS only; NULL for plaintext) */
    int chunked; /* 1 = chunked framing; 0 = identity (caller frames via CL) */
    int ended;   /* 1 once end_response has run (idempotent) */
} ZapHttpRespWriter;

/* Wrap a malloc'd writer backend in a GC handle (the io-cbreader discipline). */
static void *zap_http_writer_wrap(ZapHttpRespWriter *w) {
    ZapStr *h = zap_str_alloc((int64_t)sizeof(void *));
    *(ZapHttpRespWriter **)(void *)h->data = w;
    return h;
}
static ZapHttpRespWriter *zap_http_writer_backend(void *h_) {
    return *(ZapHttpRespWriter **)(void *)((ZapStr *)h_)->data;
}

/* Send all `len` bytes over the writer's transport. Raises on a transport fault
 * (marking the writer ended so a later write/end is a clean closed-check). */
static void zap_http_writer_send(ZapHttpRespWriter *w, const char *data, size_t len) {
    int rc;
    if (w->tls) {
        int st = zap_tls_write_all(w->ssl, w->fd, w->pd, data, len);
        rc = st == -4 ? -3 : st == -5 ? -2 : st < 0 ? -1 : 0;
    } else {
        ssize_t st = zap_sock_send_all(w->fd, w->pd, data, len);
        rc = st < 0 ? (int)st : 0;
    }
    if (rc < 0) {
        w->ended = 1;
        zap_io_panic(rc, "http: response write failed");
    }
}

/* Core of begin_response: emit the head from a flat header array and return the
 * writer handle. Decides the framing (see the section comment) and, when
 * defaulting, adds `Transfer-Encoding: chunked`. Shares respond's header
 * validation + the auto Date / default Content-Type / default Connection: close
 * rules, but writes NO body and NO auto Content-Length. */
static void *zap_http_begin_response_core(void *c_, int64_t status, const ZapHdrKV *kv,
                                          size_t nkv) {
    if (status < 100 || status > 999) {
        zap_http_value_error("http: response status code must be in 100..999");
        return NULL;
    }
    {
        const char *err = zap_http_bad_kv(kv, nkv);
        if (err) {
            zap_http_value_error(err);
            return NULL;
        }
    }
    int has_cl = 0, has_conn = 0, has_te = 0, has_date = 0, has_ct = 0;
    size_t hdrbytes = 0;
    for (size_t i = 0; i < nkv; i++) {
        const ZapStr *name = kv[i].name;
        if (zap_http_name_eq(name, "Content-Length")) {
            has_cl = 1;
        } else if (zap_http_name_eq(name, "Connection")) {
            has_conn = 1;
        } else if (zap_http_name_eq(name, "Transfer-Encoding")) {
            has_te = 1;
        } else if (zap_http_name_eq(name, "Date")) {
            has_date = 1;
        } else if (zap_http_name_eq(name, "Content-Type")) {
            has_ct = 1;
        }
        size_t nl = (size_t)(name->len < 0 ? 0 : name->len);
        size_t vl = (size_t)(kv[i].val->len < 0 ? 0 : kv[i].val->len);
        hdrbytes += nl + vl + 4;
    }
    int bodiless = (status / 100 == 1) || status == 204 || status == 304;
    if (has_te && has_cl) {
        zap_http_value_error(
            "http: response must not set both Transfer-Encoding and Content-Length");
        return NULL;
    }
    /* chunked unless the status is bodiless, the caller framed with an explicit
     * Content-Length (identity), or (no framing header at all) we add chunked. */
    int add_te = !bodiless && !has_te && !has_cl;
    int chunked = !bodiless && !has_cl; /* has_te or defaulted-to-chunked */

    size_t cap = hdrbytes + 256;
    char *out = (char *)malloc(cap);
    if (!out) {
        zap_net_panic("http: out of memory");
        return NULL;
    }
    int hdr = snprintf(out, cap, "HTTP/1.1 %ld %s\r\n", (long)status, zap_http_reason(status));
    if (!has_date) {
        char datebuf[48];
        zap_http_imfdate(datebuf, sizeof datebuf);
        hdr += snprintf(out + hdr, cap - (size_t)hdr, "Date: %s\r\n", datebuf);
    }
    if (!bodiless && !has_ct) {
        hdr += snprintf(out + hdr, cap - (size_t)hdr, "Content-Type: text/plain; charset=utf-8\r\n");
    }
    if (!has_conn) {
        hdr += snprintf(out + hdr, cap - (size_t)hdr, "Connection: close\r\n");
    }
    if (add_te) {
        hdr += snprintf(out + hdr, cap - (size_t)hdr, "Transfer-Encoding: chunked\r\n");
    }
    for (size_t i = 0; i < nkv; i++) {
        const ZapStr *name = kv[i].name;
        const ZapStr *val = kv[i].val;
        size_t nl = (size_t)(name->len < 0 ? 0 : name->len);
        size_t vl = (size_t)(val->len < 0 ? 0 : val->len);
        hdr += snprintf(out + hdr, cap - (size_t)hdr, "%.*s: %.*s\r\n", (int)nl, name->data,
                        (int)vl, val->data);
    }
    hdr += snprintf(out + hdr, cap - (size_t)hdr, "\r\n");

    ZapHttpRespWriter *w = (ZapHttpRespWriter *)malloc(sizeof *w);
    if (!w) {
        free(out);
        zap_net_panic("http: out of memory");
        return NULL;
    }
    if (((ZapConnHdr *)c_)->kind == ZAP_CONN_TLS) {
        ZapTls *t = (ZapTls *)c_;
        w->tls = 1;
        w->fd = t->fd;
        w->pd = t->pd;
        w->ssl = t->ssl;
    } else {
        ZapSock *s = (ZapSock *)c_;
        w->tls = 0;
        w->fd = s->fd;
        w->pd = s->pd;
        w->ssl = NULL;
    }
    w->chunked = chunked;
    w->ended = 0;
    /* Send the head. On a transport fault this raises and the writer backend is
     * leaked (one small per-failed-response leak), never used again. */
    zap_http_writer_send(w, out, (size_t)hdr);
    free(out);
    return zap_http_writer_wrap(w);
}

/* http.begin_response(conn, status) -> writer: no caller headers (chunked). */
void *zap_http_begin_response(void *c_, int64_t status) {
    return zap_http_begin_response_core(c_, status, NULL, 0);
}

/* http.begin_response(conn, status, headers) — dict form. */
void *zap_http_begin_response_h(void *c_, int64_t status, void *headers_) {
    const ZapDict *hdrs = (const ZapDict *)headers_;
    size_t nkv = 0;
    if (hdrs) {
        for (int64_t e = 0; e < hdrs->cap; e++) {
            if (zap_d_tags(hdrs)[e] >= 2) {
                nkv++;
            }
        }
    }
    ZapHdrKV *kv = nkv ? (ZapHdrKV *)malloc(nkv * sizeof *kv) : NULL;
    if (nkv && !kv) {
        zap_net_panic("http: out of memory");
        return NULL;
    }
    size_t k = 0;
    if (hdrs) {
        for (int64_t e = 0; e < hdrs->cap && k < nkv; e++) {
            if (zap_d_tags(hdrs)[e] < 2) {
                continue;
            }
            kv[k].name = (const ZapStr *)(intptr_t)zap_d_keys(hdrs)[e];
            kv[k].val = (const ZapStr *)(intptr_t)zap_d_vals(hdrs)[e];
            k++;
        }
    }
    void *w = zap_http_begin_response_core(c_, status, kv, nkv);
    free(kv);
    return w;
}

/* http.begin_response(conn, status, headers) — list-of-pairs form (repeatable
 * headers; the respond_hl twin). */
void *zap_http_begin_response_hl(void *c_, int64_t status, void *pairs_) {
    size_t nkv = pairs_ ? (size_t)zap_list_len(pairs_) : 0;
    ZapHdrKV *kv = nkv ? (ZapHdrKV *)malloc(nkv * sizeof *kv) : NULL;
    if (nkv && !kv) {
        zap_net_panic("http: out of memory");
        return NULL;
    }
    for (size_t i = 0; i < nkv; i++) {
        void *tup = zap_list_get_ptr(pairs_, (int64_t)i);
        const ZapStr *const *fields = (const ZapStr *const *)tup;
        kv[i].name = fields[0];
        kv[i].val = fields[1];
    }
    void *w = zap_http_begin_response_core(c_, status, kv, nkv);
    free(kv);
    return w;
}

/* http.write_chunk(writer, piece): stream one body piece. In chunked mode an
 * empty piece is a no-op (an empty chunk would be the terminator); otherwise the
 * piece is framed "<hex len>\r\n<bytes>\r\n". In identity mode the bytes pass
 * through verbatim (the caller is responsible for not exceeding its declared
 * Content-Length). Raises if the response has already ended. */
void zap_http_write_chunk(void *w_, void *piece_) {
    ZapHttpRespWriter *w = zap_http_writer_backend(w_);
    if (w->ended) {
        zap_http_value_error("http: write after end_response");
        return;
    }
    const ZapStr *piece = (const ZapStr *)piece_;
    size_t len = (size_t)(piece && piece->len > 0 ? piece->len : 0);
    if (len == 0) {
        return;
    }
    if (w->chunked) {
        char hdr[32];
        int hn = snprintf(hdr, sizeof hdr, "%zx\r\n", len);
        zap_http_writer_send(w, hdr, (size_t)hn);
        zap_http_writer_send(w, piece->data, len);
        zap_http_writer_send(w, "\r\n", 2);
    } else {
        zap_http_writer_send(w, piece->data, len);
    }
}

/* http.end_response(writer): finish the body. In chunked mode writes the
 * terminating "0\r\n\r\n"; in identity mode nothing (sends are unbuffered).
 * Idempotent. The writer backend is intentionally NOT freed (a tiny
 * per-response leak, like the pool struct) so a double end is a clean no-op
 * rather than a use-after-free. */
void zap_http_end_response(void *w_) {
    ZapHttpRespWriter *w = zap_http_writer_backend(w_);
    if (w->ended) {
        return;
    }
    w->ended = 1;
    if (w->chunked) {
        zap_http_writer_send(w, "0\r\n\r\n", 5);
    }
}

/* http.keep_alive(req) -> bool: should this connection be kept alive after the
 * request? HTTP/1.1 keeps alive by default unless `Connection: close`; HTTP/1.0
 * only when `Connection: keep-alive` is present. Drives a keep-alive accept loop
 * (read_request / respond / `if not keep_alive(req): break`). Returns 0/1. */
int64_t zap_http_keep_alive(void *req_) {
    const ZapHttpReq *req = (const ZapHttpReq *)req_;
    const ZapStr *ver = req->version;
    const ZapStr *hdrs = req->headers;
    const char *hbuf = hdrs ? hdrs->data : "";
    size_t hlen = (size_t)(hdrs && hdrs->len > 0 ? hdrs->len : 0);
    int http11 = (ver && ver->len == 8 && memcmp(ver->data, "HTTP/1.1", 8) == 0);
    if (http11) {
        return zap_http_hdr_has_token(hbuf, hlen, "Connection", "close") ? 0 : 1;
    }
    return zap_http_hdr_has_token(hbuf, hlen, "Connection", "keep-alive") ? 1 : 0;
}

/* ===== pull-based streaming body reader / writer (zaplang-io/zap#2366) =======
 *
 * A `ZapHttpStream` is the non-GC backend behind an io CB-reader (os_fs.inc.c
 * `zap_io_reader_new_cb`): it holds the transport (a `ZapHttpConn` copied by
 * value, never a GC handle held across a park), a malloc'd `raw` window of
 * transport bytes not yet de-framed, and an incremental Content-Length / chunked
 * / read-to-EOF decoder. The io fill callback decodes the next body bytes on
 * demand, so a large download is never held whole in memory — the whole point of
 * #2366. The stream carries no GC pointer, matching the one-shot client's
 * discipline, so parks inside the fill are safe. See
 * decisions/stdlib/2366-http-streaming.md and
 * decisions/runtime/2366-io-callback-reader.md. The `ZapHttpStream` struct itself
 * is defined earlier (just after `ZapHttpConn`) so the server streaming request
 * reader can build one. */

/* Close the stream's transport exactly once (client-owned conns only). */
static void zap_hstream_shutdown(ZapHttpStream *s) {
    if (s->owns_conn && !s->closed && s->hc.fd >= 0) {
        zap_httpconn_close(&s->hc);
    }
    s->closed = 1;
}

/* fin_cb: run once at EOF or explicit close. Frees the backend; closes the
 * connection when the stream owns it. A borrowed server/in-memory conn is left
 * open (the server still writes its response on it). */
static void zap_hstream_fin(void *ctx_) {
    ZapHttpStream *s = (ZapHttpStream *)ctx_;
    zap_hstream_shutdown(s);
    zap_dyn_free(&s->raw);
    free(s);
}

/* Compact the consumed prefix and read one more block of raw transport bytes.
 * Returns bytes read (0 = EOF), -1 error, -2/-3 a read-deadline timeout. */
static ssize_t zap_hstream_raw_more(ZapHttpStream *s) {
    if (s->raw_pos > 0) {
        size_t rem = s->raw.len - s->raw_pos;
        if (rem > 0) {
            memmove(s->raw.buf, s->raw.buf + s->raw_pos, rem);
        }
        s->raw.len = rem;
        s->raw_pos = 0;
        if (s->raw.buf) {
            s->raw.buf[s->raw.len] = '\0';
        }
    }
    if (s->hc.fd < 0 && !s->hc.tls) {
        return 0; /* in-memory body: no transport to refill from */
    }
    if (s->hc.tls) {
        return zap_http_tls_fill(&s->raw, s->hc.ssl, s->hc.fd, s->hc.pd, s->read_timeout_ms,
                                 s->whole_deadline_ns);
    }
    return zap_dyn_fill(&s->raw, s->hc.fd, s->hc.pd, s->read_timeout_ms, s->whole_deadline_ns);
}

/* Record a fault on the stream: mark it drained (so a later read returns EOF and
 * the cbreader runs fin), close an owned transport, then raise. `kind`: 1 =
 * io/timeout (code in `code`), 2 = HTTP protocol error. Never returns. */
static void zap_hstream_fail(ZapHttpStream *s, int kind, int code, const char *msg) {
    s->mode = ZAP_HSTREAM_DONE;
    zap_hstream_shutdown(s);
    if (kind == 2) {
        zap_http_proto_panic(msg);
    } else {
        zap_io_panic(code, msg);
    }
}

/* Read one CRLF-terminated line's length (bytes before the CRLF) at raw_pos,
 * refilling as needed and bounding it to ZAP_HTTP_MAX_LINE_BYTES. On success
 * returns the line length and the CRLF is known to sit at raw_pos+len. Raises on
 * an over-long line or EOF before a CRLF. */
static size_t zap_hstream_line(ZapHttpStream *s) {
    for (;;) {
        const char *crlf = zap_memfind(s->raw.buf + s->raw_pos, s->raw.len - s->raw_pos, "\r\n", 2);
        if (crlf) {
            return (size_t)(crlf - (s->raw.buf + s->raw_pos));
        }
        if (s->raw.len - s->raw_pos > ZAP_HTTP_MAX_LINE_BYTES) {
            zap_hstream_fail(s, 2, -1, "http: chunk size line too large");
        }
        ssize_t r = zap_hstream_raw_more(s);
        if (r == -2 || r == -3) {
            zap_hstream_fail(s, 1, (int)r, "http: read timed out");
        }
        if (r <= 0) {
            zap_hstream_fail(s, 2, -1, "http: malformed chunked body");
        }
    }
}

/* io fill callback: decode up to `cap` body bytes into `dst`, returning the
 * count (0 at end-of-body). Pulls transport bytes on demand via raw_more; never
 * allocates a GC object (os_fs.inc.c requires this of a cb reader). */
static ssize_t zap_http_stream_fill(void *ctx_, char *dst, size_t cap) {
    ZapHttpStream *s = (ZapHttpStream *)ctx_;
    size_t produced = 0;
    while (produced < cap && s->mode != ZAP_HSTREAM_DONE) {
        if (s->mode == ZAP_HSTREAM_CL) {
            if (s->cl_remain == 0) {
                s->mode = ZAP_HSTREAM_DONE;
                break;
            }
            size_t avail = s->raw.len - s->raw_pos;
            if (avail == 0) {
                ssize_t r = zap_hstream_raw_more(s);
                if (r == -2 || r == -3) {
                    zap_hstream_fail(s, 1, (int)r, "http: read timed out");
                }
                if (r == 0) {
                    zap_hstream_fail(s, 2, -1, "http: truncated response body");
                }
                if (r < 0) {
                    zap_hstream_fail(s, 1, -1, "http: read failed");
                }
                continue;
            }
            size_t take = avail;
            if (take > cap - produced) {
                take = cap - produced;
            }
            if ((uint64_t)take > s->cl_remain) {
                take = (size_t)s->cl_remain;
            }
            memcpy(dst + produced, s->raw.buf + s->raw_pos, take);
            produced += take;
            s->raw_pos += take;
            s->cl_remain -= take;
        } else if (s->mode == ZAP_HSTREAM_EOF) {
            size_t avail = s->raw.len - s->raw_pos;
            if (avail == 0) {
                ssize_t r = zap_hstream_raw_more(s);
                if (r == -2 || r == -3) {
                    zap_hstream_fail(s, 1, (int)r, "http: read timed out");
                }
                if (r == 0) {
                    s->mode = ZAP_HSTREAM_DONE;
                    break;
                }
                if (r < 0) {
                    zap_hstream_fail(s, 1, -1, "http: read failed");
                }
                continue;
            }
            size_t take = avail;
            if (take > cap - produced) {
                take = cap - produced;
            }
            memcpy(dst + produced, s->raw.buf + s->raw_pos, take);
            produced += take;
            s->raw_pos += take;
        } else { /* ZAP_HSTREAM_CHUNKED */
            if (s->phase == 1) {
                if (s->chunk_remain == 0) {
                    s->phase = 2;
                    continue;
                }
                size_t avail = s->raw.len - s->raw_pos;
                if (avail == 0) {
                    ssize_t r = zap_hstream_raw_more(s);
                    if (r == -2 || r == -3) {
                        zap_hstream_fail(s, 1, (int)r, "http: read timed out");
                    }
                    if (r <= 0) {
                        zap_hstream_fail(s, 2, -1, "http: truncated chunked body");
                    }
                    continue;
                }
                size_t take = avail;
                if (take > cap - produced) {
                    take = cap - produced;
                }
                if ((uint64_t)take > s->chunk_remain) {
                    take = (size_t)s->chunk_remain;
                }
                memcpy(dst + produced, s->raw.buf + s->raw_pos, take);
                produced += take;
                s->raw_pos += take;
                s->chunk_remain -= take;
            } else if (s->phase == 2) {
                /* consume the CRLF that terminates a chunk's data */
                while (s->raw.len - s->raw_pos < 2) {
                    ssize_t r = zap_hstream_raw_more(s);
                    if (r == -2 || r == -3) {
                        zap_hstream_fail(s, 1, (int)r, "http: read timed out");
                    }
                    if (r <= 0) {
                        zap_hstream_fail(s, 2, -1, "http: malformed chunked body");
                    }
                }
                if (s->raw.buf[s->raw_pos] != '\r' || s->raw.buf[s->raw_pos + 1] != '\n') {
                    zap_hstream_fail(s, 2, -1, "http: malformed chunked body");
                }
                s->raw_pos += 2;
                s->phase = 0;
            } else { /* phase 0: a chunk-size line */
                size_t line = zap_hstream_line(s);
                uint64_t csize = 0;
                if (!zap_http_parse_chunk_size(s->raw.buf + s->raw_pos, line, &csize)) {
                    zap_hstream_fail(s, 2, -1, "http: malformed chunked body");
                }
                s->raw_pos += line + 2; /* size line + CRLF */
                if (csize == 0) {
                    /* final chunk: drain optional trailer lines up to the blank
                     * line, then finish. */
                    for (;;) {
                        size_t tl = zap_hstream_line(s);
                        s->raw_pos += tl + 2;
                        if (tl == 0) {
                            break; /* blank line ends the trailer */
                        }
                    }
                    s->mode = ZAP_HSTREAM_DONE;
                    break;
                }
                if (csize > (uint64_t)(SIZE_MAX / 2)) {
                    zap_hstream_fail(s, 2, -1, "http: chunk size too large");
                }
                s->chunk_remain = csize;
                s->phase = 1;
            }
        }
    }
    return (ssize_t)produced;
}

/* Build an in-memory stream backend over an already-materialized body buffer, so
 * `http.body_reader` / `http.req_body_reader` compose with io even on an eagerly
 * read response/request (the body is simply replayed through the reader). */
static ZapHttpStream *zap_hstream_new_memory(const ZapStr *body) {
    ZapHttpStream *s = (ZapHttpStream *)calloc(1, sizeof *s);
    if (!s) {
        zap_sys_oom("http.body_reader");
    }
    s->hc.fd = -1;
    s->owns_conn = 0;
    s->mode = ZAP_HSTREAM_CL;
    size_t n = (body && body->len > 0) ? (size_t)body->len : 0;
    s->cl_remain = n;
    if (n) {
        if (zap_dyn_reserve(&s->raw, n) != 0) {
            free(s);
            zap_sys_oom("http.body_reader");
        }
        memcpy(s->raw.buf, body->data, n);
        s->raw.len = n;
        s->raw.buf[n] = '\0';
    }
    return s;
}

/* Read the response status line + header block off `hc` (leaving the body
 * unread), decide the framing, and build the streaming backend. Follows the same
 * robustness bounds and 1xx handling as `zap_http_read_one`. Raises (closing hc)
 * on a protocol fault. On return *out_stream owns hc. */
static void zap_http_stream_begin(ZapHttpConn *hc, const char *method, ZapHttpStream **out_stream,
                                  long *out_status, char **out_headers, size_t *out_headers_len) {
    ZapDynBuf b = {NULL, 0, 0};
    size_t hlen = 0, body_off = 0;
restart:
    for (;;) {
        if (b.len > 0 && zap_http_split(&b, &hlen, &body_off) == 0) {
            break;
        }
        if (b.len > ZAP_HTTP_MAX_HEADER_BYTES) {
            zap_dyn_free(&b);
            zap_httpconn_close(hc);
            zap_http_proto_panic("http: response header section too large");
        }
        ssize_t r = zap_httpconn_fill(hc, &b);
        if (r == -2 || r == -3) {
            zap_dyn_free(&b);
            zap_httpconn_close(hc);
            zap_io_panic((int)r, "http: read timed out");
        }
        if (r == 0) {
            zap_dyn_free(&b);
            zap_httpconn_close(hc);
            zap_http_proto_panic(b.len == 0 ? "http: remote closed before sending a response"
                                            : "http: incomplete response");
        }
        if (r < 0) {
            zap_dyn_free(&b);
            zap_httpconn_close(hc);
            zap_io_panic((int)r, "http: read failed");
        }
    }

    long status = 0;
    size_t sp = 0;
    while (sp < hlen && b.buf[sp] != ' ') {
        sp++;
    }
    sp++;
    while (sp < hlen && b.buf[sp] >= '0' && b.buf[sp] <= '9') {
        status = status * 10 + (b.buf[sp] - '0');
        sp++;
    }
    size_t hstart = 0;
    while (hstart < hlen && b.buf[hstart] != '\n') {
        hstart++;
    }
    if (hstart < hlen) {
        hstart++;
    }
    const char *hblk = b.buf + hstart;
    size_t hblk_len = hlen > hstart ? hlen - hstart : 0;
    if (!(hlen >= 5 && memcmp(b.buf, "HTTP/", 5) == 0) || status < 100 || status > 999) {
        zap_dyn_free(&b);
        zap_httpconn_close(hc);
        zap_http_proto_panic("http: invalid status line");
    }
    /* interim 1xx (except 101): discard and read the next response. */
    if (status >= 100 && status < 200 && status != 101) {
        if (body_off > 0 && body_off <= b.len) {
            memmove(b.buf, b.buf + body_off, b.len - body_off);
            b.len -= body_off;
            if (b.buf) {
                b.buf[b.len] = '\0';
            }
        }
        goto restart;
    }
    int bodiless = zap_http_method_is(method, "HEAD") || status == 204 || status == 304;
    int chunked = zap_http_hdr_has_token(hblk, hblk_len, "Transfer-Encoding", "chunked");
    long clen = chunked ? -1 : zap_http_content_length(hblk, hblk_len);
    if (!bodiless && clen == -2) {
        zap_dyn_free(&b);
        zap_httpconn_close(hc);
        zap_http_proto_panic("http: invalid Content-Length");
    }

    /* Copy the header block out before freeing b. */
    char *headers = (char *)malloc(hblk_len ? hblk_len : 1);
    if (!headers) {
        zap_dyn_free(&b);
        zap_httpconn_close(hc);
        zap_net_panic("http: out of memory");
    }
    memcpy(headers, hblk, hblk_len);

    ZapHttpStream *s = (ZapHttpStream *)calloc(1, sizeof *s);
    if (!s) {
        free(headers);
        zap_dyn_free(&b);
        zap_httpconn_close(hc);
        zap_net_panic("http: out of memory");
    }
    s->hc = *hc;
    s->owns_conn = 1;
    s->whole_deadline_ns = hc->deadline_ns;
    s->read_timeout_ms = 0;
    if (bodiless) {
        s->mode = ZAP_HSTREAM_DONE;
    } else if (chunked) {
        s->mode = ZAP_HSTREAM_CHUNKED;
        s->phase = 0;
    } else if (clen >= 0) {
        s->mode = ZAP_HSTREAM_CL;
        s->cl_remain = (uint64_t)clen;
    } else {
        s->mode = ZAP_HSTREAM_EOF;
    }
    /* Seed raw with the bytes already read past the headers (the body prefix). */
    size_t pre = (body_off < b.len) ? b.len - body_off : 0;
    if (pre > 0 && !bodiless) {
        if (zap_dyn_reserve(&s->raw, pre) != 0) {
            free(s);
            free(headers);
            zap_dyn_free(&b);
            zap_httpconn_close(hc);
            zap_net_panic("http: out of memory");
        }
        memcpy(s->raw.buf, b.buf + body_off, pre);
        s->raw.len = pre;
        s->raw.buf[pre] = '\0';
    }
    zap_dyn_free(&b);
    *out_stream = s;
    *out_status = status;
    *out_headers = headers;
    *out_headers_len = hblk_len;
}

/* http.stream(method, url, body, headers, timeout) -> streaming response handle.
 * Sends the request (Connection: close — the streaming client does not pool),
 * reads only the status + headers, and returns a response whose body is read on
 * demand through `http.body_reader`. Does NOT follow redirects (a 3xx is returned
 * as-is); `http.status`/`http.header`/`http.headers` work exactly as on an eager
 * response. */
static void *zap_http_stream_do(const ZapStr *method, void *url_, void *body_, void *headers_,
                                int headers_is_list, int verify, SSL_CTX *ext_ctx,
                                int64_t timeout_ms) {
    const ZapStr *u0 = (const ZapStr *)url_;
    const ZapStr *m0 = method;
    const ZapStr *bodyArg = (const ZapStr *)body_;
    void *hdrs = headers_; /* dict[str,str] or (headers_is_list) list[(str,str)] (#2375) */
    {
        const char *err = zap_http_bad_method(m0->data, m0->len);
        if (!err) {
            err = zap_http_bad_url(u0->data, u0->len);
        }
        if (!err) {
            err = zap_http_bad_headers_any(hdrs, headers_is_list);
        }
        if (err) {
            zap_http_value_error(err);
        }
    }
    char *mz = zap_net_dupz(m0);
    char *urlz = zap_net_dupz(u0);
    if (!mz || !urlz) {
        free(mz);
        free(urlz);
        zap_net_panic("http: out of memory");
    }
    ZapHttpUrl u;
    int pr = zap_http_url_parse(urlz, &u);
    if (pr != 0) {
        free(mz);
        free(urlz);
        if (pr == -2) {
            zap_http_value_error("http: invalid URL");
        }
        zap_net_panic("http: out of memory");
    }
    int64_t deadline_ns = (timeout_ms > 0) ? zap_deadline_after_ms(timeout_ms) : 0;
    ZapHttpConn hc;
    /* verify / ext_ctx thread a Client's TLS policy (#2380): the top-level
     * `http.stream` passes (verify=1, NULL) — always verify, like the one-shot
     * verbs — while `http.Client(...).stream(...)` passes the pool's policy, so a
     * `verify=False` / custom-context streaming https request is possible. */
    zap_http_dial(&u, deadline_ns, ext_ctx, verify, NULL, &hc);
    int sent = zap_http_send_req(&hc, mz, &u, bodyArg, hdrs, headers_is_list, 0 /*suppress_ctype*/,
                                 0 /*strip*/, 1 /*close*/);
    if (sent < 0) {
        zap_httpconn_close(&hc);
        zap_http_url_free(&u);
        free(mz);
        free(urlz);
        if (sent == -3) {
            zap_io_panic(-3, "http: request send cancelled");
        } else if (sent == -2) {
            zap_io_panic(-2, "http: request send timed out");
        }
        zap_net_panic("http: send failed");
    }
    ZapHttpStream *s = NULL;
    long status = 0;
    char *hdr = NULL;
    size_t hdr_len = 0;
    zap_http_stream_begin(&hc, mz, &s, &status, &hdr, &hdr_len);
    zap_http_url_free(&u);
    free(mz);

    void *headers = zap_str_new(hdr ? hdr : "", (int64_t)hdr_len);
    free(hdr);
    void *final_url = zap_str_new(urlz, (int64_t)strlen(urlz));
    free(urlz);
    void *chain = zap_list_new();

    ZapHttpResp *resp = (ZapHttpResp *)zap_obj(&zap_desc_httpresp);
    resp->status = (int64_t)status;
    resp->headers = (const ZapStr *)headers;
    resp->body = (const ZapStr *)zap_str_new("", 0);
    resp->final_url = (const ZapStr *)final_url;
    resp->chain = chain;
    resp->stream = (int64_t)(intptr_t)s;
    return resp;
}

void *zap_http_stream(void *method_, void *url_, void *body_) {
    return zap_http_stream_do((const ZapStr *)method_, url_, body_, NULL, 0, 1, NULL, 0);
}
void *zap_http_stream_h(void *method_, void *url_, void *body_, void *headers_) {
    return zap_http_stream_do((const ZapStr *)method_, url_, body_, headers_, 0, 1, NULL, 0);
}
void *zap_http_stream_ht(void *method_, void *url_, void *body_, void *headers_, int64_t timeout_ms) {
    return zap_http_stream_do((const ZapStr *)method_, url_, body_, headers_, 0, 1, NULL, timeout_ms);
}
/* Repeatable request headers (list of pairs) for the streaming client (#2375). */
void *zap_http_stream_hl(void *method_, void *url_, void *body_, void *pairs_) {
    return zap_http_stream_do((const ZapStr *)method_, url_, body_, pairs_, 1, 1, NULL, 0);
}
void *zap_http_stream_htl(void *method_, void *url_, void *body_, void *pairs_, int64_t timeout_ms) {
    return zap_http_stream_do((const ZapStr *)method_, url_, body_, pairs_, 1, 1, NULL, timeout_ms);
}

/* http.Client(...).stream(method, url, body[, headers][, timeout]) (#2380): a
 * streaming request that borrows the Client's TLS policy (verify / custom
 * context) so a `verify=False` / shared-context streaming https request works
 * against a self-signed server. Does NOT pool (streaming reads the body on
 * demand); it only reads the pool's TLS policy. `headers` is a dict (the
 * repeatable list form is the top-level `http.stream([pairs])`). */
void *zap_http_stream_pool(int64_t handle, void *method_, void *url_, void *body_, void *headers_,
                           int64_t timeout_ms) {
    ZapHttpPool *p = (ZapHttpPool *)(intptr_t)handle;
    if (!p) {
        zap_http_value_error("http: client is closed");
        return NULL;
    }
    return zap_http_stream_do((const ZapStr *)method_, url_, body_, headers_, 0, p->verify,
                              p->user_ctx, timeout_ms);
}

/* Build and send the request head for a chunked upload (Transfer-Encoding:
 * chunked, Connection: close, no Content-Length). Mirrors zap_http_send_req's
 * Host derivation and caller-header emission, but drops the body and any
 * caller Content-Length / Transfer-Encoding. Returns 0 or a negative transport
 * status. */
static int zap_http_send_req_chunked_head(ZapHttpConn *hc, const char *method, const ZapHttpUrl *u,
                                           const ZapDict *hdrs) {
    size_t hdrbytes = 0;
    int caller_content_type = 0;
    const ZapStr *caller_host = NULL;
    if (hdrs) {
        for (int64_t e = 0; e < hdrs->cap; e++) {
            if (zap_d_tags(hdrs)[e] < 2) {
                continue;
            }
            const ZapStr *name = (const ZapStr *)(intptr_t)zap_d_keys(hdrs)[e];
            const ZapStr *val = (const ZapStr *)(intptr_t)zap_d_vals(hdrs)[e];
            if (zap_http_name_eq(name, "Host")) {
                caller_host = val;
            }
            if (zap_http_hdr_managed(name) || zap_http_name_eq(name, "Transfer-Encoding")) {
                continue;
            }
            if (zap_http_name_eq(name, "Content-Type")) {
                caller_content_type = 1;
            }
            size_t nl = (size_t)(name->len < 0 ? 0 : name->len);
            size_t vl = (size_t)(val->len < 0 ? 0 : val->len);
            hdrbytes += nl + vl + 4;
        }
    }
    size_t caller_host_len =
        caller_host ? (size_t)(caller_host->len < 0 ? 0 : caller_host->len) : 0;
    size_t reqcap =
        strlen(method) + strlen(u->target) + strlen(u->host) + caller_host_len + hdrbytes + 512;
    char *req = (char *)malloc(reqcap);
    if (!req) {
        zap_net_panic("http: out of memory");
        return -1;
    }
    int hdr;
    if (hc->proxied_plain) {
        if (u->is_ipv6) {
            hdr = u->default_port
                      ? snprintf(req, reqcap, "%s http://[%s]%s HTTP/1.1\r\n", method, u->host,
                                 u->target)
                      : snprintf(req, reqcap, "%s http://[%s]:%ld%s HTTP/1.1\r\n", method, u->host,
                                 u->port, u->target);
        } else {
            hdr = u->default_port
                      ? snprintf(req, reqcap, "%s http://%s%s HTTP/1.1\r\n", method, u->host,
                                 u->target)
                      : snprintf(req, reqcap, "%s http://%s:%ld%s HTTP/1.1\r\n", method, u->host,
                                 u->port, u->target);
        }
    } else {
        hdr = snprintf(req, reqcap, "%s %s HTTP/1.1\r\n", method, u->target);
    }
    if (caller_host) {
        hdr += snprintf(req + hdr, reqcap - (size_t)hdr, "Host: %.*s\r\n", (int)caller_host_len,
                        caller_host->data);
    } else if (u->is_ipv6) {
        hdr += u->default_port
                   ? snprintf(req + hdr, reqcap - (size_t)hdr, "Host: [%s]\r\n", u->host)
                   : snprintf(req + hdr, reqcap - (size_t)hdr, "Host: [%s]:%ld\r\n", u->host,
                              u->port);
    } else {
        hdr += u->default_port
                   ? snprintf(req + hdr, reqcap - (size_t)hdr, "Host: %s\r\n", u->host)
                   : snprintf(req + hdr, reqcap - (size_t)hdr, "Host: %s:%ld\r\n", u->host,
                              u->port);
    }
    hdr += snprintf(req + hdr, reqcap - (size_t)hdr, "Connection: close\r\n");
    hdr += snprintf(req + hdr, reqcap - (size_t)hdr, "Transfer-Encoding: chunked\r\n");
    if (!caller_content_type) {
        hdr += snprintf(req + hdr, reqcap - (size_t)hdr,
                        "Content-Type: application/octet-stream\r\n");
    }
    if (hdrs) {
        for (int64_t e = 0; e < hdrs->cap; e++) {
            if (zap_d_tags(hdrs)[e] < 2) {
                continue;
            }
            const ZapStr *name = (const ZapStr *)(intptr_t)zap_d_keys(hdrs)[e];
            const ZapStr *val = (const ZapStr *)(intptr_t)zap_d_vals(hdrs)[e];
            if (zap_http_hdr_managed(name) || zap_http_name_eq(name, "Transfer-Encoding")) {
                continue;
            }
            size_t nl = (size_t)(name->len < 0 ? 0 : name->len);
            size_t vl = (size_t)(val->len < 0 ? 0 : val->len);
            hdr += snprintf(req + hdr, reqcap - (size_t)hdr, "%.*s: %.*s\r\n", (int)nl, name->data,
                            (int)vl, val->data);
        }
    }
    hdr += snprintf(req + hdr, reqcap - (size_t)hdr, "\r\n");
    int sent = zap_httpconn_send_all(hc, req, (size_t)hdr);
    free(req);
    return sent;
}

/* http.request_from(method, url, body_reader, headers, timeout) -> response.
 * Streams the request body as HTTP/1.1 chunked transfer, pulling it from an io
 * reader handle (e.g. a file opened with io.reader) so a large upload is never
 * held whole in memory (#2366). Reads the single response eagerly (Connection:
 * close). The pull uses zap_io_readn_into, which allocates no Zap object, so the
 * reader handle is never moved across a send park. */
static void *zap_http_request_from_do(const ZapStr *method, void *url_, void *reader_,
                                      void *headers_, int64_t timeout_ms) {
    const ZapStr *m0 = method;
    const ZapStr *u0 = (const ZapStr *)url_;
    const ZapDict *hdrs = (const ZapDict *)headers_;
    {
        const char *err = zap_http_bad_method(m0->data, m0->len);
        if (!err) {
            err = zap_http_bad_url(u0->data, u0->len);
        }
        if (!err) {
            err = zap_http_bad_headers(hdrs);
        }
        if (err) {
            zap_http_value_error(err);
        }
    }
    char *mz = zap_net_dupz(m0);
    char *urlz = zap_net_dupz(u0);
    if (!mz || !urlz) {
        free(mz);
        free(urlz);
        zap_net_panic("http: out of memory");
    }
    ZapHttpUrl u;
    int pr = zap_http_url_parse(urlz, &u);
    free(urlz);
    if (pr != 0) {
        free(mz);
        if (pr == -2) {
            zap_http_value_error("http: invalid URL");
        }
        zap_net_panic("http: out of memory");
    }
    int64_t deadline_ns = (timeout_ms > 0) ? zap_deadline_after_ms(timeout_ms) : 0;
    ZapHttpConn hc;
    zap_http_dial(&u, deadline_ns, NULL, 1, NULL, &hc);
    int sent = zap_http_send_req_chunked_head(&hc, mz, &u, hdrs);
    if (sent < 0) {
        zap_httpconn_close(&hc);
        zap_http_url_free(&u);
        free(mz);
        zap_net_panic("http: send failed");
    }
    /* Pump the body as chunks. `buf` holds raw bytes pulled from the reader;
     * `frame` holds one wire chunk "<hexsize>\r\n<data>\r\n". No GC object is
     * allocated in the loop, so `reader_` never moves. */
    char buf[8192];
    char frame[8192 + 32];
    for (;;) {
        int64_t n = zap_io_readn_into(reader_, buf, (int64_t)sizeof buf);
        if (n <= 0) {
            break;
        }
        int h = snprintf(frame, sizeof frame, "%llx\r\n", (unsigned long long)n);
        memcpy(frame + h, buf, (size_t)n);
        h += (int)n;
        frame[h++] = '\r';
        frame[h++] = '\n';
        if (zap_httpconn_send_all(&hc, frame, (size_t)h) < 0) {
            zap_httpconn_close(&hc);
            zap_http_url_free(&u);
            free(mz);
            zap_net_panic("http: send failed");
        }
    }
    if (zap_httpconn_send_all(&hc, "0\r\n\r\n", 5) < 0) {
        zap_httpconn_close(&hc);
        zap_http_url_free(&u);
        free(mz);
        zap_net_panic("http: send failed");
    }

    long status = 0;
    char *rhdr = NULL, *rbody = NULL;
    size_t rhdr_len = 0, rbody_len = 0;
    int reusable = 0;
    int rc = zap_http_read_one(&hc, mz, 0, &status, &rhdr, &rhdr_len, &rbody, &rbody_len, &reusable);
    zap_httpconn_close(&hc);
    zap_http_url_free(&u);
    free(mz);
    if (rc == 1) {
        zap_http_proto_panic("http: remote closed before sending a response");
    }
    void *headers = zap_str_new(rhdr ? rhdr : "", (int64_t)rhdr_len);
    void *bodyobj = zap_str_new(rbody ? rbody : "", (int64_t)rbody_len);
    free(rhdr);
    free(rbody);
    ZapHttpResp *resp = (ZapHttpResp *)zap_obj(&zap_desc_httpresp);
    resp->status = (int64_t)status;
    resp->headers = (const ZapStr *)headers;
    resp->body = (const ZapStr *)bodyobj;
    resp->final_url = (const ZapStr *)zap_str_new(u0->data, u0->len);
    resp->chain = zap_list_new();
    resp->stream = 0;
    return resp;
}

void *zap_http_request_from(void *method_, void *url_, void *reader_) {
    return zap_http_request_from_do((const ZapStr *)method_, url_, reader_, NULL, 0);
}
void *zap_http_request_from_h(void *method_, void *url_, void *reader_, void *headers_) {
    return zap_http_request_from_do((const ZapStr *)method_, url_, reader_, headers_, 0);
}
void *zap_http_request_from_ht(void *method_, void *url_, void *reader_, void *headers_,
                               int64_t timeout_ms) {
    return zap_http_request_from_do((const ZapStr *)method_, url_, reader_, headers_, timeout_ms);
}

/* http.body_reader(resp) -> io reader over the response body. On a streaming
 * response it hands over the deferred stream backend (consumed once); on an
 * eager response it replays the already-read body through an in-memory backend,
 * so the call always composes with io.readn / io.readall / io.readline /
 * io.lines. */
void *zap_http_body_reader(void *resp_) {
    ZapHttpResp *resp = (ZapHttpResp *)resp_;
    ZapHttpStream *s;
    if (resp->stream != 0) {
        s = (ZapHttpStream *)(intptr_t)resp->stream;
        resp->stream = 0; /* transferred to the reader (one reader per response) */
    } else {
        s = zap_hstream_new_memory(resp->body);
    }
    return zap_io_reader_new_cb(zap_http_stream_fill, zap_hstream_fin, s);
}

/* http.req_body_reader(req) -> io reader over the request body (server side).
 * Streaming requests (`http.read_request_stream`) defer the body; an eagerly
 * read request replays its buffered body. The server borrows the connection, so
 * the reader never closes it. */
void *zap_http_req_body_reader(void *req_) {
    ZapHttpReq *req = (ZapHttpReq *)req_;
    ZapHttpStream *s;
    if (req->stream != 0) {
        s = (ZapHttpStream *)(intptr_t)req->stream;
        req->stream = 0;
    } else {
        s = zap_hstream_new_memory(req->body);
    }
    return zap_io_reader_new_cb(zap_http_stream_fill, zap_hstream_fin, s);
}
#endif /* !ZAP_NO_OPENSSL — end TLS transport + http client/server (#853) */

