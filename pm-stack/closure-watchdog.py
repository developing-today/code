#!/usr/bin/env python3
"""Closure watchdog (code#10105) — reopen issues automation wrongly closes.

The developing-today[bot] status automation (Kaneo's GitHub sync) has
closed issues seconds after a PR merge that merely *referenced* them —
no closing keyword, work deliberately left open (defect #7610, fixed at
the source 2026-11-14 by moving Kaneo's onPRMerge transition to
in-review, and asserted continuously by pm-stack/kaneo-sync-guard.py).
This watchdog is the outer safety net for every close path the guard
cannot see (a re-connect restoring the upstream default, a task moved
to Done inside Kaneo, a future regression): it polls recent issue-close
events in the app-covered repos and reopens an automation close when

  (a) the issue still has OPEN native sub-issues, or
  (b) the closing PR referenced the issue WITHOUT a closing keyword
      (Closes/Fixes/Resolves #n) in its title/body — a Refs-only merge.

On a wrongful close it reopens the issue, removes the status:done
label, and posts a short evidence comment naming the closing actor,
the close time, the closing PR, and which rule fired.

Legitimate closes are left untouched: a closing keyword in the closing
PR makes the close legitimate, and a human close (including a human
close within HUMAN_GUARD_SECONDS before a bot echo close) is never
reopened.

State is a JSON watermark file: per repo, the newest close-event time
processed. Each close event is processed once; the watermark advances
past skipped events too. The file also keeps _pending_repairs: issues
that were reopened but whose label removal or evidence comment failed.
A reopened issue drops out of the closed-issue scan, so each run
retries those steps first until they succeed (#21327). Within a repo
the watermark is also checkpointed to the state file after
every examined close, so a run killed mid-repo resumes from
the last examined close instead of the repo's start — the
2026-12-12 catch-up sweep was killed by a sandbox restart
25 minutes in and, saving only per repo, lost every close it
had examined.

The original 2026-11-14 implementation lived only in the Muse sandbox
(~/workspace/closure-watchdog/) and was lost in the 2026-11-21 sandbox
recovery — the live cron job and the script both vanished while
doc/fleet-schedule-registry.md kept listing the job as enabled. This
repo-owned copy is the durable replacement; the sandbox cron job runs
it from a checkout of this repo.

Run (gh CLI only, on the Muse sandbox):
  python3 pm-stack/closure-watchdog.py [--dry-run] [--state PATH]
"""

import argparse
import json
import os
import re
import subprocess
import sys
import urllib.parse
from datetime import datetime, timedelta, timezone
from pathlib import Path

REPOS = [
    "developing-today/code",
    "developing-today-forks/opencode",
    "developing-today-forks/openchamber",
]

# Actors whose closes this watchdog polices. Human closes are never
# reopened; other bots are left alone unless listed here.
AUTOMATION_ACTORS = {"developing-today[bot]"}

DONE_LABEL = "status:done"

# A human close this many seconds before a bot close marks the bot
# close as an echo of the human's action, not an automation decision.
HUMAN_GUARD_SECONDS = 120

# A merged PR counts as the closing PR when it merged within this
# window before the close (the observed bot closes land seconds after
# the merge; the window is generous to timeline read lag).
PR_MERGE_WINDOW_SECONDS = 900

# Re-scan overlap behind the watermark so a close whose timeline read
# lagged a run is still seen exactly once (the watermark comparison,
# not the scan window, decides what is new).
SCAN_OVERLAP_SECONDS = 3600

# Hard bound on every gh subprocess call (#18151). The fleet gh cache
# daemon has an accepts-but-never-answers failure mode; with no
# timeout one wedged call hung the whole watchdog run silently until
# the cron job's own timeout killed it, and because state was saved
# only at the very end, every later run restarted from the same
# watermarks — a livelock. A bounded call surfaces as a named error.
GH_TIMEOUT_SECONDS = 30

# Width of one recently-closed chunk, in days. The list call for a
# busy repo over a long backlog window returns thousands of issues
# (the code repo had ~2,800 closed in the 16 days from 2026-11-25),
# and fetching them all inside one subprocess call blows the 30s
# bound above — the 2026-12-12 catch-up run proved it twice, and
# the code repo was SKIPPED with its watermark pinned. One day is
# ~170 closes on the code repo, ~2 pages: each page fetch is its
# own bounded call, so no single call can time out on volume.
LIST_CHUNK_DAYS = 1

