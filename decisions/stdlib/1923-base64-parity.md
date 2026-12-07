---
title: Base-N codecs and Python parity
status: Accepted
issue: 1923
pr: 2340
date: 2026-12-07
domain: stdlib
supersedes: D-0056 and D-0133 (Base64 and hex decode error contracts)
superseded-by:
---

# Base-N codecs and Python parity (#1923)

## Decoder policies

The existing `base64.decode(data)`, `base64.urlsafe_decode(data)`, and
`crypto.b64url_decode(s)` support completely unpadded input. They skip ASCII
space, tab, CR and LF. Reject a one-digit final group, short explicit padding,
misplaced padding and data after padding with `ValueError`. The standard
decoder accepts the RFC 4648 standard alphabet. The URL-safe and crypto
decoders accept both alphabets for compatibility with existing callers. JSON
byte fields keep the padded standard alphabet on the wire.

The shared byte-input error helper raises `ValueError` for malformed Base64
and hex, out-of-range elements in `bytes([...])`, and invalid UTF-8 in the
runtime's direct bytes-to-text conversion helper. Explicit UTF-8 decoding and
bytes translation already have their own `ValueError` paths. The affected
errors are still caught by `except Exception`.

Use the Python 3.13 decoder defaults for `b64decode`. It accepts padded
standard input and discards non-alphabet octets by default. `validate=True`
rejects those octets, including whitespace, and rejects extra or misplaced
padding and trailing data. A partial final group requires complete padding in
both modes. Validated decoding checks the syntax of the input and accepts
unused nonzero pad bits as Python 3.13 does.

`b64encode` and `b64decode` accept two alternative bytes for `+` and `/`;
`None` selects the standard pair. The alternative pair is passed as bytes in
Zap. The Python decoder also permits the pair as ASCII text. Encoded input
passed as `str` must contain only ASCII, while `bytes` input can contain any
octet subject to the selected validation policy.

## Python names and legacy names

Python-named encoders accept Zap `bytes` and return `bytes`. Their decoders
accept ASCII `str` or `bytes`, except `decodebytes`, which also requires
`bytes`. Match the Python 3.13 names, including the standard and URL-safe
wrappers and the MIME pair. `encodebytes` wraps every 76 columns and ends
each nonempty line with LF.

Keep the existing Zap short names and their types. `encode(data)` and
`decode(data)` continue to operate in memory. Python's legacy file-object
functions are out of scope, as are the Python 3.15 Base64 `padded=` and
`wrapcol=` options. The existing `_nopad` encoders and short decoders cover
explicitly unpadded workflows.

## Base16 and Base32

Include the RFC 4648 uppercase Base16, Base32 and Base32hex codecs. Case-fold
only by request. Standard Base32 can translate `0` to `O` and `1` to the
caller's one-byte `map01` value. Require complete Base32 padding and keep the
Python 3.13 acceptance of nonzero unused pad bits. Base32hex treats `0` and
`1` as ordinary digits. Python 3.15's extended Base32 options remain outside
this API.

## Ascii85, Base85 and Z85

Include all three families. Ascii85 supports zero and space shorthands,
wrapping, explicit padding, Adobe framing and an optional ignore set for
decoding. The default set is space, tab, LF, CR and vertical tab. Match
Python's keyword-only Ascii85 options. Git Base85 supports explicit zero
padding and Z85 uses the ZeroMQ alphabet with Python's short-group extension.
Each Base85-family function names its data parameter `b`, including Z85.
Reject a one-character final group in all three decoders, following Python
3.15. Reject invalid digits and groups that overflow 32 bits. The Python 3.15
Base85-family `canonical=` and additional `ignorechars=` options are deferred.

Run the portable C codec tests on the host compiler and reuse the merged
I/O and data golden for compiler and runtime coverage. These codecs require
no platform-specific libraries or CPU instructions.
