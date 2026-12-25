#!/usr/bin/env python3
"""Compare captured local evidence for one Explorer/Launchpad release.

This is a readback check, not a source of trusted observations or a publisher.
A mutable alias is diagnostic only. Production configuration is untouched.
"""
import argparse
import json
from pathlib import Path
import re
import stat


COMMIT = r"[0-9a-f]{40}"
DIGEST = r"sha256:[0-9a-f]{64}"
IMAGE_REF = rf"[A-Za-z0-9][A-Za-z0-9._:/-]{{0,510}}@({DIGEST})"
MAX_BYTES = 4096
REQUIRED = {"worker_revision", "image_revision", "image_ref", "catalog_revision", "catalog_digest"}


def unique_fields(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError("duplicate evidence field")
        result[key] = value
    return result


def matches(pattern, value):
    return isinstance(value, str) and re.fullmatch(pattern, value)


def inspect(expected_sha, expected_image, expected_catalog, observed):
    if not matches(COMMIT, expected_sha) or any(
        not matches(DIGEST, item) for item in (expected_image, expected_catalog)
    ):
        raise ValueError("expected full source commit and sha256 digests")
    if (not isinstance(observed, dict) or not REQUIRED <= observed.keys()
            or observed.keys() - (REQUIRED | {"mutable_alias_digest"})):
        raise ValueError("invalid or incomplete release readback")
    for name in ("worker_revision", "image_revision", "catalog_revision"):
        if not matches(COMMIT, observed[name]):
            raise ValueError(f"expected a complete source commit in {name}")
    pinned = matches(IMAGE_REF, observed["image_ref"])
    if not pinned or not matches(DIGEST, observed["catalog_digest"]):
        raise ValueError("readback must include a digest-pinned image and a catalog digest")
    alias = observed.get("mutable_alias_digest")
    if "mutable_alias_digest" in observed and not matches(DIGEST, alias):
        raise ValueError("invalid mutable alias digest")
    checks = {
        "worker_revision": observed["worker_revision"] == expected_sha,
        "image_revision": observed["image_revision"] == expected_sha,
        "image_digest": pinned.group(1) == expected_image,
        "catalog_revision": observed["catalog_revision"] == expected_sha,
        "catalog_digest": observed["catalog_digest"] == expected_catalog,
    }
    return {"match": all(checks.values()), "checks": checks,
            "alias_matches_pinned_image": None if alias is None else alias == pinned.group(1),
            "scope": "supplied_readback_only"}


def nonempty_path(raw):
    if not raw or not raw.strip() or "\x00" in raw:
        raise argparse.ArgumentTypeError("readback path must not be empty")
    return Path(raw)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("source_commit")
    parser.add_argument("image_digest")
    parser.add_argument("catalog_digest")
    parser.add_argument("readback", type=nonempty_path)
    args = parser.parse_args(argv)
    try:
        if not stat.S_ISREG(args.readback.lstat().st_mode):
            raise ValueError("readback must be a regular local file")
        with args.readback.open("rb") as stream:
            raw = stream.read(MAX_BYTES + 1)
        if len(raw) > MAX_BYTES:
            raise ValueError("readback exceeded the byte limit")
        observed = json.loads(raw.decode("utf-8"), object_pairs_hook=unique_fields)
        report = inspect(args.source_commit, args.image_digest, args.catalog_digest, observed)
    except (OSError, ValueError) as exc:
        parser.exit(2, f"{exc}\n")
    print(json.dumps(report, sort_keys=True))
    if not report["match"]:
        parser.exit(1)


if __name__ == "__main__":
    main()