# Hard cap on pages fetched for one chunk walk. The busiest
# measured day on the code repo is 24 pages; 50 is 5,000 issues
# in a window, far past anything real. The cap exists so a pathological Link cycle (a
# next URL that keeps pointing at the same page) cannot page
# forever inside the run. Hitting the cap no longer fails the
# chunk, though: it subdivides the window and walks each half
# (see _recently_closed_chunk). Only a window already at the
# minimum width still fails loudly — as a skipped repo — when it
# overflows, because there a Link cycle is the plausible cause.
LIST_MAX_PAGES_PER_CHUNK = 50

# Smallest window a chunk may subdivide into. Subdivision halves
# the window each level, so from a 1-day chunk the depth is at
# most ~5 (24h → 12h → 6h → 3h → 1.5h → 45m): termination is
# guaranteed by the strictly shrinking width, and a window this
# small overflowing the 50-page cap means >5,000 closed issues
# updated inside an hour — ~50x the code repo's busiest measured
# hour — which is a wedged Link cycle, not real volume.
LIST_MIN_CHUNK = timedelta(hours=1)

CLOSING_KEYWORD = re.compile(
    r"\b(?:close[sd]?|fix(?:e[sd])?|resolve[sd]?)\s+#(\d+)", re.IGNORECASE
)


def parse_iso(ts):
    return datetime.fromisoformat(ts.replace("Z", "+00:00"))


def has_closing_keyword(text, issue_number):
    """True when text carries a closing keyword for this issue."""
    if not text:
        return False
    return any(int(m.group(1)) == issue_number for m in CLOSING_KEYWORD.finditer(text))


def find_closing_pr(events, close_time):
    """The merged PR whose merge most plausibly triggered this close.

    Timeline cross-referenced events carry the source issue; a source
    that is a pull request merged inside the window before the close
    qualifies. The latest such merge wins.
    """
    best = None
    for ev in events:
        if ev.get("event") != "cross-referenced":
            continue
        src = (ev.get("source") or {}).get("issue") or {}
        pr = src.get("pull_request") or {}
        merged_at = pr.get("merged_at")
        if not merged_at:
            continue
        delta = (close_time - parse_iso(merged_at)).total_seconds()
        if 0 <= delta <= PR_MERGE_WINDOW_SECONDS:
            if best is None or merged_at > best["merged_at"]:
                best = {
                    "number": src.get("number"),
                    "title": src.get("title") or "",
                    "body": src.get("body") or "",
                    "merged_at": merged_at,
                }
    return best


def decide_close(
    *, actor, human_close_before, open_sub_issues, closing_pr, issue_number
):
    """Verdict for one close event.

    Returns (rules_fired, reason). A non-empty rules_fired means the
    close is wrongful and the issue must be reopened; an empty list
    with a reason means the close is left untouched.
    """
    if actor not in AUTOMATION_ACTORS:
        return [], f"close actor {actor!r} is not a policed automation"
    if human_close_before:
        return [], "human close inside the guard window before this bot close"
    rules = []
    if open_sub_issues > 0:
        rules.append("open-sub-issues")
    if closing_pr is not None and not has_closing_keyword(
        f"{closing_pr['title']}\n{closing_pr['body']}", issue_number
    ):
        rules.append("refs-only-merge")
    if rules:
        return rules, "wrongful automation close"
    if closing_pr is not None:
        return [], "closing PR carries a closing keyword for this issue"
    return [], "no open sub-issues and no linked merged PR"


def evidence_comment(*, actor, closed_at, closing_pr, rules):
    lines = [
        "Closure watchdog (#10105): reopening this issue — it was closed "
        f"by {actor} at {closed_at} and the close matches the wrongful-close "
        "rule(s): " + ", ".join(rules) + ".",
    ]
    if closing_pr is not None:
        lines.append(
            f"Closing PR: #{closing_pr['number']} (merged {closing_pr['merged_at']})."
        )
    if "open-sub-issues" in rules:
        lines.append("The issue still has open sub-issues.")
    if "refs-only-merge" in rules:
        lines.append(
            "The closing PR referenced this issue without a closing keyword "
            "(Closes/Fixes/Resolves) — a Refs-only merge must not close it."
        )
    return "\n".join(lines)


