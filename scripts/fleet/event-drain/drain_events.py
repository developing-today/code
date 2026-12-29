#!/usr/bin/env python3
"""C2 event drain runner (#9570 design record D2/D4/D5; slices C2-S2 #17077, C2-S3 #17078).

The github-ci Worker (slice C2-S1, #15834) is the intake of record: it
appends raw events and derived per-kind queue rows to the fleet-queue
`events` log and raises `drain-due:<kind>` in `agent_watermarks` when a
kind's queue crosses its threshold (count leg on append, age leg on the
Worker's 5-minute cron). This runner is the drain half:

- For each due kind it reads the events rows with id greater than the
  `drain:<kind>` cursor, up to the high water read at drain start
  (D2). Rows arriving mid-drain are above the high water and wait for
  the next drain — the cursor never advances past the start high
  water.
- For each event it ensures a task minds the item (D5) through the
  sanctioned CLI enqueue path (`fleet queue enqueue`), deduplicated
  per item. The cursor advances after each fully handled row and is
  persisted immediately, so a failed drain resumes from the last
  fully handled row.
- It clears `drain-due:<kind>` only after the cursor has advanced to
  the high water (D4 step 4). A drain that fails mid-kind leaves the
  signal set, so the next detector pass wakes Muse again.
- It makes no claim, merges nothing, and closes nothing (D5).
- It writes one report per drain: the configured store's safe endpoint
  identity (scheme/host and the known queue path; any other path is
  redacted), counts by kind, the tasks created or found, and quota
  current + projected. Credentials, URL query/fragment data, and
  unrecognized path segments never appear in the report. The projected
  line comes from C4's prediction records; where no prediction is
  available the line says so rather than guessing (D5).

Dedupe keys: for issues and PRs the drain uses the SAME canonical
keys the coverage-reconcile importer and the stale-PR warden use
(`repo-health:v1:triage:<repo>:issue:<n>` and
`repo-health:v1:pr:<repo>:pr:<n>`, scripts/fleet/queue-reconcile), so
the drain and the importer never create twin tasks for one item —
that is the property design D5 names; the design's `gh:<repo>#<n>`
shorthand predates the importer's canonical form. Kinds with no
importer equivalent use the design's keys: `ci:<repo>:<run_id>` for
ci_failure and `mention:<comment_id>` for mention.

Usage:
    drain_events.py [--run] [--kind KIND ...] [--all-kinds]
                    [--turso-url URL] [--token-file PATH]
                    [--fleet PATH] [--fixture JSON] [--now ISO8601]
                    [--quota-file PATH]

`--quota-file` (env `EVENT_DRAIN_QUOTA_FILE`) points at a JSON
record `{"current": ..., "projected": ...}` written by the quota
gatherer + C4's prediction records; it sources the report's quota
lines in live mode (in fixture mode it overrides the fixture's
embedded `quota` when given). A malformed or unreadable quota file
is a configuration error (exit 2), never a silent fall back to the
unavailable lines.

Default is observe-only: the run reports what it *would* ensure and
writes nothing (no enqueue, no cursor move, no signal clear). Pass
`--run` to actually drain. `--fixture` replaces the Turso store and
the enqueue path with a JSON file shaped
`{"events": [...], "watermarks": {...}, "quota": {...}}`, so the
whole decision path runs offline in tests; in fixture mode `--run`
still never touches a live queue — enqueues go to the fixture's
recording fake and watermark changes stay in memory (the report
shows them).

Exit codes: 0 = drain completed (a kind may report a failure and
keep its signal — that is a completed drain with a named failure),
2 = configuration/usage error, 3 = the store could not be read at
all (a failure never masquerades as "nothing due").
"""

from __future__ import annotations

import argparse
from collections.abc import Iterator
import json
import math
import os
import subprocess
import sys
import tempfile
from datetime import datetime, timezone
from pathlib import Path
from urllib.parse import urlsplit

# The queued kinds, in the design D3 threshold-table order. This list
# mirrors QUEUE_KINDS in the one checked-in thresholds file
# (pkgs/github-ci/worker/src/thresholds.ts); test_drain_events.py
# carries a drift guard that parses that file when it is present.
# Log-only kinds (push, sub_issues, other actions) are absent on
# purpose: they never raise a drain signal and are never drained.
QUEUED_KINDS: list[str] = ["issue_new", "pr_open", "ci_failure", "mention", "pr_review"]

# The four pilot queues and the repo each one covers — the same map
# the coverage-reconcile importer uses (its PILOT_QUEUES). A repo
# outside this map has no pilot queue; its events are reported as
# unrouted, never silently dropped.
PILOT_QUEUES: dict[str, str] = {
    "repo-health-code-pilot": "developing-today/code",
    "repo-health-opencode-pilot": "developing-today-forks/opencode",
    "repo-health-openchamber-pilot": "developing-today-forks/openchamber",
    "repo-health-nix-pilot": "dezren39/darwin-nix",
}
REPO_QUEUES: dict[str, str] = {repo: queue for queue, repo in PILOT_QUEUES.items()}


def queue_now(now: datetime | None = None) -> str:
    """Queue-backend timestamp format: whole seconds, Z."""
    return (now or datetime.now(timezone.utc)).strftime("%Y-%m-%dT%H:%M:%SZ")


# ---------------------------------------------------------------------------
# Store: the events log + agent_watermarks (fleet-queue Turso store)
# ---------------------------------------------------------------------------


class StoreError(Exception):
    pass


