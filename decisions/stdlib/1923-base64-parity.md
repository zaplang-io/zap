# Base-N codecs and Python parity (#1923)

## Decoder policies

The existing `base64.decode(data)`, `base64.urlsafe_decode(data)`, and
`crypto.b64url_decode(s)` support completely unpadded input. They skip ASCII
space, tab, CR and LF. Reject a one-digit final group, short explicit padding,
misplaced padding and data after padding with `ValueError`. The standard
decoder accepts the RFC 4648 standard alphabet. The URL-safe and crypto
decoders accept both alphabets for compatibility with existing callers. JSON
byte fields keep the padded standard alphabet on the wire.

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
