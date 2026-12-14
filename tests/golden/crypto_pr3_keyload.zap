# crypto PR3 (#1951): password-protected and DER key loading, as a walled garden.
# Disposable keys/vectors generated with OpenSSL 3.5.0 over the message
#   "zap crypto pr3 interop vector"
# (embedded below). The encrypted key uses `-v2 aes-256-cbc -passout pass:secret`;
# DER forms are `openssl pkey ... -outform DER`. Loading never prompts.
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
    auto rsa_enc = """
-----BEGIN ENCRYPTED PRIVATE KEY-----
MIIFNTBfBgkqhkiG9w0BBQ0wUjAxBgkqhkiG9w0BBQwwJAQQdxvqkqjpXWV958wJ
N7U9gAICCAAwDAYIKoZIhvcNAgkFADAdBglghkgBZQMEASoEECKMwUPr/bivqEy1
JApY3+UEggTQipnI3HFX0ve7RkqSWmBhTopFuufD+1DbTDo8jWaVBjzS718+qBEM
DmjMKIWyk21vFIO5fL+h0nbd/4d5HJaI7bjdlhddtoZt2Ya5LR8Ol3V9GtCRFinP
2omhmjqekXsoKFELRb0ExlONPQdix5EYf7aARQJGbqtVrvdrO9bkqG7SCuqIFSJB
e3BJO8fT6THLNEjVbMWoS7r8IaN4Q++/0UVKGvASY3DYlh0+C/I74a7xKULK5vJZ
f4P96Oxdn2thIprenmbDigM3o1FHtZRYgd6yrn+wG4LJ9kfBPsN51JVKTmW1r6qO
ybjgkv8j6/v8GYU7AG/rW5smghp5UsMeW/yJaf1+Yrp4EhHaFIzfguwc8TDE/3i9
tbO0lKRMotsmroCCudhN0H8zQXqwtfTTGTR+jMCPN3ZYeqzRp0VPh/2v7lWxoI23
BOzxsYxqMdhtErkNhL92x2lTFVW4Uc9N/J/BQMfrDNVr02UmaFQr1sGChz/TkzpY
+0pvY+MBCrA70vPJZMxfHbvvUFm82oOuyyr1UceVaplz1Rf5TYdAETWF4XDayb5o
dhVoS74gg58wSsZKK3GUtqftpMb/G8rV2HoLZNK+vZw7jcKd4ROSdOe98Jnx1aIN
jxLBoNP8irYTepKo8qk/GBNO8JZxFsWHdtb+Rk9z9H7YOQ09VuQ+e91czaCATZw6
k3FMm/1PHvmQ3MuIwBcZrqZqVgT7v2HVUjT4JLusREjaclviQD0VHKQCZ7bChQzA
HBxmgNdwMLE9zCQzjdbC1/B/lrsldQiKl2dK6YUNmuf/qgLReIH0dduqS/86g3W6
w06wBe6kMiYejHgLBUo/gjDQb0gtjOGYsl4ieyk4/M3isNPEmYtAWvoS946E6njL
DR37ryRdgKscTyLdBnpiqH8UA81UidODwH8SJn5pJYSz2Btfhu+NEZxQ8+MivQRe
cr0Vmcbyk4wgNl8FuBJBwCfnJkv80Yb/eNE2NHhRym1WujB47M8TJH7NQTtIpH7O
hcWDvsFEFcP1tNY+jQf4lWrjLU5vedTuhm9nNt+0wAFRkoP3y+uyZLCmn9XxIQlT
PjMdWoB3qZzQoVsMsjkiZKI6uJnPtIR/998WecpBtWml8fXMg9CntFii6TMbXENa
/fQ5A35j5jTJGTS00McbG8TFZY0l4lIIL3kjAfg3o0Zvsk0jXOwODmGUkpygXJhA
s29dlrNl4Kc2VvG3+EjuxZIqXhN3idr7wpd1H+3MVzEStY108cjfylkXdY5HMFo/
QQD0oa/vpb29izdfI6qgJwpxD0qaa8g25GdBSpWAp+24DCgvCyqboUkzacsCj+yT
0ZXeIX0p5LC88l+Z/2hZjNoMdskTOPL6Eg2LLLVxRwlX4d7dkmOFEYwGY/XQmwLQ
5WV/GybkNP8Ey/2TNsXASZkhrDlr/gU0NizwBf+Tn9gfg0EVirKmwhOdPwG6lzTm
/Ei8VurL9HULW7+XQYO1iJdwmNiIu+tZt41eEg2uWjaHyR2JxKpYb7OntyzO3Xuh
7p2VNOmsTTJdok8gWN7nrm+jJUUeoauistA5gKAmkIMnPSXCvwGEARNgNQMUZzbb
MgCBDX9Us1/C1dO+anm5e9hRMPGZrYinasl4QesgDMvX81TErp15Flk=
-----END ENCRYPTED PRIVATE KEY-----
"""
    auto rsa_der_hex = "308204a50201000282010100ed2757057fb849dc708825ea36c6a7bfb7fab556784a778cc76ac1e75980459b4e7883a10a11ce6cf1f605889638cdacb1b247c678d09ee3e3aa7a1c0f56cda924a5e476225333b8963b9c403845ecdac312f3c731c189448baab12b9c81c2a1f359de511e8c6a766097e21459b242d241234c0b9a4989b38d0db552b3ca33e85484054d851f9b682c78cfbea9c93fed520be1eae581a5bc2f9c2387f9b522545e00eb59e11cc7a54fc4b22be859db05d2b4d0a47c66dd479d04e936582f76979c1377cb6c0f6e6e268036fca8287583545b80312897b8407c5252945213809c47ff4e52b21d77ac88a4383fa45a4fd7fc22b4916fa685e1c236ca0af72d8b2f02030100010282010035363b8767560174ade74ea293f1d517e67f218b2a6883149a7630d5e93627e8261e5262a2f0c5e19a14fabedffe14e027eaf9c1e5bfe1b6fe9174deb0ee682d08a5147311569be75206441400cc67cdda3179737b8d927047ea5fe08a386f648946e3e44db771f7e7ca8c96c65d8232cd1ccf665713230b9f9db0cec2ba9f1496b70db026d5895409d878662821492fedc55fefab1b80e1d59fc9e36879fb41076dc220baf8cd0aecf715799724fdea277a0a0962aee3af39149612a710dd708df58abf56f855ef4aeef388e11677014c40fcdc515aedbfd75722b492ca347303dac24f9bdf6a7c24d23d146884f33623d976b5e7b91a173d9f3ac597c4c3a902818100f78e2963ec851ee3fcff2bca2b25b9cda8c7c16f5a457ea69bff7e933dd092ce7bc8ea59327acac2b5ed3cbd9a66e10fa76212866039a285dd7ae3a0ca1f68f006adf9cf7b37eabcfd1d3b75c7f56e17f1ee1e25394a2c2311217d576923972cc91981695e4a2f7655229b37633ef6cdde524aefaf5e1b94105768254987349302818100f53e57e0f3bec80b4fb9aaa9fdfee18d5fac3cf214d0cf06010d3cb50b9a1fcf181ef14f00f36d55be85b730c527f7f08a0f536d772257abda09fe374cc9853f594391274fc76e1c7d9ff0dbaa16061e30327c77ddfa0454106b9f5cac3c5559b1bc6a8fb3d5f4f3b17d288df202e48dd50d1bb3d95598dde1ab6d4d9e49ec7502818100a61f9d40f3f88539438ecd08f71972ed42e501b6c2e23dd27a7ee2a6d665800ed65c867ee2f429daae110ca0c3db640e8829b4fabdda0f693bae7ad06cb2d54db57dcc54e2802ca3344c0899ca5cb5cb95cb5029749f84ace7930cb4bad66a5d607a2030e058722f3b84649aaf9c122d26931cbc6977829442bf1521688d35c702818100f47be033bc0ab776bf5602d35109256640b87e517f7ae2c7c388a4ba8004782d8688625c3640770101dc5fd1d8da8d8c58b60a9f9822be6fee000454b0d23d69f7dd29f99cc8ddf6bd2e13798948477514eb5fb647ae955e10b899b853641a5a3e9bed47b12a5cf60c3d0f8ee2730bd271508e0b6f60abf296a4c56499a66c7902818100b9f168393f843eeee3bd34a5854fca038f8273cc6ec50af5bce9362d75bccd458f048c1e8798ed7a2f9a67060c4e192c720eb61bb8bc87039f4b7a0bed8812d6041a1a1126029e7960d357958299ecfc3cc94c4a1fbd8a3ae63b8bd09154c11ca057e9ebaa42ca7758993bb00c2323cf00a7cc1ba4fb3a4caabd2ca4e10d047e"
    auto rsa_pub_der_hex = "30820122300d06092a864886f70d01010105000382010f003082010a0282010100ed2757057fb849dc708825ea36c6a7bfb7fab556784a778cc76ac1e75980459b4e7883a10a11ce6cf1f605889638cdacb1b247c678d09ee3e3aa7a1c0f56cda924a5e476225333b8963b9c403845ecdac312f3c731c189448baab12b9c81c2a1f359de511e8c6a766097e21459b242d241234c0b9a4989b38d0db552b3ca33e85484054d851f9b682c78cfbea9c93fed520be1eae581a5bc2f9c2387f9b522545e00eb59e11cc7a54fc4b22be859db05d2b4d0a47c66dd479d04e936582f76979c1377cb6c0f6e6e268036fca8287583545b80312897b8407c5252945213809c47ff4e52b21d77ac88a4383fa45a4fd7fc22b4916fa685e1c236ca0af72d8b2f0203010001"
    auto p256_der_hex = "307702010104204565ab82079675e2b27940b84b5672a28113e43587a62d23bb5b8cf48085fec1a00a06082a8648ce3d030107a14403420004d471dc03c2bbc7d16ace0c49cf6042f8292425e0f6a72144ee1fca377e3eba82d89da537d62cfcecc887ec7ba67fa5901aac63f6c23e4026cdb33b487bf08d35"
    # 1. An unencrypted PEM normalizes to a usable PKCS#8 private PEM.
    auto norm = crypto.load_pem_private_key(rsa_priv)
    assert crypto.key_info(norm).is_private
    auto sig = crypto.rsa_sha256_sign(norm, "m")
    assert crypto.rsa_sha256_verify(crypto.public_key_pem(norm), "m", sig)

    # 2. An OpenSSL-encrypted PKCS#8 key loads with the right password.
    auto dec = crypto.load_pem_private_key(rsa_enc, password="secret")
    assert crypto.key_info(dec).kind == "RSA"
    auto sig2 = crypto.rsa_sha256_sign(dec, "m")
    assert crypto.rsa_sha256_verify(crypto.public_key_pem(dec), "m", sig2)

    # 3. The wrong password is a catchable ValueError (never a prompt).
    auto wrong = False
    try:
        auto x = crypto.load_pem_private_key(rsa_enc, password="nope")
    except ValueError:
        wrong = True
    assert wrong

    # 4. An encrypted key with no password fails immediately (never prompts).
    auto noprompt = False
    try:
        auto y = crypto.load_pem_private_key(rsa_enc)
    except ValueError:
        noprompt = True
    assert noprompt

    # 5. encrypt -> load round trip with our own key.
    auto enc = crypto.encrypt_pem_private_key(rsa_priv, "pw123")
    auto back = crypto.load_pem_private_key(enc, password="pw123")
    assert crypto.key_info(back).is_private
    auto emptypw = False
    try:
        auto z = crypto.encrypt_pem_private_key(rsa_priv, "")
    except ValueError:
        emptypw = True
    assert emptypw

    # 6. DER private / public loading -> PEM.
    auto rsa_from_der = crypto.load_der_private_key(crypto.unhex(rsa_der_hex))
    assert crypto.key_info(rsa_from_der).kind == "RSA"
    auto pub_from_der = crypto.load_der_public_key(crypto.unhex(rsa_pub_der_hex))
    assert not crypto.key_info(pub_from_der).is_private
    auto sig3 = crypto.rsa_sha256_sign(rsa_from_der, "m")
    assert crypto.rsa_sha256_verify(pub_from_der, "m", sig3)

    auto p256_from_der = crypto.load_der_private_key(crypto.unhex(p256_der_hex))
    assert crypto.key_info(p256_from_der).curve == "P-256"

    auto bad = False
    try:
        auto w = crypto.load_der_public_key(b"not der")
    except ValueError:
        bad = True
    assert bad

    print("crypto PR3 keyload: PASS")
