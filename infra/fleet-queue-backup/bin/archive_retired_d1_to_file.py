#!/usr/bin/env python3
"""Export only the retired Fleet Queue shadow database, never live D1."""

import argparse
from datetime import datetime, timezone
import os
from pathlib import Path
import re

import fq_common
from export_queue_snapshot_to_file import snapshot

RETIRED_NAME = "fleet-queue-backup"
UUID = re.compile(r"[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}")


def export(d1, confirm_database_id, output):
    if not UUID.fullmatch(confirm_database_id):
        raise ValueError("expected canonical retired D1 UUID")
    retired = d1.find_database(RETIRED_NAME)
    if (
        not retired
        or retired.get("name") != RETIRED_NAME
        or retired.get("uuid") != confirm_database_id
    ):
        raise RuntimeError("retired database name and confirmation UUID do not match")
    output.mkdir(mode=0o700)
    return snapshot(
        fq_common.D1SourceClient(d1, confirm_database_id),
        output,
        datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        retired_source_id=confirm_database_id,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    try:
        record = export(
            fq_common.D1Client(
                os.environ["CLOUDFLARE_API_TOKEN"], os.environ["CLOUDFLARE_ACCOUNT_ID"]
            ),
            os.environ["CONFIRM_RETIRED_DATABASE_ID"],
            args.output,
        )
        print(
            f"Retired SQLite archive verified: {len(record['tables'])} tables, "
            f"{sum(record['tables'].values())} rows, {record['archive_bytes']} compressed bytes"
        )
    except Exception as exc:
        raise SystemExit(
            f"Retired archive failed ({type(exc).__name__}); no archive published"
        ) from None