class _ChunkOverflow(RuntimeError):
    """One chunk walk hit LIST_MAX_PAGES_PER_CHUNK.

    A RuntimeError so a minimum-width window that still overflows
    propagates exactly like any other list failure (process_repo
    skips the repo, watermark untouched); wider windows catch it
    in _recently_closed_chunk and subdivide instead of failing.
    """


class GhClient:
    """The gh boundary. Tests replace this with an in-memory fake."""

    def run(self, args, check=True):
        try:
            out = subprocess.run(
                ["gh"] + args,
                capture_output=True,
                text=True,
                timeout=GH_TIMEOUT_SECONDS,
            )
        except subprocess.TimeoutExpired:
            raise RuntimeError(
                f"gh {' '.join(args[:3])} timed out after "
                f"{GH_TIMEOUT_SECONDS}s (wedged gh call, #18151)"
            ) from None
        if check and out.returncode != 0:
            raise RuntimeError(
                f"gh {' '.join(args[:3])} failed: {out.stderr.strip()[:300]}"
            )
        return out

    def api(self, path):
        out = self.run(["api", path])
        return json.loads(out.stdout) if out.stdout.strip() else None

    def api_paginated(self, path):
        # --paginate follows the response's Link: rel="next" URL
        # verbatim and concatenates every page into one JSON array.
        # For large result sets GitHub serves that next link with a
        # cursor instead of an offset, so this never sends a `page`
        # parameter (see recently_closed_issues, #23224).
        out = self.run(["api", "--paginate", path])
        return json.loads(out.stdout) if out.stdout.strip() else []

    def api_page(self, path):
        """One page of a list endpoint, plus the next-page URL.

        Returns (items, next_path). Uses `gh api -i` so the Link
        header is visible: --paginate would fetch every page inside
        one subprocess call and re-create the 30s timeout on a large
        result set — this is the page layer the chunked
        recently-closed list walks instead (see
        recently_closed_issues). next_path is the verbatim Link
        rel="next" URL (a cursor URL served by GitHub, never a
        `page` parameter constructed here — #23224) or None when
        there is no next page.
        """
        out = self.run(["api", "-i", path])
        lines = out.stdout.splitlines()
        try:
            blank = lines.index("")
        except ValueError:
            blank = len(lines)
        head = lines[:blank]
        body = "\n".join(lines[blank + 1:]) if blank < len(lines) else ""
        next_path = None
        for line in head:
            if line.lower().startswith("link:"):
                match = re.search(r'<([^>]+)>;\s*rel="next"', line)
                if match:
                    next_path = match.group(1)
                break
        return (json.loads(body) if body.strip() else []), next_path

    def _recently_closed_chunk(self, repo, chunk_start, chunk_end):
        """Closed issues updated in [chunk_start, chunk_end).

        Walks the window page by page (see _walk_chunk_pages). If
        the walk hits the page cap, the window is split in half
        and each half is walked instead, recursively: a shifted
        chunk grid can put two busy half-days inside one 1-day
        chunk (>5,000 updated closes), and the 2026-12-12 sweep
        proved that window can never pass a hard cap — the
        watermark checkpointed into the middle of it, the chunk
        failed, and every rerun rebuilt the identical grid and
        failed identically. Subdivision terminates because each
        level strictly halves the window width and a window at
        LIST_MIN_CHUNK that still overflows re-raises, so the repo
        skips cleanly with its watermark untouched (the skip
        guard). Halves merge in order, deduped by issue number
        with the first occurrence kept — the same merge the
        caller applies across chunks — because the second half's
        `since` re-offers the boundary-exact close the first half
        already kept.
        """
        try:
            return self._walk_chunk_pages(repo, chunk_start, chunk_end)
        except _ChunkOverflow:
            if chunk_end - chunk_start <= LIST_MIN_CHUNK:
                raise
            mid = chunk_start + (chunk_end - chunk_start) / 2
            merged = []
            seen = set()
            for item in self._recently_closed_chunk(
                repo, chunk_start, mid
            ) + self._recently_closed_chunk(repo, mid, chunk_end):
                number = item.get("number")
                if number in seen:
                    continue
                seen.add(number)
                merged.append(item)
            return merged

    def _walk_chunk_pages(self, repo, chunk_start, chunk_end):
        """One window's page walk. Raises _ChunkOverflow at the cap.

        Fetches page by page with one gh call per page — each with
        its own 30s budget — and stops at the first item updated
        after chunk_end: the list is sorted by updated_at ascending,
        so every later page is past the chunk too. The chunk end is
        inclusive (an item updated exactly at chunk_end is kept
        here, and the next chunk's `since` re-offers it — the caller
        dedupes by number), so no boundary-exact close can fall
        between two chunks. A page fetch is retried once (#18190
        pattern); a persistent failure raises and process_repo
        skips the repo with its watermark untouched.
        """
        query = urllib.parse.urlencode(
            {
                "state": "closed",
                "since": chunk_start.isoformat(),
                "sort": "updated",
                "direction": "asc",
                "per_page": 100,
            }
        )
        path = f"repos/{repo}/issues?{query}"
        out = []
        pages = 0
        while path is not None:
            pages += 1
            if pages > LIST_MAX_PAGES_PER_CHUNK:
                raise _ChunkOverflow(
                    f"recently-closed chunk for {repo} exceeded "
                    f"{LIST_MAX_PAGES_PER_CHUNK} pages"
                )
            try:
                items, path = self.api_page(path)
            except RuntimeError:
                items, path = self.api_page(path)
            for item in items:
                updated = item.get("updated_at")
                if updated and parse_iso(updated) > chunk_end:
                    return out
                out.append(item)
        return out

    def recently_closed_issues(self, repo, since_iso):
        # Percent-encode the query: since_iso carries a "+00:00" UTC
        # offset, and a raw "+" in a query string decodes as a space,
        # which makes GitHub silently return an empty list (found
        # live 2026-11-25 during the #10105 fixture verification --
        # the watchdog saw no closes at all).
        # Read through every page (#18190): the list is sorted by
        # updated_at ascending and `since` filters on updated_at, not
        # closed_at, so a busy repo has more than one page of closed
        # issues updated since the watermark — old closes re-touched
        # by later activity fill the early pages. Reading only page 1
        # pinned the developing-today/code watermark at 2026-11-25:
        # current closes sit on later pages and were never examined,
        # so the watermark never advanced. The fork repos have few
        # enough closed issues that one page sufficed, which is why
        # only the code watermark was stuck.
        # Cursor pagination, not offset pagination (#23224): the
        # #18190 fix walked ?page=1, 2, ... and GitHub 422s that on
        # a large result set ("Pagination with the page parameter is
        # not supported for large datasets, please use cursor based
        # pagination") — the 2026-12-12 catch-up run proved it at
        # page=100 on the code repo's 16-day backlog window, and the
        # whole code repo was SKIPPED. api_paginated follows the
        # Link rel="next" cursor, so no `page` parameter is sent.
        # Chunked by day (this fix): cursor pagination alone did
        # not save the code repo — one --paginate call still has to
        # fetch every page inside a single 30s-bounded subprocess,
        # and ~2,800 closes over 16 days never fit. The 2026-12-12
        # catch-up run timed the list call out twice (main run +
        # retry), so the code watermark stayed pinned at
        # 2026-11-25. The window is now split into 1-day chunks
        # and each chunk is walked page by page (one bounded gh
        # call per page, early stop at the chunk end), so no single
        # call's volume can time out; the chunks are merged and
        # deduped by issue number below.
        # Adaptive subdivision (this fix): even a 1-day chunk can
        # overflow the per-chunk page cap when the checkpointed
        # watermark shifts the grid so two busy half-days land in
        # one chunk — the 2026-12-12 sweep checkpointed the code
        # watermark to 19:07Z, rebuilt that grid on every rerun,
        # and skipped the repo at the same chunk forever. A chunk
        # that hits the cap now splits in half and walks each half
        # instead of failing (see _recently_closed_chunk).
        start = parse_iso(since_iso)
        end = datetime.now(timezone.utc)
        issues = []
        seen = set()
        chunk_start = start
        while chunk_start < end:
            chunk_end = min(
                chunk_start + timedelta(days=LIST_CHUNK_DAYS), end
            )
            for item in self._recently_closed_chunk(
                repo, chunk_start, chunk_end
            ):
                if "pull_request" in item:
                    continue
                number = item.get("number")
                if number in seen:
                    continue
                seen.add(number)
                issues.append(item)
            chunk_start = chunk_end
        return issues

    def timeline(self, repo, number):
        # Read through every page (#18190): the timeline is
        # chronological, so page 1 alone holds the OLDEST events —
        # on an issue with more than 100 timeline events the close
        # event (and the cross-references around it) sits on a later
        # page and latest_close finds no close at all. Such an issue
        # was silently skipped as unexaminable while the watermark
        # still advanced past its close on other issues' evidence —
        # the watermark must only advance past closes actually
        # examined.
        # Cursor pagination, not offset pagination (#23235): the
        # #18190 fix walked ?page=1, 2, ... and the same walk 422s
        # on a large result set ("Pagination with the page
        # parameter is not supported for large datasets, please use
        # cursor based pagination") — proven live for the
        # recently-closed list at page=100 (#23224). api_paginated
        # follows the Link rel="next" cursor, so no `page`
        # parameter is sent.
        return (
            self.api_paginated(
                f"repos/{repo}/issues/{number}/timeline?per_page=100"
            )
            or []
        )

    def open_sub_issue_count(self, repo, number):
        # Cursor pagination, not a single page (#23249): the old
        # single `per_page=100` read missed open sub-issues past
        # the first 100, so the open-sub-issues rule under-fired.
        # api_paginated follows the Link rel="next" cursor, so no
        # `page` parameter is sent (same fix as #23224/#23235).
        subs = (
            self.api_paginated(
                f"repos/{repo}/issues/{number}/sub_issues?per_page=100"
            )
            or []
        )
        return sum(1 for s in subs if s.get("state") == "open")

    def reopen(self, repo, number):
        self.run(
            ["api", "-X", "PATCH", f"repos/{repo}/issues/{number}", "-f", "state=open"]
        )

    def remove_label(self, repo, number, label):
        # A 404 means the label is already off the issue, which is the
        # state we want. Any other failure is raised (#21327): it used
        # to be swallowed, so a reopened issue could keep status:done
        # with nothing ever noticing.
        out = self.run(
            ["api", "-X", "DELETE", f"repos/{repo}/issues/{number}/labels/{label}"],
            check=False,
        )
        if out.returncode != 0 and "HTTP 404" not in (out.stderr or ""):
            raise RuntimeError(
                f"gh label delete {repo}#{number} failed: "
                f"{(out.stderr or '').strip()[:300]}"
            )

    def comment(self, repo, number, body):
        self.run(
            [
                "api",
                "-X",
                "POST",
                f"repos/{repo}/issues/{number}/comments",
                "-f",
                f"body={body}",
            ]
        )


