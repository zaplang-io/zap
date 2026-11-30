# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): 2 cases,
# one compile+link+run cycle. Banner `== case: <stem> ==` localizes a diff.
# Strategy: bin-packed (no symbol rename).

# === case: exception_family_catch ===
# Golden fixture (#1278): package-defined exception families. `@exception`
# marks a catchable exception; `@exception(DNSException)` groups a member under
# it, so `except DNSException` catches the whole family. A more specific clause
# still wins when it comes first (source order), and the built-in `Exception`
# still catches any user member. `e` in `except E as e` is the message string.
@exception
struct DNSException:
    str message

@exception(DNSException)
struct NXDOMAIN:
    str message

@exception(DNSException)
struct ServFail:
    str message

def c0_main() -> int64:
    # 1. The family base catches a member.
    try:
        raise NXDOMAIN("no such domain")
    except DNSException as e:
        print("family caught:")
        print(e)

    # 2. A concrete clause placed before the base wins (first match in order).
    try:
        raise NXDOMAIN("nx again")
    except NXDOMAIN as e:
        print("concrete first:")
        print(e)
    except DNSException:
        print("UNREACHED base")

    # 3. A different member of the same family, caught by the shared base.
    try:
        raise ServFail("server failure")
    except DNSException as e:
        print("family caught 2:")
        print(e)

    # 4. The built-in `Exception` still catches a user member (its chain ends
    #    at Exception -> BaseException, the family edge notwithstanding).
    try:
        raise NXDOMAIN("via Exception")
    except Exception as e:
        print("exception caught:")
        print(e)

    return 0

# === case: exception_fields ===
# Golden fixture (#1432): a package-defined exception carries its declared
# fields across raise/catch. The catch binds the message string (unchanged from
# #1278, so `str(e)` / `print(e)` are identical), and `e.<field>` reads declared
# fields off the struct payload — a string, a non-string (int64), and an
# Optional — without parsing the diagnostic message. A message-only catch (via
# the built-in `Exception` base) still binds the message string.
@exception
struct TokenEndpointError:
    str message
    str error
    int64 status
    Optional[str] uri = None

def c1_main() -> int64:
    # 1. A typed catch reads the string + int64 fields, and `print(e)` (the
    #    message binding) is unchanged.
    try:
        raise TokenEndpointError("request refused", "invalid_client", 401)
    except TokenEndpointError as failure:
        print("typed caught:")
        print(failure.error)
        print(failure.status)
        print(failure)

    # 2. An Optional field supplied as `Some(...)` survives the boundary.
    try:
        raise TokenEndpointError(
            "refused",
            "invalid_grant",
            400,
            Optional.Some("see docs"),
        )
    except TokenEndpointError as e:
        if e.uri.is_some():
            print(e.uri.unwrap())

    # 3. The Optional field's declared `None` default is preserved when omitted.
    try:
        raise TokenEndpointError("refused", "invalid_client", 401)
    except TokenEndpointError as e:
        if e.uri.is_none():
            print("uri defaulted none")

    # 4. A message-only catch (built-in `Exception` base) still binds the
    #    message string — the fields are additive, never required to read `e`.
    try:
        raise TokenEndpointError("just a message", "server_error", 500)
    except Exception as e:
        print("message-only:")
        print(e)

    return 0

def main():
    print("== case: exception_family_catch ==")
    c0_main()
    print("== case: exception_fields ==")
    c1_main()
