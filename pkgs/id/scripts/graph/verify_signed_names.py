"""Usage: verify_signed_names.py SIGNER VERIFIER. Uses two public test seeds only."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

# Public test vectors, used solely in the temporary directory.
KEYS = [
    (bytes(range(32)), "03a107bff3ce10be1d70dd18e74bc09967e4d6309ba50d5f1ddc8664125531b8"),
    (bytes(32), "3b6a27bcceb6a42d62a3a8d02a6f0d73653215771de243a63ac048a18b59da29"),
]


def verify(root, signer, verifier):
    if not isinstance(root, (str, os.PathLike)):
        raise ValueError("expected a root directory path")
    root = Path(os.fspath(root)) if isinstance(os.fspath(root), str) else None
    if root is None or not str(root) or "\0" in str(root):
        raise ValueError("expected a non-empty root directory path")
    try:
        root_bytes = str(root).encode("utf-8")
    except UnicodeEncodeError:
        raise ValueError("expected a non-empty root directory path") from None
    # Boundary (BE779): cap path lengths at 4096 bytes (as in
    # verify_local_model) and require an existing root directory, so
    # overlong/missing/file roots refuse with ValueError instead of
    # leaking OSError from the first write or subprocess call.
    if len(root_bytes) > 4096 or not root.is_dir():
        raise ValueError("expected an existing root directory path")
    for label, value in (("signer", signer), ("verifier", verifier)):
        if not isinstance(value, (str, os.PathLike)) \
                or not isinstance(os.fspath(value), str) \
                or not os.fspath(value) or "\0" in os.fspath(value):
            raise ValueError(f"expected a non-empty {label} path")
        try:
            value_bytes = os.fspath(value).encode("utf-8")
        except UnicodeEncodeError:
            raise ValueError(f"expected a non-empty {label} path") from None
        if len(value_bytes) > 4096:
            raise ValueError(f"expected a non-empty {label} path")
    signer, verifier = os.fspath(signer), os.fspath(verifier)

    def cli(device, *args, refused=False):
        try:
            process = subprocess.run(
                [sys.executable, str(Path(__file__).with_name("graph.py")), "--store",
                 root / device, *args], text=True, capture_output=True, timeout=60)
        except subprocess.TimeoutExpired:
            # Boundary (#24153): graph.py invokes external signer/
            # verifier binaries; a hung one must refuse with
            # ValueError, not block verification forever.
            raise ValueError("unexpected CLI result for " + args[0] + " (timed out after 60s)") from None
        if (process.returncode != 0) != refused or (refused and process.stdout):
            raise ValueError("unexpected CLI result for " + args[0] + " " + process.stderr)
        return process.stdout.strip()

    answers = []
    for n, (seed, owner) in enumerate(KEYS):
        path = root / str(n)
        path.write_text("client " + str(n))
        target = cli("sender", "add", path)
        path.write_text(json.dumps({owner: [{"layer": "apps", "bindings": {"chat": target}}]}))
        policy = cli("sender", "add", path, "--format", "json")
        key = root / ("key-" + str(n))
        key.touch(mode=0o600)
        key.write_bytes(seed)
        pin = cli("sender", "sign-names", policy, owner, "--signer", signer, "--key-file", key,
                  "--expires", str(int(time.time()) + 600))
        answers.append((owner, pin, target))

    snapshot = cli("sender", "publish", root / "bucket", "--full")
    cli("receiver", "pull", root / "bucket", snapshot, "--full")
    for n, (owner, pin, target) in enumerate(answers):
        result = cli("receiver", "resolve-signed", owner, pin, "chat", "--verifier", verifier)
        if result != target:
            raise ValueError("unexpected signed answer")
        cli("receiver", "resolve-signed", KEYS[1-n][1], pin, "chat",
            "--verifier", verifier, refused=True)
    print("Both signed answers verified on the second device. Both swapped owners refused.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("signer")
    parser.add_argument("verifier")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        verify(Path(tmp), args.signer, args.verifier)