def report_endpoint_identity(url: str) -> str:
    """Return the configured route identity without URL-carried secrets.

    Only the known queue D1 path is echoed. Any other path is represented by
    a placeholder, while URL query/fragment/userinfo are never serialized.
    """
    try:
        parsed = urlsplit(url)
        host = parsed.hostname
        port = parsed.port
    except ValueError as exc:
        raise StoreError("invalid turso URL") from exc
    if not host:
        raise StoreError("invalid turso URL")
    authority = f"[{host}]" if ":" in host else host
    if port is not None and port != 443:
        authority = f"{authority}:{port}"
    path = parsed.path.rstrip("/")
    if path not in ("", "/db/fleet-queue"):
        path = "/<redacted-path>"
    return f"{parsed.scheme}://{authority}{path}"


def _targ(value):
    return {"type": "null"} if value is None else {"type": "text", "value": str(value)}


def _iarg(value):
    return (
        {"type": "null"}
        if value is None
        else {"type": "integer", "value": str(int(value))}
    )


class TursoStore:
    """Live store over the libSQL /v2/pipeline HTTP route — the same
    route and typed-arg shape the Worker's client uses
    (pkgs/github-ci/worker/src/turso.ts). Statements use typed args,
    never string interpolation."""

    def __init__(self, url: str, token: str):
        if not url or not token:
            raise StoreError("turso url/token unset")
        self.url = url.rstrip("/")
        try:
            parsed = urlsplit(self.url)
        except ValueError as exc:
            raise StoreError("invalid turso URL") from exc
        if (
            parsed.scheme != "https"
            or not parsed.hostname
            or parsed.username
            or parsed.password
            or parsed.query
            or parsed.fragment
            or any(ord(ch) < 33 or ord(ch) > 126 or ch in '"\\' for ch in self.url)
        ):
            raise StoreError("invalid turso URL")
        if any(ord(ch) < 33 or ord(ch) > 126 or ch in '"\\' for ch in token):
            raise StoreError("turso token contains unsupported characters")
        self.endpoint_identity = report_endpoint_identity(self.url)
        self.token = token

    def _pipeline(self, stmts: list[dict]) -> list[dict]:
        # The pipeline body: one execute request per statement + close.
        requests = []
        for s in stmts:
            stmt = {"sql": s["sql"]}
            if s.get("args"):
                stmt["args"] = s["args"]
            requests.append({"type": "execute", "stmt": stmt})
        requests.append({"type": "close"})
        # The installed Muse detector reaches this same gateway with curl;
        # Python urllib is rejected by Cloudflare's bot screen (HTTP 403 /
        # error 1010) even though the endpoint, token, and SQL are valid.
        # Feed the curl config over stdin so the bearer token and request body
        # stay out of argv and disk, matching the fleet monitor's Turso client.
        body = json.dumps({"requests": requests}, ensure_ascii=False)
        config = "\n".join(
            [
                f'url = "{self.url}/v2/pipeline"',
                'request = "POST"',
                f'header = "Authorization: Bearer {self.token}"',
                'header = "Content-Type: application/json"',
                f"data = {json.dumps(body, ensure_ascii=False)}",
                "fail",
                "silent",
                "show-error",
                "max-time = 60",
            ]
        )
        try:
            res = subprocess.run(
                ["curl", "--disable", "--globoff", "--config", "-"],
                input=config.encode("utf-8"),
                capture_output=True,
                timeout=65,
            )
        except (OSError, subprocess.TimeoutExpired) as exc:
            raise StoreError("turso pipeline request failed") from exc
        if res.returncode != 0:
            raise StoreError(
                f"turso pipeline request failed (curl exit {res.returncode})"
            )
        try:
            stdout = (
                res.stdout.decode("utf-8")
                if isinstance(res.stdout, bytes)
                else res.stdout
            )
            out = json.loads(stdout)
        except (UnicodeDecodeError, ValueError) as exc:
            raise StoreError("turso pipeline returned malformed JSON") from exc
        results = out.get("results") if isinstance(out, dict) else None
        if not isinstance(results, list):
            raise StoreError(
                "turso pipeline failed: malformed response (missing results)"
            )
        for r in results:
            if isinstance(r, dict) and r.get("type") == "error":
                error = r.get("error")
                if not isinstance(error, dict) or not isinstance(
                    error.get("message"), str
                ):
                    raise StoreError("turso pipeline returned a malformed error record")
                # Gateway diagnostics may echo SQL bindings; keep them out
                # of the drain report and error stream.
                raise StoreError("turso pipeline reported a statement error")
        if len(results) != len(stmts) + 1:
            raise StoreError("turso pipeline returned an incomplete response batch")
        for result in results[:-1]:
            response = result.get("response") if isinstance(result, dict) else None
            if (
                not isinstance(result, dict)
                or result.get("type") != "ok"
                or not isinstance(response, dict)
                or response.get("type") != "execute"
                or not isinstance(response.get("result"), dict)
                or not isinstance(response["result"].get("cols"), list)
                or not isinstance(response["result"].get("rows"), list)
            ):
                raise StoreError("turso pipeline returned a malformed execute result")
        close = results[-1]
        if (
            not isinstance(close, dict)
            or close.get("type") != "ok"
            or not isinstance(close.get("response"), dict)
            or close["response"].get("type") != "close"
        ):
            raise StoreError("turso pipeline did not confirm the close request")
        return results

    def _rows(self, sql: str, args: list) -> list[list]:
        results = self._pipeline([{"sql": sql, "args": args}])
        first = results[0] if results else {}
        result = (first.get("response") or {}).get("result") or {}
        return result.get("rows") or []

    @staticmethod
    def _cell_text(cell) -> str | None:
        if not isinstance(cell, dict) or cell.get("type") == "null":
            return None
        return str(cell.get("value"))

    @staticmethod
    def _cell_int(cell) -> int | None:
        text = TursoStore._cell_text(cell)
        if text is None:
            return None
        try:
            return int(text)
        except ValueError:
            return None

    def get_watermark(self, key: str) -> str | None:
        rows = self._rows(
            "SELECT value FROM agent_watermarks WHERE key = ?", [_targ(key)]
        )
        return self._cell_text(rows[0][0]) if rows else None

    def set_watermark(self, key: str, value: str, now_iso: str) -> None:
        self._pipeline(
            [
                {
                    "sql": (
                        "INSERT INTO agent_watermarks (key, value, updated_at) VALUES (?, ?, ?) "
                        "ON CONFLICT(key) DO UPDATE SET value = excluded.value, "
                        "updated_at = excluded.updated_at "
                        "WHERE CAST(excluded.value AS INTEGER) > "
                        "COALESCE(CAST(agent_watermarks.value AS INTEGER), 0)"
                    ),
                    "args": [_targ(key), _targ(value), _targ(now_iso)],
                }
            ]
        )

    def clear_if_caught_up(self, kind: str, high: int) -> bool:
        # Check for concurrent arrivals in the DELETE itself. A separate
        # read followed by an unconditional delete loses the next wake.
        key = f"drain-due:{kind}"
        self._rows(
            "DELETE FROM agent_watermarks WHERE key = ? "
            "AND NOT EXISTS (SELECT 1 FROM events WHERE kind = ? AND id > ?)",
            [_targ(key), _targ(kind), _iarg(high)],
        )
        return self.get_watermark(key) is None

    def high_water(self, kind: str) -> int:
        rows = self._rows("SELECT MAX(id) FROM events WHERE kind = ?", [_targ(kind)])
        value = self._cell_int(rows[0][0]) if rows else None
        return value or 0

    def events_between(self, kind: str, cursor: int, high: int) -> Iterator[dict]:
        # Bound each gateway response even on a first drain.
        # Continue from the last ID, never an offset.
        while cursor < high:
            rows = self._rows(
                "SELECT id, kind, detail, created_at FROM events "
                "WHERE kind = ? AND id > ? AND id <= ? ORDER BY id ASC LIMIT 100",
                [_targ(kind), _iarg(cursor), _iarg(high)],
            )
            if not rows:
                raise StoreError("drain page ended before the start high water")
            for row in rows:
                event_id = self._cell_int(row[0])
                if event_id is None or not cursor < event_id <= high:
                    raise StoreError("invalid drain event order")
                cursor = event_id
                detail_raw = self._cell_text(row[2])
                try:
                    detail = json.loads(detail_raw) if detail_raw else {}
                except ValueError:
                    detail = {}
                yield {
                    "id": event_id,
                    "kind": self._cell_text(row[1]),
                    "detail": detail if isinstance(detail, dict) else {},
                    "created_at": self._cell_text(row[3]),
                }


