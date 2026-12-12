#!/usr/bin/env python3
"""Package one already-exported ID snapshot as a BagIt 1.0 directory."""

import argparse
import hashlib
import os
from pathlib import Path
import shutil

PAYLOAD_PATH = "data/snapshot"


def _path(value: object, name: str) -> Path:
    if not isinstance(value, (str, os.PathLike)):
        raise ValueError(f"expected a {name} path")
    text = os.fspath(value)
    if not isinstance(text, str) or not text or "\x00" in text:
        raise ValueError(f"expected a non-empty {name} path")
    try:
        encoded = text.encode("utf-8")
    except UnicodeEncodeError:
        raise ValueError(f"expected a non-empty {name} path") from None
    if len(encoded) > 4096:
        raise ValueError(f"expected a non-empty {name} path")
    return Path(text)


def write_bag(snapshot: Path, destination: Path) -> None:
    """Stream the exact input bytes into a new bag with both fixity manifests."""
    snapshot = _path(snapshot, "snapshot")
    destination = _path(destination, "destination")
    if not snapshot.is_file():
        raise ValueError(f"expected a snapshot file: {snapshot}")

    with snapshot.open("rb") as source:
        # Exclusive mkdir reserves the destination even for simultaneous exports.
        try:
            destination.mkdir(mode=0o700)
        except OSError:
            raise ValueError("expected a new destination directory") from None
        try:
            (destination / "data").mkdir()
            digests = (hashlib.sha256(), hashlib.sha512())
            with (destination / PAYLOAD_PATH).open("xb") as payload:
                while chunk := source.read(1024 * 1024):
                    payload.write(chunk)
                    for digest in digests:
                        digest.update(chunk)

            for digest in digests:
                manifest = destination / f"manifest-{digest.name}.txt"
                manifest.write_bytes(f"{digest.hexdigest()}  {PAYLOAD_PATH}\n".encode("ascii"))
            # Write the required declaration last so an interrupted copy lacks
            # the declaration that identifies a usable bag.
            (destination / "bagit.txt").write_bytes(
                b"BagIt-Version: 1.0\nTag-File-Character-Encoding: UTF-8\n"
            )
        except BaseException:
            shutil.rmtree(destination)
            raise


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("snapshot", type=Path, help="single snapshot already approved for export")
    parser.add_argument("destination", type=Path, help="new bag directory")
    args = parser.parse_args()
    try:
        write_bag(args.snapshot, args.destination)
    except (OSError, ValueError) as error:
        parser.exit(1, f"{parser.prog}: {error}\n")


if __name__ == "__main__":
    main()
