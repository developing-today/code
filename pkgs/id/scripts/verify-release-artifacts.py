#!/usr/bin/env python3
"""Read-only digest check of explicitly mapped staged release artifacts.

Usage: verify-release-artifacts.py [--receipt] MANIFEST PROFILE ARTIFACT=PATH [...]
This checks the declared bytes, not signatures, dependency discovery, runtime
compatibility or whether a release should be promoted. No manifest field is
used as a filesystem path. The optional receipt binds the exact manifest bytes;
it does not authorize promotion, activation, or independent trust decisions.
"""
import argparse
import errno
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import stat

MAX_MANIFEST = 64 * 1024
MAX_ARTIFACTS = 64
MAX_BYTES = 32 * 1024 * 1024
FORMAT = "id.release-artifacts.v1"


def unique_fields(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError("duplicate manifest field")
        result[key] = value
    return result


def open_regular(path):
    path = Path(path)
    flags = os.O_RDONLY
    if hasattr(os, "O_BINARY"):
        flags |= os.O_BINARY
    nofollow = hasattr(os, "O_NOFOLLOW")
    if nofollow:
        flags |= os.O_NOFOLLOW
    checked = None if nofollow else path.lstat()
    try:
        fd = os.open(path, flags)
    except OSError as exc:
        if exc.errno == errno.ELOOP:
            raise ValueError("inputs must be explicitly mapped regular local files") from exc
        raise
    try:
        opened = os.fstat(fd)
        if not stat.S_ISREG(opened.st_mode):
            raise ValueError("inputs must be explicitly mapped regular local files")
        if checked is not None and (checked.st_dev, checked.st_ino) != (opened.st_dev, opened.st_ino):
            raise ValueError("inputs must be explicitly mapped regular local files")
    except BaseException:
        os.close(fd)
        raise
    return os.fdopen(fd, "rb")


def readback(manifest_path, profile, mappings):
    with open_regular(manifest_path) as stream:
        raw = stream.read(MAX_MANIFEST + 1)
    if len(raw) > MAX_MANIFEST:
        raise ValueError("manifest exceeds 64 KiB")
    doc = json.loads(raw.decode("utf-8"), object_pairs_hook=unique_fields)
    if not isinstance(doc, dict) or set(doc) != {"format", "profile", "module", "dependencies"}:
        raise ValueError("invalid release artifact manifest")
    if doc["format"] != FORMAT or not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._-]{0,95}", profile):
        raise ValueError("expected v1 manifest and a named runtime profile")
    if doc["profile"] != profile:
        raise ValueError("runtime profile does not match")
    if not isinstance(doc["dependencies"], list) or len(doc["dependencies"]) >= MAX_ARTIFACTS:
        raise ValueError("expected a dependency list with at most 63 entries")

    declared = {}
    for row in [doc["module"], *doc["dependencies"]]:
        if not isinstance(row, dict) or set(row) != {"id", "sha256"}:
            raise ValueError("invalid declared artifact shape")
        name, digest = row["id"], row["sha256"]
        if (not isinstance(name, str) or not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._-]{0,95}", name)
                or not isinstance(digest, str) or not re.fullmatch(r"[0-9a-f]{64}", digest)
                or name in declared):
            raise ValueError("invalid or repeated artifact ID/digest")
        declared[name] = digest

    local = {}
    for text in mappings:
        name, separator, path = text.partition("=")
        if not separator or not path or name not in declared or name in local:
            raise ValueError("supply exactly one explicit path for every declared artifact")
        local[name] = path
    if local.keys() != declared.keys():
        raise ValueError("missing explicit artifact mapping")

    remaining = MAX_BYTES
    for name, expected in declared.items():
        digest = sha256()
        with open_regular(local[name]) as stream:
            while block := stream.read(min(65536, remaining + 1)):
                remaining -= len(block)
                if remaining < 0:
                    raise ValueError("combined artifact bytes exceed 32 MiB")
                digest.update(block)
        if digest.hexdigest() != expected:
            raise ValueError(f"artifact digest mismatch: {name}")
    return len(declared), sha256(raw).hexdigest(), MAX_BYTES - remaining


def verify(manifest_path, profile, mappings):
    return readback(manifest_path, profile, mappings)[0]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--receipt", action="store_true", help="include the exact manifest digest and checked byte count")
    parser.add_argument("manifest")
    parser.add_argument("profile")
    parser.add_argument("mapping", nargs="+")
    args = parser.parse_args()
    try:
        count, manifest_digest, checked_bytes = readback(args.manifest, args.profile, args.mapping)
    except (OSError, ValueError) as exc:
        parser.exit(2, f"{exc}\n")
    result = {"artifact_count": count, "profile": args.profile,
              "scope": "declared_digest_readback_only", "promoted": False}
    if args.receipt:
        result.update(receipt_format="id.release-artifact-readback.v1",
                      manifest_sha256=manifest_digest, checked_bytes=checked_bytes)
    print(json.dumps(result))


if __name__ == "__main__":
    main()