class FixtureStore:
    """In-memory store for tests and offline runs. Mutations are kept
    in memory and exposed on `.watermarks` so a test (or a fixture
    report) can see exactly what a live run would have written."""

    def __init__(self, events: list[dict], watermarks: dict[str, str]):
        self.events = sorted(events, key=lambda e: int(e["id"]))
        self.watermarks = dict(watermarks)

    def get_watermark(self, key: str) -> str | None:
        return self.watermarks.get(key)

    def set_watermark(self, key: str, value: str, now_iso: str) -> None:
        self.watermarks[key] = value

    def clear_if_caught_up(self, kind: str, high: int) -> bool:
        if self.high_water(kind) > high:
            return False
        self.watermarks.pop(f"drain-due:{kind}", None)
        return True

    def high_water(self, kind: str) -> int:
        ids = [int(e["id"]) for e in self.events if e.get("kind") == kind]
        return max(ids) if ids else 0

    def events_between(self, kind: str, cursor: int, high: int) -> list[dict]:
        return [
            e
            for e in self.events
            if e.get("kind") == kind and cursor < int(e["id"]) <= high
        ]

    def append_event(self, event: dict) -> None:
        """Test helper: a row arriving mid-drain."""
        self.events.append(event)
        self.events.sort(key=lambda e: int(e["id"]))


# ---------------------------------------------------------------------------
# Enqueue: ensure a task minds the item (fleet queue enqueue CLI)
# ---------------------------------------------------------------------------


class EnqueueError(Exception):
    pass


def dedupe_key_for(kind: str, detail: dict) -> str | None:
    """The per-item dedupe key (module docstring carries the why)."""
    repo = detail.get("repo")
    if kind == "issue_new":
        number = detail.get("number")
        return (
            f"repo-health:v1:triage:{repo}:issue:{number}" if repo and number else None
        )
    if kind in ("pr_open", "pr_review"):
        number = detail.get("number")
        return f"repo-health:v1:pr:{repo}:pr:{number}" if repo and number else None
    if kind == "ci_failure":
        run_id = detail.get("run_id")
        return f"ci:{repo}:{run_id}" if repo and run_id else None
    if kind == "mention":
        comment_id = detail.get("comment_id")
        return f"mention:{comment_id}" if comment_id else None
    return None


