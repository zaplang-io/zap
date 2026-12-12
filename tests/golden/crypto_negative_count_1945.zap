# crypto negative-count hardening (zaplang-io/zap#1945). random_bytes and
# token_hex used to clamp a negative count to 0, silently returning an empty
# key / salt / token from a miscomputed length. They now raise a catchable
# ValueError, matching crypto.token_urlsafe and Python's secrets.token_bytes /
# token_hex. 0 still returns an empty value. Walled garden: -1 and the int64
# minimum are rejected for both functions; 0 and positives are unchanged.

def expect_random_rejected(int64 n):
    auto raised = False
    try:
        crypto.random_bytes(n)
    except ValueError:
        raised = True
    assert raised

def expect_token_rejected(int64 n):
    auto raised = False
    try:
        crypto.token_hex(n)
    except ValueError:
        raised = True
    assert raised

def main():
    int64 int64_min = -9223372036854775807 - 1
    for n in [-1, -32, int64_min]:
        expect_random_rejected(n)
        expect_token_rejected(n)
    print("negative counts rejected")

    # token_urlsafe already raised on a negative count; confirm it still does.
    auto urlsafe_raised = False
    try:
        crypto.token_urlsafe(-1)
    except ValueError:
        urlsafe_raised = True
    assert urlsafe_raised

    # 0 is valid and returns an empty value for all three.
    assert len(crypto.random_bytes(0)) == 0
    assert crypto.token_hex(0) == ""
    assert crypto.token_urlsafe(0) == ""

    # A positive count is unchanged (structural length check, no probabilistic
    # assertion on the random content).
    assert len(crypto.random_bytes(16)) == 16
    assert len(crypto.token_hex(16)) == 32
    print("zero still empty")
