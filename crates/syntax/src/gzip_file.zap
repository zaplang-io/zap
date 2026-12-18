# GzipFile owns its codec. The path adapter owns a descriptor; borrowed
# GzipStream implementations keep ownership of their own resources.
interface GzipStream:
    def read(self, int64 n) -> bytes
    def write(self, bytes data) -> int64
    def flush(self)
    def seek(self, int64 offset, int64 whence) -> int64
    def seekable(self) -> bool

struct __GzipFd:
    int64 fd

    def read(self, int64 n) -> bytes:
        return os.read(self.fd, n)

    def write(self, bytes data) -> int64:
        return os.write(self.fd, data)

    def flush(self):
        # os.write has no userspace buffer to drain.
        pass

    def seek(self, int64 offset, int64 whence) -> int64:
        return os.lseek(self.fd, offset, whence)

    def seekable(self) -> bool:
        try:
            auto pos = os.lseek(self.fd, 0, os.SEEK_CUR)
            return True
        except OSError:
            return False

struct GzipFile:
    gzip.Codec _codec
    GzipStream _stream
    int64 _fd
    bool _writing
    bool _closed
    int64 _pos
    int64 _origin
    bytes _pending
    int64 _offset
    str name
    str mode

    def _check_open(self):
        if self._closed:
            raise ValueError("gzip: I/O operation on closed file")

    def _check_read(self):
        self._check_open()
        if self._writing:
            raise OSError("gzip: file is not open for reading")

    def _check_write(self):
        self._check_open()
        if not self._writing:
            raise OSError("gzip: file is not open for writing")

    def _pull(self) -> bool:
        if self._offset < len(self._pending):
            return True
        while not gzip._codec_done(self._codec):
            if gzip._codec_needs_input(self._codec):
                gzip._codec_feed(self._codec, self._stream.read(8192))
            self._pending = gzip._codec_read(self._codec, 8192)
            self._offset = 0
            if len(self._pending) != 0:
                return True
        return False

    def _consume(self, int64 n) -> bytes:
        auto begin = self._offset
        self._offset += n
        self._pos += n
        return self._pending[begin:self._offset]

    def read(self, int64 n = -1) -> bytes:
        self._check_read()
        if n == 0 or not self._pull():
            return b""
        auto available = len(self._pending) - self._offset
        if n >= 0 and n <= available:
            return self._consume(n)
        auto out = bytearray(self._consume(available))
        while (n < 0 or len(out) < n) and self._pull():
            available = len(self._pending) - self._offset
            auto take = available
            if n >= 0:
                take = min(take, n - len(out))
            out.extend(self._consume(take))
        return bytes(out)

    def readline(self, int64 limit = -1) -> bytes:
        self._check_read()
        auto out = bytearray()
        while (limit < 0 or len(out) < limit) and self._pull():
            auto end = len(self._pending)
            if limit >= 0:
                end = min(end, self._offset + (limit - len(out)))
            auto i = self._offset
            while i < end and self._pending[i] != 10:
                i += 1
            if i < end:
                out.extend(self._consume(i - self._offset + 1))
                break
            out.extend(self._consume(end - self._offset))
        return bytes(out)

    def read1(self, int64 n = -1) -> bytes:
        self._check_read()
        if n == 0 or not self._pull():
            return b""
        auto available = len(self._pending) - self._offset
        if n >= 0:
            available = min(n, available)
        return self._consume(available)

    def peek(self, int64 n = 0) -> bytes:
        self._check_read()
        if not self._pull():
            return b""
        return self._pending[self._offset:]

    def readinto(self, bytearray target) -> int64:
        auto data = self.read(len(target))
        for i in range(len(data)):
            target[i] = data[i]
        return len(data)

    def readlines(self, int64 hint = -1) -> list[bytes]:
        list[bytes] lines = []
        auto size = 0
        for line in self:
            lines.append(line)
            size += len(line)
            if hint > 0 and size > hint:
                break
        return lines

    def writelines(self, list[bytes] lines):
        self._check_write()
        for line in lines:
            self.write(line)

    def _skip(self, int64 target):
        while self._pos < target and self._pull():
            auto skipped = min(target - self._pos, len(self._pending) - self._offset)
            self._offset += skipped
            self._pos += skipped

    def seek(self, int64 offset, int64 whence = 0) -> int64:
        self._check_open()
        if whence == 2 and not self._writing:
            self._skip(9223372036854775807)
            whence = 1
        auto target = offset
        if whence == 1:
            if offset > 9223372036854775807 - self._pos:
                raise OverflowError("gzip: seek position exceeds int64")
            target = self._pos + offset
        elif whence != 0:
            raise ValueError("gzip: invalid whence")
        if self._writing:
            if target < self._pos:
                raise OSError("gzip: negative seek on a write stream")
            while self._pos < target:
                self.write(bytes(min(8192, target - self._pos)))
        else:
            target = max(0, target)
            if target < self._pos:
                if not self._stream.seekable():
                    raise OSError("gzip: wrapped stream cannot seek backward")
                self._stream.seek(self._origin, 0)
                gzip._codec_rewind(self._codec)
                self._pending = b""
                self._offset = 0
                self._pos = 0
            self._skip(target)
        return self._pos

    def tell(self) -> int64:
        self._check_open()
        return self._pos

    def readable(self) -> bool:
        self._check_open()
        return not self._writing

    def writable(self) -> bool:
        self._check_open()
        return self._writing

    def seekable(self) -> bool:
        self._check_open()
        return self._writing or self._stream.seekable()

    def _get_closed(self) -> bool:
        return self._closed

    def _get_mtime(self) -> Optional[int64]:
        auto stamp = gzip._codec_mtime(self._codec)
        if stamp < 0:
            return Optional.None
        return Optional.Some(stamp)

    def _get_member_name(self) -> str:
        return str(gzip._codec_member_name(self._codec), "latin-1")

    def _send(self, bytes data):
        auto sent = 0
        while sent < len(data):
            auto n = self._stream.write(data[sent:])
            if n <= 0 or n > len(data) - sent:
                raise OSError("gzip: source returned an invalid write count")
            sent += n

    def write(self, bytes data) -> int64:
        self._check_write()
        auto offset = 0
        while offset < len(data):
            auto end = min(offset + 8192, len(data))
            self._send(gzip._codec_write(self._codec, data[offset:end], 0))
            self._pos += end - offset
            offset = end
        return len(data)

    def flush(self):
        self._check_open()
        if self._writing:
            self._send(gzip._codec_write(self._codec, b"", 2))
            self._stream.flush()

    # Python's `close()` spelling (#2525); `close_()` remains an alias.
    def close(self):
        self.close_()

    def close_(self):
        if self._closed:
            return
        self._closed = True
        try:
            if self._writing:
                self._send(gzip._codec_write(self._codec, b"", 4))
                self._stream.flush()
        finally:
            gzip._codec_close(self._codec)
            if self._fd >= 0:
                os.close(self._fd)

    def __enter__(self) -> GzipFile:
        self._check_open()
        return self

    def __exit__(self):
        self.close_()

    def __iter__(self) -> GzipFile:
        self._check_read()
        return self

    def __next__(self) -> (bytes, bool):
        auto line = self.readline()
        return (line, len(line) != 0)

