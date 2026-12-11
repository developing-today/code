#!/usr/bin/env python3
"""Build a live Cloudflare input snapshot for the drift census (#14134 U1).

Command line: exactly `--workers-json PATH --main-rev SHA --output PATH`.
Cloudflare credentials come from `CLOUDFLARE_ACCOUNT_ID` and
`CLOUDFLARE_API_TOKEN`. Arguments and credentials are validated before
reading the inventory, making network requests, or writing the snapshot.
Unknown and duplicate options are errors.

The read-only snapshot reads each in-service Worker's active Cloudflare
deployment and version metadata. It prefers the full revision in the version
message, then resolves a repository-generated `git-<sha>` or `gha-<sha>` tag
against fetched git history. Missing, split, ambiguous, or malformed revisions
stay `unreadable`, so the census reports the gap rather than guessing or omitting
the Worker.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
from pathlib import Path
from urllib.parse import quote
from urllib.request import Request, urlopen

SHA_RE = re.compile(r"^[0-9a-fA-F]{40}$")


def _cloudflare_json(url: str, api_token: str) -> dict:
    request = Request(
        url,
        headers={
            "Accept": "application/json",
            "Authorization": f"Bearer {api_token}",
        },
    )
    with urlopen(request, timeout=10) as response:
        document = json.loads(response.read(256 * 1024))
    return document if isinstance(document, dict) else {}


def _git_tag_revision(tag: object) -> str | None:
    """Resolve a repository-generated git-SHA tag only when git proves it unique."""
    if not isinstance(tag, str):
        return None
    match = re.fullmatch(r"(?:git|gha)-([0-9a-fA-F]{12,40})", tag)
    if not match:
        return None
    prefix = match.group(1).lower()
    repository = Path(__file__).resolve().parents[2]
    try:
        result = subprocess.run(
            [
                "git",
                "-C",
                str(repository),
                "rev-parse",
                "--verify",
                f"{prefix}^{{commit}}",
            ],
            check=False,
            capture_output=True,
            text=True,
            timeout=10,
        )
    except (OSError, subprocess.TimeoutExpired):
        return None
    revision = result.stdout.strip().lower()
    if result.returncode != 0 or not SHA_RE.fullmatch(revision):
        return None
    return revision if revision.startswith(prefix) else None


def _active_revision(worker_name: str, account_id: str, api_token: str) -> str:
    """Read one 100%-active version's release SHA from Cloudflare metadata."""
    worker = quote(worker_name, safe="")
    base = f"https://api.cloudflare.com/client/v4/accounts/{account_id}"
    deployments = _cloudflare_json(
        f"{base}/workers/scripts/{worker}/deployments?per_page=1", api_token
    )
    result = deployments.get("result")
    deployment_rows = result.get("deployments") if isinstance(result, dict) else None
    if deployments.get("success") is not True or not deployment_rows:
        return "unreadable"
    active = deployment_rows[0]
    versions = active.get("versions") if isinstance(active, dict) else None
    if (
        not isinstance(versions, list)
        or len(versions) != 1
        or not isinstance(versions[0], dict)
        or versions[0].get("percentage") != 100
    ):
        return "unreadable"
    version_id = versions[0].get("version_id")
    if not isinstance(version_id, str) or not re.fullmatch(
        r"[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}",
        version_id,
    ):
        return "unreadable"
    version = _cloudflare_json(
        f"{base}/workers/workers/{worker}/versions/{quote(version_id, safe='')}",
        api_token,
    )
    if version.get("success") is not True:
        return "unreadable"
    result = version.get("result")
    if not isinstance(result, dict):
        return "unreadable"
    metadata = result.get("metadata")
    annotations = [
        result.get("annotations"),
        metadata.get("annotations") if isinstance(metadata, dict) else None,
    ]
    for candidate in annotations:
        message = (
            candidate.get("workers/message") if isinstance(candidate, dict) else None
        )
        if isinstance(message, str):
            match = re.search(
                r"(?<![0-9a-fA-F])[0-9a-fA-F]{40}(?![0-9a-fA-F])", message
            )
            if match:
                return match.group(0).lower()
    for candidate in annotations:
        tag = candidate.get("workers/tag") if isinstance(candidate, dict) else None
        revision = _git_tag_revision(tag)
        if revision:
            return revision
    return "unreadable"


def observe_workers(
    workers: list[dict], account_id: str, api_token: str
) -> dict[str, str]:
    """Return active full SHAs; unavailable in-service Workers stay visible."""
    observed: dict[str, str] = {}
    for worker in workers:
        if not isinstance(worker, dict) or worker.get("state") != "in service":
            continue
        name = worker.get("name")
        if not isinstance(name, str) or not name:
            raise ValueError("in-service Worker is missing its name")

        version = "unreadable"
        try:
            version = _active_revision(name, account_id, api_token)
        except (OSError, TimeoutError, ValueError):
            pass
        observed[name] = version
    return observed


class StoreOnce(argparse.Action):
    """Store one declared option value, rejecting repeated occurrences."""

    def __call__(self, parser, namespace, values, option_string=None):
        if getattr(namespace, self.dest, None) is not None:
            parser.error(f"{option_string or self.dest} may be specified only once")
        setattr(namespace, self.dest, values)


def parser() -> argparse.ArgumentParser:
    result = argparse.ArgumentParser(allow_abbrev=False)
    result.add_argument("--workers-json", required=True, action=StoreOnce)
    result.add_argument("--main-rev", required=True, action=StoreOnce)
    result.add_argument("--output", required=True, action=StoreOnce)
    return result


def main(argv: list[str] | None = None) -> int:
    args = parser().parse_args(argv)
    if not SHA_RE.fullmatch(args.main_rev):
        parser().error("--main-rev must be a full 40-character commit SHA")
    account_id = os.environ.get("CLOUDFLARE_ACCOUNT_ID", "")
    api_token = os.environ.get("CLOUDFLARE_API_TOKEN", "")
    if not re.fullmatch(r"[0-9a-fA-F]{32}", account_id) or not api_token:
        parser().error("CLOUDFLARE_ACCOUNT_ID and CLOUDFLARE_API_TOKEN are required")

    try:
        inventory = json.loads(Path(args.workers_json).read_text())
    except (OSError, json.JSONDecodeError) as exc:
        print(f"cannot read Worker inventory: {exc}", file=sys.stderr)
        return 1
    if not isinstance(inventory, dict) or not isinstance(inventory.get("workers"), list):
        print("Worker inventory must contain a workers array", file=sys.stderr)
        return 1

    workers = observe_workers(inventory["workers"], account_id, api_token)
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
