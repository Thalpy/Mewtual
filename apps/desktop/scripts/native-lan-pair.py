"""Run two Chat V2 LAN acceptance commands with a private invitation pipe.

Pass the founder command (possibly ssh -T ...) followed by --joiner and
the joiner command. Both must be trusted. Do not run inside a shell that
logs pipe contents. Only test progress, never libtest stdout, is printed.
"""
import re
import subprocess
import sys
import threading
import time


def forward(source, dest, sent):
    # libtest prints banners and a partial test name before the invitation.
    # Never copy arbitrary output into the joiner, even on a failed run.
    with dest:
        for line in source:
            match = re.fullmatch(rb"LAN_INVITE ([0-9a-fA-F]{2,1048574})\r?\n", line)
            if match and len(match[1]) % 2 == 0 and not sent.is_set():
                try:
                    dest.write(match[1] + b"\n")
                    dest.close()
                    sent.set()
                except BrokenPipeError:
                    return


def progress(side, stream, closed):
    for line in stream:
        # Native logs can contain peer addresses, identities and SDP.
        # The endpoint emits a separate small set of synthetic test markers.
        if line.strip() == b"LAN room left and vault closed":
            closed.set()
        if re.fullmatch(rb"LAN (?:vault |roster |native |room |audio |RTP |transport |dtlsState |dtlsCipher |srtpCipher |DTLS |WebRTC )[a-zA-Z0-9_ .,:=()/+-]{1,180}\r?\n", line):
            print(side, line.decode("ascii").strip(), flush=True)


def run(founder, joiner):
    sent = threading.Event()
    closed = [threading.Event(), threading.Event()]
    children = []
    try:
        client = subprocess.Popen(joiner, stdin=subprocess.PIPE, stdout=subprocess.DEVNULL,
                                  stderr=subprocess.PIPE)
        children.append(client)
        host = subprocess.Popen(founder, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                                stderr=subprocess.PIPE)
        children.append(host)
        readers = [
            threading.Thread(target=forward, args=(host.stdout, client.stdin, sent), daemon=True),
            threading.Thread(target=progress, args=("joiner", client.stderr, closed[0]), daemon=True),
            threading.Thread(target=progress, args=("founder", host.stderr, closed[1]), daemon=True),
        ]
        for reader in readers:
            reader.start()
        deadline = time.monotonic() + 350
        while any(child.poll() is None for child in children):
            if time.monotonic() >= deadline:
                print("LAN acceptance timed out", file=sys.stderr)
                return 1
            time.sleep(0.2)
        for reader in readers:
            reader.join(timeout=2)
        print("Exit codes (founder, joiner)", host.returncode, client.returncode)
        ok = sent.is_set() and all(event.is_set() for event in closed)
        return 0 if ok and host.returncode == client.returncode == 0 else 1
    finally:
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