def latest_close(events):
    """(closed_at_iso, actor, human_close_before) of the newest close."""
    closes = [e for e in events if e.get("event") == "closed"]
    if not closes:
        return None
    last = max(closes, key=lambda e: e["created_at"])
    close_time = parse_iso(last["created_at"])
    human_before = any(
        e is not last
        and (e.get("actor") or {}).get("login") not in AUTOMATION_ACTORS
        and 0
        <= (close_time - parse_iso(e["created_at"])).total_seconds()
        <= HUMAN_GUARD_SECONDS
        for e in closes
    )
    return last["created_at"], (last.get("actor") or {}).get("login"), human_before


def _read_with_retry(read, repo, number):
    """One retry for a per-issue gh read (#18190): a single wedged
    call is often transient, and the retry is what lets the caller
    distinguish a blip from a genuinely stuck call before skipping."""
    try:
        return read(repo, number)
    except RuntimeError:
        return read(repo, number)


# Repair steps that may still be owed after a reopen (#21327). The
# reopen itself is never pending: until it succeeds the issue is still
# closed and the next run's closed-issue scan re-examines it.
REPAIR_STEPS = ("remove_label", "comment")

# State-file key for repairs left half-done by a failed gh call. It is
# not a repo name, so the per-repo watermark loop never touches it.
PENDING_KEY = "_pending_repairs"