def packet_for(kind: str, detail: dict, checked_at: str) -> dict | None:
    """The repo-task/v1 packet ensuring a task minds this event's
    item. Returns None when the event lacks the fields its kind
    needs (reported as unroutable, never guessed at)."""
    repo = detail.get("repo")
    queue = REPO_QUEUES.get(repo or "")
    key = dedupe_key_for(kind, detail)
    if not repo or not key:
        return None
    number = detail.get("number")
    url = (
        f"https://github.com/{repo}/issues/{number}"
        if number
        else f"https://github.com/{repo}"
    )
    if kind == "issue_new":
        title = detail.get("title") or f"issue {number}"
        return {
            "title": f"Triage {repo}#{number}: {title}"[:180],
            "body": (
                f"Ensured by the C2 event drain (#9570, slice C2-S2): {url} was opened "
                "and its issue_new event crossed the drain threshold with no triage yet."
            ),
            "priority": 30,
            "dedupe_key": key,
            "payload": {
                "schema": "repo-task/v1",
                "kind": "triage",
                "repo": repo,
                "queue": queue,
                "issue": {
                    "number": number,
                    "url": url,
                    "title": title,
                    "state_checked_at": checked_at,
                },
                "problem": "A new issue needs triage: labels and priority per the standing triage rules.",
                "evidence": [
                    f"Event drain {checked_at}: issue_new event for {url}",
                    url,
                ],
                "acceptance": [
                    "Issue triaged per the standing triage doctrine: annotate, validate, and "
                    "either fix it in a small edit (merge with a closing keyword) or return it "
                    "to the queue for real work"
                ],
                "tests": ["Triage verdict recorded on the issue"],
                "scope": {
                    "include": [f"Triage of {repo}#{number}"],
                    "exclude": [
                        "Secrets, credentials, purchases, or Drew-only decisions"
                    ],
                },
                "risk": {"level": "low", "flags": ["event-drain"]},
                "priority_reason": "Normal (30): ensured by the event drain on the issue_new threshold.",
                "timebox_minutes": 45,
                "max_attempts": 1000,
                "context_refs": [url],
                "dedupe": {
                    "checked_at": checked_at,
                    "basis": "C2 event drain: issue_new event past the drain cursor.",
                },
            },
        }
    if kind in ("pr_open", "pr_review"):
        # C2-S3 (#17078): pr_open and pr_review share the PR's one
        # dedupe key, so a PR has exactly one minding task; the
        # pr_review packet is what makes that task *see* the review
        # when it is the event that creates the task, and its
        # evidence names the review either way.
        pr_url = f"https://github.com/{repo}/pull/{number}"
        if kind == "pr_open":
            trigger = detail.get("action") or "opened"
            action_text = f"was {trigger}"
            problem = (
                f"PR {trigger} and its event crossed the drain threshold; "
                "ensure a task reviews/shepherds it."
            )
            evidence = [
                f"Event drain {checked_at}: pr_open ({trigger}) event for {pr_url}",
                pr_url,
            ]
            acceptance = [
                "PR reviewed or shepherded to a recorded disposition (merge, changes, or park with a wake)"
            ]
        else:
            review_id = detail.get("review_id")
            review_ref = f"review {review_id}" if review_id else "a review"
            action_text = f"received a changes-requested review ({review_ref})"
            problem = (
                f"A pull_request_review submitted with changes requested ({review_ref}) crossed "
                "the drain threshold; the PR's task must see the review and mind the requested changes."
            )
            evidence = [
                f"Event drain {checked_at}: pr_review event for {pr_url} ({review_ref}, state: changes_requested)",
                pr_url,
            ]
            acceptance = [
                "Requested changes addressed or dispositioned on the PR (new commits, a reply to the review, or a park with a wake)"
            ]
        return {
            "title": f"Shepherd {repo}#{number}: PR {action_text} (event drain)"[:180],
            "body": (
                f"Ensured by the C2 event drain (#9570, slices C2-S2/C2-S3): {pr_url} {action_text}; "
                "a review/shepherd task must mind the PR."
            ),
            "priority": 40,
            "dedupe_key": key,
            "payload": {
                "schema": "repo-task/v1",
                "kind": "pr_shepherd",
                "repo": repo,
                "queue": queue,
                "issue": {
                    "number": number,
                    "url": pr_url,
                    "title": detail.get("title"),
                    "state_checked_at": checked_at,
                },
                "problem": problem,
                "evidence": evidence,
                "acceptance": acceptance,
                "tests": ["Disposition recorded on the PR"],
                "scope": {
                    "include": [f"Review/shepherd of PR {repo}#{number}"],
                    "exclude": [
                        "Secrets, credentials, purchases, or Drew-only decisions"
                    ],
                },
                "risk": {"level": "low", "flags": ["event-drain"]},
                "priority_reason": "Normal (40): ensured by the event drain on the pr threshold.",
                "timebox_minutes": 45,
                "max_attempts": 1000,
                "context_refs": [pr_url],
                "dedupe": {
                    "checked_at": checked_at,
                    "basis": f"C2 event drain: {kind} event past the drain cursor.",
                },
            },
        }
    if kind == "ci_failure":
        run_id = detail.get("run_id")
        run_url = f"https://github.com/{repo}/actions/runs/{run_id}"
        return {
            "title": f"CI failure {repo}: run {run_id} ({detail.get('workflow') or 'workflow'})"[
                :180
            ],
            "body": (
                f"Ensured by the C2 event drain (#9570, slices C2-S2/C2-S3): workflow run {run_id} "
                f"completed with failure on the default branch of {repo}"
                + (f" ({detail['branch']})" if detail.get("branch") else "")
                + "."
            ),
            "priority": 40,
            "dedupe_key": key,
            "payload": {
                "schema": "repo-task/v1",
                "kind": "ci_failure",
                "repo": repo,
                "queue": queue,
                "issue": {
                    "number": number,
                    "url": run_url,
                    "title": detail.get("workflow"),
                    "state_checked_at": checked_at,
                },
                "problem": "A default-branch workflow run failed; a task must mind the failing run.",
                "evidence": [
                    f"Event drain {checked_at}: ci_failure event for run {run_id}"
                    + (
                        f" on branch {detail['branch']}" if detail.get("branch") else ""
                    ),
                    run_url,
                ],
                "acceptance": [
                    "Failing run dispositioned: fixed forward, or filed as an issue with the failure evidence"
                ],
                "tests": ["Disposition recorded on the run's issue or the queue task"],
                "scope": {
                    "include": [f"CI failure run {run_id} in {repo}"],
                    "exclude": [
                        "Secrets, credentials, purchases, or Drew-only decisions"
                    ],
                },
                "risk": {"level": "low", "flags": ["event-drain"]},
                "priority_reason": "Normal (40): ensured by the event drain on the ci_failure threshold (drains on first item).",
                "timebox_minutes": 45,
                "max_attempts": 1000,
                "context_refs": [run_url],
                "dedupe": {
                    "checked_at": checked_at,
                    "basis": "C2 event drain: ci_failure event past the drain cursor.",
                },
            },
        }
    if kind == "mention":
        comment_id = detail.get("comment_id")
        return {
            "title": f"Mention in {repo}#{number}: comment {comment_id} names a fleet identity"[
                :180
            ],
            "body": (
                f"Ensured by the C2 event drain (#9570, slice C2-S2): comment {comment_id} on "
                f"{url} names a configured fleet identity; a task must answer the mention."
            ),
            "priority": 40,
            "dedupe_key": key,
            "payload": {
                "schema": "repo-task/v1",
                "kind": "mention",
                "repo": repo,
                "queue": queue,
                "issue": {
                    "number": number,
                    "url": url,
                    "title": detail.get("title"),
                    "state_checked_at": checked_at,
                },
                "problem": "A comment or review names a fleet identity and waits on a reply.",
                "evidence": [
                    f"Event drain {checked_at}: mention event for comment {comment_id} on {url}",
                    url,
                ],
                "acceptance": [
                    "Mention answered or dispositioned on the thread it arrived on"
                ],
                "tests": ["Reply or disposition recorded on the thread"],
                "scope": {
                    "include": [f"Mention {comment_id} on {repo}#{number}"],
                    "exclude": [
                        "Secrets, credentials, purchases, or Drew-only decisions"
                    ],
                },
                "risk": {"level": "low", "flags": ["event-drain"]},
                "priority_reason": "Normal (40): ensured by the event drain on the mention threshold (drains on first item).",
                "timebox_minutes": 45,
                "max_attempts": 1000,
                "context_refs": [url],
                "dedupe": {
                    "checked_at": checked_at,
                    "basis": "C2 event drain: mention event past the drain cursor.",
                },
            },
        }
    return None


