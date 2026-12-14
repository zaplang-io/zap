# crypto key-loading hardening (zaplang-io/zap#1944). Two contract fixes under
# D-0126, tested as a walled garden:
#   1. rsa_sha1_sign / rsa_sha256_sign never prompt on an encrypted private key
#      (the signer used a NULL passphrase callback, so OpenSSL's default handler
#      prompted on the terminal / consumed stdin). An encrypted PKCS#8 and an
#      encrypted PKCS#1 key now both raise an immediate, catchable ValueError.
#   2. key_info rejects an unsupported EC curve (e.g. secp224r1) with a
#      ValueError (it used to accept any curve, including ones no signer or
#      verifier in the module can use), and still reports the supported curves.
#      Note: secp256k1 became a SUPPORTED curve in #1952, so key_info now accepts
#      it (it used to be rejected here); secp224r1 remains unsupported.
# Disposable keys generated with OpenSSL 3.5.0; encrypted keys use pass:secret.

def expect_sign_rejected(str pem):
    auto sha1_rejected = False
    try:
        crypto.rsa_sha1_sign(pem, "data")
    except ValueError:
        sha1_rejected = True
    assert sha1_rejected
    auto sha256_rejected = False
    try:
        crypto.rsa_sha256_sign(pem, "data")
    except ValueError:
        sha256_rejected = True
    assert sha256_rejected

def expect_key_info_rejected(str pem):
    auto rejected = False
    try:
        crypto.key_info(pem)
    except ValueError:
        rejected = True
    assert rejected

