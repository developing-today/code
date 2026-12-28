#!/usr/bin/env python3
"""Weekly fleet-network check for the github-backup manager (#34346).

The manager (design #34346) owns the schedules of the estate-wide
hosted GitHub backup: one caller workflow per owner, living in that
owner's home repo, calling the reusable archive workflow in
dezren39/fleet. This check is the manager's weekly verdict over every
ENABLED owner in the schedule store (infra/github-backup/schedules.json):

- it queries, via `gh api`, the runs of the owner's archive caller
  workflow in its home repo over the past 7 days;
- an owner is GREEN iff at least one run in the window completed with
  conclusion "success";
- every other outcome is named, never collapsed: "no runs in window",
  "no successful run in window", "workflow not found", or the API
  error itself.

The markdown report is written to --report (default
manager-check-report.md in the working directory) and to stdout, and —
unless --no-post is given — posted as one comment on the standing
tracking issue in developing-today/code (found by its machine-readable
body marker, created on first use). Exactly one comment per run; the
issue itself is never edited after creation.

Exit code: 0 when every enabled owner is green, 1 when any enabled
owner is not green, 2 on usage or configuration errors. Credentials
arrive via gh's own environment only (GH_TOKEN, or the per-owner
override GHB_TOKEN_<OWNER> used by the manager workflow to present
each home repo owner's backup-App token); this module never reads
credential files and never prints a credential.

Command line: [--base-dir DIR] [--days N] [--report FILE]
[--issue-repo OWNER/NAME] [--no-post]. Arguments are parsed strictly
before any file or network access; anything unaccounted for is a
usage error (exit 2, #3352).
"""

import argparse
import json
import os
import re
import subprocess
import sys
import tempfile
from datetime import datetime, timedelta, timezone

TRACKING_TITLE = "[github-backup] manager weekly fleet-network check"
TRACKING_MARKER = "<!-- github-backup-manager-tracking:v1 -->"
DEFAULT_ISSUE_REPO = "developing-today/code"


def token_env_name(owner):
    return "GHB_TOKEN_" + re.sub(r"[^A-Za-z0-9]", "_", owner).upper()


def gh_env(owner=None):
    env = dict(os.environ)
    if owner:
        override = env.get(token_env_name(owner))
        if override:
            env["GH_TOKEN"] = override
    return env


def _run(argv, owner=None):
    completed = subprocess.run(
        argv, capture_output=True, text=True, timeout=120, env=gh_env(owner)
    )
    if completed.returncode:
        detail = completed.stderr.strip() or completed.stdout.strip()
        raise RuntimeError(f"{' '.join(argv[:3])} failed: {detail[:400]}")
    return completed.stdout.strip()


def gh_json(argv, owner=None):
    return json.loads(_run(argv, owner=owner))


def workflow_runs(home_repo, workflow_file, owner):
    """Recent runs of workflow_file in home_repo, newest first.

    Returns (runs, error): error is None on success, else a short
    human-readable reason (a 404 here means the caller workflow is
    not installed in the home repo yet).
    """
    try:
        data = gh_json(
            [
                "gh",
                "api",
                f"repos/{home_repo}/actions/workflows/{workflow_file}/runs"
                "?per_page=100",
            ],
            owner=owner,
        )
    except RuntimeError as exc:
        message = str(exc)
        if "404" in message or "Not Found" in message:
            return [], "workflow not found in home repo"
        return [], message
    return data.get("workflow_runs", []), None


def judge(entry, days, now):
    """Judge one enabled store entry; returns a result dict."""
    result = {
        "owner": entry["owner"],
        "home_repo": entry.get("home_repo") or "-",
        "workflow_file": entry.get("workflow_file") or "-",
        "cron": entry.get("cron") or "-",
        "last_run": "-",
        "last_conclusion": "-",
        "verdict": "",
        "green": False,
    }
    if not entry.get("home_repo") or not entry.get("workflow_file"):
        result["verdict"] = "red — enabled but home_repo/workflow_file unset in store"
        return result
    runs, error = workflow_runs(
        entry["home_repo"], entry["workflow_file"], entry["owner"]
    )
    if error:
        result["verdict"] = f"red — {error}"
        return result
    cutoff = now - timedelta(days=days)
    window = []
    for run in runs:
        created = run.get("created_at") or ""
        try:
            created_at = datetime.strptime(created, "%Y-%m-%dT%H:%M:%SZ").replace(
                tzinfo=timezone.utc
            )
        except ValueError:
            continue
        if created_at >= cutoff:
            window.append((created_at, run))
    if not window:
        result["verdict"] = f"missing — no runs in past {days} days"
        return result
    window.sort(key=lambda item: item[0], reverse=True)
    _, last = window[0]
    result["last_run"] = last.get("created_at", "-")
    result["last_conclusion"] = last.get("conclusion") or last.get("status") or "-"
    if any(
        run.get("status") == "completed" and run.get("conclusion") == "success"
        for _, run in window
    ):
        result["verdict"] = "green"
        result["green"] = True
    else:
        result["verdict"] = f"red — no successful run in past {days} days"
    return result


