"""Usage: nix-ci-plan.py (no arguments). A manual run is always full.

Only a recent, successful scheduled run that actually executed all three
jobs can justify an idle decision. Missing proof always runs the checks.
"""

import datetime as dt
import json
import os
import re
import subprocess
import sys


REQUIRED = {
    "basic: proxy port fallbacks",
    "basic: NixOS host evaluation",
    "full (main tier): Nix flake evaluation",
}


def is_document(path):
    return (
        isinstance(path, str)
        and path.startswith("doc/")
        and path.endswith(".md")
        and all(part not in {"", "..", "."} for part in path.split("/"))
    )


def plan(event, head, now, read, current_id=None):
    if event != "schedule" or now.weekday() == 6:
        return True, "manual or weekly full check"
    runs = read(
        "actions/workflows/nix-ci.yml/runs?branch=main&event=schedule&per_page=8"
    )["workflow_runs"]
    for run in runs:
        if run["id"] == current_id:
            continue
        if run["conclusion"] != "success":
            return True, "a more recent run is incomplete or failed"
        base = run["head_sha"]
        if not re.fullmatch("[0-9a-f]{40}", base) or not isinstance(run["id"], int):
            return True, "invalid baseline metadata"
        age = now - dt.datetime.fromisoformat(run["created_at"].replace("Z", "+00:00"))
        if not dt.timedelta() <= age < dt.timedelta(days=7):
            return True, "no recent baseline"
        jobs = read(f"actions/runs/{run['id']}/jobs?filter=latest&per_page=100")["jobs"]
        passed = {j["name"] for j in jobs if j["conclusion"] == "success"}
        if not REQUIRED <= passed:
            # An idle run is green but is never proof for later skips.
            continue
        if base == head:
            return False, f"unchanged since full run {run['id']}"
        diff = read(f"compare/{base}...{head}")
        files = diff["files"]
        if (
            diff["status"] != "ahead"
            or diff["base_commit"]["sha"] != base
            or diff["merge_base_commit"]["sha"] != base
            or not isinstance(files, list)
            or not 0 < len(files) < 300
        ):
            return True, "ambiguous or truncated comparison"
        for item in files:
            if item["status"] not in {
                "added",
                "modified",
                "removed",
                "copied",
                "renamed",
            }:
                return True, "unknown file status"
            if not is_document(item["filename"]):
                return True, "change outside doc Markdown"
            if item["status"] in {"renamed", "copied"} or "previous_filename" in item:
                if not is_document(item.get("previous_filename")):
                    return True, "rename or copy from outside doc Markdown"
        return False, f"only doc Markdown since full run {run['id']}"
    return True, "no successful complete baseline"


def read_api(path):
    result = subprocess.run(
        ["gh", "api", f"repos/{os.environ['GITHUB_REPOSITORY']}/{path}"],
        capture_output=True,
        check=True,
        timeout=12,
    )
    return json.loads(result.stdout)


def main():
    if len(sys.argv) != 1:
        print(f"unexpected argument: {sys.argv[1]!r}", file=sys.stderr)
        return 2
    try:
        run, reason = plan(
            os.environ["GITHUB_EVENT_NAME"],
            os.environ["GITHUB_SHA"],
            dt.datetime.now(dt.timezone.utc),
            read_api,
            int(os.environ["GITHUB_RUN_ID"]),
        )
    except (
        OSError,
        subprocess.SubprocessError,
        KeyError,
        ValueError,
        TypeError,
        AttributeError,
    ):
        run, reason = True, "baseline API unavailable or malformed"
    message = f"Nix checks {'selected' if run else 'idle'} — {reason}"
    print(message)
    with open(os.environ["GITHUB_STEP_SUMMARY"], "a", encoding="utf-8") as summary:
        print(message, file=summary)
    with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as output:
        print(f"run_checks={str(run).lower()}", file=output)
    return 0


if __name__ == "__main__":
    sys.exit(main())
