import crypto as digests

def read_and_return() -> str:
    with digests.sha3_256_new(data=b"abc") as h:
        return h.hexdigest()

def reject_input() -> bytes:
    raise ValueError("second context was not opened")

def return_through_finally():
    with digests.blake2b_new() as h:
        try:
            return
        finally:
            reject_input()

def main():
    # SHA-3 known answers for the empty message and "abc".
    str sha3_256_abc = "3a985da74fe225b2045c172d6bd390bd855f086e3e9d525b46bfe24511431532"
    with digests.sha3_256_new() as h:
        assert h.name == "sha3_256"
        assert h.digest_size == 32
        assert h.block_size == 136
        assert h.hexdigest() == "a7ffc6f8bf1ed76651c14756a061d662f580ff4de43b49fa82d80a4b80f8434a"
        h.update(data=b"a")
        auto chunk = bytearray(b"b")
        digests.update(data=chunk, h=h)
        chunk[0] = 120
        with h.copy() as branch:
            h.update("c")
            assert h.hexdigest() == sha3_256_abc
            assert h.digest() == bytes.fromhex(sha3_256_abc)
            assert digests.hexdigest(h=h) == sha3_256_abc
            bytes suffix = b"d"
            branch.update(suffix.view())
            assert branch.hexdigest() == digests.sha3_256(b"abd")
        h.update(b"!")
        assert h.hexdigest() == digests.sha3_256(b"abc!")
    assert read_and_return() == sha3_256_abc

    with digests.sha3_512_new(b"a") as h:
        assert h.name == "sha3_512"
        h.update(b"")
        h.update(b"bc")
        str expected = "b751850b1a57168a5693cd924b6b096e08f621827444f70d884f5d0240d2712e10e116e9192af3c91a7ec57647e3934057340b4cf408d5a56592f8274eec53f0"
        assert h.digest_size == 64
        assert h.block_size == 72
        assert h.hexdigest() == expected
        assert digests.digest(h) == bytes.fromhex(expected)

    # Reference BLAKE2 answers, including a binary message spanning digest blocks.
    with digests.blake2b_new(data=b"a") as h:
        assert h.name == "blake2b"
        h.update(b"bc")
        str expected = "ba80a53f981c4d0d6a2797b69f12f6e94c212f14685ac4b74b12bb6fdbffa2d17d87c5392aab792dc252d5de4533cc9518d38aa8dbf1925ab92386edd4009923"
        assert h.hexdigest() == expected
        assert h.digest_size == 64
        assert h.block_size == 128
    with digests.blake2s_new() as h:
        assert h.name == "blake2s"
        assert h.hexdigest() == "69217a3079908094e11121d042354a7c1f55b6482ca1a51e1b250dfd1ed0eef9"
        h.update(b"a")
        h.update(b"bc")
        assert h.hexdigest() == "508c5e8c327c14e2e1a72ba34eeb452f37458b209ed63a294d999b4c86675982"
        assert h.digest_size == 32
        assert h.block_size == 64

    bytes block = b"\x00abcdefghijklmnopqrstuvwxyz0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ\xff"
    with digests.blake2b_new() as b, digests.blake2s_new() as s:
        for i in range(5):
            b.update(block)
            s.update(block)
        gc.collect()
        bytes message = block + block + block + block + block
        assert b.hexdigest() == digests.blake2b(message)
        assert s.hexdigest() == digests.blake2s(message)

    for i in range(2):
        with digests.blake2s_new() as h:
            if i == 0:
                continue
            break
    with expect_raises(ValueError):
        with digests.blake2b_new() as first, digests.blake2s_new(reject_input()) as second:
            pass
    with expect_raises(ValueError):
        with digests.sha3_512_new():
            reject_input()
    with expect_raises(ValueError):
        return_through_finally()
    print("scoped hashes match")
