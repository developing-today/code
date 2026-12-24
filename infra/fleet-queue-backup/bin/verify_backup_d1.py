#!/usr/bin/env python3
"""Read-only D1 backup monitor. Accepts no command-line arguments."""

import argparse
import os
import re
import sys
from datetime import datetime, timezone

import fq_common


def verify(d1, now):
    backup = d1.find_database(fq_common.DEFAULT_D1_NAME)
    if not backup:
        raise RuntimeError("backup database unavailable")
    db_id = backup["uuid"]
    meta = d1.read_meta(db_id)
    if not isinstance(meta, dict):
        raise RuntimeError("missing export record")
    timestamp = meta.get("exported_at")
    if not isinstance(timestamp, str):
        raise RuntimeError("missing export timestamp")
    exported = datetime.strptime(timestamp, "%Y-%m-%dT%H:%M:%SZ").replace(
        tzinfo=timezone.utc
    )
    age = (now - exported).total_seconds()
    if not 0 <= age <= 86400:
        raise RuntimeError(f"backup age {age:.0f}s outside 0..86400s")
    counts = meta.get("counts")
    required = {
        "tasks",
        "events",
        "leases",
        "workers",
        "lanes",
        "checkpoints",
        "repo_task_lane_ledger",
        "placement_sessions",
    }
    if not isinstance(counts, dict) or not required.issubset(counts):
        raise RuntimeError("incomplete export manifest")
    if (
        any(
            not re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", name)
            or type(count) is not int
            or count < 0
            for name, count in counts.items()
        )
        or not counts["tasks"]
        or not counts["events"]
    ):
        raise RuntimeError("invalid backup counts or table names")
    actual = d1.counts(db_id, sorted(counts))
    if d1.read_meta(db_id) != meta:
        raise RuntimeError("backup changed during verification, retry after export")
    if actual != counts:
        raise RuntimeError("stored counts differ from backup manifest")
    return (
        f"{timestamp} age={int(age)}s tables={len(counts)} rows={sum(counts.values())}"
    )


def main(argv=None):
    argparse.ArgumentParser(description=__doc__, allow_abbrev=False).parse_args(argv)
    try:
        d1 = fq_common.D1Client(
            os.environ["CLOUDFLARE_API_TOKEN"], os.environ["CLOUDFLARE_ACCOUNT_ID"]
        )
        print("fleet-queue-backup verified", verify(d1, datetime.now(timezone.utc)))
    except (OSError, KeyError, ValueError, RuntimeError) as exc:
        print(f"fleet-queue-backup verification failed: {exc}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
