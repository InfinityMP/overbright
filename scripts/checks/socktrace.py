#!/usr/bin/env python3
"""The socket tracer (online_off.sh, online_two_hosts.sh socket-trace): every socket and socketpair system call of a
program, its threads and its children, one SOCKETCALL line per call. Run: socktrace.py PROGRAM ARGS...

A seccomp filter (no root, no ptrace) hands each socket/socketpair call to this supervisor through a seccomp user
notification before the kernel runs it; the supervisor prints the line and lets the call go on unchanged. The filter
is set in the child before it becomes PROGRAM and is inherited by every thread and child process, so no call can pass
unseen; a call in a foreign ABI (x32, 32-bit int 0x80) is reported as a call too. Unlike gdb's syscall catchpoints
nothing here reads the registers of a thread that may already be gone, so a many-threaded program's exit cannot cut
the trace short (gdb then stopped with "Couldn't get registers: No such process" and never saw the end).

Output: SOCKETCALL lines, then "SOCKTRACE: exited normally" when PROGRAM exited with 0 (the line the checks look for),
else "SOCKTRACE: exited with code N" / "SOCKTRACE: killed by signal N". Exit status: PROGRAM's (128+N on a signal).
On SIGTERM/SIGINT/SIGHUP (a timeout) PROGRAM is killed with it.
"""
import ctypes
import os
import select
import signal
import socket
import struct
import sys

LIBC = ctypes.CDLL(None, use_errno=True)
LIBC.syscall.restype = ctypes.c_long
LIBC.ioctl.argtypes = [ctypes.c_int, ctypes.c_ulong, ctypes.c_void_p]

NR_SECCOMP = 317
SECCOMP_SET_MODE_FILTER, SECCOMP_GET_NOTIF_SIZES = 1, 3
SECCOMP_FILTER_FLAG_NEW_LISTENER = 1 << 3
SECCOMP_RET_ALLOW, SECCOMP_RET_USER_NOTIF = 0x7FFF0000, 0x7FC00000
SECCOMP_USER_NOTIF_FLAG_CONTINUE = 1
PR_SET_PDEATHSIG, PR_SET_NO_NEW_PRIVS = 1, 38
AUDIT_ARCH_X86_64 = 0xC000003E
X32 = 0x40000000
NAMES = {41: "socket", 53: "socketpair", X32 | 41: "socket(x32)", X32 | 53: "socketpair(x32)"}


def die(msg):
    sys.stderr.write("socktrace: %s\n" % msg)
    sys.exit(97)


def check(rc, what):
    if rc < 0:
        e = ctypes.get_errno()
        die("%s failed: %s" % (what, os.strerror(e)))
    return rc


class SockFilter(ctypes.Structure):
    _fields_ = [("code", ctypes.c_uint16), ("jt", ctypes.c_uint8), ("jf", ctypes.c_uint8), ("k", ctypes.c_uint32)]


class SockFprog(ctypes.Structure):
    _fields_ = [("len", ctypes.c_ushort), ("filter", ctypes.POINTER(SockFilter))]


def program():
    ld, jeq, ret = 0x20, 0x15, 0x06  # BPF_LD|BPF_W|BPF_ABS, BPF_JMP|BPF_JEQ|BPF_K, BPF_RET|BPF_K
    ins = [
        (ld, 0, 0, 4),                       # 0: arch
        (jeq, 0, 6, AUDIT_ARCH_X86_64),      # 1: a foreign arch → 8 (reported)
        (ld, 0, 0, 0),                       # 2: nr
        (jeq, 4, 0, 41),                     # 3: socket → 8
        (jeq, 3, 0, 53),                     # 4: socketpair → 8
        (jeq, 2, 0, X32 | 41),               # 5
        (jeq, 1, 0, X32 | 53),               # 6
        (ret, 0, 0, SECCOMP_RET_ALLOW),      # 7
        (ret, 0, 0, SECCOMP_RET_USER_NOTIF),  # 8
    ]
    arr = (SockFilter * len(ins))(*[SockFilter(*i) for i in ins])
    return arr, SockFprog(len(ins), arr)


def iowr(nr, size):
    return (3 << 30) | (size << 16) | (ord("!") << 8) | nr