def _retry_once(call, *args):
    """One immediate retry for a gh mutation, as _read_with_retry does
    for reads: most failures here are a single transient blip."""
    try:
        return call(*args)
    except RuntimeError:
        return call(*args)


def finish_repair(client, repair):
    """Run the repair steps still owed for one reopened issue.

    repair is {"repo", "issue", "body", "steps"}. Each step that
    succeeds is dropped from steps; the first that fails (after one
    retry) stops the sequence. Returns the repair with the steps still
    owed, or None once nothing is owed.
    """
    repo, number = repair["repo"], repair["issue"]
    steps = list(repair["steps"])
    while steps:
        step = steps[0]
        try:
            if step == "remove_label":
                _retry_once(client.remove_label, repo, number, DONE_LABEL)
            elif step == "comment":
                _retry_once(client.comment, repo, number, repair["body"])
        except RuntimeError as exc:
            print(
                f"closure-watchdog: {repo}#{number} repair step {step} "
                f"failed, kept for the next run — {exc}",
                flush=True,
            )
            return dict(repair, steps=steps)
        steps.pop(0)
    return None


def retry_pending_repairs(client, pending):
    """Retry every repair a previous run left half-done (#21327).
    Returns the repairs still owed."""
    still_owed = []
    for repair in pending or []:
        left = finish_repair(client, repair)
        if left is None:
            print(
                f"closure-watchdog: {repair['repo']}#{repair['issue']} "
                "pending repair completed",
                flush=True,
            )
        else:
            still_owed.append(left)
    return still_owed


