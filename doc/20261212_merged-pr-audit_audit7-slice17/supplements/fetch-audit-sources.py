#!/usr/bin/env python3
"""Fetch the exact source records for AUDIT-7 Lane 4 slice 17.

Command line contract (strictly parsed before subprocess/network/file-write work):
  python3 -I fetch-audit-sources.py --packet PATH --output DIR [--jobs N]
The packet must be a Fleet task JSON for developing-today/code with exactly
250 unique PR numbers. Reads use only `fleet gh api`; no GitHub writes occur.
"""

import argparse
import concurrent.futures
import json
import os
import re
import subprocess
import sys
import tempfile
import time
from pathlib import Path

EXPECTED_REPO = "developing-today/code"
EXPECTED_COUNT = 250
ISSUE_URL = re.compile(r"https?://github\.com/([^/\s]+)/([^/\s]+)/issues/(\d+)", re.I)
REPO_REF = re.compile(r"\b([A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+)#(\d+)\b")
NUMBER_REF = re.compile(r"(?<![\w/])#(\d+)\b")


def parse_args(argv):
    parser = argparse.ArgumentParser(allow_abbrev=False)
    parser.add_argument("--packet", required=True)
    parser.add_argument("--output", required=True)
    parser.add_argument("--jobs", type=int, default=12)
    args = parser.parse_args(argv)
    if not (1 <= args.jobs <= 24):
        parser.error("--jobs must be between 1 and 24")
    return args


def atomic_json(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    fd, tmp = tempfile.mkstemp(prefix=path.name + ".", dir=path.parent)
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as f:
            json.dump(value, f, ensure_ascii=False, separators=(",", ":"))
            f.write("\n")
        os.replace(tmp, path)
    except BaseException:
        try:
            os.unlink(tmp)
        except FileNotFoundError:
            pass
        raise


def fleet_json(endpoint, paginate=False):
    command = ["fleet", "gh", "api"]
    if paginate:
        command.extend(["--paginate", "--slurp"])
    command.append(endpoint)
    last = None
    for attempt in range(3):
        proc = subprocess.run(command, capture_output=True, text=True, timeout=120)
        if proc.returncode == 0:
            try:
                return json.loads(proc.stdout)
            except json.JSONDecodeError as exc:
                last = f"invalid JSON from {endpoint}: {exc}"
        else:
            last = f"fleet gh api failed ({proc.returncode}) for {endpoint}: {proc.stderr[-1000:]}"
        if attempt < 2:
            time.sleep(1 + attempt * 2)
    raise RuntimeError(last or f"failed to fetch {endpoint}")


def issue_refs(repo, pull):
    text = f"{pull.get('title') or ''}\n{pull.get('body') or ''}"
    found = set()
    for owner, name, number in ISSUE_URL.findall(text):
        found.add((f"{owner}/{name}", int(number)))
    for ref, number in REPO_REF.findall(text):
        # Documentation examples often use the literal placeholder owner/repo#123.
        # It is not a source issue and must not trigger an API read.
        normalized = ref.lower()
        if normalized not in {"owner/repo", "org/repo", "example/repo"}:
            found.add((normalized, int(number)))
    for number in NUMBER_REF.findall(text):
        found.add((repo, int(number)))
    found.discard((repo, int(pull["number"])))
    return sorted(found)


def fetch_pull(repo, number, out_dir):
    pull = fleet_json(f"repos/{repo}/pulls/{number}")
    files = fleet_json(f"repos/{repo}/pulls/{number}/files?per_page=100", paginate=True)
    refs = issue_refs(repo, pull)
    atomic_json(out_dir / "pulls" / f"{number}.json", {"pull": pull, "files_pages": files, "candidate_issues": refs})
    return number, refs


def fetch_issue(repo, number, out_dir):
    issue = fleet_json(f"repos/{repo}/issues/{number}")
    comments = fleet_json(f"repos/{repo}/issues/{number}/comments?per_page=100", paginate=True)
    atomic_json(out_dir / "issues" / repo.replace("/", "__") / f"{number}.json", {"issue": issue, "comment_pages": comments})
    return repo, number


def main(argv):
    args = parse_args(argv)
    packet_path = Path(args.packet)
    output_path = Path(args.output)
    try:
        packet = json.loads(packet_path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as exc:
        raise SystemExit(f"packet read/parse failed: {exc}")
    task = packet.get("task", packet)
    payload = task.get("payload", {})
    repo = payload.get("repo")
    numbers = payload.get("slice", {}).get("pr_numbers")
    if repo != EXPECTED_REPO:
        raise SystemExit(f"packet repo must be {EXPECTED_REPO}, got {repo!r}")
    if not isinstance(numbers, list) or len(numbers) != EXPECTED_COUNT:
        raise SystemExit(f"packet must contain exactly {EXPECTED_COUNT} PR numbers")
    if any(type(n) is not int or n <= 0 for n in numbers) or len(set(numbers)) != len(numbers):
        raise SystemExit("packet PR numbers must be positive unique integers")
    if not output_path.is_absolute():
        raise SystemExit("--output must be an absolute path")

    # All CLI and packet validation is complete before the first write or subprocess.
    output_path.mkdir(parents=True, exist_ok=True)
    failures = []
    refs_by_pr = {}
    with concurrent.futures.ThreadPoolExecutor(max_workers=args.jobs) as pool:
        futures = {pool.submit(fetch_pull, repo, n, output_path): n for n in numbers}
        for future in concurrent.futures.as_completed(futures):
            number = futures[future]
            try:
                _, refs = future.result()
                refs_by_pr[str(number)] = refs
                print(f"pull {number}: captured", flush=True)
            except Exception as exc:
                failures.append({"pull": number, "error": str(exc)})
                print(f"pull {number}: ERROR {exc}", file=sys.stderr, flush=True)
    atomic_json(output_path / "pull-issue-refs.json", refs_by_pr)

    unique_refs = sorted({(repo_name, number) for refs in refs_by_pr.values() for repo_name, number in refs})
    with concurrent.futures.ThreadPoolExecutor(max_workers=args.jobs) as pool:
        futures = {pool.submit(fetch_issue, repo_name, number, output_path): (repo_name, number) for repo_name, number in unique_refs}
        for future in concurrent.futures.as_completed(futures):
            ref = futures[future]
            try:
                future.result()
                print(f"issue {ref[0]}#{ref[1]}: captured", flush=True)
            except Exception as exc:
                failures.append({"issue": f"{ref[0]}#{ref[1]}", "error": str(exc)})
                print(f"issue {ref[0]}#{ref[1]}: ERROR {exc}", file=sys.stderr, flush=True)
    atomic_json(output_path / "fetch-summary.json", {
        "repo": repo,
        "expected_prs": EXPECTED_COUNT,
        "captured_prs": len(refs_by_pr),
        "candidate_issue_refs": len(unique_refs),
        "failures": failures,
    })
    return 1 if failures else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
