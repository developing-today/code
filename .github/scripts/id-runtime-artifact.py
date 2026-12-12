#!/usr/bin/env python3
"""Package the id-lib Nix closure for artifact-only board-game participants.

Usage: id-runtime-artifact.py --output-dir DIR --source-sha FULL_SHA
Strict contract: exactly one of each option, no positionals or abbreviations;
parse and validate everything before subprocesses or writes. Existing output
is never overwritten. Nix builds only on the producer, never on consumers.
"""

import argparse
import gzip
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]


def _clean_path_text(value, what):
    if (
        not value
        or value != value.strip()
        or any(ord(ch) < 0x20 or ord(ch) == 0x7F for ch in value)
    ):
        raise ValueError(f"{what} must be a non-empty unpadded path")
    return value


def validate_store_path(value, what="store path"):
    """A Nix output/closure entry: one absolute, clean, non-root path.

    The store prefix is deliberately not pinned to /nix/store (relocated
    stores exist); what must never reach nix-store --export or the
    manifest is a blank, relative, option-like, padded, or forged entry.
    """
    _clean_path_text(value, what)
    path = Path(value)
    if (
        not path.is_absolute()
        or len(path.parts) < 3
        or path.name in ("", ".", "..")
        or any(ch.isspace() for ch in value)
        or value.endswith("/")
    ):
        raise ValueError(f"{what} is not a single absolute store path: {value!r}")
    return value


def validate_closure(closure, store):
    if not closure:
        raise ValueError("runtime closure is empty")
    for entry in closure:
        validate_store_path(entry, "closure path")
    if len(set(closure)) != len(closure):
        raise ValueError("runtime closure repeats a path")
    if store not in closure:
        raise ValueError("runtime closure does not contain its package root")
    return closure


def capture(*command):
    return subprocess.run(
        command, cwd=ROOT, check=True, text=True, stdout=subprocess.PIPE
    ).stdout.strip()


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--output-dir", required=True, action="append")
    parser.add_argument("--source-sha", required=True, action="append")
    argv = sys.argv[1:]
    if any(arg in ("-h", "--help") for arg in argv) and len(argv) != 1:
        parser.error("--help must be the only argument")
    args = parser.parse_args(argv)
    if len(args.output_dir) != 1 or len(args.source_sha) != 1:
        parser.error("each option must appear exactly once")
    sha = args.source_sha[0]
    if re.fullmatch(r"[0-9a-f]{40}", sha) is None:
        parser.error("--source-sha must be a full lowercase 40-character commit SHA")
    try:
        _clean_path_text(args.output_dir[0], "--output-dir")
    except ValueError as exc:
        parser.error(str(exc))
    output = Path(args.output_dir[0]).absolute()
    # lexists, not exists: a dangling symlink is an existing entry and
    # must never be replaced by the publish rename.
    if os.path.lexists(output):
        parser.error(f"--output-dir already exists: {output}")
    ancestor = output.parent
    while not os.path.lexists(ancestor):
        ancestor = ancestor.parent
    if not ancestor.is_dir():
        parser.error(f"--output-dir parent is not a directory: {ancestor}")
    if capture("git", "rev-parse", "HEAD") != sha:
        raise RuntimeError("source SHA differs from the producer checkout")
    store = capture(
        "nix",
        "build",
        "--no-link",
        "--print-out-paths",
        str(ROOT / "pkgs/id") + "#id-lib",
    )
    try:
        validate_store_path(store, "package output")
    except ValueError as exc:
        raise RuntimeError(str(exc)) from exc
    binary = str(Path(store) / "bin/id")
    for command in (("serve", "--help"), ("world", "join", "--help")):
        capture(binary, *command)
    closure = capture("nix-store", "--query", "--requisites", store).splitlines()
    try:
        validate_closure(closure, store)
    except ValueError as exc:
        raise RuntimeError(str(exc)) from exc
    # Stage privately; failed export/probes never publish a partial artifact.
    with tempfile.TemporaryDirectory(prefix="id-runtime-") as temporary:
        staged = Path(temporary)
        raw = staged / "runtime.closure"
        with raw.open("wb") as stream:
            subprocess.run(
                ["nix-store", "--export", *closure], check=True, stdout=stream
            )
        if raw.stat().st_size == 0:
            raise RuntimeError("empty runtime closure export")
        with (
            raw.open("rb") as source,
            (staged / "runtime.closure.gz").open("wb") as target,
        ):
            with gzip.GzipFile(fileobj=target, mode="wb", mtime=0) as compressed:
                shutil.copyfileobj(source, compressed)
        raw.unlink()
        (staged / "manifest.json").write_text(
            json.dumps(
                {
                    "source_sha": sha,
                    "store_path": store,
                    "package": "id-lib",
                    "system": "x86_64-linux",
                    "closure_paths": closure,
                },
                indent=2,
            )
            + "\n"
        )
        (staged / "INSTALL.txt").write_text(
            "Requires x86_64 Linux with Nix; run from the downloaded artifact directory.\n"
            "No source checkout, compiler or profile changes are needed.\n\n"
            "sha256sum --check SHA256SUMS\n"
            "gzip -dc runtime.closure.gz | nix-store --import\n"
            f"{binary} serve --help\n{binary} world join --help\n"
            "\nUse this exact executable with the separately downloaded game wasm.\n"
        )
        names = sorted(path.name for path in staged.iterdir())
        (staged / "SHA256SUMS").write_text(
            "".join(
                f"{hashlib.file_digest((staged / name).open('rb'), 'sha256').hexdigest()}  {name}\n"
                for name in names
            )
        )
        # Copy to a sibling staging directory, then atomically publish it.
        output.parent.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(
            prefix=".id-runtime-", dir=output.parent
        ) as sibling:
            package = Path(sibling) / "artifact"
            shutil.copytree(staged, package)
            if os.path.lexists(output):
                raise RuntimeError(
                    "output appeared while packaging; refusing overwrite"
                )
            package.rename(output)
    print(f"Packaged {store} at {sha}: {output}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