def _running_watermark(examined, skip_floor, watermark_iso, pending_closes):
    """The watermark as it stands mid-run, for checkpointing.

    The base is the final-watermark computation (max examined,
    capped below skip_floor) — but a checkpoint must never advance
    past a close that has not been examined: the recently-closed
    list is sorted by updated_at, not closed_at, so an unexamined
    close later in the list can carry an EARLIER closed_at than one
    already examined, and the next run drops closes with
    closed_at <= watermark, so advancing past it would skip it
    forever. The running watermark is therefore capped one second
    before the earliest pending (not-yet-examined, in-scope) close,
    and clamped to never move backward from the incoming watermark.
    A pending close with no known time blocks advancement entirely.
    """
    if skip_floor is not None:
        before_skip = [c for c in examined if c < skip_floor]
        candidate = max(before_skip) if before_skip else watermark_iso
    elif examined:
        candidate = max(examined)
    else:
        candidate = watermark_iso
    pending = list(pending_closes or [])
    if any(p is None for p in pending):
        return watermark_iso
    if pending:
        cap = parse_iso(min(pending)) - timedelta(seconds=1)
        cap_iso = cap.astimezone(timezone.utc).isoformat().replace(
            "+00:00", "Z"
        )
        if candidate is None or cap_iso < candidate:
            candidate = cap_iso
    if (
        candidate is not None
        and watermark_iso is not None
        and candidate < watermark_iso
    ):
        candidate = watermark_iso
    return candidate


