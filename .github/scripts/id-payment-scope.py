"""Select proven payment changes from a mixed push. Usage: id-payment-scope.py < JSON array."""

import fnmatch
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import time

SHA = re.compile(r"[a-f0-9]{40}")
PAGE_SIZE = 100
MAX_METADATA_LOOKUPS = 256


def filters():
    # The agreement checker pins this exact subset of Actions path globs.
    # Unknown syntax must keep coverage, including any new integration.
    source = Path(__file__).resolve().parents[1] / "workflows" / "id-payment-fuzz.yml"
    block = (
        source.read_text()
        .split("\n    paths:\n", 1)[1]
        .split("\n  workflow_dispatch:", 1)[0]
    )
    paths = []
    for line in block.splitlines():
        match = re.fullmatch(r'      - "([a-zA-Z0-9_./*-]+)"', line)
        if not match:
            return []
        paths.append(match[1])
    return paths


def unrelated(commit, sha, paths):
    if not isinstance(commit, dict) or commit.get("sha") != sha:
        return False
    parents, files = commit.get("parents"), commit.get("files")
    if not isinstance(parents, list) or len(parents) != 1:
        return False
    if not isinstance(parents[0], dict) or not SHA.fullmatch(
        str(parents[0].get("sha"))
    ):
        return False
    if not isinstance(files, list) or not 0 < len(files) < PAGE_SIZE:
        return False
    for change in files:
        if not isinstance(change, dict):
            return False
        status = change.get("status")
        if status not in ("added", "removed", "modified", "renamed"):
            return False
        names = [change.get("filename")]
        if status == "renamed" or "previous_filename" in change:
            names.append(change.get("previous_filename"))
        for name in names:
            if not isinstance(name, str) or not name:
                return False
            # fnmatch permits * to span directories. Extra coverage is safe.
            if any(fnmatch.fnmatchcase(name, pattern) for pattern in paths):
                return False
    return True


def select(revisions):
    tip = os.environ["GITHUB_SHA"]
    repo = os.environ.get("GITHUB_REPOSITORY", "")
    if not re.fullmatch(r"[\w.-]+/[\w.-]+", repo) or not os.environ.get("GH_TOKEN"):
        return revisions
    try:
        paths = filters()
    except (OSError, IndexError, ValueError):
        return revisions
    if not paths:
        return revisions
    # The job has a three-minute limit. Retain unexamined revisions rather
    # than timing out, retrying or trusting incomplete event file lists.
    deadline = time.monotonic() + 90
    selected = []
    lookups = 0
    for sha in revisions:
        if (
            sha != tip
            and lookups < MAX_METADATA_LOOKUPS
            and time.monotonic() < deadline
        ):
            lookups += 1
            try:
                endpoint = f"repos/{repo}/commits/{sha}?per_page={PAGE_SIZE}"
                raw = subprocess.check_output(
                    ["gh", "api", endpoint], timeout=5, stderr=subprocess.DEVNULL
                )
                if unrelated(json.loads(raw), sha, paths):
                    print(f"Unrelated single-parent revision {sha}", file=sys.stderr)
                    continue
            except (OSError, subprocess.SubprocessError, ValueError):
                print(
                    f"Retaining {sha} without complete commit evidence", file=sys.stderr
                )
        selected.append(sha)
    return selected


if __name__ == "__main__":
    if len(sys.argv) != 1:
        sys.exit(__doc__)
    items = json.load(sys.stdin)
    if (
        not isinstance(items, list)
        or not 0 < len(items) <= 2049
        or not all(isinstance(s, str) and SHA.fullmatch(s) for s in items)
        or os.environ.get("GITHUB_SHA") not in items
    ):
        sys.exit("Invalid payment revision list")
    # The caller appends the immutable tip, which can already be present.
    items = list(dict.fromkeys(items))
    if len(items) > 2048:
        sys.exit("Incomplete payment push inventory: tip outside the event window")
    print(json.dumps(select(items), separators=(",", ":")))
