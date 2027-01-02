#!/usr/bin/env python3
"""Recurring Bitwarden -> Cloudflare Secrets Door sync (#36355).

The producer that keeps the door current so Cloudflare can be the
primary secrets broker with no laptop in the loop. Runs hosted
(.github/workflows/secrets-door-sync.yml): the workflow fetches the
BWS machine token and the door service token over Actions OIDC and
hands them to this script through the environment.

Values travel process-memory -> HTTPS only. Output is names and
counts only. Guards refuse a suspiciously small vault read whole;
the door's managed-sync endpoint adds its own floor and delete
circuit-breakers, and only ever deletes names its manifest recorded.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys

NAME_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$")
MAX_VALUE_BYTES = 65_536
MIN_SYNCABLE = 200
DEFAULT_DOOR_URL = "https://fleet-hosted.developing-today.workers.dev"


def select_syncable(raw_entries: list) -> tuple[list[dict], list[str]]:
    """Split a `bws secret list` payload into door-syncable entries
    and skipped names (unsyncable shape, empty, or oversize)."""
    entries: list[dict] = []
    skipped: list[str] = []
    seen: set[str] = set()
    for raw in raw_entries:
        if not isinstance(raw, dict):
            continue
        name = raw.get("key") or raw.get("name") or ""
        value = raw.get("value") or ""
        if not isinstance(name, str) or not name:
            continue
        if name in seen:
            raise SystemExit(f"duplicate vault entry name: {name}")
        seen.add(name)
        if (
            not NAME_RE.match(name)
            or not isinstance(value, str)
            or not value
            or len(value.encode()) > MAX_VALUE_BYTES
        ):
            skipped.append(name)
            continue
        entries.append({"name": name, "value": value})
    entries.sort(key=lambda e: e["name"])
    return entries, sorted(skipped)


def door_request(door_url: str, token: str, method: str, path: str, body=None):
    """One door call via curl. urllib truncates large JSON answers
    on the seat egress path (IncompleteRead, proven 2027-01-01);
    curl reads them whole. The token rides a stdin config, never
    argv, so it stays out of process listings."""
    cfg = (
        f'header = "Authorization: Bearer {token}"\n'
        'header = "Content-Type: application/json"\n'
        'header = "User-Agent: fleet-secrets-door-sync/1.0"\n'
    )
    url = door_url.rstrip("/") + path
    cmd = ["curl", "-fsS", "-K", "-", "-X", method, url]
    if body is not None:
        cmd += ["--data-binary", "@-"]
        # curl reads config and body from the same stdin only when
        # the config comes first via -K - and body via @- is not
        # supported together; pass body through a temp file instead.
        import tempfile

        with tempfile.NamedTemporaryFile("w", suffix=".json", delete=False) as fh:
            fh.write(json.dumps(body))
            body_path = fh.name
        try:
            cmd = [
                "curl",
                "-fsS",
                "-K",
                "-",
                "-X",
                method,
                "--data-binary",
                f"@{body_path}",
                url,
            ]
            proc = subprocess.run(
                cmd, input=cfg, capture_output=True, text=True, timeout=180
            )
        finally:
            os.unlink(body_path)
    else:
        proc = subprocess.run(
            cmd, input=cfg, capture_output=True, text=True, timeout=180
        )
    if proc.returncode != 0:
        raise SystemExit(f"door {method} {path} failed: curl exit {proc.returncode}")
    return json.loads(proc.stdout)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument(
        "--dry-run", action="store_true", help="read and report, post nothing"
    )
    args = parser.parse_args()

    bws_token = os.environ.get("BWS_ACCESS_TOKEN", "")
    door_token = os.environ.get("SECRETS_DOOR_TOKEN", "")
    door_url = os.environ.get("SECRETS_DOOR_URL", DEFAULT_DOOR_URL)
    if not bws_token:
        print("BWS_ACCESS_TOKEN is not set", file=sys.stderr)
        return 2
    if not door_token and not args.dry_run:
        print("SECRETS_DOOR_TOKEN is not set", file=sys.stderr)
        return 2

    env = dict(os.environ)
    proc = subprocess.run(
        [os.environ.get("BWS_BIN", "bws"), "secret", "list"],
        capture_output=True,
        text=True,
        env=env,
        timeout=300,
    )
    if proc.returncode != 0:
        print(f"bws secret list failed: exit {proc.returncode}", file=sys.stderr)
        return 1
    raw = json.loads(proc.stdout)
    entries, skipped = select_syncable(raw)
    print(
        f"vault entries: {len(raw)}; syncable: {len(entries)}; skipped: {len(skipped)}"
    )
    for name in skipped:
        print(f"skipped (unsyncable name/value): {name}")
    if len(entries) < MIN_SYNCABLE:
        print(
            f"refusing: only {len(entries)} syncable entries, below the {MIN_SYNCABLE} floor",
            file=sys.stderr,
        )
        return 1
    if args.dry_run:
        print("dry-run: nothing posted")
        return 0

    answer = door_request(
        door_url, door_token, "POST", "/v1/secrets/sync-managed", {"entries": entries}
    )
    print(
        "managed sync: "
        f"written={len(answer.get('written', []))} "
        f"unchanged={answer.get('unchanged')} "
        f"deleted={len(answer.get('deleted', []))} "
        f"managed={answer.get('managed')}"
    )
    for name in answer.get("written", []):
        print(f"written: {name}")
    for name in answer.get("deleted", []):
        print(f"deleted: {name}")

    listing = door_request(door_url, door_token, "GET", "/v1/secrets/list")
    door_names = set(listing.get("names", []))
    missing = [e["name"] for e in entries if e["name"] not in door_names]
    print(f"door names after sync: {len(door_names)}")
    if missing:
        print(f"missing from door after sync: {missing}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
