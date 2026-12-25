#!/usr/bin/env python3
"""Voice Worker release-channel promotion guard (#28813).

Production must promote the exact artifact digest that passed staging
smoke -- never a rebuild -- with a monotonic version and a retained
rollback digest distinct from the promoted one.
"""

from __future__ import annotations

import re
import sys

_DIGEST = re.compile(r"^sha256:[0-9a-f]{64}$")


def _version(v) -> tuple | None:
    if not isinstance(v, str):
        return None
    parts = v.split(".")
    if not parts or not all(p.isdigit() for p in parts):
        return None
    return tuple(int(p) for p in parts)


def validate_promotion(rec: dict) -> list[str]:
    errors: list[str] = []
    staging = rec.get("staging_digest") or ""
    promoted = rec.get("promoted_digest") or ""
    for label, digest in (("staging_digest", staging), ("promoted_digest", promoted)):
        if not _DIGEST.match(digest):
            errors.append(f"{label} is not a sha256 digest")
    if staging and promoted and staging != promoted:
        errors.append("promoted digest differs from staging: rebuilt, not promoted")
    if not rec.get("staging_smoke_passed"):
        errors.append("staging smoke did not pass before promotion")

    version, previous = (
        _version(rec.get("version")),
        _version(rec.get("previous_version")),
    )
    if version is None:
        errors.append("version is not a dotted numeric version")
    if previous is None:
        errors.append("previous_version is not a dotted numeric version")
    if version is not None and previous is not None and version <= previous:
        errors.append("version does not advance past previous_version")

    rollback = rec.get("rollback_digest") or ""
    if not _DIGEST.match(rollback):
        errors.append("rollback_digest is not a retained sha256 digest")
    elif promoted and rollback == promoted:
        errors.append("rollback digest equals promoted digest")
    if rec.get("channel") not in ("staging", "production"):
        errors.append("channel must be staging or production")
    return errors


def main() -> int:
    d, r = "sha256:" + "a" * 64, "sha256:" + "b" * 64
    good = {
        "staging_digest": d,
        "promoted_digest": d,
        "rollback_digest": r,
        "staging_smoke_passed": True,
        "version": "1.4.0",
        "previous_version": "1.3.9",
        "channel": "production",
    }
    errs = validate_promotion(good)
    print("voice_worker_release_channel_guard self-check:", errs or "ok")
    return 1 if errs else 0


if __name__ == "__main__":
    sys.exit(main())
