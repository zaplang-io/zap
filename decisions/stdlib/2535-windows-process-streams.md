---
title: Use overlapped subprocess pipes on Windows
status: accepted
date: 2026-12-22
issue: 2535
---

Windows uses byte-mode named pipes for subprocess capture. The parent's end is
overlapped and registered with the IOCP poller. The synchronous child end is
inherited through the explicit standard-handle list. The same engine backs
`Popen.communicate` and captured `run` calls, and drains output through EOF.
Each pipe has at most one operation in flight. A deadline or cancelled scope
cancels and drains pending I/O before its buffers can be released, accounting
for bytes transferred while cancellation races completion.

A registered wait on the process handle posts to IOCP. `Popen.wait` shares the
scheduler's deadline and cancellation machinery, and a timeout or cancellation
leaves the child running. A failed, cancelled, or timed-out `run` closes its
pipes and reaps the direct child. Windows retains the native exit code, and
`terminate` and `kill` both use exit code 1.

`process_group=0` selects a new Windows console group for console control
events. A targeted `CTRL_BREAK_EVENT` can reach that group on the same console.
`SIGINT` (`CTRL_C_EVENT`) is accepted for CPython parity but is not delivered: Windows ignores a CTRL+C addressed to a group, and a new group starts with CTRL+C disabled. `pass_fds`,
`start_new_session`, and joining an existing process group remain POSIX APIs.
The overlapped parent pipe cannot be passed as a synchronous Windows CRT
descriptor through `fileno()`. An ordinary file descriptor can still be used
for redirection.
