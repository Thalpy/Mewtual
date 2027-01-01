"""Run two Chat V2 LAN acceptance commands with a private invitation pipe.

Pass the founder command (possibly ssh -T ...) followed by --joiner and
the joiner command. Both must be trusted. Do not run inside a shell that
logs pipe contents. Only test progress, never libtest stdout, is printed.
"""
import os
import re
import signal
import subprocess
import sys
import threading
import time


def records(stream, limit):
    """Skip whole oversized records, including any marker-like suffix."""
    while True:
        line = stream.readline(limit + 1)
        if not line:
            return
        if len(line) <= limit and line.endswith(b"\n"):
            yield line
        else:
            while line and not line.endswith(b"\n"):
                line = stream.readline(limit + 1)


def forward(source, dest, sent):
    # libtest prints banners and a partial test name before the invitation.
    # Never copy arbitrary output into the joiner, even on a failed run.
    with dest:
        for line in records(source, 1048600):
            match = re.fullmatch(rb"LAN_INVITE ([0-9a-fA-F]{2,1048574})\r?\n", line)
            if match and len(match[1]) % 2 == 0 and not sent.is_set():
                try:
                    dest.write(match[1] + b"\n")
                    dest.close()
                    sent.set()
                except BrokenPipeError:
                    return


# Match only the harness vocabulary. Arbitrary diagnostics can contain
# credentials even when they begin with a familiar progress prefix.
MARKER = re.compile(
    rb"LAN (?:vault mounted|roster ready|native description exchange complete|"
    rb"room left and vault closed|RTP packets received [0-9]{1,9} sent [0-9]{1,9}|"
    rb"dtlsState (?:new|connecting|connected|closed|failed)|"
    rb"dtlsCipher TLS_(?:ECDHE_(?:ECDSA|RSA)_WITH_)?AES_(?:128|256)_GCM_SHA(?:256|384)|"
    rb"srtpCipher (?:AES_CM_128_HMAC_SHA1_80|SRTP_AES128_CM_HMAC_SHA1_80|"
    rb"(?:SRTP_)?AEAD_AES_(?:128|256)_GCM)|"
    rb"audio (?:founder|joiner|endpoint failed at) (?:bootstrap|synthetic device|room|"
    rb"joining|waiting|connecting|connected|remote tone|remote acknowledgement|"
    rb"RTP growth|transport|draining|teardown|leave|complete))"
)


def progress(side, stream, closed):
    for record in records(stream, 256):
        line = record.removesuffix(b"\n").removesuffix(b"\r")
        if line == b"LAN room left and vault closed":
            closed.set()
        if MARKER.fullmatch(line):
            print(side, line.decode("ascii"), flush=True)


def windows_job():
    """A private non-inherited job. Closing its handle stops owned descendants."""
    import ctypes as c
    from ctypes import wintypes as w

    class Limits(c.Structure):
        _fields_ = [("user", c.c_int64), ("job", c.c_int64), ("flags", w.DWORD),
                    ("minimum", c.c_size_t), ("maximum", c.c_size_t), ("active", w.DWORD),
                    ("affinity", c.c_size_t), ("priority", w.DWORD), ("scheduling", w.DWORD)]

    class Extended(c.Structure):
        _fields_ = [("limits", Limits), ("io", c.c_uint64 * 6), ("memory", c.c_size_t * 4)]

    kernel = c.WinDLL("kernel32", use_last_error=True)
    kernel.CreateJobObjectW.restype = w.HANDLE
    handle = w.HANDLE(kernel.CreateJobObjectW(None, None))
    if not handle:
        raise c.WinError(c.get_last_error())
    info = Extended()
    info.limits.flags = 0x2000  # JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
    if not kernel.SetInformationJobObject(handle, 9, c.byref(info), c.sizeof(info)):
        error = c.WinError(c.get_last_error())
        kernel.CloseHandle(handle)
        raise error

    def attach(child):
        if not kernel.AssignProcessToJobObject(handle, w.HANDLE(int(child._handle))):
            raise c.WinError(c.get_last_error())

    return attach, lambda: kernel.CloseHandle(handle)


def run(founder, joiner, timeout=420):
    sent = threading.Event()
    closed = [threading.Event(), threading.Event()]
    children = []
    if os.name == "nt":
        attach, close_job = windows_job()

    stopped = False

    def stop_descendants():
        nonlocal stopped
        if stopped:
            return
        stopped = True
        if os.name == "nt":
            close_job()
        else:
            for child in children:
                try:
                    os.killpg(child.pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass

    def launch(command, **pipes):
        # The trusted native launchers start media only after exchanging the
        # invitation. Attach both before starting any invitation reader.
        child = subprocess.Popen(command, start_new_session=os.name != "nt", **pipes)
        children.append(child)
        if os.name == "nt":
            attach(child)
        return child

    try:
        client = launch(joiner, stdin=subprocess.PIPE, stdout=subprocess.DEVNULL,
                                  stderr=subprocess.PIPE)
        host = launch(founder, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                                stderr=subprocess.PIPE)
        readers = [
            threading.Thread(target=forward, args=(host.stdout, client.stdin, sent), daemon=True),
            threading.Thread(target=progress, args=("joiner", client.stderr, closed[0]), daemon=True),
            threading.Thread(target=progress, args=("founder", host.stderr, closed[1]), daemon=True),
        ]
        for reader in readers:
            reader.start()
        deadline = time.monotonic() + timeout
        def running(child):
            if os.name == "nt":
                return child.poll() is None
            # Leave the group leader waitable until group cleanup so the
            # OS cannot recycle its PID while the other endpoint is running.
            return os.waitid(os.P_PID, child.pid, os.WEXITED | os.WNOHANG | os.WNOWAIT) is None

        while any(running(child) for child in children):
            if time.monotonic() >= deadline:
                print("LAN acceptance timed out", file=sys.stderr)
                return 1
            time.sleep(0.2)
        for reader in readers:
            reader.join(timeout=2)
        # Both leaders have exited. Drain any remaining local descendants
        # before reaping either leader (and releasing its process group ID).
        stop_descendants()
        host.wait()
        client.wait()
        print("Exit codes (founder, joiner)", host.returncode, client.returncode)
        ok = sent.is_set() and all(event.is_set() for event in closed)
        return 0 if ok and host.returncode == client.returncode == 0 else 1
    finally:
        stop_descendants()
        for child in children:
            if child.poll() is None:
                child.kill()
            child.wait()
            for pipe in (child.stdin, child.stdout, child.stderr):
                if pipe is not None:
                    pipe.close()


if __name__ == "__main__":
    args = sys.argv[1:]
    if args.count("--joiner") != 1 or args[0] == "--joiner" or args[-1] == "--joiner":
        sys.exit("Expected founder command --joiner joiner command")
    split = args.index("--joiner")
    sys.exit(run(args[:split], args[split + 1:]))