class FleetEnqueuer:
    """Live enqueue through the sanctioned CLI path — the same call
    the coverage-reconcile importer makes. A dedupe hit on a live
    task is `existing`, not an error: ensuring is idempotent."""

    def __init__(
        self,
        fleet: str = "fleet",
        broker_url: str | None = None,
        token_file: str | None = None,
    ):
        self.fleet = fleet
        self.broker_url = broker_url
        self.token_file = token_file

    def ensure(self, packet: dict) -> tuple[str, str]:
        queue = (packet.get("payload") or {}).get("queue")
        if not queue:
            raise EnqueueError(
                f"no pilot queue for repo {(packet.get('payload') or {}).get('repo')}"
            )
        with tempfile.NamedTemporaryFile("w", suffix=".json", delete=False) as tmp:
            json.dump(packet, tmp)
            tmp_path = tmp.name
        try:
            cmd = [self.fleet, "queue", "enqueue", tmp_path, "--queue", queue]
            if self.broker_url:
                cmd += ["--broker-url", self.broker_url]
            if self.token_file:
                cmd += ["--token-file", self.token_file]
            out = subprocess.run(cmd, capture_output=True, text=True, timeout=180)
        except (OSError, subprocess.TimeoutExpired) as exc:
            raise EnqueueError(f"could not run enqueue: {exc}") from exc
        finally:
            Path(tmp_path).unlink(missing_ok=True)
        if out.returncode != 0:
            raise EnqueueError(
                f"enqueue failed (rc={out.returncode}): {(out.stderr or out.stdout)[:300]}"
            )
        response = _enqueue_response(out.stdout)
        if (
            response.get("dedupe")
            or response.get("existing")
            or response.get("status") in ("existing", "duplicate")
        ):
            return "existing", str(
                response.get("task_id") or response.get("id") or packet["dedupe_key"]
            )
        return "created", str(
            response.get("task_id") or response.get("id") or packet["dedupe_key"]
        )


def _enqueue_response(stdout: str) -> dict:
    for line in reversed((stdout or "").strip().splitlines()):
        line = line.strip()
        if line.startswith("{"):
            try:
                parsed = json.loads(line)
                if isinstance(parsed, dict):
                    return parsed
            except ValueError:
                continue
    return {}


