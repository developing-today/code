#!/usr/bin/env python3
"""Verify committed Cargo locks against their workspace manifests, offline.

Usage: check-cargo-lockfiles-frozen.py --manifest-path Cargo.toml [--manifest-path Cargo.toml ...]
Arguments: one or more explicit workspace manifests; no positional arguments.

Every input is parsed and validated before Cargo runs. `cargo metadata
--frozen` is read-only with respect to Cargo.lock (`--locked`) and cannot
access the network (`--offline`).
"""

from __future__ import annotations

import argparse
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys


def parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(allow_abbrev=False)
    parser.add_argument(
        "--manifest-path",
        action="append",
        required=True,
        metavar="CARGO_TOML",
        help="workspace manifest with a committed Cargo.lock (repeatable)",
    )
    args = parser.parse_args(argv)
    for manifest in args.manifest_path:
        if (
            not manifest
            or manifest.startswith("-")
            or "\n" in manifest
            or "\r" in manifest
        ):
            parser.error(f"invalid manifest path: {manifest!r}")
        path = Path(manifest)
        if not path.is_file():
            parser.error(f"manifest does not exist: {manifest!r}")
        if not (path.parent / "Cargo.lock").is_file():
            parser.error(f"committed Cargo.lock is missing beside: {manifest!r}")
    return args


def main(argv: list[str] | None = None) -> int:
    args = parse_args(sys.argv[1:] if argv is None else argv)
    cargo = shutil.which("cargo")
    if cargo is None:
        print("cargo lockfile guard: cargo is not on PATH", file=sys.stderr)
        return 1

    env = {**os.environ, "CARGO_NET_OFFLINE": "true", "CARGO_TERM_COLOR": "never"}
    failed = False
    for manifest in args.manifest_path:
        result = subprocess.run(
            [
                cargo,
                "metadata",
                "--frozen",
                "--format-version",
                "1",
                "--manifest-path",
                manifest,
            ],
            env=env,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.PIPE,
            text=True,
            check=False,
        )
        if result.returncode == 0:
            print(f"cargo lockfile guard: OK — {manifest}")
            continue
        print(result.stderr, end="", file=sys.stderr)
        if re.search(
            r"lock file .*needs to be updated|cannot update the lock file|--locked was passed",
            result.stderr,
        ):
            message = f"{manifest} has a stale Cargo.lock; update the manifest and lock intentionally"
        else:
            message = (
                f"{manifest} could not be resolved offline; ensure the exact locked package sources "
                "and registry metadata are cached or vendored. This is not, by itself, evidence of lock drift."
            )
        print(f"::error::cargo lockfile guard: {message}", file=sys.stderr)
        failed = True
    return 1 if failed else 0


if __name__ == "__main__":
    raise SystemExit(main())