def process_repo(
    client, repo, watermark_iso, dry_run=False, on_progress=None
):
    """Process every close newer than the watermark.

    Returns (actions, new_watermark_iso). actions is a list of dicts
    describing each reopen performed (or, in dry-run, that would be
    performed). The watermark advances past every close examined,
    fired or skipped, so each close is processed once.

    A per-issue gh failure (e.g. a timeline call timing out, #18190)
    is NOT fatal: the read is retried once, then the issue is logged
    and skipped and the run continues with the remaining issues. A
    skipped close is not "examined", so the watermark never advances
    past it — it is re-examined on the next run. The same holds for
    the recently-closed list call itself: if it fails, the repo is
    skipped with its watermark untouched and the run continues with
    the remaining repos.

    on_progress, when given, is called after every issue with the
    running watermark (see _running_watermark); main() wires it
    to the state file, so a run killed mid-repo resumes from the
    last examined close instead of the repo's starting watermark.
    """
    if watermark_iso:
        since = parse_iso(watermark_iso) - timedelta(seconds=SCAN_OVERLAP_SECONDS)
    else:
        since = datetime.now(timezone.utc) - timedelta(hours=1)
    actions = []
    examined = []
    skip_floor = None
    try:
        issues = client.recently_closed_issues(repo, since.isoformat())
    except RuntimeError as exc:
        # Non-fatal (#18190): the list call is a gh call too, and a
        # wedged one must not kill the run — the remaining repos
        # still deserve their sweep and the run its summary. No
        # close was examined, so the watermark stays exactly where
        # it was and every close is re-offered next run.
        print(
            f"closure-watchdog: {repo}: SKIPPED — recently-closed list failed: {exc}",
            flush=True,
        )
        return [], watermark_iso
    print(
        f"closure-watchdog: {repo}: {len(issues)} recently closed "
        f"issue(s) since {since.isoformat()} (watermark {watermark_iso})",
        flush=True,
    )
    # Checkpoint support: suffix minima of the list entries' close
    # times. pending_min[i] is the earliest in-scope list closed_at
    # among issues[i:] (None when there is none) and
    # pending_blocked[i] is True when any of issues[i:] carries no
    # list closed_at at all. In-scope means newer than the incoming
    # watermark: an older list entry was processed by an earlier
    # run and must not hold the checkpoint back.
    pending_min = [None] * (len(issues) + 1)
    pending_blocked = [False] * (len(issues) + 1)
    for i in range(len(issues) - 1, -1, -1):
        listed = issues[i].get("closed_at")
        pending_min[i] = pending_min[i + 1]
        pending_blocked[i] = pending_blocked[i + 1]
        if listed is None:
            pending_blocked[i] = True
        elif not watermark_iso or listed > watermark_iso:
            if pending_min[i] is None or listed < pending_min[i]:
                pending_min[i] = listed
    # Closes whose timeline shows no close event: the close could
    # not be examined, so its list closed_at stays pending for the
    # rest of the run and no checkpoint advances past it.
    unresolved = []
    for idx, issue in enumerate(issues):
        number = issue["number"]
        closed_at = None
        try:
            try:
                events = _read_with_retry(client.timeline, repo, number)
                close = latest_close(events)
                if close is None:
                    listed = issue.get("closed_at")
                    if (
                        listed is None
                        or not watermark_iso
                        or listed > watermark_iso
                    ):
                        unresolved.append(listed)
                    continue
                closed_at, actor, human_before = close
                if watermark_iso and closed_at <= watermark_iso:
                    continue
                # Progress as each close is examined (#18151): if the run is
                # killed later, the output shows exactly where it stalled.
                print(
                    f"closure-watchdog: {repo}#{number} closed by {actor} at {closed_at}",
                    flush=True,
                )
                closing_pr = find_closing_pr(events, parse_iso(closed_at))
                # Cheapest-first (#18151): the sub_issues call is a per-issue
                # gh request, and decide_close can only fire for a policed
                # automation actor with no human close in the guard window —
                # every other close is left untouched regardless of its open
                # sub-issues, so only fetch the count when it can matter.
                if actor in AUTOMATION_ACTORS and not human_before:
                    open_subs = _read_with_retry(
                        client.open_sub_issue_count, repo, number
                    )
                else:
                    open_subs = 0
            except RuntimeError as exc:
                # Non-fatal (#18190): log, skip, and cap the watermark at
                # this close so it is re-examined next run. The close time
                # comes from the timeline when it was read, else from the
                # issue list entry itself.
                skipped_at = closed_at or issue.get("closed_at")
                print(
                    f"closure-watchdog: {repo}#{number} SKIPPED — {exc}",
                    flush=True,
                )
                if skipped_at and (skip_floor is None or skipped_at < skip_floor):
                    skip_floor = skipped_at
                continue
            examined.append(closed_at)
            rules, _reason = decide_close(
                actor=actor,
                human_close_before=human_before,
                open_sub_issues=open_subs,
                closing_pr=closing_pr,
                issue_number=number,
            )
            if not rules:
                continue
            action = {
                "repo": repo,
                "issue": number,
                "actor": actor,
                "closed_at": closed_at,
                "closing_pr": closing_pr["number"] if closing_pr else None,
                "rules": rules,
                "dry_run": dry_run,
            }
            if not dry_run:
                try:
                    _retry_once(client.reopen, repo, number)
                except RuntimeError as exc:
                    # Still closed, so treat it like a skipped read: cap the
                    # watermark here and the next run re-examines it.
                    print(
                        f"closure-watchdog: {repo}#{number} reopen FAILED — {exc}",
                        flush=True,
                    )
                    examined.pop()
                    if skip_floor is None or closed_at < skip_floor:
                        skip_floor = closed_at
                    continue
                # Reopened: the issue has left the closed-issue scan, so a
                # failed label removal or comment must be remembered and
                # retried on later runs, never dropped (#21327).
                left = finish_repair(
                    client,
                    {
                        "repo": repo,
                        "issue": number,
                        "body": evidence_comment(
                            actor=actor,
                            closed_at=closed_at,
                            closing_pr=closing_pr,
                            rules=rules,
                        ),
                        "steps": list(REPAIR_STEPS),
                    },
                )
                if left is not None:
                    action["pending_repair"] = left
            actions.append(action)
        finally:
            # Checkpoint after every issue, on every path — examined,
            # skipped, no close event, reopen failed, and a kill
            # (KeyboardInterrupt/SystemExit) mid-iteration — so the
            # state file always holds the running watermark.
            if on_progress is not None:
                pending = list(unresolved)
                if pending_blocked[idx + 1]:
                    pending.append(None)
                elif pending_min[idx + 1] is not None:
                    pending.append(pending_min[idx + 1])
                running = _running_watermark(
                    examined, skip_floor, watermark_iso, pending
                )
                if running is not None:
                    try:
                        on_progress(running)
                    except OSError as exc:
                        # A failed checkpoint must never mask the
                        # iteration's outcome; the next checkpoint
                        # (or the per-repo save) retries the write.
                        print(
                            f"closure-watchdog: {repo}: checkpoint "
                            f"save failed — {exc}",
                            flush=True,
                        )
    if skip_floor is not None:
        before_skip = [c for c in examined if c < skip_floor]
        new_watermark = max(before_skip) if before_skip else watermark_iso
    elif examined:
        new_watermark = max(examined)
    else:
        new_watermark = watermark_iso
    return actions, new_watermark


