#!/usr/bin/env python3
"""Close the loop on stale `main CI failure:` trackers (code#36621).

The gap this closes: the fleet's CI watch files one tracking issue per
failing workflow per round (title `main CI failure: <workflow> (run
<id>)`, label `source/ci-watch`). When a *single* upstream outage makes
many workflows fail at once, dozens of trackers are filed and none of
them is ever closed by the watch itself: the watch only knows how to
file, not how to retire. On 2026-12-30 one pm-dispatch HTTP 530 outage
(Cloudflare error 1033, the dispatch tunnel origin unreachable) filed
30+ trackers, each naming a different workflow but the same root cause;
18 of them were still open on 2027-01-01 describing workflows that had
been green for days, burying the trackers that were still real.

This probe reconciles the two surfaces: an open tracker is STALE when
the same workflow has since completed a green run on the default branch
*after* the run the tracker cites. A stale tracker is commented (naming
the green run that superseded it) and closed, which re-arms the watch:
the design of that watch is one tracker per live breakage, so closing
is the correct retirement, never silence.

Default is observe-only: the probe prints the verdicts and writes
nothing. Pass `--apply` to comment on and close the STALE trackers.

Usage:
    reconcile.py [--apply] [--repo owner/name ...] [--now ISO8601]
                 [--label NAME] [--limit N] [--min-green N]
                 [--history N] [--report PATH] [--fixture PATH]

`--fixture` replaces every GitHub read with one JSON file so the whole
decision path runs offline in tests:

    {
      "issues": [{"number": 1, "title": "...", "labels": ["source/ci-watch"],
                  "createdAt": "..."}],
      "runs": {"<workflow>": [{"databaseId": 9, "workflowName": "<workflow>",
                               "conclusion": "success", "status": "completed",
                               "headBranch": "main", "createdAt": "..."}]}
    }

A run object carries the `gh run list` fields this probe uses. Fixture
mode never writes, even with `--apply`.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import shlex
import subprocess
import sys
from datetime import UTC, datetime

DEFAULT_REPO = "developing-today/code"
DEFAULT_LABEL = "source/ci-watch"
DEFAULT_LIMIT = 200
# A tracker must be superseded by at least this many consecutive green
# completed runs (newest first) to count as stale. One is enough for a
# workflow whose fix is one merge away; raise it for flaky suites.
DEFAULT_MIN_GREEN = 1
# Runs fetched per workflow. The cited failure run must appear in this
# window for the workflow name to be verified (see verdict_from_runs);
# busy workflows therefore skip rather than guess.
DEFAULT_HISTORY = 20
# Every gh call is bounded: a hung gh must never hang the reconcile pass.
GH_TIMEOUT_S = 90.0

ISSUE_TITLE = re.compile(r"^main CI failure: (?P<workflow>.+) \(run (?P<run>[0-9]+)\)$")
DEPENDABOT_JOB_TITLE = re.compile(
    r"^[a-z0-9_]+ in .+ for [a-z0-9_]+ - Update #[0-9]+$", re.I
)
CLOSE_MARKER = "<!-- ci-watch-reconcile:v1 -->"

# Labels that mean the issue is not a bare watch tracker: a live
# main-broken chain, an active remediation dispatch, or a human hold.
# The probe never closes any of these.
PROTECTED_LABELS = {
    "main-broken",
    "dispatch/remediate",
    "held",
    "user/owned",
    "do-not-auto-edit",
    "do-not-merge",
}

# One gh read or write can raise any of these; each is recorded as a
# per-issue error and the pass carries on.
GH_ERRORS = (
    subprocess.CalledProcessError,
    subprocess.TimeoutExpired,
    OSError,
    json.JSONDecodeError,
)


class UnverifiedWorkflow(Exception):
    """The title's workflow name does not resolve to one active workflow.

    Two real cases, both of which must never close a tracker:

    - Dependabot update titles name a job ("npm_and_yarn in /pkgs/id
      for ws - Update #..."), not a repository workflow.
    - A name shared by a live workflow and a retired one still listed
      by GitHub (`gh run list --workflow <name>` answers "could not
      resolve to a unique workflow"). The probe resolves the name itself
      instead (see live_resolver).
    """


def parse_ts(value):
    """Parse an ISO-8601 timestamp into an aware UTC datetime.

    `fromisoformat` accepts the trailing `Z` GitHub emits on Python
    3.11+, which is this repo's floor for scripts.
    """
    dt = datetime.fromisoformat(value)
    if dt.tzinfo is None:
        return dt.replace(tzinfo=UTC)
    return dt.astimezone(UTC)


def _ts(value):
    """parse_ts that returns None for missing/unparseable values."""
    if not isinstance(value, str):
        return None
    try:
        return parse_ts(value)
    except ValueError:
        return None


def completed_runs(runs, branch):
    """Completed runs of `branch`, newest first, with a usable timestamp.

    Runs on other branches, unfinished runs, and runs whose createdAt is
    missing or unparseable cannot prove a recovery, so they are dropped.
    """
    kept = []
    for run in runs:
        if not isinstance(run, dict):
            continue
        if run.get("status") not in (None, "completed"):
            continue
        if not run.get("conclusion"):
            continue
        if run.get("headBranch") not in (None, branch):
            continue
        created = _ts(run.get("createdAt"))
        if created is None:
            continue
        kept.append({**run, "_created": created})
    kept.sort(key=lambda r: (r["_created"], r.get("databaseId") or 0), reverse=True)
    return kept


def workflow_name_for_tracker(workflow):
    """Return the Actions workflow name represented by a watch title field.

    Dependabot reports package-manager job titles in the watch issue, but
    the cited run and run history belong to the repository's Dependabot
    workflow. Keep all other workflow names unchanged.
    """
    if DEPENDABOT_JOB_TITLE.fullmatch(workflow):
        return "Dependabot Updates"
    return workflow


def verdict_from_runs(issue, runs, *, branch, min_green, cited=None):
    """One tracker's verdict from that workflow's run history.

    `cited` is the run the tracker names, as fetched on its own (`gh run
    view`). Claiming a recovery needs that run's real workflow name and
    creation time, so a cited run that cannot be read is never closed
    over -- the verdict is `unverified-name` instead.

    Returns a dict with `verdict` in:

    - stale-green: the cited run's workflow matches the workflow named
      by the title (including known Dependabot job-title mapping) AND at
      least `min_green` consecutive newest completed default-branch
      runs, all newer than the cited run, are green.
    - still-red: a newer completed run exists and is not green, or the
      newest green run does not yet meet `min_green`.
    - unverified-name: the cited run cannot be read, or its workflow
      name does not match the title's resolved workflow (renamed/deleted
      workflows or unknown job-title formats) -- never close.
    - no-newer-run: the cited run is the newest completed run, so
      nothing proves a recovery -- never close.
    """
    match = ISSUE_TITLE.match(issue["title"])
    if not match:
        return {
            **issue,
            "verdict": "unparsed-title",
            "detail": "title does not match the watch's filing format",
        }
    workflow = match.group("workflow")
    cited_id = int(match.group("run"))

    if cited is None:
        return {
            **issue,
            "workflow": workflow,
            "cited_run": cited_id,
            "verdict": "unverified-name",
            "detail": "the cited run was not in the fetched runs",
        }
    expected_workflow = workflow_name_for_tracker(workflow)
    cited_workflow = cited.get("workflowName")
    if cited_workflow not in (None, expected_workflow):
        return {
            **issue,
            "workflow": workflow,
            "cited_run": cited_id,
            "verdict": "unverified-name",
            "detail": f"cited run {cited_id} belongs to workflow {cited_workflow!r}, not {workflow!r}",
        }
    cited_created = _ts(cited.get("createdAt"))
    if cited_created is None:
        return {
            **issue,
            "workflow": workflow,
            "cited_run": cited_id,
            "verdict": "unverified-name",
            "detail": f"cited run {cited_id} has no usable createdAt",
        }

    history = completed_runs(runs, branch)
    newer = [r for r in history if r["_created"] > cited_created]
    if not newer:
        return {
            **issue,
            "workflow": workflow,
            "cited_run": cited_id,
            "verdict": "no-newer-run",
            "detail": f"run {cited_id} is the newest completed {branch} run; no later run proves a recovery",
        }

    newest = newer[0]
    if newest["conclusion"] != "success":
        return {
            **issue,
            "workflow": workflow,
            "cited_run": cited_id,
            "verdict": "still-red",
            "detail": f"newest later run {newest.get('databaseId')} concluded {newest['conclusion']}",
            "newest": _run_view(newest),
        }

    streak = 0
    for run in newer:
        if run["conclusion"] != "success" or run["_created"] <= cited_created:
            break
        streak += 1
    if streak < min_green:
        return {
            **issue,
            "workflow": workflow,
            "cited_run": cited_id,
            "verdict": "still-red",
            "detail": f"only {streak} green run(s) since the failure; {min_green} required",
            "newest": _run_view(newest),
        }

    return {
        **issue,
        "workflow": workflow,
        "cited_run": cited_id,
        "verdict": "stale-green",
        "detail": f"{streak} green completed {branch} run(s) since the cited failure",
        "green_streak": streak,
        "newest": _run_view(newest),
    }


def _run_view(run):
    return {
        "databaseId": run.get("databaseId"),
        "conclusion": run.get("conclusion"),
        "createdAt": run.get("createdAt"),
        "url": run.get("url"),
        "displayTitle": run.get("displayTitle"),
    }


def label_names(issue):
    """Label names from either `gh` JSON (objects) or a fixture (strings)."""
    names = set()
    for label in issue.get("labels") or []:
        if isinstance(label, dict):
            if isinstance(label.get("name"), str):
                names.add(label["name"])
        elif isinstance(label, str):
            names.add(label)
    return names


def should_close(issue):
    """Labels that protect an issue from the reconcile pass."""
    return not (label_names(issue) & PROTECTED_LABELS)


def close_comment(verdict, repo):
    """The comment posted before closing a stale tracker."""
    newest = verdict["newest"]
    run_id = newest.get("databaseId")
    url = newest.get("url") or f"https://github.com/{repo}/actions/runs/{run_id}"
    return (
        f"{CLOSE_MARKER}\n"
        f"Reconciled as stale: `{verdict['workflow']}` has been green on the "
        f"default branch since the cited failure.\n\n"
        f"- Cited failure: run {verdict['cited_run']}\n"
        f"- Superseding green run: [{run_id}]({url}) "
        f"({newest.get('createdAt')})\n"
        f"- Evidence: {verdict['detail']}\n\n"
        "Closing to re-arm the CI watch: its design is one open tracker per "
        "live breakage, so a recovered tracker is retired by closing it. "
        "If this breakage returns, the watch files a fresh tracker.\n\n"
        "Filed by `scripts/fleet/ci-watch-reconcile` (observe-only "
        "reconciliation of the fleet's `source/ci-watch` trackers)."
    )


# --- GitHub access (gh CLI only) -------------------------------------------


def gh_command():
    """The GitHub CLI command prefix.

    `gh` in Actions (authenticated by the workflow token); a seat runs
    `CI_WATCH_GH="fleet gh"` so the fleet's rotating token owns the
    call (the repo's rule is `fleet gh`, never bare `gh`).
    """
    return shlex.split(os.environ.get("CI_WATCH_GH", "gh"))


def gh(args):
    """Run one `gh` command, bounded; return stdout."""
    return subprocess.run(
        gh_command() + args,
        capture_output=True,
        text=True,
        check=True,
        timeout=GH_TIMEOUT_S,
    ).stdout


def gh_json(args):
    out = gh(args)
    return json.loads(out) if out.strip() else []


def load_issues(repo, label, limit):
    return gh_json(
        [
            "issue",
            "list",
            "--repo",
            repo,
            "--state",
            "open",
            "--limit",
            str(limit),
            "--label",
            label,
            "--json",
            "number,title,labels,createdAt",
        ]
    )


def load_runs(repo, workflow, history):
    return gh_json(
        [
            "run",
            "list",
            "--repo",
            repo,
            "--workflow",
            str(workflow),
            "--branch",
            "main",
            "--limit",
            str(history),
            "--json",
            "databaseId,workflowName,conclusion,status,"
            + "headBranch,createdAt,url,displayTitle",
        ]
    )


def load_run(repo, run_id):
    """The run a tracker cites, fetched on its own."""
    return gh_json(
        [
            "run",
            "view",
            str(run_id),
            "--repo",
            repo,
            "--json",
            "databaseId,workflowName,conclusion,status,"
            + "headBranch,createdAt,url,displayTitle",
        ]
    )


def load_workflow_id(repo, workflow):
    """Resolve a workflow name to the id `gh run list --workflow` wants.

    GitHub keeps a workflow object for a retired workflow file, so a
    name can resolve ambiguously (daily-codebase-ideation.yml lists two
    names, one retired). Resolving here, to the single ACTIVE match,
    keeps the probe's `gh run list` call unambiguous; anything else is
    UnverifiedWorkflow, which never closes a tracker.
    """
    workflows = gh_json(
        [
            "workflow",
            "list",
            "--repo",
            repo,
            "--all",
            "--limit",
            "500",
            "--json",
            "id,name,path,state",
        ]
    )
    workflow = workflow_name_for_tracker(workflow)
    matches = [w for w in workflows if w.get("name") == workflow]
    active = [w for w in matches if w.get("state") == "active"]
    if len(active) == 1:
        return active[0]["id"]
    if not matches:
        raise UnverifiedWorkflow(
            f"no workflow named {workflow!r} (Dependabot update titles name a "
            "job, not a repository workflow)"
        )
    if not active:
        raise UnverifiedWorkflow(
            f"workflow {workflow!r} exists only in a non-active state "
            f"({', '.join(sorted(w.get('state') or '?' for w in matches))})"
        )
    raise UnverifiedWorkflow(
        f"workflow name {workflow!r} is ambiguous across "
        f"{len(active)} active workflows ({', '.join(w['path'] for w in active)})"
    )


def fixture_inputs(path):
    with open(path, encoding="utf-8") as handle:
        data = json.load(handle)
    issues = data.get("issues") or []
    runs = data.get("runs") or {}
    cited = data.get("cited") or {}
    return issues, runs, cited


def reconcile(repo, issues, runs_for, branch, min_green, cited_for=None):
    """Evaluate every issue.

    `runs_for(workflow)` supplies that workflow's recent run history and
    `cited_for(run_id)` the run the tracker names; with the latter
    omitted the cited run is looked up in the history (fixture mode).
    """
    verdicts = []
    for issue in issues:
        if not should_close(issue):
            verdicts.append(
                {
                    **issue,
                    "verdict": "protected-label",
                    "detail": "carries a hold or active-remediation label",
                }
            )
            continue
        match = ISSUE_TITLE.match(issue["title"])
        if not match:
            verdicts.append(
                {
                    **issue,
                    "verdict": "unparsed-title",
                    "detail": "title does not match the watch's filing format",
                }
            )
            continue
        workflow = match.group("workflow")
        cited_id = int(match.group("run"))
        try:
            runs = runs_for(workflow_name_for_tracker(workflow))
            cited = cited_for(cited_id) if cited_for else None
        except UnverifiedWorkflow as err:
            verdicts.append(
                {
                    **issue,
                    "workflow": workflow,
                    "cited_run": cited_id,
                    "verdict": "unverified-name",
                    "detail": str(err),
                }
            )
            continue
        except GH_ERRORS as err:
            verdicts.append(
                {
                    **issue,
                    "workflow": workflow,
                    "cited_run": cited_id,
                    "verdict": "probe-error",
                    "detail": str(err),
                }
            )
            continue
        verdicts.append(
            verdict_from_runs(
                issue, runs, branch=branch, min_green=min_green, cited=cited
            )
        )
    return verdicts


def already_commented(repo, number):
    """True when this probe already posted its close comment.

    Re-running an interrupted pass must not stack comments: the marker
    in close_comment is the probe's own idempotency key.
    """
    try:
        data = gh_json(
            ["issue", "view", str(number), "--repo", repo, "--json", "comments"]
        )
    except GH_ERRORS:
        return False
    for comment in data.get("comments") or []:
        body = comment.get("body") if isinstance(comment, dict) else None
        if isinstance(body, str) and CLOSE_MARKER in body:
            return True
    return False


def close_issue(repo, number):
    """Close an issue with the environment's supported reason wording.

    The fleet `gh` forks GitHub's new issue state reasons (implemented /
    superseded / cancelled / started-incorrectly, where `superseded`
    additionally requires a successor item) while the upstream CLI in
    Actions still takes completed / "not planned", so try the wording
    the environment accepts instead of hard-coding one.
    """
    for reason in ("implemented", "completed"):
        try:
            gh(["issue", "close", str(number), "--repo", repo, "--reason", reason])
            return
        except GH_ERRORS:
            continue
    gh(["issue", "close", str(number), "--repo", repo])


def apply_verdicts(repo, verdicts):
    """Comment on and close the stale-green trackers; return outcomes."""
    outcomes = []
    for verdict in verdicts:
        if verdict["verdict"] != "stale-green":
            continue
        number = verdict["number"]
        try:
            if not already_commented(repo, number):
                gh(
                    [
                        "issue",
                        "comment",
                        str(number),
                        "--repo",
                        repo,
                        "--body",
                        close_comment(verdict, repo),
                    ]
                )
            close_issue(repo, number)
            outcomes.append({"number": number, "action": "closed"})
        except GH_ERRORS as err:
            outcomes.append({"number": number, "action": "failed", "detail": str(err)})
    return outcomes


def render(results, outcomes, apply):
    lines = []
    order = {"stale-green": 0, "still-red": 1}
    for result in sorted(
        results, key=lambda r: (order.get(r["verdict"], 2), -r["number"])
    ):
        row = f"{result['number']}\t{result['verdict']}\t{result.get('workflow', '-')}"
        if result.get("detail"):
            row += f"\t{result['detail']}"
        lines.append(row)
    if outcomes:
        lines.append("")
        for outcome in outcomes:
            lines.append(
                f"apply\t{outcome['number']}\t{outcome['action']}"
                + (f"\t{outcome['detail']}" if outcome.get("detail") else "")
            )
    elif not apply:
        stale = sum(1 for r in results if r["verdict"] == "stale-green")
        lines.append("")
        lines.append(f"observe-only: {stale} tracker(s) would be closed with --apply")
    return "\n".join(lines)


def counts(results):
    out = {}
    for result in results:
        out[result["verdict"]] = out.get(result["verdict"], 0) + 1
    return out


def main(argv):
    parser = argparse.ArgumentParser(
        prog="reconcile.py",
        description="Reconcile the fleet's source/ci-watch trackers against "
        "current run history: close trackers a later green run "
        "has superseded, and never touch anything else.",
    )
    parser.add_argument(
        "--apply",
        action="store_true",
        help="comment on and close the stale trackers (default observe-only)",
    )
    parser.add_argument(
        "--repo",
        action="append",
        default=None,
        help=f"repository to reconcile (repeatable; default {DEFAULT_REPO})",
    )
    parser.add_argument(
        "--now", default=None, help="ISO-8601 reference time (informational only)"
    )
    parser.add_argument(
        "--label",
        default=DEFAULT_LABEL,
        help=f"tracker label (default {DEFAULT_LABEL})",
    )
    parser.add_argument(
        "--limit",
        type=int,
        default=DEFAULT_LIMIT,
        help=f"maximum open trackers read (default {DEFAULT_LIMIT})",
    )
    parser.add_argument(
        "--min-green",
        type=int,
        default=DEFAULT_MIN_GREEN,
        help=f"consecutive green runs required (default {DEFAULT_MIN_GREEN})",
    )
    parser.add_argument(
        "--history",
        type=int,
        default=DEFAULT_HISTORY,
        help=f"runs fetched per workflow (default {DEFAULT_HISTORY})",
    )
    parser.add_argument(
        "--branch",
        default="main",
        help="default branch whose runs decide recovery (default main)",
    )
    parser.add_argument(
        "--report", default=None, help="write the full JSON verdicts to this path"
    )
    parser.add_argument(
        "--fixture",
        default=None,
        help="JSON inputs replacing every GitHub read (never writes)",
    )
    args = parser.parse_args(argv)

    if args.limit < 1 or args.min_green < 1 or args.history < 2:
        parser.error("--limit and --min-green must be >= 1 and --history >= 2")
    if args.now is not None:
        parse_ts(args.now)  # reject an unparseable --now before any read
    repos = args.repo or [DEFAULT_REPO]

    all_results = []
    outcomes = []
    if args.fixture:
        issues, runs_by_workflow, fixture_cited = fixture_inputs(args.fixture)

        def cited_for(run_id):
            explicit = (fixture_cited or {}).get(str(run_id))
            if explicit:
                return explicit
            for workflow_runs in runs_by_workflow.values():
                for candidate in workflow_runs:
                    if candidate.get("databaseId") == run_id:
                        return candidate
            return None

        for repo in repos:
            results = reconcile(
                repo,
                issues,
                lambda w: runs_by_workflow.get(w, []),
                args.branch,
                args.min_green,
                cited_for,
            )
            all_results.extend(results)
            if args.apply:
                print(
                    "fixture mode is observe-only: no GitHub writes performed",
                    file=sys.stderr,
                )
    else:
        cache = {}
        cited_cache = {}
        workflow_ids = {}
        for repo in repos:
            issues = load_issues(repo, args.label, args.limit)

            def runs_for(workflow, repo=repo):
                if workflow not in workflow_ids:
                    workflow_ids[workflow] = load_workflow_id(repo, workflow)
                if workflow not in cache:
                    cache[workflow] = load_runs(
                        repo, workflow_ids[workflow], args.history
                    )
                return cache[workflow]

            def cited_for(run_id, repo=repo):
                if run_id not in cited_cache:
                    cited_cache[run_id] = load_run(repo, run_id)
                return cited_cache[run_id]

            results = reconcile(
                repo, issues, runs_for, args.branch, args.min_green, cited_for
            )
            all_results.extend([{**r, "repo": repo} for r in results])
            if args.apply:
                outcomes.extend(apply_verdicts(repo, results))

    if args.report:
        with open(args.report, "w", encoding="utf-8") as handle:
            json.dump(
                {
                    "results": all_results,
                    "outcomes": outcomes,
                    "counts": counts(all_results),
                },
                handle,
                indent=2,
            )
            handle.write("\n")

    print(render(all_results, outcomes, args.apply))
    summary = counts(all_results)
    print(
        "\nsummary: " + ", ".join(f"{k}={v}" for k, v in sorted(summary.items())),
        file=sys.stderr,
    )
    failures = [o for o in outcomes if o["action"] == "failed"]
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