class RecordingEnqueuer:
    """Fixture/test enqueue: the first ensure of a dedupe key is
    `created`; a repeat of the same key returns the existing task —
    the queue's own dedupe semantics, recorded for assertions."""

    def __init__(self, fail_on_key: str | None = None):
        self.tasks: dict[str, str] = {}
        self.calls: list[str] = []
        self.fail_on_key = fail_on_key

    def ensure(self, packet: dict) -> tuple[str, str]:
        key = packet["dedupe_key"]
        self.calls.append(key)
        if self.fail_on_key is not None and key == self.fail_on_key:
            raise EnqueueError(f"injected failure for {key}")
        if key in self.tasks:
            return "existing", self.tasks[key]
        task_ref = f"task-{len(self.tasks) + 1}"
        self.tasks[key] = task_ref
        return "created", task_ref


# ---------------------------------------------------------------------------
# The drain
# ---------------------------------------------------------------------------


def read_cursor(store, kind: str) -> int:
    raw = store.get_watermark(f"drain:{kind}")
    try:
        value = int(raw) if raw is not None else 0
    except (TypeError, ValueError):
        value = 0
    return value if value > 0 else 0


def drain_kind(store, enqueuer, kind: str, now_iso: str, run: bool) -> dict:
    """Drain one kind per D2/D4/D5. Returns the kind's report entry.

    Cursor discipline: the high water is read once, at drain start;
    rows are handled in id order; the persisted cursor advances
    after each fully handled row and never past the high water; the
    drain-due signal is cleared only when the cursor has reached
    the high water with no failure. In observe mode nothing is
    enqueued and no watermark moves — the entry reports what a run
    would do (cursor/signal fields describe the live state).
    """
    cursor = read_cursor(store, kind)
    high = store.high_water(kind)
    rows = store.events_between(kind, cursor, high) if high > cursor else []
    entry = {
        "kind": kind,
        "cursor_before": cursor,
        "high_water": high,
        "read": 0,
        "created": 0,
        "found": 0,
        "unrouted": 0,
        "tasks": [],
        "failed_at": None,
        "error": None,
        "cursor_after": cursor,
        "signal_cleared": False,
    }
    handled_to = cursor
    for row in rows:
        entry["read"] += 1
        detail = row.get("detail") or {}
        packet = packet_for(kind, detail, now_iso)
        if packet is None:
            # No dedupe key / no pilot queue: the row cannot be
            # ensured. Count it and treat it as handled — parking the
            # whole kind behind one malformed row would stall every
            # later event; the report names the gap.
            entry["unrouted"] += 1
            handled_to = int(row["id"])
            if run:
                store.set_watermark(f"drain:{kind}", str(handled_to), now_iso)
            continue
        if not run:
            entry["tasks"].append(
                {
                    "dedupe_key": packet["dedupe_key"],
                    "outcome": "would-ensure",
                    "event_id": int(row["id"]),
                }
            )
            handled_to = int(row["id"])
            continue
        try:
            outcome, task_ref = enqueuer.ensure(packet)
        except EnqueueError as exc:
            entry["failed_at"] = int(row["id"])
            entry["error"] = str(exc)
            break
        entry["created" if outcome == "created" else "found"] += 1
        entry["tasks"].append(
            {
                "dedupe_key": packet["dedupe_key"],
                "outcome": outcome,
                "task": task_ref,
                "event_id": int(row["id"]),
            }
        )
        handled_to = int(row["id"])
        store.set_watermark(f"drain:{kind}", str(handled_to), now_iso)
    entry["cursor_after"] = handled_to if run else cursor
    # D4 step 4: clear the signal only after the cursor advanced to
    # the high water (which includes the already-caught-up case
    # cursor == high: everything up to the high water is handled).
    if run and entry["failed_at"] is None and handled_to >= high:
        entry["signal_cleared"] = store.clear_if_caught_up(kind, high)
        entry["cursor_after"] = handled_to
    return entry


def due_kinds(store, kinds: list[str]) -> list[str]:
    return [k for k in kinds if store.get_watermark(f"drain-due:{k}") is not None]


class QuotaError(Exception):
    pass


def load_quota_record(path: str) -> dict:
    """Load a quota record file ({"current": ..., "projected": ...})
    written by the quota gatherer + C4's prediction records. Either
    key may be absent — quota_lines says so plainly for that leg —
    but an unreadable or malformed file is a QuotaError: a drain
    whose operator named a record must not silently report the
    unavailable lines instead."""
    try:
        raw = Path(path).read_text()
    except OSError as exc:
        raise QuotaError(f"quota file unreadable: {exc}") from exc
    try:
        record = json.loads(raw)
    except ValueError as exc:
        raise QuotaError(f"quota file malformed: {exc}") from exc
    if not isinstance(record, dict):
        raise QuotaError("quota file malformed: top level is not a JSON object")
    return validate_quota(record)


def validate_quota(record) -> dict:
    """A quota record whose values can be printed on one report line
    each (#23869: a newline in `current` forged extra report lines,
    and `projected: 0` read as unavailable)."""
    if not isinstance(record, dict):
        raise QuotaError("quota record malformed: top level is not a JSON object")
    for key in ("current", "projected"):
        if key not in record or record[key] is None:
            continue
        value = record[key]
        if isinstance(value, str):
            if (
                not value
                or value != value.strip()
                or any(ord(ch) < 0x20 or ord(ch) == 0x7F for ch in value)
            ):
                raise QuotaError(
                    f"quota record malformed: {key!r} is not one clean line"
                )
        elif type(value) in (int, float):
            if not math.isfinite(value) or value < 0:
                raise QuotaError(
                    f"quota record malformed: {key!r} is not a finite count"
                )
        else:
            raise QuotaError(
                f"quota record malformed: {key!r} is not a string or number"
            )
    return record


