#!/usr/bin/env python3
"""Audit Atlas ingestion completeness per configured source (#37138 lane 1).

Usage:
  ingest_source_audit.py --db ATLAS.db --config locations.json
      --machine NAME [--max-age-days N] [--now ISO8601]

Why: the canonical ingest adapters report success (rc=0, zero sessions)
when a configured source root does not exist, so a missing/renamed
source is indistinguishable from "nothing new" and the corpus silently
freezes for that client (observed 2027-01-02: copilot root absent,
ingest rc=0 with 0 sessions; canonical store static since 2026-12-28).
This audit makes that state loud instead: for every client configured
for the machine it checks the root exists, counts sessions/messages in
the canonical store, and reports the newest session timestamp.

Output is one JSON object; paths are never printed (client names,
counts and statuses only). Exit 0 = every configured source present
and fresh within --max-age-days; 1 = at least one gap (missing root,
no sessions, stale, or unparseable newest timestamp); 2 = invalid
input. Read-only: the database is opened mode=ro and never written.
Strict argument contract (#3352): argparse parses the whole command
line before any file or database access.
"""

import argparse
from datetime import datetime, timezone
import json
from pathlib import Path
import sqlite3
import sys


def parse_ts(value):
    """Parse an ISO-8601-ish timestamp to an aware datetime, or None."""
    if not value or not isinstance(value, str):
        return None
    text = value.strip().replace("Z", "+00:00")
    try:
        parsed = datetime.fromisoformat(text)
    except ValueError:
        return None
    if parsed.tzinfo is None:
        parsed = parsed.replace(tzinfo=timezone.utc)
    return parsed


def audit(db_path, roots, max_age_days, now):
    con = sqlite3.connect(Path(db_path).expanduser().as_uri() + "?mode=ro", uri=True)
    try:
        con.execute("PRAGMA query_only=ON")
        totals = {
            "sessions": con.execute("SELECT COUNT(*) FROM sessions").fetchone()[0],
            "messages": con.execute("SELECT COUNT(*) FROM messages").fetchone()[0],
            "chunks": con.execute("SELECT COUNT(*) FROM chunks").fetchone()[0],
        }
        by_client = {
            row[0]: row[1:]
            for row in con.execute(
                "SELECT s.client, COUNT(DISTINCT s.id), COUNT(m.id), MAX(s.created_at) "
                "FROM sessions s LEFT JOIN messages m ON m.session_id = s.id "
                "GROUP BY s.client"
            )
        }
    finally:
        con.close()

    sources = []
    gaps = 0
    for client in sorted(roots):
        root = Path(str(roots[client])).expanduser()
        sessions, messages, newest = by_client.get(client, (0, 0, None))
        newest_dt = parse_ts(newest)
        age_days = None
        if newest_dt is not None:
            age_days = round((now - newest_dt).total_seconds() / 86400, 2)
        if not root.exists():
            status = "missing_root"
        elif sessions == 0:
            status = "no_sessions"
        elif newest_dt is None:
            status = "unknown_freshness"
        elif age_days > max_age_days:
            status = "stale"
        else:
            status = "ok"
        if status != "ok":
            gaps += 1
        sources.append(
            {
                "client": client,
                "status": status,
                "sessions": sessions,
                "messages": messages,
                "newest_session_at": newest,
                "age_days": age_days,
            }
        )
    # Clients present in the store but not configured on this machine are
    # inventory, not gaps: they may be fed from another machine/export.
    unconfigured = [
        {"client": c, "sessions": v[0], "newest_session_at": v[2]}
        for c, v in sorted(by_client.items())
        if c not in roots
    ]
    return {
        "totals": totals,
        "sources": sources,
        "unconfigured_clients": unconfigured,
        "gaps": gaps,
        "max_age_days": max_age_days,
    }


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--db", required=True, help="canonical atlas.db path")
    parser.add_argument("--config", required=True, help="locations.json path")
    parser.add_argument("--machine", required=True, help="machine profile name")
    parser.add_argument("--max-age-days", type=float, default=7.0)
    parser.add_argument("--now", help="ISO-8601 override for the audit instant")
    args = parser.parse_args(argv)

    now = parse_ts(args.now) if args.now else datetime.now(timezone.utc)
    if now is None or args.max_age_days < 0:
        parser.error("invalid --now or --max-age-days")
    try:
        config = json.loads(Path(args.config).expanduser().read_text())
        roots = config[args.machine]
        if not isinstance(roots, dict) or not roots:
            raise ValueError("machine profile is empty")
        report = audit(args.db, roots, args.max_age_days, now)
    except Exception as exc:  # invalid input: name the kind, never paths
        print(json.dumps({"error": type(exc).__name__}))
        return 2
    print(json.dumps(report, indent=2, sort_keys=True))
    return 1 if report["gaps"] else 0


if __name__ == "__main__":
    sys.exit(main())
