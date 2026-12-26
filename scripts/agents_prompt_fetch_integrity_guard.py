#!/usr/bin/env python3
"""agents prompt-fetch integrity guard (#28781).

The agents workflow fetches its dispatch prompt before POSTing a
session. The fetch must be pinned to an immutable ref with the content
hash recorded, and a fetch failure (e.g. HTTP 5xx from the raw host)
must be counted as a fetch failure, never as a pm-dispatch failure --
otherwise the outage signal points at the wrong layer.
"""

from __future__ import annotations

import re
import sys

UNPINNED = {"main", "master", "HEAD", "latest"}
SHA40 = re.compile(r"^[0-9a-f]{40}$")
SHA256 = re.compile(r"^[0-9a-f]{64}$")


def validate_prompt_fetch(records: list) -> list[str]:
    errors: list[str] = []
    if not records:
        errors.append("no prompt fetch records reported")
    for r in records:
        ref = (r.get("source_ref") or "").strip()
        if not ref:
            errors.append("prompt fetch without source_ref")
            continue
        if ref in UNPINNED:
            errors.append(f"prompt fetched from unpinned ref {ref}")
        pinned = r.get("pinned_sha") or ""
        if not SHA40.match(pinned):
            errors.append(
                f"prompt fetch pinned_sha {pinned!r} is not a full commit sha"
            )
        fetched = r.get("fetched_sha") or ""
        if fetched and pinned and fetched != pinned:
            errors.append("prompt fetched_sha does not match pinned_sha")
        digest = r.get("sha256") or ""
        status = r.get("http_status")
        if status == 200 and not SHA256.match(digest):
            errors.append("successful prompt fetch without recorded sha256")
        if (
            status is not None
            and status >= 500
            and r.get("counted_as") == "dispatch_failure"
        ):
            errors.append(
                f"prompt fetch HTTP {status} counted as dispatch_failure, "
                "must be fetch_failure"
            )
        if r.get("dispatched") and status != 200:
            errors.append("session dispatched without a successful prompt fetch")
    return errors


def main() -> int:
    sha = "a" * 40
    records = [
        {
            "source_ref": sha,
            "pinned_sha": sha,
            "fetched_sha": sha,
            "sha256": "b" * 64,
            "http_status": 200,
            "dispatched": True,
        }
    ]
    errs = validate_prompt_fetch(records)
    print("agents_prompt_fetch_integrity_guard self-check:", errs or "ok")
    return 1 if errs else 0


if __name__ == "__main__":
    sys.exit(main())