struct GzipTextFile:
    GzipFile _binary
    str _errors
    bool _universal

    # Consume one UTF-8 scalar (one character after newline translation).
    # The following non-continuation byte must survive malformed UTF-8.
    def _unit(self) -> bytes:
        auto first = self._binary.read(1)
        if first == b"":
            return first
        auto lead = first[0]
        if self._universal and lead == 13:
            if self._binary._pull() and self._binary._pending[self._binary._offset] == 10:
                self._binary.read(1)
            return b"\n"
        auto width = 1
        if lead >= 194 and lead <= 223:
            width = 2
        elif lead >= 224 and lead <= 239:
            width = 3
        elif lead >= 240 and lead <= 244:
            width = 4
        while len(first) < width and self._binary._pull():
            auto next = self._binary._pending[self._binary._offset]
            if next < 128 or next > 191:
                break
            # These second-byte restrictions make a malformed prefix consume
            # exactly what the standard decoder would consume.
            if len(first) == 1 and (lead == 224 and next < 160 or lead == 237 and next >= 160 or lead == 240 and next < 144 or lead == 244 and next >= 144):
                break
            first = first + self._binary.read(1)
        return first

    def read(self, int64 n = -1) -> str:
        self._binary._check_read()
        if n < 0:
            auto text = str(self._binary.read(), "utf-8", self._errors)
            if self._universal:
                return text.replace("\r\n", "\n").replace("\r", "\n")
            return text
        auto out = bytearray()
        auto count = 0
        while count < n:
            auto unit = self._unit()
            if unit == b"":
                break
            auto decoded = str(unit, "utf-8", self._errors)
            count += len(decoded)
            out.extend(bytes(decoded))
        return str(bytes(out), "utf-8")

    def readline(self, int64 limit = -1) -> str:
        self._binary._check_read()
        if limit < 0 and not self._universal:
            return str(self._binary.readline(), "utf-8", self._errors)
        auto out = bytearray()
        auto count = 0
        while limit < 0 or count < limit:
            auto unit = self._unit()
            if unit == b"":
                break
            auto decoded = str(unit, "utf-8", self._errors)
            count += len(decoded)
            out.extend(bytes(decoded))
            if unit == b"\n":
                break
        return str(bytes(out), "utf-8")

    def write(self, str data) -> int64:
        self._binary.write(bytes(data))
        return len(data)

    def flush(self):
        self._binary.flush()

    # Python's `close()` spelling (#2525); `close_()` remains an alias.
    def close(self):
        self.close_()

    def close_(self):
        self._binary.close_()

    def __enter__(self) -> GzipTextFile:
        self._binary._check_open()
        return self

    def __exit__(self):
        self.close_()

    def __iter__(self) -> GzipTextFile:
        self._binary._check_read()
        return self

    def __next__(self) -> (str, bool):
        auto line = self.readline()
        return (line, len(line) != 0)