def load_state(path):
    if path and Path(path).exists():
        return json.loads(Path(path).read_text())
    return {}


def save_state(path, state):
    if path:
        # Atomic write (#19279): write a sibling temp file, fsync,
        # then rename over the target — the same temp-file + rename
        # pattern as host-health-collector / invariant-sweeper. A
        # truncate-in-place write here could leave the watermark
        # file empty or half-written if the run is killed mid-save,
        # and load_state would then raise on the unparsable file,
        # defeating the per-repo crash-resume design (#18151). A
        # leftover .tmp from a crashed save is ignored by load_state
        # (it reads only the target path) and overwritten next save.
        target = Path(path)
        tmp = target.with_name(target.name + ".tmp")
        with tmp.open("w") as fh:
            fh.write(json.dumps(state, indent=2, sort_keys=True) + "\n")
            fh.flush()
            os.fsync(fh.fileno())
        tmp.replace(target)


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument(
        "--dry-run",
        action="store_true",
        help="report wrongful closes without reopening",
    )
    ap.add_argument(
        "--state",
        default=str(Path(__file__).with_name("state.json")),
        help="watermark state file (default: state.json beside the script)",
    )
    ap.add_argument(
        "--repo",
        action="append",
        dest="repos",
        help="repo to police (repeatable; default: the app-covered set)",
    )
    args = ap.parse_args(argv)

    state = load_state(args.state)
    client = GhClient()
    total = 0
    pending = state.get(PENDING_KEY) or []
    if pending and not args.dry_run:
        pending = retry_pending_repairs(client, pending)
        state[PENDING_KEY] = pending
        save_state(args.state, state)
    for repo in args.repos or REPOS:
        def _checkpoint(wm, repo=repo):
            # Persist the running watermark as the repo is swept
            # (see _running_watermark), so a run killed mid-repo
            # resumes from the last examined close. save_state is
            # atomic (#19279), so a kill during the save itself is
            # safe too.
            if state.get(repo) != wm:
                state[repo] = wm
                save_state(args.state, state)

        actions, new_watermark = process_repo(
            client,
            repo,
            state.get(repo),
            dry_run=args.dry_run,
            on_progress=None if args.dry_run else _checkpoint,
        )
        state[repo] = new_watermark
        owed = [a["pending_repair"] for a in actions if a.get("pending_repair")]
        if owed:
            state[PENDING_KEY] = (state.get(PENDING_KEY) or []) + owed
        # Save per repo, as each repo finishes (#18151): a run killed
        # mid-way (timeout, restart) keeps the progress it made
        # instead of restarting every repo from the same watermarks.
        if not args.dry_run:
            save_state(args.state, state)
        total += len(actions)
        for a in actions:
            verb = "WOULD REOPEN" if a["dry_run"] else "REOPENED"
            print(
                f"{verb} {a['repo']}#{a['issue']} closed by {a['actor']} "
                f"at {a['closed_at']} rules={','.join(a['rules'])} "
                f"closing_pr={a['closing_pr']}"
            )
    if not args.dry_run:
        if not state.get(PENDING_KEY):
            state.pop(PENDING_KEY, None)
        save_state(args.state, state)
    owed = len(state.get(PENDING_KEY) or [])
    if owed:
        print(f"closure-watchdog: {owed} repair(s) still owed, retried next run")
    print(f"closure-watchdog: {total} wrongful close(s) handled")
    return 0


if __name__ == "__main__":
    sys.exit(main())
