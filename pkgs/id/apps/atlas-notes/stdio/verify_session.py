#!/usr/bin/env python3
"""Exercise the shipped terminal entry point with real terminal I/O against a running notebook service."""

import argparse
import os
from pathlib import Path
import pty
import select
import subprocess
import sys
import time


def read_prompt(master, timeout=20):
    data = bytearray()
    deadline = time.monotonic() + timeout
    while not data.endswith(b"> "):
        remaining = deadline - time.monotonic()
        if remaining <= 0 or not select.select([master], [], [], remaining)[0]:
            raise TimeoutError(f"No terminal prompt after {bytes(data)!r}")
        chunk = os.read(master, 4096)
        if not chunk:
            raise RuntimeError(f"Terminal exited before its prompt: {bytes(data)!r}")
        data.extend(chunk)
    return data.decode().replace("\r\n", "\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", required=True, type=int)
    parser.add_argument("--binary", type=Path, help="installed id-atlas-notes binary")
    args = parser.parse_args()
    master, slave = pty.openpty()
    if args.binary:
        command = [str(args.binary.resolve()), "text"]
    else:
        command = [sys.executable, str(Path(__file__).with_name("main.py"))]
    command.extend(["--port", str(args.port)])
    output = []
    with subprocess.Popen(command, stdin=slave, stdout=slave, stderr=slave) as terminal:
        os.close(slave)
        try:
            output.append(read_prompt(master))
            for command, checks in [
                ("publish", ["Created note-a@r2 and note-b@r1"]),
                ("search orchard", ["1. note-a @ r2 (score ", "Reader:", "Generation:"]),
                ("inspect 1", ["Source: note-a @ r2", "Publication: pub-a2",
                               "Matched terms: orchard", "Permitted one-hop links:"]),
                ("open 1", ["Opened: note-a @ r2", "The orchard ledger records spring grafts."]),
                ("search quasarzz", ["No matches."]),
                ("open 1", ["Choose a numbered result from the latest search."]),
            ]:
                os.write(master, (command + "\n").encode())
                received = read_prompt(master)
                output.append(received)
                for expected in checks:
                    if expected not in received:
                        raise AssertionError(f"{command!r} omitted {expected!r}: {received!r}")
            os.write(master, b"quit\n")
            if terminal.wait(timeout=10) != 0:
                raise RuntimeError("Terminal exited unsuccessfully")
            print("".join(output) + "quit")
        finally:
            if terminal.poll() is None:
                terminal.kill()
            os.close(master)


if __name__ == "__main__":
    main()