def quota_lines(quota: dict | None) -> list[str]:
    """The report's quota lines (D5). Current comes from the quota
    gatherer's latest record when one is supplied; projected comes
    from C4's prediction records — where C4 has no prediction yet,
    the line says so rather than guessing."""
    quota = quota or {}
    current = quota.get("current")
    projected = quota.get("projected")
    lines = [
        f"quota current: {current}"
        if current is not None and current != ""
        else "quota current: unavailable (no gatherer record supplied)",
        f"quota projected: {projected}"
        if projected is not None and projected != ""
        else "quota projected: no C4 prediction available yet",
    ]
    return lines


def run_drain(
    store,
    enqueuer,
    now_iso: str,
    run: bool,
    kinds: list[str] | None = None,
    quota: dict | None = None,
) -> dict:
    selected = kinds if kinds is not None else due_kinds(store, QUEUED_KINDS)
    entries = [drain_kind(store, enqueuer, kind, now_iso, run) for kind in selected]
    return {
        "drained_at": now_iso,
        "mode": "run" if run else "observe",
        "store_endpoint": getattr(store, "endpoint_identity", "fixture"),
        "kinds": entries,
        "totals": {
            "read": sum(e["read"] for e in entries),
            "created": sum(e["created"] for e in entries),
            "found": sum(e["found"] for e in entries),
            "unrouted": sum(e["unrouted"] for e in entries),
            "failed": sum(1 for e in entries if e["failed_at"] is not None),
        },
        "quota": quota_lines(quota),
    }


def format_report(report: dict) -> str:
    lines = [f"event drain report {report['drained_at']} (mode: {report['mode']})"]
    lines.append(f"store endpoint: {report.get('store_endpoint', 'unknown')}")
    for e in report["kinds"]:
        lines.append(
            f"- {e['kind']}: read {e['read']} (cursor {e['cursor_before']} -> {e['cursor_after']}, "
            f"high water {e['high_water']}), created {e['created']}, found {e['found']}, "
            f"unrouted {e['unrouted']}, signal cleared: {'yes' if e['signal_cleared'] else 'no'}"
        )
        if e["failed_at"] is not None:
            lines.append(
                f"  FAILED at event {e['failed_at']}: {e['error']} — signal left set, cursor at last handled row"
            )
        for task in e["tasks"]:
            lines.append(f"  task {task['outcome']}: {task['dedupe_key']}")
    t = report["totals"]
    lines.append(
        f"totals: read {t['read']}, created {t['created']}, found {t['found']}, unrouted {t['unrouted']}, failed kinds {t['failed']}"
    )
    lines.extend(report["quota"])
    return "\n".join(lines)


class FixtureError(Exception):
    pass


def validate_fixture(fixture) -> tuple[list[dict], dict, dict | None]:
    """Shape-check a --fixture document (#23869).

    A list top level, `events` as a string, or an event without a
    usable id crashed with a traceback instead of the documented
    configuration error; a negative id silently read as nothing due.
    """
    if not isinstance(fixture, dict):
        raise FixtureError("fixture malformed: top level is not a JSON object")
    events = fixture.get("events", [])
    watermarks = fixture.get("watermarks", {})
    if not isinstance(events, list):
        raise FixtureError("fixture malformed: 'events' is not a list")
    if not isinstance(watermarks, dict) or any(
        not isinstance(k, str) or not isinstance(v, str) for k, v in watermarks.items()
    ):
        raise FixtureError("fixture malformed: 'watermarks' is not a string map")
    seen: set[int] = set()
    for event in events:
        if not isinstance(event, dict):
            raise FixtureError("fixture malformed: an event is not an object")
        if type(event.get("id")) is not int or event["id"] <= 0:
            raise FixtureError(
                "fixture malformed: an event id is not a positive integer"
            )
        if event["id"] in seen:
            raise FixtureError(f"fixture malformed: duplicate event id {event['id']}")
        seen.add(event["id"])
        if not isinstance(event.get("kind"), str) or not event["kind"]:
            raise FixtureError("fixture malformed: an event kind is not a string")
        if "detail" in event and not isinstance(event["detail"], dict):
            raise FixtureError("fixture malformed: an event detail is not an object")
    quota = fixture.get("quota")
    if quota is not None:
        try:
            quota = validate_quota(quota)
        except QuotaError as exc:
            raise FixtureError(str(exc)) from exc
    return events, watermarks, quota


def checked_now(value: str) -> str:
    """A --now stamp that is a real, timezone-aware, non-future time,
    normalized to the queue format (#23869: `garbage` and year-2999
    stamps were written into reports and watermark rows unchecked)."""
    try:
        parsed = datetime.fromisoformat(value.replace("Z", "+00:00"))
    except ValueError as exc:
        raise FixtureError(f"--now is not an ISO8601 timestamp: {value!r}") from exc
    if parsed.tzinfo is None:
        raise FixtureError(f"--now has no timezone: {value!r}")
    if parsed.timestamp() > datetime.now(timezone.utc).timestamp() + 300:
        raise FixtureError(f"--now is in the future: {value!r}")
    return queue_now(parsed.astimezone(timezone.utc))


