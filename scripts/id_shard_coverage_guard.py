#!/usr/bin/env python3
"""id integration-binary shard coverage guard (#29822).

Bounding binaries per Nix shard only helps if the sharding is also
complete: every expected binary appears in exactly one shard, no
shard is empty, no shard exceeds the bound, and nothing unknown
sneaks in. A silently dropped binary is a false-green full tier.
"""

from __future__ import annotations

import sys


def validate_shards(expected: list, shards: list, max_per_shard: int) -> list[str]:
    errors: list[str] = []
    if not isinstance(max_per_shard, int) or max_per_shard <= 0:
        errors.append("max_per_shard must be a positive int")
        max_per_shard = 0
    if not expected:
        errors.append("expected binary list is empty")
    if len(set(expected)) != len(expected):
        errors.append("expected binary list has duplicates")
    if not shards:
        errors.append("no shards declared")

    seen: dict = {}
    for i, shard in enumerate(shards):
        if not shard:
            errors.append(f"shard {i} is empty")
        if max_per_shard and len(shard) > max_per_shard:
            errors.append(
                f"shard {i} has {len(shard)} binaries, over bound {max_per_shard}"
            )
        for name in shard:
            if name in seen:
                errors.append(f"binary {name!r} in shards {seen[name]} and {i}")
            seen[name] = i

    expected_set = set(expected)
    for name in sorted(expected_set - set(seen)):
        errors.append(f"binary {name!r} missing from every shard")
    for name in sorted(set(seen) - expected_set):
        errors.append(f"unknown binary {name!r} in shard {seen[name]}")
    return errors


def main() -> int:
    errs = validate_shards(["a", "b", "c", "d"], [["a", "b"], ["c", "d"]], 2)
    print("id_shard_coverage_guard self-check:", errs or "ok")
    return 1 if errs else 0


if __name__ == "__main__":
    sys.exit(main())