def __gzip_binary_mode(str mode) -> str:
    if mode == "r" or mode == "rb":
        return "rb"
    if mode == "w" or mode == "wb":
        return "wb"
    if mode == "x" or mode == "xb":
        return "xb"
    if mode == "a" or mode == "ab":
        return "ab"
    raise ValueError("gzip: expected mode r, w, x, a or their binary forms")

def __gzip_make(
    GzipStream stream,
    str filename,
    str mode,
    int64 fd,
    gzip.Codec codec,
    int64 origin,
) -> GzipFile:
    return GzipFile(
        _codec=codec,
        _stream=stream,
        _fd=fd,
        _writing=mode != "rb",
        _closed=False,
        _pos=0,
        _origin=origin,
        _pending=b"",
        _offset=0,
        name=filename,
        mode=mode,
    )

def __gzip_path(
    str filename,
    str requested_mode,
    int64 level,
    int64 mtime,
    bool now,
) -> GzipFile:
    auto mode = __gzip_binary_mode(requested_mode)
    auto flags = os.O_RDONLY
    if mode == "wb":
        flags = os.O_WRONLY | os.O_CREAT | os.O_TRUNC
    elif mode == "xb":
        flags = os.O_WRONLY | os.O_CREAT | os.O_EXCL
    elif mode == "ab":
        flags = os.O_WRONLY | os.O_CREAT | os.O_APPEND
    auto codec = gzip._codec_new(mode != "rb", level, filename, mtime, now)
    auto fd = os.open(filename, flags, 438)
    return __gzip_make(__GzipFd(fd=fd), filename, mode, fd, codec, 0)

def __gzip_stream(
    GzipStream stream,
    str filename,
    str requested_mode,
    int64 level,
    int64 mtime,
    bool now,
) -> GzipFile:
    auto mode = __gzip_binary_mode(requested_mode)
    auto origin = 0
    if mode == "rb" and stream.seekable():
        origin = stream.seek(0, 1)
    auto codec = gzip._codec_new(mode != "rb", level, filename, mtime, now)
    return __gzip_make(stream, filename, mode, -1, codec, origin)

def __gzip_text(GzipFile binary, str errors, str newline) -> GzipTextFile:
    return GzipTextFile(
        _binary=binary,
        _errors=errors,
        _universal=newline == "universal",
    )

def __gzip_check_text_options(str encoding, str errors, str newline):
    if encoding != "utf-8" and encoding != "utf8" and encoding != "UTF-8":
        raise ValueError("gzip: text encoding must be UTF-8")
    if errors != "strict" and errors != "ignore" and errors != "replace":
        raise ValueError("gzip: unsupported text error policy")
    if newline != "universal" and newline != "\n":
        raise ValueError("gzip: newline must be None or LF")

def __gzip_text_path(
    str filename,
    str mode,
    int64 level,
    str encoding,
    str errors,
    str newline,
) -> GzipTextFile:
    __gzip_check_text_options(encoding, errors, newline)
    return __gzip_text(__gzip_path(filename, mode, level, 0, True), errors, newline)

def __gzip_text_stream(
    GzipStream stream,
    str mode,
    int64 level,
    str encoding,
    str errors,
    str newline,
) -> GzipTextFile:
    __gzip_check_text_options(encoding, errors, newline)
    return __gzip_text(__gzip_stream(stream, "", mode, level, 0, True), errors, newline)