def main():
    argv = sys.argv[1:]
    if not argv:
        die("usage: socktrace.py PROGRAM ARGS...")
    sizes = (ctypes.c_uint16 * 3)()
    check(LIBC.syscall(NR_SECCOMP, SECCOMP_GET_NOTIF_SIZES, 0, ctypes.byref(sizes)), "seccomp(GET_NOTIF_SIZES)")
    notif_size, resp_size = sizes[0], sizes[1]
    recv_nr, send_nr = iowr(0, notif_size), iowr(1, resp_size)
    arr, prog = program()
    # The channel for the listener fd is made before any filter exists, so it is not traced.
    parent_end, child_end = socket.socketpair(socket.AF_UNIX, socket.SOCK_STREAM)
    ppid = os.getpid()
    pid = os.fork()
    if pid == 0:
        try:
            parent_end.close()
            check(LIBC.prctl(PR_SET_PDEATHSIG, signal.SIGKILL, 0, 0, 0), "prctl(PDEATHSIG)")
            if os.getppid() != ppid:
                os._exit(97)
            check(LIBC.prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0), "prctl(NO_NEW_PRIVS)")
            fd = check(LIBC.syscall(NR_SECCOMP, SECCOMP_SET_MODE_FILTER, SECCOMP_FILTER_FLAG_NEW_LISTENER,
                                    ctypes.byref(prog)), "seccomp(SET_MODE_FILTER)")
            socket.send_fds(child_end, [b"L"], [fd])
            os.close(fd)
            child_end.recv(1)  # the supervisor holds the listener: go
            child_end.close()
            os.execvp(argv[0], argv)
        except SystemExit as e:
            os._exit(e.code if isinstance(e.code, int) else 97)
        except BaseException as e:  # noqa: BLE001 — any failure before exec ends the child
            sys.stderr.write("socktrace: cannot start %s: %s\n" % (argv[0], e))
            os._exit(97)
    child_end.close()

    def forward(sig, _frame):
        try:
            os.kill(pid, sig)
        except ProcessLookupError:
            pass
    for s in (signal.SIGTERM, signal.SIGINT, signal.SIGHUP):
        signal.signal(s, forward)

    try:
        _, fds, _, _ = socket.recv_fds(parent_end, 1, 1)
    except OSError:
        fds = []
    if not fds:
        _, st = os.waitpid(pid, 0)
        die("the child did not hand over the seccomp listener (status %d)" % st)
    lfd = fds[0]
    parent_end.send(b"g")
    parent_end.close()

    nbuf = ctypes.create_string_buffer(notif_size)
    rbuf = ctypes.create_string_buffer(resp_size)
    poll = select.poll()
    poll.register(lfd, select.POLLIN)
    while True:
        try:
            ev = poll.poll()
        except InterruptedError:
            continue
        if not ev:
            continue
        mask = ev[0][1]
        if mask & select.POLLIN:
            ctypes.memset(nbuf, 0, notif_size)
            if LIBC.ioctl(lfd, recv_nr, nbuf) < 0:
                continue  # EINTR, or the caller died before its call was read (ENOENT): nothing ran
            nid, _tid, _fl, nr, arch, _ip = struct.unpack_from("=QIIiIQ", nbuf.raw, 0)
            a0 = struct.unpack_from("=Q", nbuf.raw, 32)[0]
            if arch != AUDIT_ARCH_X86_64:
                line = "SOCKETCALL foreign-arch arch=0x%x nr=%d" % (arch, nr)
            else:
                line = "SOCKETCALL %s domain=%d" % (NAMES.get(nr, "nr%d" % nr), a0 & 0xFFFFFFFF)
            print(line, flush=True)
            ctypes.memset(rbuf, 0, resp_size)
            struct.pack_into("=QqiI", rbuf, 0, nid, 0, 0, SECCOMP_USER_NOTIF_FLAG_CONTINUE)
            LIBC.ioctl(lfd, send_nr, rbuf)  # fails only if the caller is gone meanwhile
            continue
        if mask & (select.POLLHUP | select.POLLERR):
            break  # every task under the filter is gone
    os.close(lfd)
    while True:
        try:
            _, st = os.waitpid(pid, 0)
            break
        except InterruptedError:
            continue
    if os.WIFEXITED(st):
        code = os.WEXITSTATUS(st)
        print("SOCKTRACE: exited normally" if code == 0 else "SOCKTRACE: exited with code %d" % code, flush=True)
        sys.exit(code)
    sig = os.WTERMSIG(st)
    print("SOCKTRACE: killed by signal %d" % sig, flush=True)
    sys.exit(128 + sig)


if __name__ == "__main__":
    main()
