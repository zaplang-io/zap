# shlex — POSIX shell quoting and splitting (zaplang-io/zap#2057, process epic
# #2058).
#
# A pure-Zap bundled module (D-0081 extension, as `tarfile` / `pathlib`):
# `import shlex` resolves it as a built-in, no `zap add`. It follows CPython's
# `shlex` module in POSIX mode:
#
#     import process
#     import shlex
#
#     process.run_shell("ls -l " + shlex.quote(name))   # safe for any name
#     shlex.split("cp 'a b' c")                          # ["cp", "a b", "c"]
#     shlex.join(["echo", "it's"])                       # "echo 'it'\"'\"'s'"
#
# `quote` makes one argument safe for `/bin/sh`: a string of only ASCII
# letters, digits and `@%+=:,./-_` passes unchanged, the empty string becomes
# `''`, and anything else is wrapped in single quotes (an embedded `'` closes
# the quote, adds `"'"`, and reopens it). `split` tokenizes like a POSIX shell
# without expansion: whitespace separates words, single quotes take everything
# literally, double quotes honour `\\` and `\"`, a backslash outside quotes
# escapes the next character, and `#` starts a comment only with
# `comments=True`. An unterminated quote raises ValueError("No closing
# quotation"); a trailing backslash raises ValueError("No escaped character").
# The non-POSIX mode (`posix=False`) and the `shlex` lexer class are not
# provided (docs/PYTHON_DIFFERENCES.md).


# Is `c` (one character) safe in an unquoted shell word: an ASCII letter, digit,
# `_`, or one of `@%+=:,./-` (CPython's `[\w@%+=:,./-]` under re.ASCII)?
def _safe_char(str c) -> bool:
    if c >= "a" and c <= "z":
        return True
    if c >= "A" and c <= "Z":
        return True
    if c >= "0" and c <= "9":
        return True
    return c == "_" or c == "@" or c == "%" or c == "+" or c == "=" or c == ":" or c == "," or c == "." or c == "/" or c == "-"


# Return a shell-escaped version of `s` (CPython's shlex.quote).
def quote(str s) -> str:
    if len(s) == 0:
        return "''"
    bool safe = True
    for ch in s:
        if not _safe_char(str(ch)):
            safe = False
            break
    if safe:
        return s
    return "'" + s.replace("'", "'\"'\"'") + "'"


# Concatenate the tokens of `split_command`, each quoted, with single spaces
# (CPython's shlex.join): the inverse of `split`.
def join(list[str] split_command) -> str:
    str out = ""
    bool first = True
    for arg in split_command:
        if not first:
            out = out + " "
        out = out + quote(arg)
        first = False
    return out


def _is_space(str c) -> bool:
    return c == " " or c == "\t" or c == "\r" or c == "\n"


# Split `s` into words using POSIX shell syntax (CPython's shlex.split with
# posix=True). With `comments`, a `#` outside a word or quote starts a comment
# that runs to the end of the line.
def split(str s, bool comments = False, bool posix = True) -> list[str]:
    if not posix:
        raise ValueError("shlex.split: only posix=True is supported")
    list[str] words = []
    str token = ""
    bool quoted = False
    # " " between words, "a" in a word, "'" / "\"" in quotes, "\\" after a
    # backslash (`escaped_from` is the state it returns to).
    str state = " "
    str escaped_from = "a"
    bool skip_line = False
    for ch in s:
        str c = str(ch)
        if skip_line:
            if c == "\n":
                skip_line = False
            continue
        if state == " ":
            if _is_space(c):
                continue
            if comments and c == "#":
                skip_line = True
                continue
            if c == "\\":
                escaped_from = "a"
                state = "\\"
                continue
            if c == "'" or c == "\"":
                quoted = True
                state = c
                continue
            token = c
            state = "a"
            continue
        if state == "a":
            if _is_space(c):
                words.append(token)
                token = ""
                quoted = False
                state = " "
                continue
            if comments and c == "#":
                words.append(token)
                token = ""
                quoted = False
                state = " "
                skip_line = True
                continue
            if c == "'" or c == "\"":
                quoted = True
                state = c
                continue
            if c == "\\":
                escaped_from = "a"
                state = "\\"
                continue
            token = token + c
            continue
        if state == "\\":
            # Inside double quotes a backslash escapes only `\` and `"`; before
            # any other character it stays.
            if escaped_from == "\"" and c != "\\" and c != "\"":
                token = token + "\\"
            token = token + c
            state = escaped_from
            continue
        # In quotes (`state` is the quote character).
        if c == state:
            state = "a"
            continue
        if state == "\"" and c == "\\":
            escaped_from = "\""
            state = "\\"
            continue
        token = token + c
    if state == "'" or state == "\"":
        raise ValueError("No closing quotation")
    if state == "\\":
        raise ValueError("No escaped character")
    if state == "a" and (len(token) > 0 or quoted):
        words.append(token)
    return words
