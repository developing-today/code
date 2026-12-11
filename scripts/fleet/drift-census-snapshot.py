#!/usr/bin/env python3
"""Build a live Cloudflare input snapshot for the drift census (#14134 U1).

Command line: exactly `--workers-json PATH --main-rev SHA --output PATH`.
Arguments are validated before reading the inventory, making network
requests, or writing the snapshot. Unknown and duplicate options are errors.

The read-only snapshot probes `/version` for each in-service Worker with an
HTTPS address. A missing or malformed live revision is emitted as
`unreadable`, so the census reports the gap instead of trusting a repository
deploy record or silently omitting the Worker.
"""

from __future__ import annotations

import argparse
import json
import re
import sys
from pathlib import Path
from urllib.error import URLError
from urllib.parse import urlsplit, urlunsplit
from urllib.request import Request, urlopen

SHA_RE = re.compile(r"^[0-9a-fA-F]{40}$")


def observe_workers(workers: list[dict]) -> dict[str, str]:
    """Return live full SHAs; unavailable in-service Workers stay visible."""
    observed: dict[str, str] = {}
    for worker in workers:
        if not isinstance(worker, dict) or worker.get("state") != "in service":
            continue
        name = worker.get("name")
        address = worker.get("address")
        if not isinstance(name, str) or not name:
            raise ValueError("in-service Worker is missing its name")

        version = "unreadable"
        if isinstance(address, str):
            try:
                parts = urlsplit(address)
            except ValueError:
                parts = None
            if (
                parts is not None
                and parts.scheme == "https"
                and parts.netloc
                and not parts.username
                and not parts.password
            ):
                version_url = urlunsplit((parts.scheme, parts.netloc, "/version", "", ""))
                request = Request(version_url, headers={"Accept": "application/json"})
                try:
                    with urlopen(request, timeout=10) as response:
                        document = json.loads(response.read(256 * 1024))
                    candidate = document.get("version") if isinstance(document, dict) else None
                    if isinstance(candidate, str) and SHA_RE.fullmatch(candidate):
                        version = candidate.lower()
                except (OSError, TimeoutError, URLError, ValueError):
                    pass
        observed[name] = version
    return observed


def parser() -> argparse.ArgumentParser:
    result = argparse.ArgumentParser(allow_abbrev=False)
    result.add_argument("--workers-json", required=True)
    result.add_argument("--main-rev", required=True)
    result.add_argument("--output", required=True)
    return result


def main(argv: list[str] | None = None) -> int:
    args = parser().parse_args(argv)
    if not SHA_RE.fullmatch(args.main_rev):
        parser().error("--main-rev must be a full 40-character commit SHA")

    try:
        inventory = json.loads(Path(args.workers_json).read_text())
    except (OSError, json.JSONDecodeError) as exc:
        print(f"cannot read Worker inventory: {exc}", file=sys.stderr)
        return 1
    if not isinstance(inventory, dict) or not isinstance(inventory.get("workers"), list):
        print("Worker inventory must contain a workers array", file=sys.stderr)
        return 1

    workers = observe_workers(inventory["workers"])
    if not workers:
        print("Worker inventory has no in-service Cloudflare Workers", file=sys.stderr)
        return 1
    fixture = {"cloudflare": {"main_rev": args.main_rev.lower(), "workers": workers}}
    Path(args.output).write_text(json.dumps(fixture, indent=2, sort_keys=True) + "\n")
    readable = sum(value != "unreadable" for value in workers.values())
    print(f"snapshot: {readable}/{len(workers)} in-service Workers have a live revision")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
