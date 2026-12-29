#!/usr/bin/env python3
"""id shard cache-key guard (#29822).

Shard caches only help when the key binds the inputs that change the
build: the cache key must embed the lockfile hash and toolchain, a
restore from a different head is a partial restore and must be named
as one (never reported as an exact hit), and a miss must not be
counted as a hit.
"""

from __future__ import annotations

import sys

RESTORE_KINDS = ("exact", "partial", "miss")


def validate_cache_keys(entries: list) -> list[str]:
    errors: list[str] = []
    if not entries:
        errors.append("no shard cache entries reported")
    for e in entries:
        shard = (e.get("shard") or "").strip()
        if not shard:
            errors.append("cache entry without shard")
            continue
        key = e.get("cache_key") or ""
        lock = e.get("lockfile_hash") or ""
        toolchain = e.get("toolchain") or ""
        if not lock:
            errors.append(f"shard {shard} without lockfile_hash")
        elif lock not in key:
            errors.append(f"shard {shard} cache key does not embed lockfile hash")
        if not toolchain:
            errors.append(f"shard {shard} without toolchain")
        elif toolchain not in key:
            errors.append(f"shard {shard} cache key does not embed toolchain")
        kind = e.get("restore_kind")
        if kind not in RESTORE_KINDS:
            errors.append(
                f"shard {shard} restore_kind {kind!r} not one of {RESTORE_KINDS}"
            )
            continue
        head = e.get("head_sha") or ""
        restored = e.get("restored_head_sha") or ""
        if kind == "exact" and restored != head:
            errors.append(
                f"shard {shard} stale cache restored as exact hit "
                f"(restored {restored or 'unknown'} != head {head or 'unknown'})"
            )
        if kind == "miss" and e.get("counted_as_hit"):
            errors.append(f"shard {shard} cache miss counted as hit")
        if kind == "partial" and not restored:
            errors.append(f"shard {shard} partial restore without restored_head_sha")
    return errors


def main() -> int:
    entries = [
        {
            "shard": "id-0",
            "cache_key": "id-abc123-rust1.99",
            "lockfile_hash": "abc123",
            "toolchain": "rust1.99",
            "restore_kind": "exact",
            "head_sha": "h1",
            "restored_head_sha": "h1",
        }
    ]
    errs = validate_cache_keys(entries)
    print("id_shard_cache_key_guard self-check:", errs or "ok")
    return 1 if errs else 0


if __name__ == "__main__":
    sys.exit(main())