def main():
    auto enc_pkcs8 = """
-----BEGIN ENCRYPTED PRIVATE KEY-----
MIIFNTBfBgkqhkiG9w0BBQ0wUjAxBgkqhkiG9w0BBQwwJAQQEPUqkwZ9d5UaTV6V
FgF3UQICCAAwDAYIKoZIhvcNAgkFADAdBglghkgBZQMEASoEEIGD/tj1bEHfieCG
yCOgg3cEggTQCk2Va3CJFQipuD+aioQAr0T/D5+PFy8lVI+ry7Ry58N6r01955uz
oxRVucMSz0sWPsxKmXpPo1LTT6ARFmYRY4atLOzrjhhdd6WMfERrl77UayuXlIaN
GlwB+4javnWc7irbP8W1w/bse/hFtigXbOyTks0mEJ6vm8eOmevkkSQ1tHcumICN
fdr4/SZldMgz34vfJvUuguz11k8v4qMIyYeDojWBkTIahmMJZ/qs1gl5D3sjYBgF
XfrUQWS3uK1xcTS4CvDVe5hhAtJRWCV6/gCGqVgVEfAD2+joOfl64P63k4DhG0AL
9xXEUQnE3azyRs0zJRe0B+rRLcHNyEOzZ6WWTLTwC3hTqwozhD91jCXteRaeKVg2
mfBAjkoZUPEbdRCRHgjKXJMlk6x0Wg6lGhvaR9F6nxINsQMmnn4FSNWgtO4OQ1O4
0XLbzTU8AYlwqaKRAchMCV25Q7by4+Qwyz0jfKnhxWJGpzp/ur+SEdTCBy3JJ20r
SJjPIXfjsIvCKXv6bpjf9zU8l66YjXYpPNGF+gBUI4j3mOSbJNSdHqjaUfDcwvE8
SlfgGIvdnmRMCo7bBO5p1Xv/KRMYK5vROvohYexaXmQOqS+Iogh5FhKyIzt+EAwi
mQmUBieFL5ydwhTAI0pTrRoglTb04MtWasxuiB7lkXtbqWKnGAC+JIJEsMikYZKV
sMdTwcOXq0C86Q32jw/hH8IzpXj8UpIrLKAjbS+3ALhlf0VLTEuJD0yfC9DskmTY
HFh3dTaKhMB5kZxDdIOdf6Q6Tsx4IEDBgkOg5vZXfGAkzvFFTeppHPAt1PIFUFp4
DiZX66vVH3Xm8Sxp8lnqNCguQZMXjegQipNGUKJn7Dg+35xO+mdw40tpFP+TEmIq
cSlIpSd5rMaQOjMDBh7DLq5FzhYB3jXZ21c2UP6kMDzOCeHTTBfjbIk4deqz/N2/
PmmawPQbK7xzR334rtv8kMbPiUdkx2x6Tg5XLCFcTUxpOQ3FvFnLAlP1b1akr/bk
gzkem82+cioLnuJ3BXhWztwdk1vJXMHIIzI1qRx71r3FFEXE0gOMTWiEqKBsdCoA
IrATrPFZznmm78ZPM+597gwLQUDvbXnt+vXTsQMHFu4GA2ux6//YcbmqdA2W5BH+
uBYtGT5ZRrH0YY/Y7EKAe6M/r0hYUHY0ZlUKjg7LVqFbw4rseXlhEYLHAgKWqL9J
o3MTdYdnRLZ33MAibpVAIE2AHrfC99DHT3fE3jg6Q766Sf0oNI8U9PLMbZ6Ep1yN
kVwuQyFBD+YGhh6KekUpiLKk/iDMmnddG2Dz98TqHeHwbfKEoWiPZVaf3CsrFc5e
Z+/F9qCDYmMFedMbPlgLwha2D+Iv6rLrAqw8jnDx2KknOBJNbK6zim4IuGBFhZBL
Ju3EWgqKDe02jxlt1LjMIrQoIqSAQmNsVAC8/qqkkec2nklbw6MgA8+lbcZm/e8D
1gIer/SHBWH2iAoGaMr3dcBu29tq1XZR5XSZv3IXKg0A30xTbhj8l/Fi08YLnROA
J4Zx/XE7gs3MjNXI44/Bfd1vX1uFxElrV6Zr4gzFDgiKzcL8YBGP5snw8n6Oiwfw
0q5YZuM/bWpMRXXYh9n4MAxFicExuXRHZW+I9cbChmI0DWlCUh0R84o=
-----END ENCRYPTED PRIVATE KEY-----
"""
    auto enc_pkcs1 = """
-----BEGIN RSA PRIVATE KEY-----
Proc-Type: 4,ENCRYPTED
DEK-Info: AES-256-CBC,AF94F23FA61A8798A62913182300AA7A

YiXw3LyGrj9WvT9cuHqlZO4HfKKqRf79t3PqiZSOPiFkPbE3FvohC1yFo2h6t69h
5Q/xJHEwSn+kjsw3Bl5LGD82a9EDRtgHGPLlt+qwhgZxeHOELSIRkJmoF2giqI/3
FSRmh9i4L07MejXxygzyA6YfbWoniq9mUm+FptJb/MSy2vmJUI1fG501b61GnaYi
0isbcA7WvseV5kws7YOHyz/SEYCgZbzUcSUe9+h9Vbd0/qT6USRUMK+LMgMhOfWg
aXo3LV4nYCnM44LSfI0iCPunGttCND67DhrVUAXfs91Sqj6nAWnHQE+BppqpVnL6
Vn1SEmGkHPTWwPD7xj0QQE1eElV67YOkZZ6IL0R+AEufoJKo897cvueudo+H9ZdE
GY8ED3dsfY+6g6t0MoJ5GPxxVNc5l+eNtNZXH1hC6k1yAiuWDKd/le059K8J0IGO
Cx3BxyaIIY0C+J9x5mrGMytFZxrdCQDPHS0vhIG/J4w1EfZR9CBLNzLQP+dYdExo
BB4ll1Co1XTjhnwddxycIQnrsTM3qRC9mRrLckIR5zz5piJWc5349WW5kif9k8M+
ztsdKB7CjlhGrpqtAVg1Ff/vBX4MGs0vGZgP538mKbN5gUMZ6HGNlikAPeu+PYdM
xBOThsR4HANCa9k/pnpwjtPNXChw12+DL66rsSom1AJht8aYPWMTtyp/F5QvBTZX
OtirZdOXH8I12ms84Dv9GAoPQpOG01yMOQ66HBUIVjod8OhDQHaYsqxowksIwGQt
6qJJl1XJc/3QmNe6jxig4ck/CMUhRmVQ5ULajWHZLAjGIEGJ351c+tTil1D4Dtr6
hL2Y9l1SxG4qgBYMVKHEmqJtjtYfwH0CPbbnYaPrv3XS2SrUv+J+kZYu2T7x7wjs
r2wUmmPSfGijvXQam4LNRnwNj0lEgcmi2wDf4YjCIN60fd52zfT5+ll+Dc2WNMnH
mIoBbhuotnj30lHygBTrCyq7Q87N9gUP5ELOql1EbDS6GIbcqVmGzS8rtH1SAEbj
RYjmDol7YmNb80rPTwDYUpofiTHO3p9UEpLgLFn2aIfp/3B3XCfTlzFDf/p/U8sf
139P9w+FLuMgxNz8AG9BTWUQKJBf/DVjPm3IZYKZKcyM9T6B7sTL2L68HeMkb/wq
1T9IHSPsR4joODcD8+QKLCyx/MeQArhimiw4ye+lzWHLPVIj3ZRdX8DSqtwMUyhG
VSpUv4GiFD6WM333a1hrKddsvex10Bhiqt9VjnISOUmNslgKXfIZ8nhfaaTMVoZy
pDU2Tiq7uuzu7xVnUvh4RxLOwBxDgvz9mkGA2cNEZDOIIc7hI3lct5NQ7tA0B2/7
GuvoXcumHUiw7iwDQKKWjH6BgWVWnWmUhdI/q5mscwY7GqM36J6t9VARhGhBf/c4
axID4BMZgOvg3s1OqPtx1V4SiQpmtORSD/8lqSA+xT/1/OpDDzEe753FFKl/GxjM
5JUgwpRmyOJHROYsymPZNXc9teCsyqvr//UsjZKrQ4YfLvkjQEDNpCfplHSXPSbD
TTQgfwjxVF2QRmIhip+Yy0436kVitX6G5uBC/MuWqL3/r/ferrTan2Tg7ghfJR15
-----END RSA PRIVATE KEY-----
"""
    auto secp256k1 = """
-----BEGIN PRIVATE KEY-----
MIGEAgEAMBAGByqGSM49AgEGBSuBBAAKBG0wawIBAQQg0E/w9bPhiaXxH45VJDCf
NpY6kmeXcqULfwTJQLgpFgyhRANCAATZexNmrzONqsDBlQ5Tx3ggiIN3QPhELNjm
ZklC9CvP1BifcoBqCC5/ciNnoIuy+jHoQ8zT1PYisUpU6aB9EyWk
-----END PRIVATE KEY-----
"""
    auto secp224r1 = """
-----BEGIN PRIVATE KEY-----
MHgCAQAwEAYHKoZIzj0CAQYFK4EEACEEYTBfAgEBBBw7zFLbruNFVACfbn8ZJzql
x3IsTqJz7HiN/g/boTwDOgAEZlndJOEfF7ICJuB5IGgHfyKYey3NlDl4sILR65WS
lYCaP2Ho9ERO43ppGiuVstjuxxs+PaA5J34=
-----END PRIVATE KEY-----
"""
    auto p256_key = """
-----BEGIN PRIVATE KEY-----
MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgbENld7o1+m0cbc3L
Csll13WnwPMw5biZH2gHXungO4qhRANCAARvLBcMXdLy4deVX5OarA0DS7NdybDt
5GJPbpFXBd124vkyLfx6Ra2Ke9dMZ9Ub5X8smX2kKAAPwucB8NdYuRYW
-----END PRIVATE KEY-----
"""
    auto p384_key = """
-----BEGIN PRIVATE KEY-----
MIG2AgEAMBAGByqGSM49AgEGBSuBBAAiBIGeMIGbAgEBBDAMYX5fCJVYDp6AZ/6q
vy23P0B6TNzRyzZIa/G/azxCGbEXeyTVGJ3GchDngvm9JSWhZANiAATSbPO3UAH6
Okl6ps/jjCmnvIYIOGCexou8hV5EjGVEpfkm2EUWAKGQUxWOBIk5ZheP7t0MJ8Mn
EIok3YRJCUfstdpjdKNuH4FcPK6aM0u1DyydilT3Vpzc7ge1KLcEtyI=
-----END PRIVATE KEY-----
"""

    # 1. Encrypted keys never prompt — both signers raise immediately.
    expect_sign_rejected(enc_pkcs8)
    expect_sign_rejected(enc_pkcs1)
    print("encrypted-key signing rejected")

    # 2. An unsupported EC curve (secp224r1) is rejected by the validating gate.
    #    secp256k1 is now supported (#1952), so it is no longer rejected here.
    expect_key_info_rejected(secp224r1)
    print("unsupported curves rejected")

    # secp256k1 now validates and reports its metadata (#1952).
    auto ik1 = crypto.key_info(secp256k1)
    assert ik1.kind == "EC"
    assert ik1.curve == "secp256k1"
    assert ik1.is_private

    # Supported curves still validate and report the right metadata.
    auto i256 = crypto.key_info(p256_key)
    assert i256.kind == "EC"
    assert i256.curve == "P-256"
    assert i256.is_private
    auto i384 = crypto.key_info(p384_key)
    assert i384.kind == "EC"
    assert i384.curve == "P-384"
    print("supported curves accepted")