def render_report(results, disabled, days, now, run_id):
    since = now - timedelta(days=days)
    green = sum(1 for r in results if r["green"])
    lines = [
        "# github-backup manager weekly check",
        "",
        f"- generated_at: {now.strftime('%Y-%m-%dT%H:%M:%SZ')}",
        f"- window: past {days} days (since {since.strftime('%Y-%m-%dT%H:%M:%SZ')})",
        f"- run_id: {run_id}",
        "- checker: infra/github-backup/bin/manager_check.py (#34346)",
        f"- enabled owners: {len(results)}; green: {green}; not green: {len(results) - green}",
        "",
        "| owner | home repo | workflow | cron | last run | last conclusion | verdict |",
        "| --- | --- | --- | --- | --- | --- | --- |",
    ]
    for r in results:
        lines.append(
            f"| {r['owner']} | {r['home_repo']} | {r['workflow_file']} | "
            f"{r['cron']} | {r['last_run']} | {r['last_conclusion']} | {r['verdict']} |"
        )
    lines += ["", "## Not yet installed (disabled in schedules.json)", ""]
    if disabled:
        for entry in disabled:
            lines.append(
                f"- {entry['owner']}: {entry.get('notes') or 'not yet installed'}"
            )
    else:
        lines.append("- none")
    lines += [
        "",
        "Green = at least one completed run with conclusion `success` in the "
        "window. The laptop backup timers retire only when every enabled "
        "owner is green (#34346).",
        "",
    ]
    return "\n".join(lines)


def find_tracking_issue(repo):
    """Open issue in repo carrying the tracking marker, else None."""
    issues = gh_json(
        [
            "gh",
            "api",
            f"repos/{repo}/issues?state=open&per_page=100",
            "--paginate",
            "--slurp",
        ],
        owner=repo.split("/")[0],
    )
    for page in issues:
        for issue in page:
            if "pull_request" in issue:
                continue
            if TRACKING_MARKER in (issue.get("body") or ""):
                return issue["number"]
            if issue.get("title") == TRACKING_TITLE:
                return issue["number"]
    return None


def post_report(repo, report):
    """Post report as one comment on the tracking issue; returns its number."""
    number = find_tracking_issue(repo)
    if number is None:
        body = (
            f"{TRACKING_MARKER}\n\n"
            "Standing tracking issue for the github-backup manager's weekly "
            "fleet-network check (#34346). Each weekly run of "
            "`infra/github-backup/bin/manager_check.py` (workflow "
            "`github-backup-manager.yml`) posts its full report here as one "
            "comment. Green = at least one completed, successful archive run "
            "per enabled owner in the past 7 days. The laptop backup timers "
            "retire only when every enabled owner is green.\n"
        )
        with tempfile.NamedTemporaryFile(
            "w", suffix=".md", delete=False, encoding="utf-8"
        ) as handle:
            handle.write(body)
            body_path = handle.name
        try:
            out = _run(
                [
                    "gh",
                    "issue",
                    "create",
                    "--repo",
                    repo,
                    "--title",
                    TRACKING_TITLE,
                    "--body-file",
                    body_path,
                ],
                owner=repo.split("/")[0],
            )
        finally:
            os.unlink(body_path)
        match = re.search(r"/issues/(\d+)", out)
        if not match:
            raise RuntimeError(f"could not parse created issue number from: {out!r}")
        number = int(match.group(1))
    with tempfile.NamedTemporaryFile(
        "w", suffix=".md", delete=False, encoding="utf-8"
    ) as handle:
        handle.write(report)
        report_path = handle.name
    try:
        _run(
            [
                "gh",
                "issue",
                "comment",
                str(number),
                "--repo",
                repo,
                "--body-file",
                report_path,
            ],
            owner=repo.split("/")[0],
        )
    finally:
        os.unlink(report_path)
    return number


def parse_args(argv):
    parser = argparse.ArgumentParser(
        prog="manager_check.py",
        description="Weekly fleet-network check for the github-backup manager (#34346).",
    )
    parser.add_argument(
        "--base-dir",
        default=os.path.dirname(os.path.dirname(os.path.abspath(__file__))),
        help="infra/github-backup directory holding config.json + schedules.json",
    )
    parser.add_argument("--days", type=int, default=7, help="lookback window in days")
    parser.add_argument(
        "--report",
        default="manager-check-report.md",
        help="where to write the markdown report",
    )
    parser.add_argument(
        "--issue-repo",
        default=DEFAULT_ISSUE_REPO,
        help="repository hosting the standing tracking issue",
    )
    parser.add_argument(
        "--no-post",
        action="store_true",
        help="do not find/create the tracking issue or post the report comment",
    )
    return parser.parse_args(argv)


def main(argv=None):
    args = parse_args(argv)
    config_path = os.path.join(args.base_dir, "config.json")
    store_path = os.path.join(args.base_dir, "schedules.json")
    try:
        with open(config_path, encoding="utf-8") as handle:
            config = json.load(handle)
        with open(store_path, encoding="utf-8") as handle:
            store = json.load(handle)
    except (OSError, json.JSONDecodeError) as exc:
        print(f"manager_check: unusable config/store: {exc}", file=sys.stderr)
        return 2
    entries = store.get("owners") or []
    known = {entry.get("owner") for entry in entries}
    missing = [o for o in config.get("owners", []) if o not in known]
    if missing:
        print(
            f"manager_check: config.json owners missing from schedules.json: {missing}",
            file=sys.stderr,
        )
        return 2
    now = datetime.now(timezone.utc)
    run_id = os.environ.get("GITHUB_RUN_ID", "local")
    results = [judge(e, args.days, now) for e in entries if e.get("enabled")]
    disabled = [e for e in entries if not e.get("enabled")]
    report = render_report(results, disabled, args.days, now, run_id)
    with open(args.report, "w", encoding="utf-8") as handle:
        handle.write(report)
    print(report)
    if not args.no_post:
        number = post_report(args.issue_repo, report)
        print(
            f"manager_check: report posted to "
            f"https://github.com/{args.issue_repo}/issues/{number}"
        )
    return 0 if all(r["green"] for r in results) else 1


if __name__ == "__main__":
    sys.exit(main())