class _Once(argparse.Action):
    """Refuse a repeated option instead of last-wins (#23869)."""

    def __call__(self, parser, namespace, values, option_string=None):
        if getattr(namespace, f"_seen_{self.dest}", False):
            parser.error(f"duplicate option: {option_string}")
        setattr(namespace, f"_seen_{self.dest}", True)
        setattr(namespace, self.dest, True if self.nargs == 0 else values)


# ---------------------------------------------------------------------------
# CLI
# ---------------------------------------------------------------------------


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(
        description="C2 event drain runner (#9570 slice C2-S2)", allow_abbrev=False
    )
    ap.add_argument(
        "--run",
        action=_Once,
        nargs=0,
        default=False,
        help="actually drain (default: observe-only)",
    )
    ap.add_argument(
        "--kind",
        action="append",
        dest="kinds",
        help="drain only this kind (repeatable); default: kinds whose drain-due signal is set",
    )
    ap.add_argument(
        "--all-kinds",
        action=_Once,
        nargs=0,
        default=False,
        help="drain every queued kind, signal or not",
    )
    ap.add_argument(
        "--turso-url", action=_Once, default=os.environ.get("TURSO_QUEUE_URL", "")
    )
    ap.add_argument(
        "--token-file",
        action=_Once,
        default=os.environ.get("TURSO_QUEUE_TOKEN_FILE", ""),
    )
    ap.add_argument(
        "--fleet", action=_Once, default=os.environ.get("FLEET_BIN", "fleet")
    )
    ap.add_argument(
        "--broker-url",
        action=_Once,
        default=os.environ.get("REPO_QUEUE_BROKER_URL", ""),
    )
    ap.add_argument(
        "--queue-token-file",
        action=_Once,
        default=os.environ.get("REPO_QUEUE_TOKEN_FILE", ""),
    )
    ap.add_argument(
        "--fixture",
        action=_Once,
        help="JSON fixture replacing the store and enqueue path (offline/tests)",
    )
    ap.add_argument(
        "--quota-file",
        action=_Once,
        default=os.environ.get("EVENT_DRAIN_QUOTA_FILE", ""),
        help='JSON quota record ({"current": ..., "projected": ...}) sourcing the report\'s quota lines; env EVENT_DRAIN_QUOTA_FILE',
    )
    ap.add_argument(
        "--now",
        action=_Once,
        help="ISO8601 timestamp to stamp the drain with (default: now, UTC)",
    )
    args = ap.parse_args(argv)

    for name in (
        "turso_url",
        "token_file",
        "fleet",
        "broker_url",
        "queue_token_file",
        "fixture",
        "quota_file",
        "now",
    ):
        value = getattr(args, name)
        if value is not None and value != "" and value != value.strip():
            print(
                f"--{name.replace('_', '-')} value is padded: {value!r}",
                file=sys.stderr,
            )
            return 2
    for name in ("fixture", "quota_file", "now", "fleet"):
        if getattr(args, f"_seen_{name}", False) and getattr(args, name) == "":
            print(f"empty --{name.replace('_', '-')} value", file=sys.stderr)
            return 2
    if args.all_kinds and args.kinds:
        print("--all-kinds and --kind are mutually exclusive", file=sys.stderr)
        return 2
    if args.kinds and len(set(args.kinds)) != len(args.kinds):
        print("duplicate --kind", file=sys.stderr)
        return 2
    try:
        now_iso = checked_now(args.now) if args.now else queue_now()
    except FixtureError as exc:
        print(str(exc), file=sys.stderr)
        return 2
    quota = None
    if args.quota_file:
        try:
            quota = load_quota_record(args.quota_file)
        except QuotaError as exc:
            print(str(exc), file=sys.stderr)
            return 2
    if args.fixture:
        try:
            fixture = json.loads(Path(args.fixture).read_text())
        except (OSError, ValueError) as exc:
            print(f"fixture unreadable: {exc}", file=sys.stderr)
            return 2
        try:
            events, watermarks, fixture_quota = validate_fixture(fixture)
        except FixtureError as exc:
            print(str(exc), file=sys.stderr)
            return 2
        store = FixtureStore(events, watermarks)
        enqueuer = RecordingEnqueuer()
        if quota is None:
            quota = fixture_quota
    else:
        token = ""
        if args.token_file:
            try:
                token = Path(args.token_file).read_text().strip()
            except OSError as exc:
                print(f"token file unreadable: {exc}", file=sys.stderr)
                return 2
        token = token or os.environ.get("TURSO_QUEUE_TOKEN", "")
        try:
            store = TursoStore(args.turso_url, token)
        except StoreError as exc:
            print(f"store configuration error: {exc}", file=sys.stderr)
            return 2
        enqueuer = FleetEnqueuer(
            args.fleet, args.broker_url or None, args.queue_token_file or None
        )

    kinds = QUEUED_KINDS if args.all_kinds else args.kinds
    if kinds is not None:
        unknown = [k for k in kinds if k not in QUEUED_KINDS]
        if unknown:
            print(
                f"unknown kind(s): {', '.join(unknown)} (queued kinds: {', '.join(QUEUED_KINDS)})",
                file=sys.stderr,
            )
            return 2
    try:
        report = run_drain(
            store, enqueuer, now_iso, run=args.run, kinds=kinds, quota=quota
        )
    except StoreError as exc:
        print(f"store read failed: {exc}", file=sys.stderr)
        return 3
    print(format_report(report))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
